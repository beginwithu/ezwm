pub mod schema;
pub mod watcher;

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, Context, Result};
use mlua::{Lua, Table as LuaTable, Value as LuaValue};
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
    BindValue, DwindleSettings, GeneralConfig, InputConfig, MonitorConfig, RawConfig,
    TouchpadConfig, WindowRuleConfig,
};

pub const DEFAULT_CONFIG_LUA: &str = include_str!("../../config/ezwm.lua");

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
            return Some(PathBuf::from(xdg).join("ezwm").join("ezwm.lua"));
        }
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("ezwm").join("ezwm.lua"))
}

/// Writes `DEFAULT_CONFIG_LUA` to `path` if it does not exist yet.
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
            file.write_all(DEFAULT_CONFIG_LUA.as_bytes())?;
            Ok(true)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

/// Loads `ezwm.lua` from `explicit_path` or `~/.config/ezwm/ezwm.lua`.
/// When no `--config` flag is passed and the default file does not exist yet,
/// writes the default config to `~/.config/ezwm/ezwm.lua` automatically.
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
                "loaded ezwm.lua"
            );
            Ok((cfg, Some(path)))
        }
        Some(path) if !is_explicit => {
            match ensure_default_config_file(&path) {
                Ok(true) => {
                    info!(path = %path.display(), "created default ~/.config/ezwm/ezwm.lua");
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
            let cfg = parse_lua_str(DEFAULT_CONFIG_LUA)?;
            Ok((cfg, Some(path)))
        }
        Some(path) => {
            warn!(
                path = %path.display(),
                "explicit config file not found; using built-in default config"
            );
            let cfg = parse_lua_str(DEFAULT_CONFIG_LUA)?;
            Ok((cfg, Some(path)))
        }
        None => {
            let cfg = parse_lua_str(DEFAULT_CONFIG_LUA)?;
            Ok((cfg, None))
        }
    }
}

/// Evaluates a Lua config snippet inside a transient Lua 5.4 VM and drops the VM
/// immediately after extracting `Config` (0 bytes runtime Lua overhead).
pub fn parse_lua_str(src: &str) -> Result<Config> {
    let lua = Lua::new();
    let tbl = eval_lua_table(&lua, src, "ezwm.lua")?;
    let raw = extract_raw_config(&tbl)?;
    drop(lua);
    Ok(Config::from_raw(raw, Vec::new()))
}

pub fn load_from_file(path: &Path) -> Result<Config> {
    let lua = Lua::new();
    let mut visited = HashSet::new();
    let mut watched = Vec::new();
    let merged = load_lua_table_recursive(&lua, path, &mut visited, &mut watched)?;
    let raw = extract_raw_config(&merged)
        .with_context(|| format!("failed to extract config from {}", path.display()))?;
    drop(lua);
    Ok(Config::from_raw(raw, watched))
}

fn eval_lua_table(lua: &Lua, src: &str, chunk_name: &str) -> Result<LuaTable> {
    let val: LuaValue = lua
        .load(src)
        .set_name(chunk_name)
        .eval()
        .map_err(|e| anyhow!("invalid Lua syntax or runtime error in {chunk_name}: {e}"))?;
    match val {
        LuaValue::Table(t) => Ok(t),
        other => Err(anyhow!(
            "{chunk_name} must return a Lua table (got {})",
            other.type_name()
        )),
    }
}

fn load_lua_table_recursive(
    lua: &Lua,
    path: &Path,
    visited: &mut HashSet<PathBuf>,
    watched: &mut Vec<PathBuf>,
) -> Result<LuaTable> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical.clone()) {
        warn!(path = %canonical.display(), "ignoring cyclic config include");
        return lua
            .create_table()
            .map_err(|e| anyhow!("failed to create Lua table: {e}"));
    }
    watched.push(canonical.clone());

    let content = fs::read_to_string(&canonical)
        .with_context(|| format!("failed to read config file {}", canonical.display()))?;
    let chunk_name = canonical.display().to_string();
    let table = eval_lua_table(lua, &content, &chunk_name)?;

    let mut includes = Vec::new();
    if let Ok(LuaValue::Table(inc_tbl)) = table.get::<LuaValue>("include") {
        for s in inc_tbl.sequence_values::<String>().flatten() {
            includes.push(s);
        }
    }
    let _ = table.set("include", LuaValue::Nil);

    let base_dir = canonical.parent().unwrap_or_else(|| Path::new("."));
    let acc = lua
        .create_table()
        .map_err(|e| anyhow!("failed to create accumulator table: {e}"))?;

    for inc in includes {
        let inc_path = resolve_include_path(base_dir, &inc);
        if !inc_path.exists() {
            warn!(path = %inc_path.display(), "included config file not found, skipping");
            continue;
        }
        let child = load_lua_table_recursive(lua, &inc_path, visited, watched)?;
        merge_lua_tables(&acc, &child)?;
    }

    // Main file values override included files so the root config stays authoritative.
    merge_lua_tables(&acc, &table)?;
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

fn is_lua_array(tbl: &LuaTable) -> bool {
    tbl.raw_len() > 0 && tbl.get::<LuaValue>(1).is_ok_and(|v| !v.is_nil())
}

fn merge_lua_tables(base: &LuaTable, overlay: &LuaTable) -> Result<()> {
    for pair in overlay.pairs::<LuaValue, LuaValue>() {
        let (k, v) = pair.map_err(|e| anyhow!("failed to iterate Lua table: {e}"))?;
        let key_str = match &k {
            LuaValue::String(s) => s.to_str().ok().map(|s| s.to_string()),
            _ => None,
        };
        let existing = base
            .get::<LuaValue>(k.clone())
            .map_err(|e| anyhow!("failed to read Lua table key: {e}"))?;

        match (existing, v) {
            (LuaValue::Table(base_tbl), LuaValue::Table(overlay_tbl)) => {
                if matches!(key_str.as_deref(), Some("size" | "position")) {
                    base.set(k, overlay_tbl)
                        .map_err(|e| anyhow!("failed to assign Lua key: {e}"))?;
                } else if key_str.as_deref() == Some("exec_once")
                    || (key_str.as_deref() == Some("window_rules")
                        && is_lua_array(&base_tbl)
                        && is_lua_array(&overlay_tbl))
                {
                    for (idx, item) in
                        (base_tbl.raw_len() + 1..).zip(overlay_tbl.sequence_values::<LuaValue>())
                    {
                        let item =
                            item.map_err(|e| anyhow!("failed to read Lua array item: {e}"))?;
                        base_tbl
                            .set(idx, item)
                            .map_err(|e| anyhow!("failed to append Lua array item: {e}"))?;
                    }
                } else {
                    merge_lua_tables(&base_tbl, &overlay_tbl)?;
                }
            }
            (_, other) => {
                base.set(k, other)
                    .map_err(|e| anyhow!("failed to assign Lua key: {e}"))?;
            }
        }
    }
    Ok(())
}

fn opt_string(tbl: &LuaTable, key: &str) -> Option<String> {
    match tbl.get::<LuaValue>(key).ok()? {
        LuaValue::String(s) => s.to_str().ok().map(|v| v.to_string()),
        _ => None,
    }
}

fn opt_bool(tbl: &LuaTable, key: &str) -> Option<bool> {
    match tbl.get::<LuaValue>(key).ok()? {
        LuaValue::Boolean(b) => Some(b),
        _ => None,
    }
}

fn opt_i32(tbl: &LuaTable, key: &str) -> Option<i32> {
    match tbl.get::<LuaValue>(key).ok()? {
        LuaValue::Integer(n) => Some(n as i32),
        LuaValue::Number(f) => Some(f.round() as i32),
        _ => None,
    }
}

fn opt_u32(tbl: &LuaTable, key: &str) -> Option<u32> {
    match tbl.get::<LuaValue>(key).ok()? {
        LuaValue::Integer(n) if n >= 0 => Some(n as u32),
        LuaValue::Number(f) if f >= 0.0 => Some(f.round() as u32),
        _ => None,
    }
}

fn opt_f64(tbl: &LuaTable, key: &str) -> Option<f64> {
    match tbl.get::<LuaValue>(key).ok()? {
        LuaValue::Number(f) => Some(f),
        LuaValue::Integer(n) => Some(n as f64),
        _ => None,
    }
}

fn opt_i32_pair(tbl: &LuaTable, key: &str) -> Option<[i32; 2]> {
    let LuaValue::Table(arr) = tbl.get::<LuaValue>(key).ok()? else {
        return None;
    };
    let a = match arr.get::<LuaValue>(1).ok()? {
        LuaValue::Integer(n) => n as i32,
        LuaValue::Number(f) => f.round() as i32,
        _ => return None,
    };
    let b = match arr.get::<LuaValue>(2).ok()? {
        LuaValue::Integer(n) => n as i32,
        LuaValue::Number(f) => f.round() as i32,
        _ => return None,
    };
    Some([a, b])
}

fn extract_string_map(tbl: &LuaTable) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in tbl.pairs::<String, LuaValue>().flatten() {
        let (k, v) = pair;
        let val = match v {
            LuaValue::String(s) => s.to_str().ok().map(|x| x.to_string()),
            LuaValue::Integer(n) => Some(n.to_string()),
            LuaValue::Number(f) => Some(f.to_string()),
            LuaValue::Boolean(b) => Some(b.to_string()),
            _ => None,
        };
        if let Some(s) = val {
            map.insert(k, s);
        }
    }
    map
}

fn extract_window_rule(tbl: &LuaTable) -> WindowRuleConfig {
    WindowRuleConfig {
        match_class: opt_string(tbl, "match_class"),
        match_title: opt_string(tbl, "match_title"),
        match_xwayland: opt_bool(tbl, "match_xwayland"),
        match_float: opt_bool(tbl, "match_float"),
        float: opt_bool(tbl, "float"),
        size: opt_i32_pair(tbl, "size"),
        position: opt_i32_pair(tbl, "position"),
        workspace: opt_u32(tbl, "workspace"),
        no_focus: opt_bool(tbl, "no_focus").unwrap_or(false),
        suppress_maximize: opt_bool(tbl, "suppress_maximize").unwrap_or(false),
    }
}

fn extract_raw_config(root: &LuaTable) -> Result<RawConfig> {
    let mut raw = RawConfig::default();

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("exec_once") {
        for item in t.sequence_values::<String>().flatten() {
            raw.exec_once.push(item);
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("vars") {
        raw.vars = extract_string_map(&t);
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("env") {
        raw.env = extract_string_map(&t);
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("general") {
        let g = &mut raw.general;
        if let Some(v) = opt_string(&t, "layout") {
            g.layout = v;
        }
        if let Some(v) = opt_i32(&t, "gaps_in") {
            g.gaps_in = v;
        }
        if let Some(v) = opt_i32(&t, "gaps_out") {
            g.gaps_out = v;
        }
        if let Some(v) = opt_i32(&t, "border_size") {
            g.border_size = v;
        }
        if let Some(v) = opt_string(&t, "active_border") {
            g.active_border = v;
        }
        if let Some(v) = opt_string(&t, "inactive_border") {
            g.inactive_border = v;
        }
        if let Some(v) = opt_string(&t, "background") {
            g.background = v;
        }
        if let Some(v) = opt_bool(&t, "focus_follows_mouse") {
            g.focus_follows_mouse = v;
        }
        if let Some(v) = opt_bool(&t, "resize_on_border") {
            g.resize_on_border = v;
        }
        if let Some(v) = opt_bool(&t, "allow_tearing") {
            g.allow_tearing = v;
        }
        if let Some(v) = opt_bool(&t, "xwayland") {
            g.xwayland = v;
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("dwindle") {
        let d = &mut raw.dwindle;
        if let Some(v) = opt_bool(&t, "preserve_split") {
            d.preserve_split = v;
        }
        if let Some(v) = opt_bool(&t, "smart_split") {
            d.smart_split = v;
        }
        if let Some(v) = opt_f64(&t, "default_split_ratio") {
            d.default_split_ratio = v as f32;
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("input") {
        let i = &mut raw.input;
        if let Some(v) = opt_string(&t, "kb_layout") {
            i.kb_layout = v;
        }
        if let Some(v) = opt_string(&t, "kb_variant") {
            i.kb_variant = v;
        }
        if let Some(v) = opt_string(&t, "kb_options") {
            i.kb_options = v;
        }
        if let Some(v) = opt_i32(&t, "repeat_rate") {
            i.repeat_rate = v;
        }
        if let Some(v) = opt_i32(&t, "repeat_delay") {
            i.repeat_delay = v;
        }
        if let Some(v) = opt_bool(&t, "numlock_by_default") {
            i.numlock_by_default = v;
        }
        if let Some(v) = opt_f64(&t, "sensitivity") {
            i.sensitivity = v;
        }
        if let Some(v) = opt_string(&t, "accel_profile") {
            i.accel_profile = v;
        }
        if let Some(v) = opt_bool(&t, "natural_scroll") {
            i.natural_scroll = v;
        }
        if let Ok(LuaValue::Table(tp)) = t.get::<LuaValue>("touchpad") {
            let mut tc = TouchpadConfig::default();
            if let Some(v) = opt_bool(&tp, "natural_scroll") {
                tc.natural_scroll = v;
            }
            if let Some(v) = opt_bool(&tp, "clickfinger_behavior") {
                tc.clickfinger_behavior = v;
            }
            if let Some(v) = opt_f64(&tp, "scroll_factor") {
                tc.scroll_factor = v;
            }
            if let Some(v) = opt_bool(&tp, "disable_while_typing") {
                tc.disable_while_typing = v;
            }
            if let Some(v) = opt_bool(&tp, "tap_to_click") {
                tc.tap_to_click = v;
            }
            i.touchpad = tc;
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("monitors") {
        for (name, val) in t.pairs::<String, LuaValue>().flatten() {
            if let LuaValue::Table(mt) = val {
                let mut mcfg = MonitorConfig::default();
                if let Some(v) = opt_string(&mt, "mode") {
                    mcfg.mode = Some(v);
                }
                if let Some(v) = opt_string(&mt, "position") {
                    mcfg.position = Some(v);
                }
                if let Some(v) = opt_f64(&mt, "scale") {
                    mcfg.scale = v;
                }
                raw.monitors.insert(name, mcfg);
            }
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("window_rules") {
        if is_lua_array(&t) {
            for (idx, val) in t.sequence_values::<LuaValue>().flatten().enumerate() {
                if let LuaValue::Table(rt) = val {
                    let name =
                        opt_string(&rt, "name").unwrap_or_else(|| format!("rule-{}", idx + 1));
                    raw.window_rules.push((name, extract_window_rule(&rt)));
                }
            }
        } else {
            let mut map_rules: BTreeMap<String, WindowRuleConfig> = BTreeMap::new();
            for (name, val) in t.pairs::<String, LuaValue>().flatten() {
                if let LuaValue::Table(rt) = val {
                    map_rules.insert(name, extract_window_rule(&rt));
                }
            }
            raw.window_rules.extend(map_rules);
        }
    }

    if let Ok(LuaValue::Table(t)) = root.get::<LuaValue>("binds") {
        for (chord, val) in t.pairs::<String, LuaValue>().flatten() {
            match val {
                LuaValue::String(s) => {
                    if let Ok(action) = s.to_str() {
                        raw.binds
                            .insert(chord, BindValue::Simple(action.to_string()));
                    }
                }
                LuaValue::Table(bt) => {
                    if let Some(action) = opt_string(&bt, "action") {
                        let locked = opt_bool(&bt, "locked").unwrap_or(false);
                        let repeat = opt_bool(&bt, "repeat_key")
                            .or_else(|| opt_bool(&bt, "repeat"))
                            .unwrap_or(false);
                        raw.binds.insert(
                            chord,
                            BindValue::Detailed {
                                action,
                                locked,
                                repeat,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    Ok(raw)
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
    fn default_ezwm_lua_parses_completely() {
        let cfg = parse_lua_str(DEFAULT_CONFIG_LUA).expect("default ezwm.lua must parse");
        assert_eq!(cfg.general.gaps_in, 5);
        assert_eq!(cfg.general.gaps_out, 10);
        assert_eq!(cfg.general.border_size, 2);
        assert!(!cfg.general.xwayland);
        assert!(!cfg.input.natural_scroll);
        assert!(cfg.input.touchpad.natural_scroll);
        assert_eq!(cfg.window_rules.len(), 5);
        assert!(cfg.binds.len() >= 40);

        // Verify Lua local variable interpolation.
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
            dir.join("custom/binds.lua"),
            r#"
return {
  general = {
    gaps_in = 12,
    gaps_out = 20,
  },
  binds = {
    ["SUPER + A"] = "exec echo from-include",
  },
}
"#,
        )
        .unwrap();

        fs::write(
            dir.join("ezwm.lua"),
            r#"
return {
  include = { "custom/binds.lua" },
  general = {
    gaps_in = 4,
  },
  binds = {
    ["SUPER + B"] = "close",
  },
}
"#,
        )
        .unwrap();

        let cfg = load_from_file(&dir.join("ezwm.lua")).unwrap();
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
        let cfg_path = dir.join("ezwm/ezwm.lua");

        let created = ensure_default_config_file(&cfg_path).unwrap();
        assert!(created);
        assert!(cfg_path.exists());

        let loaded = load_from_file(&cfg_path).unwrap();
        assert_eq!(loaded.general.gaps_in, 5);
        assert!(!loaded.general.xwayland);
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
        let cfg_path = dir.join("ezwm.lua");
        fs::write(&cfg_path, "return { general = { gaps_in = 99 } }\n").unwrap();

        let created = ensure_default_config_file(&cfg_path).unwrap();
        assert!(!created);

        let loaded = load_from_file(&cfg_path).unwrap();
        assert_eq!(loaded.general.gaps_in, 99);

        let _ = fs::remove_dir_all(&dir);
    }
}
