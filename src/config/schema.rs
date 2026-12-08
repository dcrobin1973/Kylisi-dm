use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralConfig,
    pub sessions: SessionsConfig,
    pub visuals: VisualsConfig,
    pub ui: UiConfig,
    pub advanced: AdvancedConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub user_mode: UserMode,
    pub default_user: String,
    pub auto_login: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserMode {
    #[default]
    Single,
    List,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionsConfig {
    pub default: String,
    pub custom: Vec<CustomSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomSession {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualsConfig {
    pub background: BackgroundMode,
    pub effect: EffectType,
    pub image_path: Option<String>,
    pub color: String,
    pub transition_seconds: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    #[default]
    Effect,
    Image,
    Color,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectType {
    #[default]
    Particles,
    Fractal,
    Waves,
    Noise,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub show_clock: bool,
    pub clock_format: String,
    pub show_date: bool,
    pub date_format: String,
    pub font: String,
    pub accent_color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedConfig {
    pub session_dirs: Vec<String>,
    pub greetd_socket: Option<String>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            user_mode: UserMode::Single,
            default_user: String::new(),
            auto_login: false,
        }
    }
}

impl Default for SessionsConfig {
    fn default() -> Self {
        Self {
            default: "Hyprland".to_string(),
            custom: Vec::new(),
        }
    }
}

impl Default for VisualsConfig {
    fn default() -> Self {
        Self {
            background: BackgroundMode::Effect,
            effect: EffectType::Particles,
            image_path: None,
            color: "#1a1a2e".to_string(),
            transition_seconds: 30,
        }
    }
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            show_clock: true,
            clock_format: "%H:%M".to_string(),
            show_date: true,
            date_format: "%A, %B %d".to_string(),
            font: "Inter".to_string(),
            accent_color: "#7c3aed".to_string(),
        }
    }
}

impl Default for AdvancedConfig {
    fn default() -> Self {
        Self {
            session_dirs: vec![
                "/usr/share/wayland-sessions".to_string(),
                "/usr/share/xsessions".to_string(),
            ],
            greetd_socket: None,
        }
    }
}
