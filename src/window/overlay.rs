use crate::config::{AppConfig, IslandMode};
use crate::events::{
    AgentPhase, AppEvent, EventBus, MediaStatus, NotificationKind, WM_APP_EVENT, WM_TRAY_ICON,
};
use crate::island::state::UiCommand;
use crate::island::{ActiveTab, IslandModel, TickPace, WIN_H, WIN_W};
use crate::render::RenderEngine;
use crate::system::antigravity::{
    clear_agent_stop, decode_copydata, focus_antigravity_window, request_agent_stop,
    spawn_antigravity_monitor,
};
use crate::system::audio_fft::spawn_audio_fft_service;
use crate::system::notifications::spawn_notification_listener;
use crate::system::power::query_power_status;
use crate::system::smtc::{spawn_media_service, MediaHandle};
use crate::system::startup::{is_startup_enabled, sync_startup_shortcut};
use crate::system::volume::{spawn_volume_service, VolumeHandle};
use crate::window::tray::{
    TrayIcon, MENU_EXIT, MENU_HIDE_CAPTURE, MENU_TEST_NOTIF, MENU_TOGGLE_DRAGON,
    MENU_TOGGLE_EXPAND, MENU_TOGGLE_HIDE, MENU_TOGGLE_MINIMAL_IDLE, MENU_TOGGLE_MODE,
    MENU_TOGGLE_STARTUP,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, HOT_KEY_MODIFIERS,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetWindowLongW, GetWindowRect, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowDisplayAffinity, SetWindowLongW,
    SetWindowPos, ShowWindow, TranslateMessage, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    MSG, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_COPYDATA, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

const TIMER_IDLE_POLL: usize = 1;
const TIMER_ANIM: usize = 2;
const TIMER_DRAGON_IDLE: usize = 3;

const HOTKEY_HIDE_SHOW: i32 = 101;
const HOTKEY_FOCUS_TOGGLE: i32 = 102;

struct AppRuntime {
    hwnd: HWND,
    dpi: f32,
    model: IslandModel,
    renderer: RenderEngine,
    rx: Receiver<AppEvent>,
    media_handle: MediaHandle,
    volume_handle: VolumeHandle,
    fft_active: Arc<AtomicBool>,
    tray: TrayIcon,
    is_click_through: bool,
    anim_timer_running: bool,
    dragon_idle_timer_running: bool,
    last_frame_time: Instant,
}

thread_local! {
    static APP_STATE: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn primary_monitor_rect() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            info.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        }
    }
}

fn position_top_center(hwnd: HWND, dpi: f32) {
    let mon = primary_monitor_rect();
    let w_px = (WIN_W * dpi / 96.0).round() as i32;
    let h_px = (WIN_H * dpi / 96.0).round() as i32;
    let x = mon.left + ((mon.right - mon.left) - w_px) / 2;
    let y = mon.top;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

fn apply_capture_exclusion(hwnd: HWND, exclude: bool) {
    unsafe {
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let _ = SetWindowDisplayAffinity(hwnd, affinity);
    }
}

impl AppRuntime {
    fn set_click_through(&mut self, enable: bool) {
        if self.is_click_through == enable {
            return;
        }
        self.is_click_through = enable;
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            // CRITICAL Windows 11 DWM rule: WS_EX_TRANSPARENT only passes clicks & scroll wheel
            // through to other processes when paired with WS_EX_LAYERED!
            let new_ex = if enable {
                (ex | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) as i32
            } else if self.model.keyboard_mode {
                (ex & !WS_EX_LAYERED.0 & !WS_EX_TRANSPARENT.0 & !WS_EX_NOACTIVATE.0) as i32
            } else {
                ((ex & !WS_EX_LAYERED.0 & !WS_EX_TRANSPARENT.0) | WS_EX_NOACTIVATE.0) as i32
            };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, new_ex);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn apply_pace(&mut self, pace: TickPace) {
        match pace {
            TickPace::HighFps => {
                self.stop_dragon_idle_timer();
                self.ensure_anim_running();
            }
            TickPace::LowFps => {
                self.stop_anim_if_idle();
                if !self.dragon_idle_timer_running {
                    self.dragon_idle_timer_running = true;
                    unsafe {
                        SetTimer(self.hwnd, TIMER_DRAGON_IDLE, 140, None);
                    }
                }
            }
            TickPace::Sleep => {
                self.stop_anim_if_idle();
                self.stop_dragon_idle_timer();
            }
        }
    }

    fn stop_dragon_idle_timer(&mut self) {
        if self.dragon_idle_timer_running {
            self.dragon_idle_timer_running = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DRAGON_IDLE);
            }
        }
    }

    fn ensure_anim_running(&mut self) {
        if !self.anim_timer_running {
            self.anim_timer_running = true;
            self.last_frame_time = Instant::now();
            unsafe {
                // 16ms (~60Hz) paced smoothly by DirectComposition Present(1,0) VSync
                SetTimer(self.hwnd, TIMER_ANIM, 16, None);
            }
        }
    }

    fn stop_anim_if_idle(&mut self) {
        if self.anim_timer_running {
            self.anim_timer_running = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
        }
    }

    fn cursor_in_dip(&self) -> (f32, f32) {
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mut wr = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut wr);
            let scale = 96.0 / self.dpi.max(96.0);
            ((pt.x - wr.left) as f32 * scale, (pt.y - wr.top) as f32 * scale)
        }
    }

    fn drain_events(&mut self) -> bool {
        let mut any = false;
        while let Ok(ev) = self.rx.try_recv() {
            any = true;
            self.model.handle_event(ev);
        }
        // Enable WASAPI loopback FFT capture ONLY while audio is genuinely playing
        let should_capture_fft =
            !self.model.hidden && self.model.media.status == MediaStatus::Playing;
        self.fft_active.store(should_capture_fft, Ordering::Relaxed);
        any
    }

    fn run_commands(&mut self, cmds: Vec<UiCommand>) {
        for cmd in cmds {
            match cmd {
                UiCommand::Media(mc) => self.media_handle.send(mc),
                UiCommand::ToggleMute => self.volume_handle.toggle_mute(),
                UiCommand::SetVolume(lvl) => self.volume_handle.set_level(lvl),
                UiCommand::SaveConfig => {
                    let _ = self.model.config.save();
                }
                UiCommand::FocusAntigravity => {
                    let _ = focus_antigravity_window();
                }
                UiCommand::RequestAgentStop => {
                    request_agent_stop();
                }
                UiCommand::ClearAgentStop => {
                    clear_agent_stop();
                }
                UiCommand::ReleaseKeyboardFocus => {
                    self.model.keyboard_mode = false;
                    self.model.focused_index = None;
                    self.set_click_through(true);
                }
            }
        }
    }

    fn step_and_render(&mut self) {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame_time)
            .as_secs_f32()
            .clamp(0.001, 0.05);
        self.last_frame_time = now;

        let (cx, cy) = self.cursor_in_dip();
        let inside = self.model.update_cursor(cx, cy);
        self.set_click_through(!(inside || self.model.keyboard_mode));

        let pace = self.model.tick(dt);
        let _ = self.renderer.render(&self.model);
        self.apply_pace(pace);
    }

    fn enter_keyboard_focus(&mut self) {
        self.model.hidden = false;
        self.model.keyboard_mode = true;
        self.model.hovered = true;
        self.model.focused_index = Some(0);
        self.set_click_through(false);
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                self.hwnd,
                GWL_EXSTYLE,
                (ex & !WS_EX_NOACTIVATE.0 & !WS_EX_TRANSPARENT.0) as i32,
            );
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.ensure_anim_running();
        self.step_and_render();
    }

    fn exit_keyboard_focus(&mut self) {
        self.model.keyboard_mode = false;
        self.model.focused_index = None;
        self.model.hovered = false;
        self.set_click_through(true);
        self.ensure_anim_running();
        self.step_and_render();
    }

    fn handle_tray_command(&mut self, cmd: u32) {
        match cmd {
            MENU_TOGGLE_MODE => {
                self.model.config.mode = self.model.config.mode.toggle();
                let _ = self.model.config.save();
                self.ensure_anim_running();
                self.step_and_render();
            }
            MENU_TOGGLE_EXPAND => {
                if self.model.keyboard_mode {
                    self.exit_keyboard_focus();
                } else {
                    self.enter_keyboard_focus();
                }
            }
            MENU_TEST_NOTIF => {
                self.model.hidden = false;
                self.model.send_sample_notification();
                self.ensure_anim_running();
                self.step_and_render();
            }
            MENU_TOGGLE_DRAGON => {
                self.model.config.enable_dragon_mascot = !self.model.config.enable_dragon_mascot;
                let _ = self.model.config.save();
                self.ensure_anim_running();
                self.step_and_render();
            }
            MENU_TOGGLE_MINIMAL_IDLE => {
                self.model.config.minimal_idle_notch = !self.model.config.minimal_idle_notch;
                let _ = self.model.config.save();
                self.ensure_anim_running();
                self.step_and_render();
            }
            MENU_TOGGLE_STARTUP => {
                let next = !is_startup_enabled();
                if sync_startup_shortcut(next) {
                    self.model.config.launch_at_login = next;
                    let _ = self.model.config.save();
                }
            }
            MENU_HIDE_CAPTURE => {
                self.model.config.hide_from_capture = !self.model.config.hide_from_capture;
                apply_capture_exclusion(self.hwnd, self.model.config.hide_from_capture);
                let _ = self.model.config.save();
            }
            MENU_TOGGLE_HIDE => {
                self.model.hidden = !self.model.hidden;
                if self.model.hidden {
                    self.model.hovered = false;
                    self.model.keyboard_mode = false;
                    self.set_click_through(true);
                }
                self.ensure_anim_running();
                self.step_and_render();
            }
            MENU_EXIT => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }
}

pub fn run_overlay(config: AppConfig, reduced_motion: bool, demo_state: Option<String>) -> Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = wide_null("NotchWinOverlayClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let ex_style = WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_NOREDIRECTIONBITMAP
            | WS_EX_LAYERED
            | WS_EX_TRANSPARENT;

        let hwnd = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(wide_null("NotchWin").as_ptr()),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            WIN_W as i32,
            WIN_H as i32,
            None,
            None,
            hinstance,
            None,
        )?;

        let dpi = (GetDpiForWindow(hwnd) as f32).max(96.0);
        position_top_center(hwnd, dpi);
        apply_capture_exclusion(hwnd, config.hide_from_capture);

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        // Register official Win32 global hotkeys (zero keyboard hooks!)
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_HIDE_SHOW,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            b'N' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_FOCUS_TOGGLE,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
            VK_SPACE.0 as u32,
        );

        let renderer = RenderEngine::new(hwnd, dpi)?;
        let (bus, rx) = EventBus::new(hwnd);
        let media_handle = spawn_media_service(bus.clone());
        let volume_handle = spawn_volume_service(bus.clone());
        let fft_active = Arc::new(AtomicBool::new(false));
        spawn_audio_fft_service(bus.clone(), fft_active.clone());
        spawn_notification_listener(bus.clone());
        spawn_antigravity_monitor(bus);

        if demo_state.is_none() {
            let _ = sync_startup_shortcut(config.launch_at_login);
        }

        let mut model = IslandModel::new(config, reduced_motion);
        // Optional visual demo preset for QA inspection only
        if let Some(ref mode) = demo_state {
            match mode.as_str() {
                "expanded" => {
                    model.keyboard_mode = true;
                    model.hovered = true;
                    model.focused_index = Some(0);
                }
                "notifications" => {
                    model.send_sample_notification();
                    model.push_notification(
                        NotificationKind::AudioDevice,
                        "Connectivity".to_string(),
                        "Audio Connected".to_string(),
                        "AirPods Pro Stereo".to_string(),
                    );
                    model.keyboard_mode = true;
                    model.hovered = true;
                    model.active_tab = ActiveTab::Notifications;
                }
                "banner" => {
                    model.push_notification(
                        NotificationKind::AudioDevice,
                        "Connectivity".to_string(),
                        "Audio Connected".to_string(),
                        "AirPods Pro Stereo".to_string(),
                    );
                }
                "volume" => {
                    model.handle_event(AppEvent::VolumeChanged {
                        level: 0.68,
                        muted: false,
                        show_hud: true,
                    });
                }
                "muted" => {
                    model.handle_event(AppEvent::VolumeChanged {
                        level: 0.0,
                        muted: true,
                        show_hud: true,
                    });
                }
                "island" => {
                    model.config.mode = IslandMode::Island;
                    model.mode_blend = 1.0;
                    model.top_offset = 8.0;
                }
                "agent-question" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::WaitingQuestion;
                    model.agent.action_label = "Question for you".to_string();
                    model.agent.question_text = "Choose default layout style for NotchWin?".to_string();
                }
                "agent-plan" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::WaitingApproval;
                    model.agent.action_label = "Plan ready to proceed".to_string();
                    model.agent.question_text = "Review Rust Dragon Mascot plan in Antigravity".to_string();
                }
                "agent-working" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::ToolRunning;
                    model.agent.action_label = "Editing code".to_string();
                }
                "agent-tab-idle" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::Idle;
                    model.agent.action_label = "Idle".to_string();
                    model.agent.model_name = "Gemini".to_string();
                    model.keyboard_mode = true;
                    model.hovered = true;
                    model.active_tab = ActiveTab::Agent;
                }
                "agent-tab-working" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::ToolRunning;
                    model.agent.action_label = "Editing code".to_string();
                    model.agent.model_name = "Gemini".to_string();
                    model.agent.step_idx = 7;
                    model.agent.last_prompt = "Refine NotchWin contextual action buttons".to_string();
                    model.keyboard_mode = true;
                    model.hovered = true;
                    model.active_tab = ActiveTab::Agent;
                }
                "agent-tab" => {
                    model.agent.app_running = true;
                    model.agent.phase = AgentPhase::WaitingApproval;
                    model.agent.action_label = "Plan ready to proceed".to_string();
                    model.agent.model_name = "Gemini".to_string();
                    model.agent.step_idx = 12;
                    model.agent.question_text = "Review Rust Dragon Mascot plan in Antigravity".to_string();
                    model.keyboard_mode = true;
                    model.hovered = true;
                    model.active_tab = ActiveTab::Agent;
                }
                _ => {}
            }
        }

        let tray = TrayIcon::new(hwnd);

        let mut runtime = AppRuntime {
            hwnd,
            dpi,
            model,
            renderer,
            rx,
            media_handle,
            volume_handle,
            fft_active,
            tray,
            is_click_through: true,
            anim_timer_running: false,
            dragon_idle_timer_running: false,
            last_frame_time: Instant::now(),
        };

        runtime.step_and_render();

        // Lightweight 33ms idle cursor poll (GetCursorPos takes <1 microsecond, 0.0% CPU)
        SetTimer(hwnd, TIMER_IDLE_POLL, 33, None);

        APP_STATE.with(|cell| {
            *cell.borrow_mut() = Some(runtime);
        });

        let mut msg = MSG::default();
        while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterHotKey(hwnd, HOTKEY_HIDE_SHOW);
        let _ = UnregisterHotKey(hwnd, HOTKEY_FOCUS_TOGGLE);

        APP_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });

        Ok(())
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            if let Some(payload) = decode_copydata(lparam) {
                APP_STATE.with(|cell| {
                    if let Some(ref mut rt) = *cell.borrow_mut() {
                        rt.model.handle_event(AppEvent::AgentHook(payload));
                        rt.ensure_anim_running();
                        rt.step_and_render();
                    }
                });
                return LRESULT(1);
            }
            LRESULT(0)
        }
        WM_APP_EVENT => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if rt.drain_events() {
                        rt.ensure_anim_running();
                        rt.step_and_render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            let timer_id = wparam.0;
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if timer_id == TIMER_IDLE_POLL {
                        let _ = rt.drain_events();
                        let (cx, cy) = rt.cursor_in_dip();
                        let prev_hover = rt.model.hovered;
                        let prev_ctrl = rt.model.hovered_control;
                        let prev_intent = rt.model.hover_intent_start.is_some();
                        let inside = rt.model.update_cursor(cx, cy);
                        rt.set_click_through(!(inside || rt.model.keyboard_mode));

                        // Wake animation loop if hover state changed, intent timer active, or HUD/clock updated
                        if prev_hover != rt.model.hovered
                            || prev_ctrl != rt.model.hovered_control
                            || prev_intent != rt.model.hover_intent_start.is_some()
                            || rt.model.hover_intent_start.is_some()
                        {
                            rt.ensure_anim_running();
                            rt.step_and_render();
                        } else if !rt.anim_timer_running {
                            // Refresh periodic clock/battery changes cleanly when settled
                            let old_clock = rt.model.clock_text.clone();
                            let old_pct = rt.model.power.percent;
                            let _ = rt.model.tick(0.033);
                            if rt.model.clock_text != old_clock || rt.model.power.percent != old_pct
                            {
                                let _ = rt.renderer.render(&rt.model);
                            }
                        }
                    } else if timer_id == TIMER_ANIM || timer_id == TIMER_DRAGON_IDLE {
                        let _ = rt.drain_events();
                        rt.step_and_render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    let (cx, cy) = rt.cursor_in_dip();
                    let cmds = rt.model.handle_mouse_drag(cx);
                    rt.run_commands(cmds);
                    let prev_ctrl = rt.model.hovered_control;
                    let inside = rt.model.update_cursor(cx, cy);
                    rt.set_click_through(!(inside || rt.model.keyboard_mode));
                    if prev_ctrl != rt.model.hovered_control || rt.model.dragging_volume {
                        let _ = rt.renderer.render(&rt.model);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over_control = APP_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|rt| rt.model.hovered_control.is_some())
                    .unwrap_or(false)
            });
            let cursor_id = if over_control { IDC_HAND } else { IDC_ARROW };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    let (cx, cy) = rt.cursor_in_dip();
                    let cmds = rt.model.handle_mouse_down(cx, cy);
                    rt.run_commands(cmds);
                    rt.ensure_anim_running();
                    rt.step_and_render();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    let (cx, cy) = rt.cursor_in_dip();
                    let cmds = rt.model.handle_mouse_up(cx, cy);
                    rt.run_commands(cmds);
                    rt.ensure_anim_running();
                    rt.step_and_render();
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if let Some(cmd) = rt.tray.show_context_menu(
                        rt.model.config.mode,
                        rt.model.config.minimal_idle_notch,
                        rt.model.config.enable_dragon_mascot,
                        is_startup_enabled(),
                        rt.model.config.hide_from_capture,
                        rt.model.hidden,
                    ) {
                        rt.handle_tray_command(cmd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    rt.model.handle_scroll(delta);
                    rt.ensure_anim_running();
                    rt.step_and_render();
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if id == HOTKEY_HIDE_SHOW {
                        rt.handle_tray_command(MENU_TOGGLE_HIDE);
                    } else if id == HOTKEY_FOCUS_TOGGLE {
                        rt.handle_tray_command(MENU_TOGGLE_EXPAND);
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if vk == VK_ESCAPE.0 {
                        rt.exit_keyboard_focus();
                    } else if vk == VK_TAB.0 {
                        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                        rt.model.cycle_focus(shift);
                        let _ = rt.renderer.render(&rt.model);
                    } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                        let cmds = rt.model.activate_focused();
                        rt.run_commands(cmds);
                        rt.ensure_anim_running();
                        rt.step_and_render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    if rt.model.keyboard_mode {
                        rt.exit_keyboard_focus();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                APP_STATE.with(|cell| {
                    if let Some(ref mut rt) = *cell.borrow_mut() {
                        if let Some(cmd) = rt.tray.show_context_menu(
                            rt.model.config.mode,
                            rt.model.config.minimal_idle_notch,
                            rt.model.config.enable_dragon_mascot,
                            is_startup_enabled(),
                            rt.model.config.hide_from_capture,
                            rt.model.hidden,
                        ) {
                            rt.handle_tray_command(cmd);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    let p = query_power_status();
                    rt.model.handle_event(AppEvent::PowerUpdated(p));
                    rt.ensure_anim_running();
                    rt.step_and_render();
                }
            });
            LRESULT(1)
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as f32).max(96.0);
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    rt.dpi = new_dpi;
                    position_top_center(hwnd, new_dpi);
                    let _ = rt.renderer.update_dpi(new_dpi);
                    let _ = rt.renderer.render(&rt.model);
                }
            });
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            APP_STATE.with(|cell| {
                if let Some(ref mut rt) = *cell.borrow_mut() {
                    position_top_center(hwnd, rt.dpi);
                    let _ = rt.renderer.render(&rt.model);
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_IDLE_POLL);
            let _ = KillTimer(hwnd, TIMER_ANIM);
            let _ = KillTimer(hwnd, TIMER_DRAGON_IDLE);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
