//! Monitor discovery and formatting for `ezwm monitors`.
//!
//! Works both when `ezwm` is running (via live IPC in `crate::ipc`) and standalone
//! before starting `ezwm` (via read-only DRM/KMS connector inspection with sysfs fallback).

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::Path,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ModeInfo {
    pub width: i32,
    pub height: i32,
    /// Refresh rate in Hz (0.0 when unavailable, e.g. sysfs fallback).
    pub refresh_hz: f32,
    pub preferred: bool,
}

impl ModeInfo {
    /// Formats a mode string suitable for `ezwm.lua` `monitors` (e.g. `1920x1080@100`).
    pub fn to_config_str(&self) -> String {
        if self.refresh_hz > 0.0 {
            let rounded = self.refresh_hz.round();
            if (self.refresh_hz - rounded).abs() < 0.15 {
                format!("{}x{}@{}", self.width, self.height, rounded as i32)
            } else {
                format!("{}x{}@{:.2}", self.width, self.height, self.refresh_hz)
            }
        } else {
            format!("{}x{}", self.width, self.height)
        }
    }

    pub fn to_display_str(&self) -> String {
        let base = if self.refresh_hz > 0.0 {
            let rounded = self.refresh_hz.round();
            if (self.refresh_hz - rounded).abs() < 0.02 {
                format!("{}x{}@{}Hz", self.width, self.height, rounded as i32)
            } else {
                format!("{}x{}@{:.2}Hz", self.width, self.height, self.refresh_hz)
            }
        } else {
            format!("{}x{}", self.width, self.height)
        };
        if self.preferred {
            format!("{base}*")
        } else {
            base
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub name: String,
    pub connected: bool,
    pub current_mode: Option<ModeInfo>,
    pub position: Option<(i32, i32)>,
    pub scale: Option<f64>,
    pub physical_mm: Option<(i32, i32)>,
    pub active_workspace: Option<u32>,
    pub focused: Option<bool>,
    pub modes: Vec<ModeInfo>,
}

/// Deduplicates modes by `(width, height, 0.1Hz bucket)` and sorts highest resolution & Hz first.
pub fn dedup_and_sort_modes(modes: Vec<ModeInfo>) -> Vec<ModeInfo> {
    let mut map: BTreeMap<(i32, i32, i32), ModeInfo> = BTreeMap::new();
    for m in modes {
        let hz_key = (m.refresh_hz * 10.0).round() as i32;
        let key = (m.width, m.height, hz_key);
        map.entry(key)
            .and_modify(|existing| {
                if m.preferred {
                    existing.preferred = true;
                }
            })
            .or_insert(m);
    }

    let mut out: Vec<ModeInfo> = map.into_values().collect();
    out.sort_by(|a, b| {
        let area_a = (a.width as i64) * (a.height as i64);
        let area_b = (b.width as i64) * (b.height as i64);
        area_b
            .cmp(&area_a)
            .then_with(|| b.width.cmp(&a.width))
            .then_with(|| {
                b.refresh_hz
                    .partial_cmp(&a.refresh_hz)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    out
}

pub fn sort_monitors(monitors: &mut [MonitorInfo]) {
    monitors.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
}

/// Probes connected/disconnected monitors directly via read-only DRM/KMS ioctls (`/dev/dri/card*`).
/// Provides exact refresh rates and preferred modes without requiring DRM master or root.
#[cfg(feature = "udev")]
pub fn probe_drm_monitors() -> Option<Vec<MonitorInfo>> {
    use std::os::unix::io::{AsFd, BorrowedFd};
    use smithay::{
        output::Mode as OutputMode,
        reexports::drm::{
            self,
            control::{connector, Device as ControlDevice, ModeTypeFlags},
        },
    };

    struct Card(fs::File);
    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl ControlDevice for Card {}

    let entries = fs::read_dir("/dev/dri").ok()?;
    let mut card_paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("card"))
        })
        .collect();
    card_paths.sort();

    let mut result = Vec::new();
    for path in card_paths {
        let Ok(file) = fs::OpenOptions::new().read(true).open(&path) else {
            continue;
        };
        let card = Card(file);
        let Ok(res) = card.resource_handles() else {
            continue;
        };

        for &conn_handle in res.connectors() {
            let Ok(info) = card.get_connector(conn_handle, false) else {
                continue;
            };
            let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
            let connected = info.state() == connector::State::Connected;

            let physical_mm = info
                .size()
                .filter(|&(w, h)| w > 0 && h > 0)
                .map(|(w, h)| (w as i32, h as i32));

            let raw_modes: Vec<ModeInfo> = info
                .modes()
                .iter()
                .map(|m| {
                    let wl_mode = OutputMode::from(*m);
                    ModeInfo {
                        width: wl_mode.size.w,
                        height: wl_mode.size.h,
                        refresh_hz: wl_mode.refresh as f32 / 1000.0,
                        preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
                    }
                })
                .collect();
            let modes = dedup_and_sort_modes(raw_modes);

            let current_mode = info
                .current_encoder()
                .and_then(|enc_h| card.get_encoder(enc_h).ok())
                .and_then(|enc| enc.crtc())
                .and_then(|crtc_h| card.get_crtc(crtc_h).ok())
                .and_then(|crtc| crtc.mode())
                .map(|m| {
                    let wl_mode = OutputMode::from(m);
                    ModeInfo {
                        width: wl_mode.size.w,
                        height: wl_mode.size.h,
                        refresh_hz: wl_mode.refresh as f32 / 1000.0,
                        preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
                    }
                });

            result.push(MonitorInfo {
                name,
                connected,
                current_mode,
                position: None,
                scale: None,
                physical_mm,
                active_workspace: None,
                focused: None,
                modes,
            });
        }
    }

    if result.is_empty() {
        return None;
    }
    sort_monitors(&mut result);
    Some(result)
}

#[cfg(not(feature = "udev"))]
pub fn probe_drm_monitors() -> Option<Vec<MonitorInfo>> {
    None
}

/// Pure-Rust sysfs fallback (`/sys/class/drm/card*-*`) when DRM device access is unavailable.
pub fn probe_sysfs_monitors() -> Vec<MonitorInfo> {
    probe_sysfs_dir(Path::new("/sys/class/drm"))
}

pub fn probe_sysfs_dir(drm_dir: &Path) -> Vec<MonitorInfo> {
    let Ok(entries) = fs::read_dir(drm_dir) else {
        return Vec::new();
    };

    let mut monitors = Vec::new();
    for entry in entries.flatten() {
        let dir_name = entry.file_name();
        let Some(dir_str) = dir_name.to_str() else {
            continue;
        };
        let Some(conn_name) = parse_sysfs_connector_name(dir_str) else {
            continue;
        };

        let path = entry.path();
        let status = fs::read_to_string(path.join("status"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let connected = status == "connected";

        let raw_modes: Vec<ModeInfo> = fs::read_to_string(path.join("modes"))
            .unwrap_or_default()
            .lines()
            .enumerate()
            .filter_map(|(idx, line)| {
                let (w, h) = line.trim().split_once('x')?;
                Some(ModeInfo {
                    width: w.parse().ok()?,
                    height: h.parse().ok()?,
                    refresh_hz: 0.0,
                    preferred: idx == 0,
                })
            })
            .collect();

        let modes = dedup_and_sort_modes(raw_modes);
        monitors.push(MonitorInfo {
            name: conn_name.to_string(),
            connected,
            current_mode: None,
            position: None,
            scale: None,
            physical_mm: None,
            active_workspace: None,
            focused: None,
            modes,
        });
    }

    sort_monitors(&mut monitors);
    monitors
}

pub fn parse_sysfs_connector_name(dir_name: &str) -> Option<&str> {
    let rest = dir_name.strip_prefix("card")?;
    let (digits, conn) = rest.split_once('-')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || conn.is_empty() {
        return None;
    }
    Some(conn)
}

pub fn format_human(monitors: &[MonitorInfo], source: &str, show_all: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Available Monitors (source: {source}):");
    let _ = writeln!(out);

    if monitors.is_empty() {
        let _ = writeln!(out, "  (no monitors detected)");
        return out;
    }

    let mut next_x = 0i32;
    let mut has_connected = false;
    let mut hidden_disconnected = 0usize;
    let show_disconnected = show_all || monitors.iter().all(|m| !m.connected);

    for mon in monitors {
        if !mon.connected {
            if show_disconnected {
                let _ = writeln!(out, "  {} [disconnected]", mon.name);
            } else {
                hidden_disconnected += 1;
            }
            continue;
        }

        has_connected = true;
        let phys = mon
            .physical_mm
            .map(|(w, h)| format!(" ({w}x{h} mm)"))
            .unwrap_or_default();
        let focus_tag = if mon.focused == Some(true) {
            " (focused)"
        } else {
            ""
        };
        let _ = writeln!(out, "  {} [connected]{phys}{focus_tag}", mon.name);

        let suggested_mode = mon
            .current_mode
            .as_ref()
            .or_else(|| mon.modes.iter().find(|m| m.preferred))
            .or_else(|| mon.modes.first());

        if let Some(cur) = &mon.current_mode {
            let _ = writeln!(out, "    Active    : {}", cur.to_display_str());
        }
        if let Some(pref) = mon.modes.iter().find(|m| m.preferred) {
            let _ = writeln!(out, "    Preferred : {}", pref.to_display_str());
        }
        if let Some((x, y)) = mon.position {
            let scale = mon.scale.unwrap_or(1.0);
            let ws_str = mon
                .active_workspace
                .map(|w| format!(", workspace {w}"))
                .unwrap_or_default();
            let _ = writeln!(out, "    Layout    : position {x}x{y}, scale {scale:.2}{ws_str}");
        }

        if !mon.modes.is_empty() {
            let limit = if show_all { mon.modes.len() } else { 8 };
            let shown: Vec<String> = mon
                .modes
                .iter()
                .take(limit)
                .map(ModeInfo::to_display_str)
                .collect();
            let suffix = if mon.modes.len() > limit {
                format!(" ... (+{} more, use --all)", mon.modes.len() - limit)
            } else {
                String::new()
            };
            let _ = writeln!(out, "    Modes     : {}{suffix}", shown.join(", "));
        }

        let (cfg_x, cfg_y) = mon.position.unwrap_or((next_x, 0));
        let cfg_scale = mon.scale.unwrap_or(1.0);
        if let Some(m) = suggested_mode {
            let _ = writeln!(
                out,
                "    Config    : [\"{}\"] = {{ mode = \"{}\", position = \"{cfg_x}x{cfg_y}\", scale = {cfg_scale:.1} }},",
                mon.name,
                m.to_config_str()
            );
            next_x += m.width;
        }
        let _ = writeln!(out);
    }

    if hidden_disconnected > 0 {
        let noun = if hidden_disconnected == 1 {
            "port"
        } else {
            "ports"
        };
        let _ = writeln!(
            out,
            "  (+{hidden_disconnected} disconnected {noun}, use --all)"
        );
    }

    if has_connected {
        if !out.ends_with("\n\n") {
            let _ = writeln!(out);
        }
        let _ = writeln!(
            out,
            "Tip: paste a Config line above under monitors = {{ ... }} in ~/.config/ezwm/ezwm.lua"
        );
    }

    out
}

pub fn format_json(monitors: &[MonitorInfo], source: &str) -> String {
    let mut out = String::new();
    let _ = write!(out, "{{\"source\":\"{}\",\"monitors\":[", escape_json(source));

    for (i, mon) in monitors.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"name\":\"{}\",\"connected\":{}",
            escape_json(&mon.name),
            mon.connected
        );

        match &mon.current_mode {
            Some(m) => {
                let _ = write!(out, ",\"current_mode\":");
                write_mode_json(&mut out, m);
            }
            None => out.push_str(",\"current_mode\":null"),
        }

        match mon.position {
            Some((x, y)) => {
                let _ = write!(out, ",\"position\":[{x},{y}]");
            }
            None => out.push_str(",\"position\":null"),
        }

        match mon.scale {
            Some(s) => {
                let _ = write!(out, ",\"scale\":{s}");
            }
            None => out.push_str(",\"scale\":null"),
        }

        match mon.physical_mm {
            Some((w, h)) => {
                let _ = write!(out, ",\"physical_mm\":[{w},{h}]");
            }
            None => out.push_str(",\"physical_mm\":null"),
        }

        match mon.active_workspace {
            Some(w) => {
                let _ = write!(out, ",\"active_workspace\":{w}");
            }
            None => out.push_str(",\"active_workspace\":null"),
        }

        match mon.focused {
            Some(f) => {
                let _ = write!(out, ",\"focused\":{f}");
            }
            None => out.push_str(",\"focused\":null"),
        }

        out.push_str(",\"modes\":[");
        for (j, m) in mon.modes.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            write_mode_json(&mut out, m);
        }
        out.push_str("]}");
    }

    out.push_str("]}\n");
    out
}

fn write_mode_json(out: &mut String, m: &ModeInfo) {
    let _ = write!(
        out,
        "{{\"width\":{},\"height\":{},\"refresh_hz\":{:.2},\"preferred\":{},\"config\":\"{}\"}}",
        m.width,
        m.height,
        m.refresh_hz,
        m.preferred,
        escape_json(&m.to_config_str())
    );
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_and_sort_modes_prefers_highest_res_and_hz() {
        let modes = vec![
            ModeInfo { width: 1280, height: 720, refresh_hz: 60.0, preferred: false },
            ModeInfo { width: 1920, height: 1080, refresh_hz: 60.0, preferred: false },
            ModeInfo { width: 1920, height: 1080, refresh_hz: 100.0, preferred: false },
            ModeInfo { width: 1920, height: 1080, refresh_hz: 100.0, preferred: true },
        ];
        let deduped = dedup_and_sort_modes(modes);
        assert_eq!(deduped.len(), 3);
        assert_eq!(deduped[0].width, 1920);
        assert_eq!(deduped[0].refresh_hz, 100.0);
        assert!(deduped[0].preferred);
        assert_eq!(deduped[1].refresh_hz, 60.0);
        assert_eq!(deduped[2].width, 1280);
    }

    #[test]
    fn parse_sysfs_connector_name_strips_card_prefix() {
        assert_eq!(parse_sysfs_connector_name("card1-HDMI-A-1"), Some("HDMI-A-1"));
        assert_eq!(parse_sysfs_connector_name("card0-eDP-1"), Some("eDP-1"));
        assert_eq!(parse_sysfs_connector_name("card1"), None);
        assert_eq!(parse_sysfs_connector_name("renderD128"), None);
    }

    #[test]
    fn format_human_includes_ready_to_copy_lua_config() {
        let monitors = vec![
            MonitorInfo {
                name: "HDMI-A-1".into(),
                connected: true,
                current_mode: Some(ModeInfo {
                    width: 1920,
                    height: 1080,
                    refresh_hz: 100.0,
                    preferred: true,
                }),
                position: Some((0, 0)),
                scale: Some(1.0),
                physical_mm: Some((527, 296)),
                active_workspace: Some(1),
                focused: Some(true),
                modes: vec![ModeInfo {
                    width: 1920,
                    height: 1080,
                    refresh_hz: 100.0,
                    preferred: true,
                }],
            },
            MonitorInfo {
                name: "DP-1".into(),
                connected: false,
                current_mode: None,
                position: None,
                scale: None,
                physical_mm: None,
                active_workspace: None,
                focused: None,
                modes: Vec::new(),
            },
        ];

        let text = format_human(&monitors, "drm", false);
        assert!(text.contains("HDMI-A-1 [connected] (527x296 mm) (focused)"));
        assert!(text.contains(
            "[\"HDMI-A-1\"] = { mode = \"1920x1080@100\", position = \"0x0\", scale = 1.0 },"
        ));
        assert!(!text.contains("DP-1 [disconnected]"));
        assert!(text.contains("(+1 disconnected port, use --all)"));

        let text_all = format_human(&monitors, "drm", true);
        assert!(text_all.contains("DP-1 [disconnected]"));
        assert!(!text_all.contains("disconnected port, use --all"));
    }

    #[test]
    fn format_json_is_valid_structure_and_escapes_strings() {
        let monitors = vec![MonitorInfo {
            name: "HDMI-\"A\"".into(),
            connected: true,
            current_mode: Some(ModeInfo {
                width: 1920,
                height: 1080,
                refresh_hz: 60.0,
                preferred: true,
            }),
            position: Some((0, 0)),
            scale: Some(1.0),
            physical_mm: None,
            active_workspace: Some(2),
            focused: Some(true),
            modes: vec![],
        }];

        let json = format_json(&monitors, "ipc");
        assert!(json.starts_with("{\"source\":\"ipc\",\"monitors\":["));
        assert!(json.contains("\"name\":\"HDMI-\\\"A\\\"\""));
        assert!(json.contains("\"active_workspace\":2"));
    }
}
