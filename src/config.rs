use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IslandMode {
    Notch,
    Island,
}

impl IslandMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Notch => Self::Island,
            Self::Island => Self::Notch,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Notch => "Notch",
            Self::Island => "Island",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mode: IslandMode,
    pub minimal_idle_notch: bool,
    pub enable_dragon_mascot: bool,
    pub launch_at_login: bool,
    pub hide_from_capture: bool,
    pub expand_on_hover: bool,
    pub show_volume_hud: bool,
    pub show_notifications: bool,
    pub show_audio_device_alerts: bool,
    pub hover_intent_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: IslandMode::Notch,
            minimal_idle_notch: true,
            enable_dragon_mascot: true,
            launch_at_login: true,
            hide_from_capture: false,
            expand_on_hover: true,
            show_volume_hud: true,
            show_notifications: true,
            show_audio_device_alerts: true,
            hover_intent_ms: 45,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("NotchWin").join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save();
                cfg
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, json)
    }
}
