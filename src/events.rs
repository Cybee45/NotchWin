use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_EVENT: u32 = WM_APP + 1;
pub const WM_TRAY_ICON: u32 = WM_APP + 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaStatus {
    Connecting,
    Empty,
    Playing,
    Paused,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    pub status: MediaStatus,
    pub title: String,
    pub artist: String,
    pub app_name: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub updated_at: Instant,
    /// Raw encoded image bytes (PNG/JPEG/BMP) from WinRT SMTC thumbnail.
    pub artwork_bytes: Option<Vec<u8>>,
    /// Incremented whenever artwork_bytes changes so GPU bitmap cache refreshes only when needed.
    pub artwork_revision: u64,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            status: MediaStatus::Connecting,
            title: String::new(),
            artist: String::new(),
            app_name: String::new(),
            position_secs: 0.0,
            duration_secs: 0.0,
            updated_at: Instant::now(),
            artwork_bytes: None,
            artwork_revision: 0,
        }
    }
}

impl MediaSnapshot {
    pub fn is_active(&self) -> bool {
        matches!(self.status, MediaStatus::Playing | MediaStatus::Paused) && !self.title.is_empty()
    }

    pub fn current_position_secs(&self) -> f64 {
        if self.status == MediaStatus::Playing && self.duration_secs > 0.0 {
            (self.position_secs + self.updated_at.elapsed().as_secs_f64()).min(self.duration_secs)
        } else {
            self.position_secs
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    RetryConnect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    AppToast,
    AudioDevice,
    Power,
    System,
}

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub id: u64,
    pub kind: NotificationKind,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub received_at: Instant,
}

#[derive(Debug, Clone, Copy)]
pub struct PowerSnapshot {
    pub has_battery: bool,
    pub percent: u8,
    pub is_charging: bool,
}

impl Default for PowerSnapshot {
    fn default() -> Self {
        Self {
            has_battery: false,
            percent: 100,
            is_charging: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentPhase {
    Offline,
    Idle,
    Thinking,
    ToolRunning,
    WaitingQuestion,
    WaitingApproval,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentHookPayload {
    pub event: String,
    pub action_label: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub model_name: String,
    #[serde(default)]
    pub last_prompt: String,
    #[serde(default)]
    pub question_text: String,
    #[serde(default)]
    pub plan_ready: bool,
    #[serde(default)]
    pub step_idx: u32,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub termination_reason: String,
}

#[derive(Debug, Clone)]
pub struct AgentSnapshot {
    pub app_running: bool,
    pub phase: AgentPhase,
    pub action_label: String,
    pub tool_name: String,
    pub model_name: String,
    pub last_prompt: String,
    pub question_text: String,
    pub pending_plan_review: bool,
    pub stop_requested: bool,
    pub step_idx: u32,
    pub phase_changed_at: Instant,
    pub last_activity_at: Instant,
}

impl Default for AgentSnapshot {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            app_running: false,
            phase: AgentPhase::Offline,
            action_label: "Idle".to_string(),
            tool_name: String::new(),
            model_name: String::new(),
            last_prompt: String::new(),
            question_text: String::new(),
            pending_plan_review: false,
            stop_requested: false,
            step_idx: 0,
            phase_changed_at: now,
            last_activity_at: now,
        }
    }
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    MediaUpdated(MediaSnapshot),
    VolumeChanged {
        level: f32,
        muted: bool,
        show_hud: bool,
    },
    AudioSpectrum([f32; 8]),
    AudioDeviceChanged {
        device_name: String,
        connected: bool,
    },
    NotificationReceived {
        kind: NotificationKind,
        app_name: String,
        title: String,
        body: String,
    },
    PowerUpdated(PowerSnapshot),
    AntigravityRunning(bool),
    AgentHook(AgentHookPayload),
}

#[derive(Clone)]
pub struct EventBus {
    tx: Sender<AppEvent>,
    hwnd_raw: isize,
}

impl EventBus {
    pub fn new(hwnd: HWND) -> (Self, Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx,
                hwnd_raw: hwnd.0 as isize,
            },
            rx,
        )
    }

    pub fn send(&self, event: AppEvent) {
        if self.tx.send(event).is_ok() && self.hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd_raw as *mut core::ffi::c_void),
                    WM_APP_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}
