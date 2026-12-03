use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RawConfig {
    pub include: Vec<String>,
    pub exec_once: Vec<String>,
    pub vars: BTreeMap<String, String>,
    pub env: BTreeMap<String, String>,
    pub general: GeneralConfig,
    pub dwindle: DwindleSettings,
    pub input: InputConfig,
    pub monitors: BTreeMap<String, MonitorConfig>,
    pub window_rules: BTreeMap<String, WindowRuleConfig>,
    pub binds: BTreeMap<String, BindValue>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub layout: String,
    pub gaps_in: i32,
    pub gaps_out: i32,
    pub border_size: i32,
    pub active_border: String,
    pub inactive_border: String,
    pub background: String,
    pub focus_follows_mouse: bool,
    pub resize_on_border: bool,
    pub allow_tearing: bool,
    pub xwayland: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            layout: "dwindle".to_string(),
            gaps_in: 5,
            gaps_out: 10,
            border_size: 2,
            active_border: "#aaadad".to_string(),
            inactive_border: "#595959aa".to_string(),
            background: "#11111b".to_string(),
            focus_follows_mouse: true,
            resize_on_border: false,
            allow_tearing: false,
            xwayland: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DwindleSettings {
    pub preserve_split: bool,
    pub smart_split: bool,
    pub default_split_ratio: f32,
}

impl Default for DwindleSettings {
    fn default() -> Self {
        Self {
            preserve_split: true,
            smart_split: true,
            default_split_ratio: 0.5,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    pub kb_layout: String,
    pub kb_variant: String,
    pub kb_options: String,
    pub repeat_rate: i32,
    pub repeat_delay: i32,
    pub numlock_by_default: bool,
    pub sensitivity: f64,
    pub accel_profile: String,
    pub natural_scroll: bool,
    pub touchpad: TouchpadConfig,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            kb_layout: "us".to_string(),
            kb_variant: String::new(),
            kb_options: String::new(),
            repeat_rate: 40,
            repeat_delay: 250,
            numlock_by_default: true,
            sensitivity: 0.0,
            accel_profile: "flat".to_string(),
            natural_scroll: false,
            touchpad: TouchpadConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct TouchpadConfig {
    pub natural_scroll: bool,
    pub clickfinger_behavior: bool,
    pub scroll_factor: f64,
    pub disable_while_typing: bool,
    pub tap_to_click: bool,
}

impl Default for TouchpadConfig {
    fn default() -> Self {
        Self {
            natural_scroll: true,
            clickfinger_behavior: true,
            scroll_factor: 0.4,
            disable_while_typing: false,
            tap_to_click: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct MonitorConfig {
    pub mode: Option<String>,
    pub position: Option<String>,
    pub scale: f64,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            mode: None,
            position: None,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WindowRuleConfig {
    pub match_class: Option<String>,
    pub match_title: Option<String>,
    pub match_xwayland: Option<bool>,
    pub match_float: Option<bool>,
    pub float: Option<bool>,
    pub size: Option<[i32; 2]>,
    pub position: Option<[i32; 2]>,
    pub workspace: Option<u32>,
    pub no_focus: bool,
    pub suppress_maximize: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum BindValue {
    Simple(String),
    Detailed {
        action: String,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        repeat: bool,
    },
}

impl BindValue {
    pub fn action_str(&self) -> &str {
        match self {
            BindValue::Simple(s) => s,
            BindValue::Detailed { action, .. } => action,
        }
    }

    pub fn flags(&self) -> (bool, bool) {
        match self {
            BindValue::Simple(_) => (false, false),
            BindValue::Detailed { locked, repeat, .. } => (*locked, *repeat),
        }
    }
}
