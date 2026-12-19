use crate::events::{AgentHookPayload, AppEvent, EventBus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, FindWindowW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SendMessageTimeoutW, SetForegroundWindow,
    ShowWindow, SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_RESTORE, WM_COPYDATA,
};

pub const COPYDATA_MAGIC_AGENT: usize = 0x4E57_4147; // "NWAG"

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn friendly_tool_label(raw_tool: &str) -> String {
    let lower = raw_tool.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return "Working...".to_string();
    }
    if lower.contains("run_command") || lower.contains("command") || lower.contains("terminal") {
        return "Running command".to_string();
    }
    if lower.contains("edit_file") || lower.contains("replace") {
        return "Editing code".to_string();
    }
    if lower.contains("write_file") {
        return "Writing file".to_string();
    }
    if lower.contains("read_file") || lower.contains("view_file") {
        return "Reading code".to_string();
    }
    if lower.contains("search_web") {
        return "Searching web".to_string();
    }
    if lower.contains("grep") || lower.contains("find") || lower.contains("search") {
        return "Searching files".to_string();
    }
    if lower.contains("browser") {
        return "Browsing web".to_string();
    }
    if lower.contains("subagent") || lower.contains("swarm") {
        return "Coordinating agent".to_string();
    }
    if lower.contains("mcp") {
        return "Using MCP tool".to_string();
    }
    if lower.contains("image") {
        return "Generating visual".to_string();
    }
    let clean = lower.replace('_', " ");
    let mut chars = clean.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Working...".to_string(),
    }
}

fn truncate_clean(s: &str, max_chars: usize) -> String {
    let compact = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = compact.chars().count();
    if count <= max_chars {
        compact
    } else {
        let head: String = compact.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{}...", head)
    }
}

/// Ultra-fast CLI entrypoint for official Antigravity Lifecycle Hooks (`hooks.json`).
/// Runs BEFORE any GUI/Direct2D/COM init, finishes in ~3-5ms, and always fails open.
pub fn try_run_hook_cli() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    let mut hook_event_arg: Option<String> = None;
    while let Some(arg) = args.next() {
        if arg == "--hook" {
            hook_event_arg = Some(args.next().unwrap_or_default());
            break;
        }
    }
    let cli_event = hook_event_arg?;

    // Read JSON payload from Antigravity stdin (bounded safely)
    let mut raw_stdin = String::new();
    let _ = io::stdin().take(256 * 1024).read_to_string(&mut raw_stdin);
    let json: Value = serde_json::from_str(raw_stdin.trim()).unwrap_or(Value::Null);

    let event_name = json
        .get("hookEventName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(cli_event);

    let tool_name = json
        .get("toolCall")
        .and_then(|tc| tc.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let model_name = json
        .get("modelName")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let last_prompt = json
        .get("lastUserInput")
        .and_then(|v| v.as_str())
        .map(|s| truncate_clean(s, 72))
        .unwrap_or_default();

    let step_idx = json
        .get("stepIdx")
        .or_else(|| json.get("initialNumSteps"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    let err_str = json
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let termination_reason = json
        .get("terminationReason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let is_error = !err_str.is_empty() || termination_reason == "ERROR";

    let action_label = match event_name.as_str() {
        "SessionStart" => "Ready".to_string(),
        "PreInvocation" => "Thinking...".to_string(),
        "PreToolUse" => friendly_tool_label(&tool_name),
        "PostToolUse" => {
            if is_error {
                "Tool error".to_string()
            } else {
                "Thinking...".to_string()
            }
        }
        "PostInvocation" => "Thinking...".to_string(),
        "Stop" => {
            if is_error {
                "Turn stopped".to_string()
            } else {
                "Task complete".to_string()
            }
        }
        _ => "Working...".to_string(),
    };

    let payload = AgentHookPayload {
        event: event_name.clone(),
        action_label,
        tool_name,
        model_name,
        last_prompt,
        question_text: String::new(),
        plan_ready: false,
        step_idx,
        is_error,
        termination_reason,
    };

    // Deliver instantaneously to running NotchWin overlay via WM_COPYDATA (50ms timeout, fail-open)
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        send_copydata_to_overlay(&bytes);
    }

    // Emit strictly valid protojson response per Antigravity hooks.json contract
    match event_name.as_str() {
        "PreToolUse" => println!(r#"{{"decision":"allow"}}"#),
        "Stop" => println!(r#"{{"decision":"allow"}}"#),
        _ => println!("{{}}"),
    }

    Some(0)
}

fn send_copydata_to_overlay(bytes: &[u8]) {
    unsafe {
        let cls = wide_null("NotchWinOverlayClass");
        let title = wide_null("NotchWin");
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())) {
            if !hwnd.is_invalid() {
                let cds = COPYDATASTRUCT {
                    dwData: COPYDATA_MAGIC_AGENT,
                    cbData: bytes.len() as u32,
                    lpData: bytes.as_ptr() as *mut core::ffi::c_void,
                };
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&cds as *const COPYDATASTRUCT as isize),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    50,
                    None,
                );
            }
        }
    }
}

pub unsafe fn decode_copydata(lparam: LPARAM) -> Option<AgentHookPayload> {
    let ptr = lparam.0 as *const COPYDATASTRUCT;
    let cds = ptr.as_ref()?;
    if cds.dwData != COPYDATA_MAGIC_AGENT || cds.cbData == 0 || cds.cbData > 64 * 1024 || cds.lpData.is_null() {
        return None;
    }
    let slice = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
    serde_json::from_slice::<AgentHookPayload>(slice).ok()
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AgentControlFile {
    stop_requested: bool,
    requested_at_ms: u64,
}

fn control_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("NotchWin").join("agent_control.json")
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Signals `notchwin-hook.exe` to terminate/deny the active Antigravity agent turn via official hooks.json.
pub fn request_agent_stop() {
    let path = control_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ctrl = AgentControlFile {
        stop_requested: true,
        requested_at_ms: now_epoch_ms(),
    };
    if let Ok(json) = serde_json::to_string(&ctrl) {
        let _ = fs::write(path, json);
    }
}

pub fn clear_agent_stop() {
    let path = control_file_path();
    let ctrl = AgentControlFile {
        stop_requested: false,
        requested_at_ms: 0,
    };
    if let Ok(json) = serde_json::to_string(&ctrl) {
        let _ = fs::write(path, json);
    }
}

fn antigravity_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("Antigravity.exe") {
                    pids.insert(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

struct FindAgyCtx {
    pids: HashSet<u32>,
    found: Option<(HWND, u32)>,
}

unsafe extern "system" fn enum_agy_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FindAgyCtx);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if ctx.pids.contains(&pid) && GetWindowTextLengthW(hwnd) > 0 {
        ctx.found = Some((hwnd, pid));
        return BOOL(0); // stop enumeration
    }
    BOOL(1)
}

/// Restores (if minimized) and brings the Antigravity desktop window cleanly to the foreground.
pub fn focus_antigravity_window() -> bool {
    let pids = antigravity_pids();
    if pids.is_empty() {
        return false;
    }
    let mut ctx = FindAgyCtx { pids, found: None };
    unsafe {
        let _ = EnumWindows(
            Some(enum_agy_windows),
            LPARAM(&mut ctx as *mut FindAgyCtx as isize),
        );
        if let Some((hwnd, pid)) = ctx.found {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = AllowSetForegroundWindow(pid);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

pub fn is_antigravity_process_running() -> bool {
    !antigravity_pids().is_empty()
}

pub fn spawn_antigravity_monitor(bus: EventBus) {
    thread::Builder::new()
        .name("notchwin-agy-proc".into())
        .spawn(move || {
            let mut last_state: Option<bool> = None;
            loop {
                let running = is_antigravity_process_running();
                if last_state != Some(running) {
                    last_state = Some(running);
                    bus.send(AppEvent::AntigravityRunning(running));
                }
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("spawn antigravity monitor");
}
