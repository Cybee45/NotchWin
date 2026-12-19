use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_COPYDATA,
};

const COPYDATA_MAGIC_AGENT: usize = 0x4E57_4147;

#[derive(Serialize)]
struct AgentHookPayload {
    event: String,
    action_label: String,
    tool_name: String,
    model_name: String,
    last_prompt: String,
    question_text: String,
    plan_ready: bool,
    step_idx: u32,
    is_error: bool,
    termination_reason: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AgentControlFile {
    #[serde(default)]
    stop_requested: bool,
    #[serde(default)]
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

/// Checks whether the user pressed the Stop button in NotchWin within the last 20 seconds.
/// Consumes and clears the flag when triggered so future turns are never accidentally stopped.
fn consume_stop_request() -> bool {
    let path = control_file_path();
    let Ok(text) = fs::read_to_string(&path) else {
        return false;
    };
    let Ok(mut ctrl) = serde_json::from_str::<AgentControlFile>(text.trim_start_matches('\u{feff}')) else {
        return false;
    };
    if !ctrl.stop_requested {
        return false;
    }
    let fresh = now_epoch_ms().saturating_sub(ctrl.requested_at_ms) <= 20_000;
    ctrl.stop_requested = false;
    if let Ok(json) = serde_json::to_string(&ctrl) {
        let _ = fs::write(&path, json);
    }
    fresh
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn friendly_tool_label(raw_tool: &str) -> String {
    let lower = raw_tool.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return "Working...".to_string();
    }
    if lower.contains("ask_question") {
        return "Question for you".to_string();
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
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let head: String = compact.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{}...", head)
    }
}

fn send_copydata(bytes: &[u8]) {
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

fn main() {
    let cli_event = std::env::args().nth(1).unwrap_or_default();

    let mut raw_stdin = String::new();
    let _ = io::stdin().take(256 * 1024).read_to_string(&mut raw_stdin);
    let json: Value = serde_json::from_str(raw_stdin.trim()).unwrap_or(Value::Null);

    let event_name = json
        .get("hookEventName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(cli_event);

    let tool_call = json.get("toolCall");
    let tool_name = tool_call
        .and_then(|tc| tc.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let tool_args = tool_call.and_then(|tc| tc.get("args"));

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

    let err_str = json.get("error").and_then(|v| v.as_str()).unwrap_or("");
    let termination_reason = json
        .get("terminationReason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let is_error = !err_str.is_empty() || termination_reason == "ERROR";

    // Detect interactive question (ask_question) or executable plan artifact (RequestFeedback == true)
    let is_ask_question = tool_name.eq_ignore_ascii_case("ask_question");
    let question_text = if is_ask_question {
        tool_args
            .and_then(|a| a.get("questions"))
            .and_then(|q| q.as_array())
            .and_then(|arr| arr.first())
            .and_then(|q0| q0.get("question"))
            .and_then(|s| s.as_str())
            .map(|s| truncate_clean(s, 76))
            .unwrap_or_else(|| "Open Antigravity to choose an option".to_string())
    } else {
        String::new()
    };

    let artifact_meta = tool_args.and_then(|a| a.get("ArtifactMetadata"));
    let plan_ready = artifact_meta
        .and_then(|m| m.get("RequestFeedback"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let plan_summary = if plan_ready {
        artifact_meta
            .and_then(|m| m.get("Summary"))
            .and_then(|v| v.as_str())
            .map(|s| truncate_clean(s, 76))
            .unwrap_or_else(|| "Review plan & proceed in Antigravity".to_string())
    } else {
        String::new()
    };

    // Check if user requested Stop from NotchWin (applies cleanly on PreToolUse / PreInvocation / PostInvocation)
    let should_stop = matches!(
        event_name.as_str(),
        "PreToolUse" | "PreInvocation" | "PostInvocation"
    ) && consume_stop_request();

    if should_stop {
        let stop_payload = AgentHookPayload {
            event: "UserStopped".to_string(),
            action_label: "Stopped".to_string(),
            tool_name,
            model_name,
            last_prompt,
            question_text: String::new(),
            plan_ready: false,
            step_idx,
            is_error: false,
            termination_reason: "USER_CANCELED".to_string(),
        };
        if let Ok(bytes) = serde_json::to_vec(&stop_payload) {
            send_copydata(&bytes);
        }
        if event_name == "PreToolUse" {
            println!(r#"{{"decision":"deny","reason":"Stopped by user from NotchWin."}}"#);
        } else {
            println!(
                r#"{{"injectSteps":[{{"errorMessage":{{"userMessage":"Stopped from NotchWin."}}}}],"terminationBehavior":"terminate"}}"#
            );
        }
        return;
    }

    let effective_event = if event_name == "PreToolUse" && is_ask_question {
        "AskQuestion".to_string()
    } else if plan_ready && matches!(event_name.as_str(), "PreToolUse" | "PostToolUse") {
        "PlanArtifact".to_string()
    } else {
        event_name.clone()
    };

    let action_label = match effective_event.as_str() {
        "AskQuestion" => "Question for you".to_string(),
        "PlanArtifact" => "Preparing plan...".to_string(),
        "SessionStart" => "Ready".to_string(),
        "PreInvocation" | "PostInvocation" => "Thinking...".to_string(),
        "PreToolUse" => friendly_tool_label(&tool_name),
        "PostToolUse" => {
            if is_error {
                "Tool error".to_string()
            } else {
                "Thinking...".to_string()
            }
        }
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
        event: effective_event,
        action_label,
        tool_name,
        model_name,
        last_prompt,
        question_text: if !question_text.is_empty() {
            question_text
        } else {
            plan_summary
        },
        plan_ready,
        step_idx,
        is_error,
        termination_reason,
    };

    if let Ok(bytes) = serde_json::to_vec(&payload) {
        send_copydata(&bytes);
    }

    // Strict valid protojson output per official Antigravity hooks.json contract
    match event_name.as_str() {
        "PreToolUse" | "Stop" => println!(r#"{{"decision":"allow"}}"#),
        _ => println!("{{}}"),
    }
}
