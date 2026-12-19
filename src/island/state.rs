use crate::config::{AppConfig, IslandMode};
use crate::events::{
    AgentHookPayload, AgentPhase, AgentSnapshot, AppEvent, MediaCommand, MediaSnapshot,
    MediaStatus, NotificationItem, NotificationKind, PowerSnapshot,
};
use crate::physics::{exp_decay, SecondOrder2D, SpringPreset};
use crate::render::dragon::DragonAnimator;
use crate::system::power::{local_clock_hhmm, query_power_status};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Logical overlay window dimensions in DIPs (compact, ~9.5x smaller than fullscreen!).
pub const WIN_W: f32 = 540.0;
pub const WIN_H: f32 = 250.0;
pub const WIN_CENTER_X: f32 = WIN_W * 0.5;

#[derive(Debug, Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    pub fn inflated(&self, pad_x: f32, pad_y: f32) -> Self {
        Self {
            x: self.x - pad_x,
            y: self.y - pad_y,
            w: self.w + pad_x * 2.0,
            h: self.h + pad_y * 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Agent,
    NowPlaying,
    Notifications,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandVisualState {
    Hidden,
    Idle,
    AgentIdle,
    AgentWorking,
    AgentNeedsInput,
    AgentDone,
    MediaMini,
    VolumeHud,
    NotificationBanner,
    Expanded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickPace {
    /// Completely settled: stop animation timers (0% CPU).
    Sleep,
    /// Gentle dragon idle breathing/blinking (~7 FPS, <0.15% CPU).
    LowFps,
    /// Active spring, flight, hover, spectrum, or particles (60-120Hz VSync).
    HighFps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    TabAgent,
    TabNowPlaying,
    TabNotifications,
    ToggleMode,
    PetDragon,
    AgentOpen,
    AgentProceed,
    AgentStop,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaRetry,
    VolumeMute,
    VolumeSlider,
    SendTestNotif,
    DismissBanner,
    DismissNotif(u64),
    ClearAllNotifs,
}

#[derive(Debug, Clone, Copy)]
pub struct ControlHit {
    pub action: ControlAction,
    pub rect: RectF,
    pub disabled: bool,
}

#[derive(Debug, Clone)]
pub enum UiCommand {
    Media(MediaCommand),
    ToggleMute,
    SetVolume(f32),
    SaveConfig,
    FocusAntigravity,
    RequestAgentStop,
    ClearAgentStop,
    ReleaseKeyboardFocus,
}

pub struct IslandModel {
    pub config: AppConfig,
    pub reduced_motion: bool,

    // Live OS state
    pub agent: AgentSnapshot,
    pub dragon: DragonAnimator,
    pub media: MediaSnapshot,
    pub spectrum: [f32; 8],
    pub smooth_spectrum: [f32; 8],
    pub volume_level: f32,
    pub volume_muted: bool,
    pub power: PowerSnapshot,
    pub clock_text: String,
    pub notifications: VecDeque<NotificationItem>,
    next_notif_id: u64,

    // Interaction & focus state
    pub hidden: bool,
    pub hovered: bool,
    pub hover_intent_start: Option<Instant>,
    pub keyboard_mode: bool,
    pub focused_index: Option<usize>,
    pub active_tab: ActiveTab,
    pub cursor_dip: (f32, f32),
    pub hovered_control: Option<ControlAction>,
    pub pressed_control: Option<ControlAction>,
    pub dragging_volume: bool,

    // Transient HUD timers
    volume_hud_until: Option<Instant>,
    banner_item: Option<NotificationItem>,
    banner_until: Option<Instant>,
    media_paused_since: Option<Instant>,
    volume_shake_time: f32,
    volume_pop_scale: f32,

    // Spring-animated geometry
    pub size_spring: SecondOrder2D,
    pub top_offset: f32,
    pub mode_blend: f32, // 0.0 = Notch, 1.0 = Island
    pub shadow_strength: f32,
    pub content_alpha: f32,
    pub content_scale: f32,
    pub x_shake_offset: f32,
    pub current_state: IslandVisualState,
    prev_visual_state: IslandVisualState,
    pub controls: Vec<ControlHit>,
    last_clock_check: Instant,
}

impl IslandModel {
    pub fn new(config: AppConfig, reduced_motion: bool) -> Self {
        let initial_mode_blend = match config.mode {
            IslandMode::Notch => 0.0,
            IslandMode::Island => 1.0,
        };
        let initial_top = if config.mode == IslandMode::Notch {
            0.0
        } else {
            8.0
        };
        let preset = if reduced_motion {
            SpringPreset::REDUCED_MOTION
        } else {
            SpringPreset::CONTRACT
        };

        let (init_w, init_h) = if config.minimal_idle_notch {
            (162.0, 28.0)
        } else {
            (198.0, 32.0)
        };

        let default_tab = if config.enable_dragon_mascot {
            ActiveTab::Agent
        } else {
            ActiveTab::NowPlaying
        };

        Self {
            config,
            reduced_motion,
            agent: AgentSnapshot::default(),
            dragon: DragonAnimator::default(),
            media: MediaSnapshot::default(),
            spectrum: [0.0; 8],
            smooth_spectrum: [0.0; 8],
            volume_level: 0.5,
            volume_muted: false,
            power: query_power_status(),
            clock_text: local_clock_hhmm(),
            notifications: VecDeque::with_capacity(24),
            next_notif_id: 1,
            hidden: false,
            hovered: false,
            hover_intent_start: None,
            keyboard_mode: false,
            focused_index: None,
            active_tab: default_tab,
            cursor_dip: (-100.0, -100.0),
            hovered_control: None,
            pressed_control: None,
            dragging_volume: false,
            volume_hud_until: None,
            banner_item: None,
            banner_until: None,
            media_paused_since: None,
            volume_shake_time: 10.0,
            volume_pop_scale: 1.0,
            size_spring: SecondOrder2D::new(init_w, init_h, preset),
            top_offset: initial_top,
            mode_blend: initial_mode_blend,
            shadow_strength: 0.35,
            content_alpha: 1.0,
            content_scale: 1.0,
            x_shake_offset: 0.0,
            current_state: IslandVisualState::Idle,
            prev_visual_state: IslandVisualState::Idle,
            controls: Vec::new(),
            last_clock_check: Instant::now(),
        }
    }

    pub fn active_banner(&self) -> Option<&NotificationItem> {
        self.banner_item.as_ref()
    }

    pub fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::MediaUpdated(snap) => {
                match snap.status {
                    MediaStatus::Playing => {
                        self.media_paused_since = None;
                    }
                    MediaStatus::Paused => {
                        if self.media.status == MediaStatus::Playing {
                            self.media_paused_since = Some(Instant::now());
                        } else if self.media_paused_since.is_none() {
                            // Already paused on launch: return to blank MacBook notch immediately
                            self.media_paused_since =
                                Some(Instant::now() - Duration::from_secs(30));
                        }
                    }
                    _ => {
                        self.media_paused_since = None;
                    }
                }
                self.media = snap;
            }
            AppEvent::VolumeChanged {
                level,
                muted,
                show_hud,
            } => {
                let mute_toggled = self.volume_muted != muted;
                self.volume_level = level;
                self.volume_muted = muted;
                if show_hud && self.config.show_volume_hud && !self.hidden {
                    self.volume_hud_until = Some(Instant::now() + Duration::from_millis(2300));
                    self.volume_pop_scale = if self.reduced_motion { 1.0 } else { 1.07 };
                    if mute_toggled && !self.reduced_motion {
                        self.volume_shake_time = 0.0;
                    }
                }
            }
            AppEvent::AudioSpectrum(bands) => {
                self.spectrum = bands;
            }
            AppEvent::AudioDeviceChanged {
                device_name,
                connected,
            } => {
                if self.config.show_audio_device_alerts {
                    let title = if connected {
                        "Audio Connected".to_string()
                    } else {
                        "Audio Disconnected".to_string()
                    };
                    self.push_notification(
                        NotificationKind::AudioDevice,
                        "Connectivity".to_string(),
                        title,
                        device_name,
                    );
                }
            }
            AppEvent::NotificationReceived {
                kind,
                app_name,
                title,
                body,
            } => {
                if self.config.show_notifications || kind != NotificationKind::AppToast {
                    self.push_notification(kind, app_name, title, body);
                }
            }
            AppEvent::PowerUpdated(new_power) => {
                let prev = self.power;
                self.power = new_power;
                if new_power.has_battery && prev.has_battery {
                    if !prev.is_charging && new_power.is_charging {
                        self.push_notification(
                            NotificationKind::Power,
                            "Power".to_string(),
                            "Charging".to_string(),
                            format!("Battery at {}%", new_power.percent),
                        );
                    } else if prev.percent > 20 && new_power.percent <= 20 && !new_power.is_charging
                    {
                        self.push_notification(
                            NotificationKind::Power,
                            "Battery".to_string(),
                            "Low Battery".to_string(),
                            format!("{}% remaining", new_power.percent),
                        );
                    }
                }
            }
            AppEvent::AntigravityRunning(running) => {
                self.agent.app_running = running;
                let now = Instant::now();
                if running {
                    if self.agent.phase == AgentPhase::Offline {
                        self.agent.phase = AgentPhase::Idle;
                        self.agent.action_label = "Idle".to_string();
                        self.agent.phase_changed_at = now;
                        self.agent.last_activity_at = now;
                        self.dragon.wake_up();
                    }
                } else {
                    self.agent.phase = AgentPhase::Offline;
                    self.agent.action_label = "Offline".to_string();
                    self.agent.tool_name.clear();
                    self.agent.question_text.clear();
                    self.agent.pending_plan_review = false;
                    self.agent.stop_requested = false;
                    self.agent.phase_changed_at = now;
                }
            }
            AppEvent::AgentHook(payload) => {
                self.apply_agent_hook(payload);
            }
        }
    }

    pub fn apply_agent_hook(&mut self, payload: AgentHookPayload) {
        let now = Instant::now();
        self.agent.app_running = true;
        self.agent.last_activity_at = now;
        if !payload.model_name.is_empty() {
            self.agent.model_name = payload.model_name;
        }
        if !payload.last_prompt.is_empty() {
            self.agent.last_prompt = payload.last_prompt;
        }
        if !payload.question_text.is_empty() {
            self.agent.question_text = payload.question_text;
        }
        if payload.step_idx > 0 {
            self.agent.step_idx = payload.step_idx;
        }
        if !payload.tool_name.is_empty() {
            self.agent.tool_name = payload.tool_name;
        }
        if payload.plan_ready {
            self.agent.pending_plan_review = true;
        }

        let new_phase = match payload.event.as_str() {
            "SessionStart" => {
                self.agent.pending_plan_review = false;
                self.agent.stop_requested = false;
                self.agent.question_text.clear();
                AgentPhase::Idle
            }
            "AskQuestion" => {
                self.agent.stop_requested = false;
                AgentPhase::WaitingQuestion
            }
            "PlanArtifact" => {
                self.agent.pending_plan_review = true;
                AgentPhase::ToolRunning
            }
            "PreInvocation" | "PostInvocation" => {
                self.agent.stop_requested = false;
                self.agent.pending_plan_review = false;
                self.agent.question_text.clear();
                AgentPhase::Thinking
            }
            "PreToolUse" => AgentPhase::ToolRunning,
            "PostToolUse" => {
                if payload.is_error {
                    self.dragon.trigger_alert();
                    AgentPhase::Error
                } else {
                    self.agent.question_text.clear();
                    AgentPhase::Thinking
                }
            }
            "UserStopped" => {
                self.agent.stop_requested = false;
                self.agent.pending_plan_review = false;
                self.agent.question_text.clear();
                AgentPhase::Idle
            }
            "Stop" => {
                self.agent.stop_requested = false;
                if payload.is_error {
                    self.agent.pending_plan_review = false;
                    self.dragon.trigger_alert();
                    AgentPhase::Error
                } else if self.agent.pending_plan_review {
                    self.agent.pending_plan_review = false;
                    AgentPhase::WaitingApproval
                } else {
                    self.dragon.trigger_celebration(self.reduced_motion);
                    AgentPhase::Done
                }
            }
            _ => AgentPhase::Thinking,
        };

        if new_phase != self.agent.phase {
            self.agent.phase = new_phase;
            self.agent.phase_changed_at = now;
        }
        self.agent.action_label = match new_phase {
            AgentPhase::WaitingQuestion => "Question for you".to_string(),
            AgentPhase::WaitingApproval => "Plan ready to proceed".to_string(),
            _ => payload.action_label,
        };
        self.dragon.wake_up();
    }

    pub fn push_notification(
        &mut self,
        kind: NotificationKind,
        app_name: String,
        title: String,
        body: String,
    ) {
        let item = NotificationItem {
            id: self.next_notif_id,
            kind,
            app_name,
            title,
            body,
            received_at: Instant::now(),
        };
        self.next_notif_id += 1;
        self.notifications.push_front(item.clone());
        while self.notifications.len() > 20 {
            self.notifications.pop_back();
        }
        if !self.hidden {
            self.banner_item = Some(item);
            self.banner_until = Some(Instant::now() + Duration::from_millis(4500));
        }
    }

    pub fn send_sample_notification(&mut self) {
        self.push_notification(
            NotificationKind::AppToast,
            "NotchWin".to_string(),
            "Notifikasi aktif di poni".to_string(),
            "Hover untuk tahan banner, klik X untuk tutup.".to_string(),
        );
    }

    pub fn current_rect(&self) -> RectF {
        let (w, h) = self.size_spring.value();
        let x = WIN_CENTER_X - w * 0.5 + self.x_shake_offset;
        RectF::new(x, self.top_offset, w, h)
    }

    /// Surgical hit-test rectangle used to decide whether to remove `WS_EX_LAYERED | WS_EX_TRANSPARENT`.
    /// Tightly matches ONLY the visible solid notch so nearby top-edge tabs/scroll never get blocked!
    pub fn interaction_rect(&self) -> RectF {
        let r = self.current_rect();
        if self.hidden {
            return RectF::new(0.0, 0.0, 0.0, 0.0);
        }
        if self.hovered || self.keyboard_mode || self.current_state == IslandVisualState::Expanded {
            let mut hit = r.inflated(4.0, 4.0);
            if hit.y < 0.0 {
                hit.h += hit.y;
                hit.y = 0.0;
            }
            hit
        } else {
            // Exact solid notch bounds only: 0px bleed outside the visible black cutout
            let mut hit = r;
            if hit.y < 0.0 {
                hit.h += hit.y;
                hit.y = 0.0;
            }
            hit
        }
    }

    pub fn compute_desired_state(&mut self) -> IslandVisualState {
        let now = Instant::now();

        if self.hidden {
            return IslandVisualState::Hidden;
        }

        // Expire transient HUDs unless hovered over banner
        if let Some(until) = self.volume_hud_until {
            if now >= until && !self.dragging_volume {
                self.volume_hud_until = None;
            }
        }
        if let Some(until) = self.banner_until {
            if self.hovered && self.current_state == IslandVisualState::NotificationBanner {
                // Pause dismissal while reading banner
                self.banner_until = Some(now + Duration::from_millis(1200));
            } else if now >= until {
                self.banner_until = None;
                self.banner_item = None;
            }
        }

        if self.keyboard_mode {
            return IslandVisualState::Expanded;
        }

        if self.hovered && self.config.expand_on_hover {
            // If a notification banner is open and user just hovered it, keep banner readable unless clicked
            if self.banner_item.is_some()
                && self.current_state == IslandVisualState::NotificationBanner
            {
                return IslandVisualState::NotificationBanner;
            }
            return IslandVisualState::Expanded;
        }

        if self.volume_hud_until.is_some() {
            return IslandVisualState::VolumeHud;
        }

        if self.banner_item.is_some() {
            return IslandVisualState::NotificationBanner;
        }

        // Antigravity Pixel Dragon states (waiting input / working / done take priority over idle media)
        if self.config.enable_dragon_mascot {
            // Auto-expire Done / Error banner after 3.6s
            if matches!(self.agent.phase, AgentPhase::Done | AgentPhase::Error)
                && now.duration_since(self.agent.phase_changed_at) >= Duration::from_millis(3600)
            {
                self.agent.phase = if self.agent.app_running {
                    AgentPhase::Idle
                } else {
                    AgentPhase::Offline
                };
                self.agent.action_label = "Idle".to_string();
                self.agent.phase_changed_at = now;
            }

            // 90s safety watchdog so dragon never gets stuck flying if a Stop hook is missed
            if matches!(self.agent.phase, AgentPhase::Thinking | AgentPhase::ToolRunning)
                && now.duration_since(self.agent.last_activity_at) >= Duration::from_secs(90)
            {
                self.agent.phase = if self.agent.app_running {
                    AgentPhase::Idle
                } else {
                    AgentPhase::Offline
                };
                self.agent.action_label = "Idle".to_string();
                self.agent.stop_requested = false;
                self.agent.phase_changed_at = now;
            }

            match self.agent.phase {
                AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval => {
                    return IslandVisualState::AgentNeedsInput;
                }
                AgentPhase::Thinking | AgentPhase::ToolRunning | AgentPhase::Error => {
                    return IslandVisualState::AgentWorking;
                }
                AgentPhase::Done => {
                    return IslandVisualState::AgentDone;
                }
                _ => {}
            }
        }

        if self.media.is_active() {
            let show_mini = match self.media.status {
                MediaStatus::Playing => true,
                MediaStatus::Paused => self
                    .media_paused_since
                    .map(|since| since.elapsed() < Duration::from_secs(10))
                    .unwrap_or(false),
                _ => false,
            };
            if show_mini {
                return IslandVisualState::MediaMini;
            }
        }

        if self.config.enable_dragon_mascot && self.agent.phase == AgentPhase::Idle {
            return IslandVisualState::AgentIdle;
        }

        IslandVisualState::Idle
    }

    pub fn target_size_for(&self, state: IslandVisualState) -> (f32, f32) {
        match state {
            IslandVisualState::Hidden => (108.0, 4.0),
            IslandVisualState::Idle => {
                if self.config.minimal_idle_notch {
                    (162.0, 28.0)
                } else {
                    (198.0, 32.0)
                }
            }
            IslandVisualState::AgentIdle => (224.0, 34.0),
            IslandVisualState::AgentWorking => (318.0, 38.0),
            IslandVisualState::AgentNeedsInput => (368.0, 66.0),
            IslandVisualState::AgentDone => (332.0, 58.0),
            IslandVisualState::MediaMini => (264.0, 34.0),
            IslandVisualState::VolumeHud => (
                274.0 * self.volume_pop_scale,
                38.0 * (1.0 + (self.volume_pop_scale - 1.0) * 0.4),
            ),
            IslandVisualState::NotificationBanner => (376.0, 82.0),
            IslandVisualState::Expanded => match self.active_tab {
                ActiveTab::Agent => (428.0, 166.0),
                ActiveTab::NowPlaying => (428.0, 176.0),
                ActiveTab::Notifications => {
                    let count = self.notifications.len().min(3);
                    let h = if count == 0 {
                        152.0
                    } else {
                        54.0 + (count as f32) * 44.0 + 18.0
                    };
                    (428.0, h.min(204.0))
                }
            },
        }
    }

    /// Update cursor position in DIPs and manage hover-intent delay.
    /// Returns true if cursor is currently inside the active interaction geometry.
    pub fn update_cursor(&mut self, dip_x: f32, dip_y: f32) -> bool {
        self.cursor_dip = (dip_x, dip_y);
        let inside = self.interaction_rect().contains(dip_x, dip_y);

        if inside {
            if !self.hovered {
                let now = Instant::now();
                let intent = Duration::from_millis(self.config.hover_intent_ms);
                match self.hover_intent_start {
                    Some(start) if now.duration_since(start) >= intent => {
                        self.hovered = true;
                    }
                    None => {
                        self.hover_intent_start = Some(now);
                    }
                    _ => {}
                }
            }
        } else {
            self.hover_intent_start = None;
            if !self.dragging_volume {
                self.hovered = false;
                self.hovered_control = None;
            }
        }

        // Hit-test interactive controls inside the notch
        self.hovered_control = None;
        for ctrl in &self.controls {
            if !ctrl.disabled && ctrl.rect.contains(dip_x, dip_y) {
                self.hovered_control = Some(ctrl.action);
                break;
            }
        }

        inside || self.dragging_volume
    }

    pub fn tick(&mut self, dt: f32) -> TickPace {
        let now = Instant::now();
        if now.duration_since(self.last_clock_check) >= Duration::from_secs(5) {
            self.last_clock_check = now;
            self.clock_text = local_clock_hhmm();
            let p = query_power_status();
            self.power = p;
        }

        let desired = self.compute_desired_state();
        if desired != self.prev_visual_state {
            let growing = self.target_size_for(desired).1 > self.target_size_for(self.prev_visual_state).1;
            let preset = if self.reduced_motion {
                SpringPreset::REDUCED_MOTION
            } else if matches!(
                desired,
                IslandVisualState::VolumeHud | IslandVisualState::NotificationBanner
            ) {
                SpringPreset::HUD_POP
            } else if growing {
                SpringPreset::EXPAND
            } else {
                SpringPreset::CONTRACT
            };
            self.size_spring.set_preset(preset);

            // Smooth blur/fade morph when switching major content state
            if !self.reduced_motion {
                self.content_alpha = 0.0;
                self.content_scale = 0.94;
            }
            self.prev_visual_state = desired;
        }
        self.current_state = desired;

        // Decay volume HUD pop and mute shake
        self.volume_pop_scale = exp_decay(self.volume_pop_scale, 1.0, 12.0, dt);
        if self.volume_shake_time < 0.42 {
            self.volume_shake_time += dt;
            let progress = (self.volume_shake_time / 0.42).clamp(0.0, 1.0);
            let decay = (1.0 - progress) * (1.0 - progress);
            self.x_shake_offset = (self.volume_shake_time * 42.0).sin() * 6.5 * decay;
        } else {
            self.x_shake_offset = 0.0;
        }

        let (tw, th) = self.target_size_for(desired);
        self.size_spring.update(dt, tw, th);

        // Mode & top offset morph
        let target_mode_blend = match self.config.mode {
            IslandMode::Notch => 0.0,
            IslandMode::Island => 1.0,
        };
        self.mode_blend = exp_decay(self.mode_blend, target_mode_blend, 14.0, dt);
        let target_top = if self.hidden {
            -2.0
        } else {
            self.mode_blend * 8.0
        };
        self.top_offset = exp_decay(self.top_offset, target_top, 16.0, dt);

        // Shadow & content morph
        let target_shadow = match desired {
            IslandVisualState::Hidden => 0.0,
            IslandVisualState::Idle | IslandVisualState::MediaMini | IslandVisualState::AgentIdle => {
                0.34
            }
            IslandVisualState::VolumeHud | IslandVisualState::AgentWorking => 0.50,
            IslandVisualState::NotificationBanner
            | IslandVisualState::AgentDone
            | IslandVisualState::AgentNeedsInput => 0.58,
            IslandVisualState::Expanded => 0.66,
        };
        self.shadow_strength = exp_decay(self.shadow_strength, target_shadow, 11.0, dt);
        self.content_alpha = exp_decay(self.content_alpha, 1.0, 14.0, dt);
        self.content_scale = exp_decay(self.content_scale, 1.0, 15.0, dt);

        if (self.content_alpha - 1.0).abs() < 0.01 {
            self.content_alpha = 1.0;
            self.content_scale = 1.0;
        }

        // Smooth audio spectrum bars
        let mut spectrum_moving = false;
        let is_playing = self.media.status == MediaStatus::Playing;
        for i in 0..8 {
            let target = if is_playing { self.spectrum[i] } else { 0.0 };
            let speed = if target > self.smooth_spectrum[i] {
                26.0
            } else {
                10.0
            };
            self.smooth_spectrum[i] = exp_decay(self.smooth_spectrum[i], target, speed, dt);
            if self.smooth_spectrum[i] < 0.005 && target == 0.0 {
                self.smooth_spectrum[i] = 0.0;
            }
            if self.smooth_spectrum[i] > 0.005 {
                spectrum_moving = true;
            }
        }

        // Update pixel dragon choreography & particles whenever dragon is visible
        let dragon_visible = self.config.enable_dragon_mascot
            && matches!(
                self.current_state,
                IslandVisualState::AgentIdle
                    | IslandVisualState::AgentWorking
                    | IslandVisualState::AgentNeedsInput
                    | IslandVisualState::AgentDone
            )
            || (self.current_state == IslandVisualState::Expanded
                && self.active_tab == ActiveTab::Agent);

        if dragon_visible {
            let near_zone = self.current_rect().inflated(48.0, 42.0);
            let cursor_near = near_zone.contains(self.cursor_dip.0, self.cursor_dip.1);
            self.dragon
                .update(dt, self.agent.phase, cursor_near, self.reduced_motion);
        }

        self.rebuild_controls();

        // Adaptive frame pacing: 0% CPU when blank idle, ~7 FPS when dragon idle, 60Hz when flying/morphing
        let spring_moving = !self.size_spring.is_settled(tw, th);
        let morph_moving = (self.content_alpha - 1.0).abs() > 0.01
            || (self.mode_blend - target_mode_blend).abs() > 0.005
            || (self.top_offset - target_top).abs() > 0.05
            || (self.shadow_strength - target_shadow).abs() > 0.005
            || self.x_shake_offset.abs() > 0.05
            || (self.volume_pop_scale - 1.0).abs() > 0.005;
        let timeline_ticking =
            is_playing && self.current_state == IslandVisualState::Expanded && self.media.duration_secs > 0.0;
        let transient_active = self.volume_hud_until.is_some()
            || self.banner_until.is_some()
            || self.hover_intent_start.is_some();

        let dragon_high_fps = dragon_visible
            && !self.reduced_motion
            && (matches!(
                self.agent.phase,
                AgentPhase::Thinking
                    | AgentPhase::ToolRunning
                    | AgentPhase::WaitingQuestion
                    | AgentPhase::WaitingApproval
                    | AgentPhase::Done
                    | AgentPhase::Error
            ) || self.dragon.is_petting()
                || !self.dragon.particles.is_empty());

        if spring_moving
            || morph_moving
            || spectrum_moving
            || timeline_ticking
            || transient_active
            || dragon_high_fps
        {
            TickPace::HighFps
        } else if dragon_visible && !self.reduced_motion {
            TickPace::LowFps
        } else {
            TickPace::Sleep
        }
    }

    pub fn is_agent_working(&self) -> bool {
        matches!(
            self.agent.phase,
            AgentPhase::Thinking | AgentPhase::ToolRunning
        )
    }

    pub fn is_agent_awaiting_user(&self) -> bool {
        matches!(
            self.agent.phase,
            AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval
        )
    }

    pub fn rebuild_controls(&mut self) {
        self.controls.clear();
        let r = self.current_rect();

        match self.current_state {
            IslandVisualState::AgentIdle => {
                // Directly clickable pixel dragon right inside the compact notch!
                self.controls.push(ControlHit {
                    action: ControlAction::PetDragon,
                    rect: RectF::new(r.x + 8.0, r.y + 2.0, 42.0, r.h - 4.0),
                    disabled: false,
                });
            }
            IslandVisualState::AgentWorking => {
                self.controls.push(ControlHit {
                    action: ControlAction::PetDragon,
                    rect: RectF::new(r.x + 8.0, r.y + 2.0, 42.0, r.h - 4.0),
                    disabled: false,
                });
                // Pause/Stop icon button ONLY appears while the agent is actively working
                if self.is_agent_working() {
                    self.controls.push(ControlHit {
                        action: ControlAction::AgentStop,
                        rect: RectF::new(r.right() - 32.0, r.y + (r.h - 24.0) * 0.5, 24.0, 24.0),
                        disabled: false,
                    });
                }
            }
            IslandVisualState::AgentNeedsInput => {
                self.controls.push(ControlHit {
                    action: ControlAction::PetDragon,
                    rect: RectF::new(r.x + 10.0, r.y + 6.0, 48.0, r.h - 12.0),
                    disabled: false,
                });
                self.controls.push(ControlHit {
                    action: ControlAction::AgentOpen,
                    rect: RectF::new(r.x + 62.0, r.y + 8.0, r.w - 110.0, r.h - 16.0),
                    disabled: false,
                });
                // Apply/Proceed icon button ONLY appears when waiting for user verification
                if self.is_agent_awaiting_user() {
                    let by = r.y + (r.h - 30.0) * 0.5;
                    self.controls.push(ControlHit {
                        action: ControlAction::AgentProceed,
                        rect: RectF::new(r.right() - 40.0, by, 30.0, 30.0),
                        disabled: false,
                    });
                }
            }
            IslandVisualState::AgentDone => {
                self.controls.push(ControlHit {
                    action: ControlAction::PetDragon,
                    rect: RectF::new(r.x + 10.0, r.y + 6.0, 50.0, r.h - 12.0),
                    disabled: false,
                });
                self.controls.push(ControlHit {
                    action: ControlAction::AgentOpen,
                    rect: RectF::new(r.x + 64.0, r.y + 6.0, r.w - 78.0, r.h - 12.0),
                    disabled: false,
                });
            }
            IslandVisualState::NotificationBanner => {
                // Dismiss button on right side of banner
                self.controls.push(ControlHit {
                    action: ControlAction::DismissBanner,
                    rect: RectF::new(r.right() - 36.0, r.y + (r.h - 28.0) * 0.5, 26.0, 26.0),
                    disabled: false,
                });
            }
            IslandVisualState::Expanded => {
                // Header row controls (top y + 10..34)
                let top_y = r.y + 10.0;
                self.controls.push(ControlHit {
                    action: ControlAction::TabAgent,
                    rect: RectF::new(r.x + 12.0, top_y, 60.0, 24.0),
                    disabled: false,
                });
                self.controls.push(ControlHit {
                    action: ControlAction::TabNowPlaying,
                    rect: RectF::new(r.x + 76.0, top_y, 72.0, 24.0),
                    disabled: false,
                });
                self.controls.push(ControlHit {
                    action: ControlAction::TabNotifications,
                    rect: RectF::new(r.x + 152.0, top_y, 74.0, 24.0),
                    disabled: false,
                });
                self.controls.push(ControlHit {
                    action: ControlAction::ToggleMode,
                    rect: RectF::new(r.right() - 72.0, top_y, 58.0, 24.0),
                    disabled: false,
                });

                match self.active_tab {
                    ActiveTab::Agent => {
                        // Seamless right-facing pixel dragon on left (click to pet!)
                        self.controls.push(ControlHit {
                            action: ControlAction::PetDragon,
                            rect: RectF::new(r.x + 16.0, r.y + 46.0, 82.0, 68.0),
                            disabled: false,
                        });
                        // Bottom real action bar: Open Antigravity + contextual Apply (verification only) or Pause/Stop (working only)
                        let row_y = r.bottom() - 38.0;
                        self.controls.push(ControlHit {
                            action: ControlAction::AgentOpen,
                            rect: RectF::new(r.x + 16.0, row_y, 136.0, 28.0),
                            disabled: !self.agent.app_running,
                        });
                        if self.agent.app_running && self.is_agent_awaiting_user() {
                            self.controls.push(ControlHit {
                                action: ControlAction::AgentProceed,
                                rect: RectF::new(r.right() - 52.0, row_y, 36.0, 28.0),
                                disabled: false,
                            });
                        } else if self.agent.app_running && self.is_agent_working() {
                            self.controls.push(ControlHit {
                                action: ControlAction::AgentStop,
                                rect: RectF::new(r.right() - 52.0, row_y, 36.0, 28.0),
                                disabled: false,
                            });
                        }
                    }
                    ActiveTab::NowPlaying => {
                        match &self.media.status {
                            MediaStatus::Playing | MediaStatus::Paused if self.media.is_active() => {
                                let btn_y = r.bottom() - 44.0;
                                let cx = r.x + r.w * 0.5;
                                self.controls.push(ControlHit {
                                    action: ControlAction::MediaPrev,
                                    rect: RectF::new(cx - 72.0, btn_y, 34.0, 32.0),
                                    disabled: false,
                                });
                                self.controls.push(ControlHit {
                                    action: ControlAction::MediaPlayPause,
                                    rect: RectF::new(cx - 24.0, btn_y - 2.0, 48.0, 36.0),
                                    disabled: false,
                                });
                                self.controls.push(ControlHit {
                                    action: ControlAction::MediaNext,
                                    rect: RectF::new(cx + 38.0, btn_y, 34.0, 32.0),
                                    disabled: false,
                                });
                                // Mute button bottom-left
                                self.controls.push(ControlHit {
                                    action: ControlAction::VolumeMute,
                                    rect: RectF::new(r.x + 16.0, btn_y, 32.0, 32.0),
                                    disabled: false,
                                });
                            }
                            MediaStatus::Error(_) => {
                                self.controls.push(ControlHit {
                                    action: ControlAction::MediaRetry,
                                    rect: RectF::new(r.x + 18.0, r.bottom() - 44.0, 122.0, 30.0),
                                    disabled: false,
                                });
                            }
                            MediaStatus::Connecting => {}
                            MediaStatus::Empty | MediaStatus::Playing | MediaStatus::Paused => {
                                // Empty state: real working volume mute + slider + sample alert action
                                let row_y = r.bottom() - 44.0;
                                self.controls.push(ControlHit {
                                    action: ControlAction::VolumeMute,
                                    rect: RectF::new(r.x + 16.0, row_y, 30.0, 30.0),
                                    disabled: false,
                                });
                                self.controls.push(ControlHit {
                                    action: ControlAction::VolumeSlider,
                                    rect: RectF::new(r.x + 52.0, row_y + 4.0, 194.0, 22.0),
                                    disabled: false,
                                });
                                self.controls.push(ControlHit {
                                    action: ControlAction::SendTestNotif,
                                    rect: RectF::new(r.right() - 144.0, row_y, 128.0, 30.0),
                                    disabled: false,
                                });
                            }
                        }
                    }
                    ActiveTab::Notifications => {
                        if self.notifications.is_empty() {
                            self.controls.push(ControlHit {
                                action: ControlAction::SendTestNotif,
                                rect: RectF::new(r.x + r.w * 0.5 - 74.0, r.bottom() - 44.0, 148.0, 30.0),
                                disabled: false,
                            });
                        } else {
                            let visible = self.notifications.len().min(3);
                            let start_y = r.y + 46.0;
                            for i in 0..visible {
                                let item = &self.notifications[i];
                                let row_y = start_y + (i as f32) * 44.0;
                                self.controls.push(ControlHit {
                                    action: ControlAction::DismissNotif(item.id),
                                    rect: RectF::new(r.right() - 38.0, row_y + 7.0, 24.0, 24.0),
                                    disabled: false,
                                });
                            }
                            self.controls.push(ControlHit {
                                action: ControlAction::ClearAllNotifs,
                                rect: RectF::new(r.right() - 84.0, r.bottom() - 26.0, 70.0, 20.0),
                                disabled: false,
                            });
                        }
                    }
                }
            }
            _ => {}
        }

        if let Some(idx) = self.focused_index {
            if self.controls.is_empty() {
                self.focused_index = None;
            } else if idx >= self.controls.len() {
                self.focused_index = Some(self.controls.len() - 1);
            }
        }
    }

    pub fn focused_action(&self) -> Option<ControlAction> {
        if !self.keyboard_mode {
            return None;
        }
        self.focused_index
            .and_then(|i| self.controls.get(i))
            .map(|c| c.action)
    }

    pub fn handle_mouse_down(&mut self, dip_x: f32, dip_y: f32) -> Vec<UiCommand> {
        self.cursor_dip = (dip_x, dip_y);
        let mut hit = None;
        for ctrl in &self.controls {
            if !ctrl.disabled && ctrl.rect.contains(dip_x, dip_y) {
                hit = Some(*ctrl);
                break;
            }
        }
        if let Some(ctrl) = hit {
            self.pressed_control = Some(ctrl.action);
            if ctrl.action == ControlAction::VolumeSlider {
                self.dragging_volume = true;
                let frac = ((dip_x - ctrl.rect.x) / ctrl.rect.w.max(1.0)).clamp(0.0, 1.0);
                self.volume_level = frac;
                self.volume_muted = false;
                return vec![UiCommand::SetVolume(frac)];
            }
        } else if self.current_state == IslandVisualState::NotificationBanner {
            // Clicking banner body opens Notifications tab
            self.banner_item = None;
            self.banner_until = None;
            self.active_tab = ActiveTab::Notifications;
            self.hovered = true;
        }
        Vec::new()
    }

    pub fn handle_mouse_drag(&mut self, dip_x: f32) -> Vec<UiCommand> {
        if !self.dragging_volume {
            return Vec::new();
        }
        if let Some(ctrl) = self
            .controls
            .iter()
            .find(|c| c.action == ControlAction::VolumeSlider)
        {
            let frac = ((dip_x - ctrl.rect.x) / ctrl.rect.w.max(1.0)).clamp(0.0, 1.0);
            self.volume_level = frac;
            self.volume_muted = false;
            return vec![UiCommand::SetVolume(frac)];
        }
        Vec::new()
    }

    pub fn handle_mouse_up(&mut self, dip_x: f32, dip_y: f32) -> Vec<UiCommand> {
        self.dragging_volume = false;
        let pressed = self.pressed_control.take();
        let Some(action) = pressed else {
            return Vec::new();
        };
        if action == ControlAction::VolumeSlider {
            return Vec::new();
        }
        // Only activate if mouse released over the same control
        if let Some(ctrl) = self.controls.iter().find(|c| c.action == action) {
            if ctrl.rect.contains(dip_x, dip_y) {
                return self.activate_control(action);
            }
        }
        Vec::new()
    }

    pub fn handle_scroll(&mut self, delta: i16) {
        if self.current_state == IslandVisualState::Expanded {
            self.active_tab = if delta > 0 {
                match self.active_tab {
                    ActiveTab::Notifications => ActiveTab::NowPlaying,
                    ActiveTab::NowPlaying => ActiveTab::Agent,
                    ActiveTab::Agent => ActiveTab::Agent,
                }
            } else {
                match self.active_tab {
                    ActiveTab::Agent => ActiveTab::NowPlaying,
                    ActiveTab::NowPlaying => ActiveTab::Notifications,
                    ActiveTab::Notifications => ActiveTab::Notifications,
                }
            };
        }
    }

    pub fn cycle_focus(&mut self, reverse: bool) {
        if self.controls.is_empty() {
            self.focused_index = None;
            return;
        }
        let len = self.controls.len();
        let next = match self.focused_index {
            None => {
                if reverse {
                    len - 1
                } else {
                    0
                }
            }
            Some(i) => {
                if reverse {
                    (i + len - 1) % len
                } else {
                    (i + 1) % len
                }
            }
        };
        self.focused_index = Some(next);
    }

    pub fn activate_focused(&mut self) -> Vec<UiCommand> {
        if let Some(action) = self.focused_action() {
            return self.activate_control(action);
        }
        Vec::new()
    }

    pub fn activate_control(&mut self, action: ControlAction) -> Vec<UiCommand> {
        match action {
            ControlAction::TabAgent => {
                self.active_tab = ActiveTab::Agent;
                Vec::new()
            }
            ControlAction::TabNowPlaying => {
                self.active_tab = ActiveTab::NowPlaying;
                Vec::new()
            }
            ControlAction::TabNotifications => {
                self.active_tab = ActiveTab::Notifications;
                Vec::new()
            }
            ControlAction::PetDragon => {
                self.dragon.trigger_pet(self.reduced_motion);
                Vec::new()
            }
            ControlAction::AgentOpen => {
                self.hovered = false;
                self.keyboard_mode = false;
                vec![UiCommand::FocusAntigravity, UiCommand::ReleaseKeyboardFocus]
            }
            ControlAction::AgentProceed => {
                self.agent.stop_requested = false;
                if self.is_agent_awaiting_user() {
                    self.agent.phase = AgentPhase::Idle;
                    self.agent.action_label = "Idle".to_string();
                    self.agent.question_text.clear();
                }
                self.dragon.trigger_pet(self.reduced_motion);
                self.hovered = false;
                self.keyboard_mode = false;
                vec![
                    UiCommand::ClearAgentStop,
                    UiCommand::FocusAntigravity,
                    UiCommand::ReleaseKeyboardFocus,
                ]
            }
            ControlAction::AgentStop => {
                self.agent.stop_requested = true;
                if matches!(
                    self.agent.phase,
                    AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval
                ) {
                    self.agent.phase = AgentPhase::Idle;
                    self.agent.action_label = "Idle".to_string();
                    self.agent.question_text.clear();
                    return vec![UiCommand::ClearAgentStop];
                }
                self.agent.action_label = "Stopping...".to_string();
                vec![UiCommand::RequestAgentStop]
            }
            ControlAction::ToggleMode => {
                self.config.mode = self.config.mode.toggle();
                vec![UiCommand::SaveConfig]
            }
            ControlAction::MediaPrev => vec![UiCommand::Media(MediaCommand::Previous)],
            ControlAction::MediaPlayPause => vec![UiCommand::Media(MediaCommand::PlayPause)],
            ControlAction::MediaNext => vec![UiCommand::Media(MediaCommand::Next)],
            ControlAction::MediaRetry => vec![UiCommand::Media(MediaCommand::RetryConnect)],
            ControlAction::VolumeMute => vec![UiCommand::ToggleMute],
            ControlAction::VolumeSlider => Vec::new(),
            ControlAction::SendTestNotif => {
                self.hovered = false;
                self.keyboard_mode = false;
                self.send_sample_notification();
                vec![UiCommand::ReleaseKeyboardFocus]
            }
            ControlAction::DismissBanner => {
                self.banner_item = None;
                self.banner_until = None;
                if matches!(self.agent.phase, AgentPhase::Done | AgentPhase::Error) {
                    self.agent.phase = if self.agent.app_running {
                        AgentPhase::Idle
                    } else {
                        AgentPhase::Offline
                    };
                    self.agent.action_label = "Idle".to_string();
                }
                Vec::new()
            }
            ControlAction::DismissNotif(id) => {
                self.notifications.retain(|n| n.id != id);
                Vec::new()
            }
            ControlAction::ClearAllNotifs => {
                self.notifications.clear();
                self.banner_item = None;
                self.banner_until = None;
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_model() -> IslandModel {
        let mut m = IslandModel::new(AppConfig::default(), false);
        m.media.status = MediaStatus::Empty;
        m.tick(0.016);
        m
    }

    #[test]
    fn notch_mode_is_default_and_toggles_cleanly() {
        let mut m = test_model();
        assert_eq!(m.config.mode, IslandMode::Notch);
        m.keyboard_mode = true;
        m.tick(0.016);
        let cmds = m.activate_control(ControlAction::ToggleMode);
        assert_eq!(m.config.mode, IslandMode::Island);
        assert!(matches!(cmds.first(), Some(UiCommand::SaveConfig)));
    }

    #[test]
    fn all_expanded_controls_trigger_real_actions() {
        let mut m = test_model();
        m.keyboard_mode = true;
        m.tick(0.016);
        assert_eq!(m.current_state, IslandVisualState::Expanded);

        // Tab switch to Notifications & back
        m.activate_control(ControlAction::TabNotifications);
        assert_eq!(m.active_tab, ActiveTab::Notifications);
        m.activate_control(ControlAction::TabNowPlaying);
        assert_eq!(m.active_tab, ActiveTab::NowPlaying);

        // Send sample notification creates real item + banner
        m.activate_control(ControlAction::SendTestNotif);
        assert_eq!(m.notifications.len(), 1);
        assert!(m.active_banner().is_some());
        let id = m.notifications[0].id;

        // Dismiss banner
        m.activate_control(ControlAction::DismissBanner);
        assert!(m.active_banner().is_none());

        // Dismiss specific notification & clear all
        m.activate_control(ControlAction::DismissNotif(id));
        assert!(m.notifications.is_empty());

        m.send_sample_notification();
        m.send_sample_notification();
        assert_eq!(m.notifications.len(), 2);
        m.activate_control(ControlAction::ClearAllNotifs);
        assert!(m.notifications.is_empty());

        // Volume mute + drag slider
        let cmds = m.activate_control(ControlAction::VolumeMute);
        assert!(matches!(cmds.first(), Some(UiCommand::ToggleMute)));

        // Media transport controls when active
        m.media.status = MediaStatus::Playing;
        m.media.title = "Test Track".to_string();
        m.keyboard_mode = true;
        m.tick(0.016);
        assert!(matches!(
            m.activate_control(ControlAction::MediaPlayPause).first(),
            Some(UiCommand::Media(MediaCommand::PlayPause))
        ));
        assert!(matches!(
            m.activate_control(ControlAction::MediaNext).first(),
            Some(UiCommand::Media(MediaCommand::Next))
        ));
        assert!(matches!(
            m.activate_control(ControlAction::MediaPrev).first(),
            Some(UiCommand::Media(MediaCommand::Previous))
        ));

        // Keyboard focus cycle & Agent Open/Proceed/Stop controls
        m.cycle_focus(false);
        assert!(m.focused_action().is_some());
        m.handle_event(AppEvent::AntigravityRunning(true));
        let stop_cmds = m.activate_control(ControlAction::AgentStop);
        assert!(matches!(stop_cmds.first(), Some(UiCommand::RequestAgentStop)));
        let proc_cmds = m.activate_control(ControlAction::AgentProceed);
        assert!(proc_cmds.iter().any(|c| matches!(c, UiCommand::FocusAntigravity)));

        // AskQuestion hook transitions directly into WaitingQuestion / AgentNeedsInput
        m.handle_event(AppEvent::AgentHook(AgentHookPayload {
            event: "AskQuestion".to_string(),
            action_label: "Question for you".to_string(),
            tool_name: "ask_question".to_string(),
            model_name: "Gemini".to_string(),
            last_prompt: String::new(),
            question_text: "Which architecture do you prefer?".to_string(),
            plan_ready: false,
            step_idx: 3,
            is_error: false,
            termination_reason: String::new(),
        }));
        assert_eq!(m.agent.phase, AgentPhase::WaitingQuestion);
        m.keyboard_mode = false;
        m.hovered = false;
        m.tick(0.016);
        assert_eq!(m.current_state, IslandVisualState::AgentNeedsInput);
    }

    #[test]
    fn agent_action_buttons_follow_strict_contextual_visibility() {
        let mut m = test_model();
        m.handle_event(AppEvent::AntigravityRunning(true));
        m.keyboard_mode = true;
        m.active_tab = ActiveTab::Agent;

        // 1. Idle -> NEITHER Stop/Pause NOR Apply/Proceed should appear
        m.agent.phase = AgentPhase::Idle;
        m.tick(0.016);
        assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentStop));
        assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));

        // 2. Working (Thinking / ToolRunning) -> ONLY Stop/Pause appears (expanded & compact)
        for phase in [AgentPhase::Thinking, AgentPhase::ToolRunning] {
            m.agent.phase = phase;
            m.keyboard_mode = true;
            m.active_tab = ActiveTab::Agent;
            m.tick(0.016);
            assert!(m.controls.iter().any(|c| c.action == ControlAction::AgentStop));
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));

            m.keyboard_mode = false;
            m.hovered = false;
            m.tick(0.016);
            assert_eq!(m.current_state, IslandVisualState::AgentWorking);
            assert!(m.controls.iter().any(|c| c.action == ControlAction::AgentStop));
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));
        }

        // 3. Requesting user verification (WaitingQuestion / WaitingApproval) -> ONLY Apply/Proceed appears
        for phase in [AgentPhase::WaitingQuestion, AgentPhase::WaitingApproval] {
            m.agent.phase = phase;
            m.keyboard_mode = true;
            m.active_tab = ActiveTab::Agent;
            m.tick(0.016);
            assert!(m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentStop));

            m.keyboard_mode = false;
            m.hovered = false;
            m.tick(0.016);
            assert_eq!(m.current_state, IslandVisualState::AgentNeedsInput);
            assert!(m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentStop));
        }

        // 4. Done / Error -> NEITHER button appears
        for phase in [AgentPhase::Done, AgentPhase::Error] {
            m.agent.phase = phase;
            m.keyboard_mode = true;
            m.active_tab = ActiveTab::Agent;
            m.tick(0.016);
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentStop));
            assert!(!m.controls.iter().any(|c| c.action == ControlAction::AgentProceed));
        }
    }

    #[test]
    fn outer_shadow_area_remains_click_through() {
        let m = test_model();
        // Far corners inside the 540x250 overlay window must NOT capture clicks
        assert!(!m.interaction_rect().contains(10.0, 10.0));
        assert!(!m.interaction_rect().contains(530.0, 10.0));
        assert!(!m.interaction_rect().contains(270.0, 180.0));
        // Top-center notch core MUST capture hover
        assert!(m.interaction_rect().contains(270.0, 14.0));
    }
}
