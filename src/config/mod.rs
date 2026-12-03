pub mod schema;
pub mod watcher;

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, Context, Result};
use smithay::{
    backend::renderer::Color32F,
    input::keyboard::{xkb, Keysym, ModifiersState},
};
use tracing::{info, warn};

use crate::{
    layout::{Direction, DwindleConfig},
    render::parse_hex_color,
    rules::CompiledWindowRule,
};

pub use schema::{
    DwindleSettings, GeneralConfig, InputConfig, MonitorConfig, RawConfig, WindowRuleConfig,
};

pub const DEFAULT_CONFIG_TOML: &str = include_str!("../../config/ezwm.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModMask {
    pub super_mod: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl ModMask {
    pub fn matches(&self, mods: ModifiersState, alt_as_super: bool) -> bool {
        let super_match = if self.super_mod {
            if alt_as_super && !self.alt {
                mods.logo || mods.alt
            } else {
                mods.logo
            }
        } else {
            !mods.logo
        };

        let alt_match = if self.alt {
            mods.alt
        } else if alt_as_super && self.super_mod {
            // Alt was allowed as an alias for Super in nested winit mode.
            true
        } else {
            !mods.alt
        };

        super_match && alt_match && (self.shift == mods.shift) && (self.ctrl == mods.ctrl)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindTrigger {
    Key(Keysym),
    MouseButton(u32),
    MouseWheelDown,
    MouseWheelUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceTarget {
    Number(u32),
    NextExisting,
    PrevExisting,
    Next,
    Prev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorTarget {
    Direction(Direction),
    Next,
    Prev,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Exec(String),
    Close,
    Fullscreen,
    ToggleFloat,
    TogglePseudo,
    ToggleSplit,
    ResizeRatio(f32),
    Focus(Direction),
    Move(Direction),
    Workspace(WorkspaceTarget),
    MoveToWorkspace(u32),
    FocusMonitor(MonitorTarget),
    MoveToMonitor(MonitorTarget),
    ToggleSpecial(String),
    MoveToSpecial(String),
    MouseDrag,
    MouseResize,
    ReloadConfig,
    Quit,
}

#[derive(Debug, Clone)]
pub struct ParsedBind {
    pub mods: ModMask,
    pub trigger: BindTrigger,
    pub action: Action,
    #[allow(dead_code)]
    pub locked: bool,
    #[allow(dead_code)]
    pub repeat: bool,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub exec_once: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub general: GeneralConfig,
    pub dwindle: DwindleSettings,
    pub input: InputConfig,
    #[allow(dead_code)]
    pub monitors: BTreeMap<String, MonitorConfig>,
    pub window_rules: Vec<CompiledWindowRule>,
    pub binds: Vec<ParsedBind>,

    pub active_border_color: Color32F,
    pub inactive_border_color: Color32F,
    pub background_color: Color32F,
    pub watched_files: Vec<PathBuf>,
}

impl Config {
    pub fn dwindle_config(&self) -> DwindleConfig {
        DwindleConfig {
            default_split_ratio: self.dwindle.default_split_ratio.clamp(0.1, 0.9),
            preserve_split: self.dwindle.preserve_split,
            smart_split: self.dwindle.smart_split,
            gaps_in: self.general.gaps_in.max(0),
            gaps_out: self.general.gaps_out.max(0),
        }
    }

    pub fn from_raw(raw: RawConfig, watched_files: Vec<PathBuf>) -> Self {
        let vars = &raw.vars;

        let exec_once = raw
            .exec_once
            .iter()
            .map(|cmd| expand_vars(cmd, vars))
            .collect();

        let active_border_color = parse_hex_color(&raw.general.active_border)
            .unwrap_or_else(|| {
                warn!(val = %raw.general.active_border, "invalid active_border hex, using default");
                parse_hex_color("#aaadad").unwrap()
            });
        let inactive_border_color = parse_hex_color(&raw.general.inactive_border)
            .unwrap_or_else(|| {
                warn!(val = %raw.general.inactive_border, "invalid inactive_border hex, using default");
                parse_hex_color("#595959aa").unwrap()
            });
        let background_color = parse_hex_color(&raw.general.background).unwrap_or_else(|| {
            warn!(val = %raw.general.background, "invalid background hex, using default");
            parse_hex_color("#11111b").unwrap()
        });

        let mut window_rules = Vec::with_capacity(raw.window_rules.len());
        for (name, rule_cfg) in &raw.window_rules {
            match CompiledWindowRule::compile(name.clone(), rule_cfg) {
                Ok(r) => window_rules.push(r),
                Err(err) => warn!(rule = %name, ?err, "skipping invalid window rule"),
            }
        }

        let mut binds = Vec::with_capacity(raw.binds.len());
        for (chord, val) in &raw.binds {
            let expanded = expand_vars(val.action_str(), vars);
            let (locked, repeat) = val.flags();
            match (parse_chord(chord), parse_action(&expanded)) {
                (Ok((mods, trigger)), Ok(action)) => {
                    binds.push(ParsedBind {
                        mods,
                        trigger,
                        action,
                        locked,
                        repeat,
                    });
                }
                (Err(err), _) => warn!(chord = %chord, ?err, "skipping invalid keybind chord"),
                (_, Err(err)) => {
                    warn!(chord = %chord, action = %expanded, ?err, "skipping invalid keybind action")
                }
            }
        }

        Self {
            exec_once,
            env: raw.env,
            general: raw.general,
            dwindle: raw.dwindle,
            input: raw.input,
            monitors: raw.monitors,
            window_rules,
            binds,
            active_border_color,
            inactive_border_color,
            background_color,
            watched_files,
        }
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("ezwm").join("ezwm.toml"));
        }
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("ezwm").join("ezwm.toml"))
}

/// Writes `DEFAULT_CONFIG_TOML` to `path` if it does not exist yet.
/// Uses `create_new(true)` so an existing config file is never overwritten.
/// Returns `Ok(true)` if the file was created, `Ok(false)` if it already existed.
pub fn ensure_default_config_file(path: &Path) -> std::io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(DEFAULT_CONFIG_TOML.as_bytes())?;
            Ok(true)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

/// Loads `ezwm.toml` from `explicit_path` or `~/.config/ezwm/ezwm.toml`.
/// When no `--config` flag is passed and the default file does not exist yet,
/// writes the default config to `~/.config/ezwm/ezwm.toml` automatically.
pub fn load_config(explicit_path: Option<&Path>) -> Result<(Config, Option<PathBuf>)> {
    let is_explicit = explicit_path.is_some();
    let target = explicit_path
        .map(PathBuf::from)
        .or_else(default_config_path);

    match target {
        Some(path) if path.exists() => {
            let cfg = load_from_file(&path)?;
            info!(
                path = %path.display(),
                files = cfg.watched_files.len(),
                binds = cfg.binds.len(),
                "loaded ezwm.toml"
            );
            Ok((cfg, Some(path)))
        }
        Some(path) if !is_explicit => {
            match ensure_default_config_file(&path) {
                Ok(true) => {
                    info!(path = %path.display(), "created default ~/.config/ezwm/ezwm.toml");
                    let cfg = load_from_file(&path)?;
                    return Ok((cfg, Some(path)));
                }
                Ok(false) => {
                    let cfg = load_from_file(&path)?;
                    return Ok((cfg, Some(path)));
                }
                Err(err) => {
                    warn!(
                        path = %path.display(),
                        ?err,
                        "failed to write default config file; using built-in default in memory"
                    );
                }
            }
            let cfg = parse_toml_str(DEFAULT_CONFIG_TOML)?;
            Ok((cfg, Some(path)))
        }
        Some(path) => {
            warn!(
                path = %path.display(),
                "explicit config file not found; using built-in default config"
            );
            let cfg = parse_toml_str(DEFAULT_CONFIG_TOML)?;
            Ok((cfg, Some(path)))
        }
        None => {
            let cfg = parse_toml_str(DEFAULT_CONFIG_TOML)?;
            Ok((cfg, None))
        }
    }
}

pub fn parse_toml_str(src: &str) -> Result<Config> {
    let raw: RawConfig = toml::from_str(src).context("failed to parse ezwm.toml")?;
    Ok(Config::from_raw(raw, Vec::new()))
}

pub fn load_from_file(path: &Path) -> Result<Config> {
    let mut visited = HashSet::new();
    let mut watched = Vec::new();
    let merged = load_table_recursive(path, &mut visited, &mut watched)?;
    let raw: RawConfig = toml::Value::Table(merged)
        .try_into()
        .with_context(|| format!("failed to deserialize merged config from {}", path.display()))?;
    Ok(Config::from_raw(raw, watched))
}

fn load_table_recursive(
    path: &Path,
    visited: &mut HashSet<PathBuf>,
    watched: &mut Vec<PathBuf>,
) -> Result<toml::map::Map<String, toml::Value>> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical.clone()) {
        warn!(path = %canonical.display(), "ignoring cyclic config include");
        return Ok(toml::map::Map::new());
    }
    watched.push(canonical.clone());

    let content = fs::read_to_string(&canonical)
        .with_context(|| format!("failed to read config file {}", canonical.display()))?;
    let mut table: toml::map::Map<String, toml::Value> = toml::from_str(&content)
        .with_context(|| format!("invalid TOML syntax in {}", canonical.display()))?;

    let includes: Vec<String> = table
        .remove("include")
        .and_then(|v| match v {
            toml::Value::Array(arr) => Some(
                arr.into_iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();

    let base_dir = canonical.parent().unwrap_or_else(|| Path::new("."));
    let mut acc = toml::map::Map::new();

    for inc in includes {
        let inc_path = resolve_include_path(base_dir, &inc);
        if !inc_path.exists() {
            warn!(path = %inc_path.display(), "included config file not found, skipping");
            continue;
        }
        let child = load_table_recursive(&inc_path, visited, watched)?;
        merge_toml_tables(&mut acc, child);
    }

    // Main file values override included files so the root config stays authoritative.
    merge_toml_tables(&mut acc, table);
    Ok(acc)
}

fn resolve_include_path(base_dir: &Path, raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn merge_toml_tables(
    base: &mut toml::map::Map<String, toml::Value>,
    overlay: toml::map::Map<String, toml::Value>,
) {
    for (k, v) in overlay {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(base_tbl)), toml::Value::Table(overlay_tbl)) => {
                merge_toml_tables(base_tbl, overlay_tbl);
            }
            (Some(toml::Value::Array(base_arr)), toml::Value::Array(overlay_arr))
                if k == "exec_once" =>
            {
                base_arr.extend(overlay_arr);
            }
            (_, other) => {
                base.insert(k, other);
            }
        }
    }
}

pub fn expand_vars(input: &str, vars: &BTreeMap<String, String>) -> String {
    if vars.is_empty() || !input.contains('$') {
        return input.to_string();
    }
    let mut keys: Vec<&String> = vars.keys().collect();
    // Longest keys first so `$browser_private` expands before `$browser`.
    keys.sort_by_key(|a| std::cmp::Reverse(a.len()));

    let mut result = input.to_string();
    for key in keys {
        let needle = format!("${key}");
        if result.contains(&needle) {
            result = result.replace(&needle, &vars[key]);
        }
    }
    result
}

pub fn parse_chord(chord: &str) -> Result<(ModMask, BindTrigger)> {
    let mut mods = ModMask::default();
    let mut key_token: Option<&str> = None;

    for part in chord.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_uppercase().as_str() {
            "SUPER" | "MOD4" | "LOGO" | "META" => mods.super_mod = true,
            "SHIFT" => mods.shift = true,
            "CTRL" | "CONTROL" => mods.ctrl = true,
            "ALT" | "MOD1" => mods.alt = true,
            _ => {
                if key_token.is_some() {
                    return Err(anyhow!("multiple trigger keys in chord '{chord}'"));
                }
                key_token = Some(part);
            }
        }
    }

    let token = key_token.ok_or_else(|| anyhow!("missing key in chord '{chord}'"))?;
    let trigger = parse_trigger(token)?;
    Ok((mods, trigger))
}

fn parse_trigger(token: &str) -> Result<BindTrigger> {
    let lower = token.to_ascii_lowercase();
    if lower == "mouse_down" || lower == "wheel_down" {
        return Ok(BindTrigger::MouseWheelDown);
    }
    if lower == "mouse_up" || lower == "wheel_up" {
        return Ok(BindTrigger::MouseWheelUp);
    }
    if let Some(code_str) = lower.strip_prefix("mouse:") {
        let code: u32 = code_str
            .parse()
            .with_context(|| format!("invalid mouse button code '{token}'"))?;
        return Ok(BindTrigger::MouseButton(code));
    }

    let xkb_name = match lower.as_str() {
        "return" | "enter" => "Return",
        "space" => "space",
        "escape" | "esc" => "Escape",
        "tab" => "Tab",
        "backspace" => "BackSpace",
        "print" => "Print",
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "minus" => "minus",
        "equal" | "equals" => "equal",
        "comma" => "comma",
        "period" => "period",
        "slash" => "slash",
        _ => token,
    };

    let sym = xkb::keysym_from_name(xkb_name, xkb::KEYSYM_CASE_INSENSITIVE);
    if sym.raw() == xkb::keysyms::KEY_NoSymbol {
        return Err(anyhow!("unknown keysym '{token}'"));
    }
    // Normalize ASCII letters to lowercase so SHIFT + B matches consistently via raw/unmodified sym.
    Ok(BindTrigger::Key(normalize_keysym(sym)))
}

pub fn normalize_keysym(sym: Keysym) -> Keysym {
    let raw = sym.raw();
    if (b'A' as u32..=b'Z' as u32).contains(&raw) {
        Keysym::new(raw + 32)
    } else {
        sym
    }
}

pub fn parse_action(raw: &str) -> Result<Action> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("empty action"));
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap().to_ascii_lowercase();
    let arg = parts.next().map(str::trim).unwrap_or("");

    match cmd.as_str() {
        "exec" | "spawn" => {
            if arg.is_empty() {
                Err(anyhow!("exec requires a command"))
            } else {
                Ok(Action::Exec(arg.to_string()))
            }
        }
        "close" | "close_window" | "killactive" => Ok(Action::Close),
        "fullscreen" => Ok(Action::Fullscreen),
        "toggle_float" | "togglefloating" | "float" => Ok(Action::ToggleFloat),
        "toggle_pseudo" | "pseudo" => Ok(Action::TogglePseudo),
        "toggle_split" | "togglesplit" => Ok(Action::ToggleSplit),
        "resize_ratio" => {
            let delta: f32 = arg
                .parse()
                .with_context(|| format!("invalid resize_ratio delta '{arg}'"))?;
            Ok(Action::ResizeRatio(delta))
        }
        "focus" => Ok(Action::Focus(parse_direction(arg)?)),
        "move" | "swap" => Ok(Action::Move(parse_direction(arg)?)),
        "workspace" => Ok(Action::Workspace(parse_workspace_target(arg)?)),
        "move_to_workspace" | "movetoworkspace" => {
            let num: u32 = arg
                .parse()
                .with_context(|| format!("invalid workspace number '{arg}'"))?;
            if !(1..=10).contains(&num) {
                return Err(anyhow!("workspace number must be 1..=10"));
            }
            Ok(Action::MoveToWorkspace(num))
        }
        "focus_monitor" | "focusmonitor" => Ok(Action::FocusMonitor(parse_monitor_target(arg)?)),
        "move_to_monitor" | "movetomonitor" => Ok(Action::MoveToMonitor(parse_monitor_target(arg)?)),
        "toggle_special" => {
            let name = if arg.is_empty() { "magic" } else { arg };
            Ok(Action::ToggleSpecial(name.to_string()))
        }
        "move_to_special" => {
            let name = if arg.is_empty() { "magic" } else { arg };
            Ok(Action::MoveToSpecial(name.to_string()))
        }
        "mouse_drag" | "movewindow" => Ok(Action::MouseDrag),
        "mouse_resize" | "resizewindow" => Ok(Action::MouseResize),
        "reload" | "reload_config" => Ok(Action::ReloadConfig),
        "quit" | "exit" => Ok(Action::Quit),
        other => Err(anyhow!("unknown action '{other}'")),
    }
}

fn parse_direction(s: &str) -> Result<Direction> {
    match s.to_ascii_lowercase().as_str() {
        "left" | "l" => Ok(Direction::Left),
        "right" | "r" => Ok(Direction::Right),
        "up" | "u" => Ok(Direction::Up),
        "down" | "d" => Ok(Direction::Down),
        _ => Err(anyhow!("invalid direction '{s}'")),
    }
}

fn parse_monitor_target(s: &str) -> Result<MonitorTarget> {
    match s.to_ascii_lowercase().as_str() {
        "next" | "+1" => Ok(MonitorTarget::Next),
        "prev" | "-1" => Ok(MonitorTarget::Prev),
        other => Ok(MonitorTarget::Direction(parse_direction(other)?)),
    }
}

pub fn parse_monitor_position(s: &str) -> Option<(i32, i32)> {
    let (x, y) = s.trim().split_once('x').or_else(|| s.trim().split_once(','))?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

fn parse_workspace_target(s: &str) -> Result<WorkspaceTarget> {
    match s.to_ascii_lowercase().as_str() {
        "e+1" => Ok(WorkspaceTarget::NextExisting),
        "e-1" => Ok(WorkspaceTarget::PrevExisting),
        "+1" | "next" => Ok(WorkspaceTarget::Next),
        "-1" | "prev" => Ok(WorkspaceTarget::Prev),
        other => {
            let num: u32 = other
                .parse()
                .with_context(|| format!("invalid workspace target '{other}'"))?;
            if !(1..=10).contains(&num) {
                return Err(anyhow!("workspace number must be 1..=10"));
            }
            Ok(WorkspaceTarget::Number(num))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ezwm_toml_parses_completely() {
        let cfg = parse_toml_str(DEFAULT_CONFIG_TOML).expect("default ezwm.toml must parse");
        assert_eq!(cfg.general.gaps_in, 5);
        assert_eq!(cfg.general.gaps_out, 10);
        assert_eq!(cfg.general.border_size, 2);
        assert_eq!(cfg.window_rules.len(), 5);
        assert!(cfg.binds.len() >= 40);

        // Verify variable expansion ($browser_private before $browser).
        assert!(cfg
            .binds
            .iter()
            .any(|b| b.action == Action::Exec("brave-origin --incognito".to_string())));
        assert!(cfg
            .binds
            .iter()
            .any(|b| b.action == Action::Exec("foot".to_string())));
    }

    #[test]
    fn recursive_include_merges_and_root_overrides() {
        let dir = std::env::temp_dir().join(format!("ezwm_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("custom")).unwrap();

        fs::write(
            dir.join("custom/binds.toml"),
            r#"
[general]
gaps_in = 12
gaps_out = 20

[binds]
"SUPER + A" = "exec echo from-include"
"#,
        )
        .unwrap();

        fs::write(
            dir.join("ezwm.toml"),
            r#"
include = ["custom/binds.toml"]

[general]
gaps_in = 4

[binds]
"SUPER + B" = "close"
"#,
        )
        .unwrap();

        let cfg = load_from_file(&dir.join("ezwm.toml")).unwrap();
        assert_eq!(cfg.general.gaps_in, 4); // overridden by root
        assert_eq!(cfg.general.gaps_out, 20); // inherited from include
        assert_eq!(cfg.watched_files.len(), 2);
        assert!(cfg
            .binds
            .iter()
            .any(|b| b.action == Action::Exec("echo from-include".into())));
        assert!(cfg.binds.iter().any(|b| b.action == Action::Close));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_mouse_and_xf86_chords() {
        let (mods, trig) = parse_chord("SUPER + mouse:272").unwrap();
        assert!(mods.super_mod);
        assert_eq!(trig, BindTrigger::MouseButton(272));

        let (mods, trig) = parse_chord("SUPER + mouse_down").unwrap();
        assert!(mods.super_mod);
        assert_eq!(trig, BindTrigger::MouseWheelDown);

        let (mods, trig) = parse_chord("XF86AudioRaiseVolume").unwrap();
        assert!(!mods.super_mod);
        assert!(matches!(trig, BindTrigger::Key(_)));
    }

    #[test]
    fn parses_monitor_actions_and_positions() {
        assert_eq!(
            parse_action("focus_monitor right").unwrap(),
            Action::FocusMonitor(MonitorTarget::Direction(Direction::Right))
        );
        assert_eq!(
            parse_action("move_to_monitor next").unwrap(),
            Action::MoveToMonitor(MonitorTarget::Next)
        );
        assert_eq!(parse_monitor_position("1920x0"), Some((1920, 0)));
        assert_eq!(parse_monitor_position("0,1080"), Some((0, 1080)));
    }

    #[test]
    fn ensure_default_config_creates_file_when_missing() {
        let dir = std::env::temp_dir().join(format!("ezwm_autocfg_create_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg_path = dir.join("ezwm/ezwm.toml");

        let created = ensure_default_config_file(&cfg_path).unwrap();
        assert!(created);
        assert!(cfg_path.exists());

        let loaded = load_from_file(&cfg_path).unwrap();
        assert_eq!(loaded.general.gaps_in, 5);
        assert!(!loaded.input.natural_scroll);
        assert!(loaded.input.touchpad.natural_scroll);
        assert_eq!(loaded.watched_files.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_default_config_never_overwrites_existing_file() {
        let dir = std::env::temp_dir().join(format!("ezwm_autocfg_keep_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("ezwm.toml");
        fs::write(&cfg_path, "[general]\ngaps_in = 99\n").unwrap();

        let created = ensure_default_config_file(&cfg_path).unwrap();
        assert!(!created);

        let loaded = load_from_file(&cfg_path).unwrap();
        assert_eq!(loaded.general.gaps_in, 99);

        let _ = fs::remove_dir_all(&dir);
    }
}
