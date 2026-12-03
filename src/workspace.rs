//! Independent per-monitor workspace manager (1..=10 + named special/scratchpad workspaces),
//! managing dwindle tiled windows, floating windows, pseudo-tiling, and fullscreen state.

use std::collections::{BTreeMap, HashMap};

use crate::{
    config::WorkspaceTarget,
    layout::{Direction, DwindleConfig, DwindleTree, Rect, WindowId},
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkspaceId {
    Number(u32),
    Special(String),
}

#[derive(Debug, Clone)]
pub struct FloatingWindow {
    pub id: WindowId,
    pub rect: Rect,
}

#[derive(Debug, Default, Clone)]
pub struct Workspace {
    pub tiled: DwindleTree,
    pub floating: Vec<FloatingWindow>,
    pub fullscreen: Option<WindowId>,
    pub last_focused: Option<WindowId>,
    /// Preferred size for pseudo-tiled windows (centered inside their dwindle cell).
    pub pseudo_sizes: HashMap<WindowId, (i32, i32)>,
}

impl Workspace {
    pub fn is_empty(&self) -> bool {
        self.tiled.is_empty() && self.floating.is_empty()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.tiled.contains(id) || self.floating.iter().any(|f| f.id == id)
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.floating.iter().any(|f| f.id == id)
    }

    pub fn floating_rect(&self, id: WindowId) -> Option<Rect> {
        self.floating.iter().find(|f| f.id == id).map(|f| f.rect)
    }

    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) -> bool {
        if let Some(entry) = self.floating.iter_mut().find(|f| f.id == id) {
            entry.rect = rect;
            true
        } else {
            false
        }
    }

    pub fn raise_floating(&mut self, id: WindowId) {
        if let Some(idx) = self.floating.iter().position(|f| f.id == id) {
            let item = self.floating.remove(idx);
            self.floating.push(item);
        }
    }

    #[allow(dead_code)]
    pub fn all_window_ids(&self) -> Vec<WindowId> {
        let mut ids = self.tiled.window_ids();
        ids.extend(self.floating.iter().map(|f| f.id));
        ids
    }

    pub fn any_window(&self) -> Option<WindowId> {
        self.last_focused
            .filter(|id| self.contains(*id))
            .or_else(|| self.floating.last().map(|f| f.id))
            .or_else(|| self.tiled.window_ids().first().copied())
    }

    pub fn remove_window(&mut self, id: WindowId, preserve_split: bool) -> (bool, Option<WindowId>) {
        if self.fullscreen == Some(id) {
            self.fullscreen = None;
        }
        self.pseudo_sizes.remove(&id);

        if let Some(idx) = self.floating.iter().position(|f| f.id == id) {
            self.floating.remove(idx);
            if self.last_focused == Some(id) {
                self.last_focused = self.any_window();
            }
            return (true, self.last_focused);
        }

        let (removed, suggested) = self.tiled.remove(id, preserve_split);
        if removed && self.last_focused == Some(id) {
            self.last_focused = suggested.or_else(|| self.any_window());
        }
        (removed, self.last_focused)
    }
}

#[derive(Debug, Clone)]
pub struct WindowPlacement {
    pub id: WindowId,
    /// Outer rectangle (including border).
    pub outer_rect: Rect,
    pub is_floating: bool,
    pub is_fullscreen: bool,
}

#[derive(Debug, Clone)]
pub struct OutputWorkspaces {
    pub active_ws: u32,
    pub active_special: Option<String>,
    pub workspaces: BTreeMap<u32, Workspace>,
    pub specials: HashMap<String, Workspace>,
}

impl Default for OutputWorkspaces {
    fn default() -> Self {
        let mut workspaces = BTreeMap::new();
        workspaces.insert(1, Workspace::default());
        Self {
            active_ws: 1,
            active_special: None,
            workspaces,
            specials: HashMap::new(),
        }
    }
}

impl OutputWorkspaces {
    pub fn active_workspace_id(&self) -> WorkspaceId {
        match &self.active_special {
            Some(name) => WorkspaceId::Special(name.clone()),
            None => WorkspaceId::Number(self.active_ws),
        }
    }

    pub fn workspace(&self, id: &WorkspaceId) -> Option<&Workspace> {
        match id {
            WorkspaceId::Number(n) => self.workspaces.get(n),
            WorkspaceId::Special(name) => self.specials.get(name),
        }
    }

    pub fn workspace_mut(&mut self, id: &WorkspaceId) -> &mut Workspace {
        match id {
            WorkspaceId::Number(n) => self.workspaces.entry(*n).or_default(),
            WorkspaceId::Special(name) => self.specials.entry(name.clone()).or_default(),
        }
    }

    pub fn active_workspace(&self) -> &Workspace {
        let id = self.active_workspace_id();
        self.workspace(&id)
            .expect("active workspace must exist")
    }

    pub fn active_workspace_mut(&mut self) -> &mut Workspace {
        let id = self.active_workspace_id();
        self.workspace_mut(&id)
    }

    pub fn find_window_workspace(&self, win_id: WindowId) -> Option<WorkspaceId> {
        for (&num, ws) in &self.workspaces {
            if ws.contains(win_id) {
                return Some(WorkspaceId::Number(num));
            }
        }
        for (name, ws) in &self.specials {
            if ws.contains(win_id) {
                return Some(WorkspaceId::Special(name.clone()));
            }
        }
        None
    }

    pub fn switch_workspace(&mut self, target: WorkspaceTarget) -> u32 {
        self.active_special = None;
        let next = match target {
            WorkspaceTarget::Number(n) => n.clamp(1, 10),
            WorkspaceTarget::Next => {
                if self.active_ws >= 10 {
                    1
                } else {
                    self.active_ws + 1
                }
            }
            WorkspaceTarget::Prev => {
                if self.active_ws <= 1 {
                    10
                } else {
                    self.active_ws - 1
                }
            }
            WorkspaceTarget::NextExisting => {
                let mut existing: Vec<u32> = self
                    .workspaces
                    .iter()
                    .filter(|(&n, ws)| !ws.is_empty() || n == self.active_ws)
                    .map(|(&n, _)| n)
                    .collect();
                existing.sort_unstable();
                existing.dedup();
                if existing.len() <= 1 {
                    self.active_ws
                } else {
                    let pos = existing
                        .iter()
                        .position(|&n| n == self.active_ws)
                        .unwrap_or(0);
                    existing[(pos + 1) % existing.len()]
                }
            }
            WorkspaceTarget::PrevExisting => {
                let mut existing: Vec<u32> = self
                    .workspaces
                    .iter()
                    .filter(|(&n, ws)| !ws.is_empty() || n == self.active_ws)
                    .map(|(&n, _)| n)
                    .collect();
                existing.sort_unstable();
                existing.dedup();
                if existing.len() <= 1 {
                    self.active_ws
                } else {
                    let pos = existing
                        .iter()
                        .position(|&n| n == self.active_ws)
                        .unwrap_or(0);
                    existing[(pos + existing.len() - 1) % existing.len()]
                }
            }
        };

        self.active_ws = next;
        self.workspaces.entry(next).or_default();
        next
    }

    pub fn toggle_special(&mut self, name: &str) -> bool {
        if self.active_special.as_deref() == Some(name) {
            self.active_special = None;
            false
        } else {
            self.specials.entry(name.to_string()).or_default();
            self.active_special = Some(name.to_string());
            true
        }
    }
}

/// Manages independent workspace sets per monitor name (e.g. `"winit-1"`, `"HDMI-A-1"`).
#[derive(Debug, Default)]
pub struct WorkspaceManager {
    outputs: HashMap<String, OutputWorkspaces>,
}

impl WorkspaceManager {
    pub fn new() -> Self {
        Self {
            outputs: HashMap::new(),
        }
    }

    pub fn ensure_output(&mut self, output: &str) -> &mut OutputWorkspaces {
        self.outputs.entry(output.to_string()).or_default()
    }

    pub fn output(&self, output: &str) -> Option<&OutputWorkspaces> {
        self.outputs.get(output)
    }

    pub fn output_mut(&mut self, output: &str) -> &mut OutputWorkspaces {
        self.ensure_output(output)
    }

    pub fn insert_tiled(
        &mut self,
        output: &str,
        ws_id: Option<WorkspaceId>,
        id: WindowId,
        focused: Option<WindowId>,
        area: Rect,
        cfg: &DwindleConfig,
    ) {
        let out = self.ensure_output(output);
        let ws = match ws_id {
            Some(ref wid) => out.workspace_mut(wid),
            None => out.active_workspace_mut(),
        };
        let target_focus = focused.filter(|f| ws.tiled.contains(*f));
        ws.tiled.insert(id, target_focus, area, cfg);
        ws.last_focused = Some(id);
    }

    pub fn insert_floating(
        &mut self,
        output: &str,
        ws_id: Option<WorkspaceId>,
        id: WindowId,
        rect: Rect,
    ) {
        let out = self.ensure_output(output);
        let ws = match ws_id {
            Some(ref wid) => out.workspace_mut(wid),
            None => out.active_workspace_mut(),
        };
        ws.floating.push(FloatingWindow { id, rect });
        ws.last_focused = Some(id);
    }

    pub fn remove_window(
        &mut self,
        id: WindowId,
        preserve_split: bool,
    ) -> Option<(String, WorkspaceId, Option<WindowId>)> {
        for (out_name, out) in &mut self.outputs {
            if let Some(ws_id) = out.find_window_workspace(id) {
                let ws = out.workspace_mut(&ws_id);
                let (_, suggested) = ws.remove_window(id, preserve_split);
                return Some((out_name.clone(), ws_id, suggested));
            }
        }
        None
    }

    pub fn find_window(&self, id: WindowId) -> Option<(String, WorkspaceId)> {
        for (out_name, out) in &self.outputs {
            if let Some(ws_id) = out.find_window_workspace(id) {
                return Some((out_name.clone(), ws_id));
            }
        }
        None
    }

    pub fn is_window_visible(&self, output: &str, id: WindowId) -> bool {
        let Some(out) = self.outputs.get(output) else {
            return false;
        };
        let active_ws = out.workspaces.get(&out.active_ws);
        if active_ws.is_some_and(|w| w.contains(id)) {
            return true;
        }
        if let Some(spec_name) = &out.active_special {
            if out.specials.get(spec_name).is_some_and(|w| w.contains(id)) {
                return true;
            }
        }
        false
    }

    pub fn move_window_to_workspace(
        &mut self,
        output: &str,
        id: WindowId,
        target: WorkspaceId,
        area: Rect,
        cfg: &DwindleConfig,
    ) -> Option<Option<WindowId>> {
        let out = self.ensure_output(output);
        let src_id = out.find_window_workspace(id)?;
        if src_id == target {
            return Some(Some(id));
        }

        let src_ws = out.workspace_mut(&src_id);
        let was_floating = src_ws.floating_rect(id);
        let was_fullscreen = src_ws.fullscreen == Some(id);
        let (_, suggested_src_focus) = src_ws.remove_window(id, cfg.preserve_split);

        let dst_ws = out.workspace_mut(&target);
        if let Some(rect) = was_floating {
            dst_ws.floating.push(FloatingWindow { id, rect });
        } else {
            let focus = dst_ws.last_focused;
            dst_ws.tiled.insert(id, focus, area, cfg);
        }
        if was_fullscreen {
            dst_ws.fullscreen = Some(id);
        }
        dst_ws.last_focused = Some(id);

        Some(suggested_src_focus)
    }

    pub fn move_window_to_output(
        &mut self,
        from_output: &str,
        to_output: &str,
        id: WindowId,
        dst_area: Rect,
        cfg: &DwindleConfig,
    ) -> Option<Option<WindowId>> {
        if from_output == to_output {
            return Some(Some(id));
        }
        let src_out = self.outputs.get_mut(from_output)?;
        let src_ws_id = src_out.find_window_workspace(id)?;
        let src_ws = src_out.workspace_mut(&src_ws_id);
        let was_floating = src_ws.floating_rect(id);
        let was_fullscreen = src_ws.fullscreen == Some(id);
        let (_, suggested_src_focus) = src_ws.remove_window(id, cfg.preserve_split);

        let dst_ws = self.ensure_output(to_output).active_workspace_mut();
        if let Some(mut rect) = was_floating {
            // Re-center floating window on destination monitor.
            rect.x = dst_area.x + (dst_area.w - rect.w) / 2;
            rect.y = dst_area.y + (dst_area.h - rect.h) / 2;
            dst_ws.floating.push(FloatingWindow { id, rect });
        } else {
            let focus = dst_ws.last_focused;
            dst_ws.tiled.insert(id, focus, dst_area, cfg);
        }
        if was_fullscreen {
            dst_ws.fullscreen = Some(id);
        }
        dst_ws.last_focused = Some(id);
        Some(suggested_src_focus)
    }

    pub fn toggle_float(
        &mut self,
        output: &str,
        id: WindowId,
        area: Rect,
        cfg: &DwindleConfig,
    ) -> Option<bool> {
        let out = self.ensure_output(output);
        let ws_id = out.find_window_workspace(id)?;
        let ws = out.workspace_mut(&ws_id);

        if ws.fullscreen == Some(id) {
            ws.fullscreen = None;
        }

        if let Some(idx) = ws.floating.iter().position(|f| f.id == id) {
            ws.floating.remove(idx);
            let target_focus = ws.tiled.window_ids().last().copied();
            ws.tiled.insert(id, target_focus, area, cfg);
            ws.last_focused = Some(id);
            Some(false)
        } else if ws.tiled.contains(id) {
            ws.tiled.remove(id, cfg.preserve_split);
            let rect = default_floating_rect(area, None);
            ws.floating.push(FloatingWindow { id, rect });
            ws.last_focused = Some(id);
            Some(true)
        } else {
            None
        }
    }

    pub fn toggle_fullscreen(&mut self, output: &str, id: WindowId) -> Option<bool> {
        let out = self.ensure_output(output);
        let ws_id = out.find_window_workspace(id)?;
        let ws = out.workspace_mut(&ws_id);
        if ws.fullscreen == Some(id) {
            ws.fullscreen = None;
            Some(false)
        } else {
            ws.fullscreen = Some(id);
            Some(true)
        }
    }

    pub fn toggle_pseudo(&mut self, output: &str, id: WindowId, area: Rect) -> Option<bool> {
        let out = self.ensure_output(output);
        let ws_id = out.find_window_workspace(id)?;
        let ws = out.workspace_mut(&ws_id);
        let enabled = ws.tiled.toggle_pseudo(id)?;
        if enabled {
            let w = ((area.w as f32) * 0.45).round() as i32;
            let h = ((area.h as f32) * 0.55).round() as i32;
            ws.pseudo_sizes.entry(id).or_insert((w.max(300), h.max(200)));
        }
        Some(enabled)
    }

    pub fn toggle_split(&mut self, output: &str, id: WindowId) -> bool {
        let out = self.ensure_output(output);
        let Some(ws_id) = out.find_window_workspace(id) else {
            return false;
        };
        out.workspace_mut(&ws_id).tiled.toggle_split(id)
    }

    pub fn adjust_split_ratio(&mut self, output: &str, id: WindowId, delta: f32) -> bool {
        let out = self.ensure_output(output);
        let Some(ws_id) = out.find_window_workspace(id) else {
            return false;
        };
        out.workspace_mut(&ws_id).tiled.adjust_split_ratio(id, delta)
    }

    pub fn focus_direction(
        &self,
        output: &str,
        focused: WindowId,
        dir: Direction,
        area: Rect,
        cfg: &DwindleConfig,
    ) -> Option<WindowId> {
        let out = self.outputs.get(output)?;
        let ws = out.active_workspace();
        ws.tiled.focus_direction(focused, dir, area, cfg)
    }

    pub fn swap_direction(
        &mut self,
        output: &str,
        focused: WindowId,
        dir: Direction,
        area: Rect,
        cfg: &DwindleConfig,
    ) -> bool {
        let out = self.ensure_output(output);
        let ws = out.active_workspace_mut();
        ws.tiled.swap_direction(focused, dir, area, cfg)
    }

    /// Computes ordered placements (bottom-to-top) for all visible windows on `output`:
    /// base workspace tiled -> base workspace floating -> special workspace (if toggled open).
    pub fn compute_visible_placements(
        &self,
        output: &str,
        area: Rect,
        cfg: &DwindleConfig,
    ) -> Vec<WindowPlacement> {
        let Some(out) = self.outputs.get(output) else {
            return Vec::new();
        };

        let mut placements = Vec::new();

        if let Some(ws) = out.workspaces.get(&out.active_ws) {
            append_workspace_placements(ws, area, cfg, &mut placements);
        }

        if let Some(spec_name) = &out.active_special {
            if let Some(spec_ws) = out.specials.get(spec_name) {
                // Scratchpad overlay sits slightly inset above the active workspace.
                let spec_area = area.inset(24);
                append_workspace_placements(spec_ws, spec_area, cfg, &mut placements);
            }
        }

        placements
    }
}

fn append_workspace_placements(
    ws: &Workspace,
    area: Rect,
    cfg: &DwindleConfig,
    out: &mut Vec<WindowPlacement>,
) {
    if let Some(fs_id) = ws.fullscreen {
        if ws.contains(fs_id) {
            out.push(WindowPlacement {
                id: fs_id,
                outer_rect: area,
                is_floating: ws.is_floating(fs_id),
                is_fullscreen: true,
            });
            return;
        }
    }

    for (id, cell) in ws.tiled.compute_geometries(area, cfg) {
        let rect = if ws.tiled.is_pseudo(id) {
            let (pw, ph) = ws
                .pseudo_sizes
                .get(&id)
                .copied()
                .unwrap_or((cell.w, cell.h));
            let w = pw.min(cell.w).max(1);
            let h = ph.min(cell.h).max(1);
            Rect::new(cell.x + (cell.w - w) / 2, cell.y + (cell.h - h) / 2, w, h)
        } else {
            cell
        };
        out.push(WindowPlacement {
            id,
            outer_rect: rect,
            is_floating: false,
            is_fullscreen: false,
        });
    }

    for fl in &ws.floating {
        out.push(WindowPlacement {
            id: fl.id,
            outer_rect: fl.rect,
            is_floating: true,
            is_fullscreen: false,
        });
    }
}

pub fn default_floating_rect(area: Rect, explicit_size: Option<(i32, i32)>) -> Rect {
    let (w, h) = explicit_size.unwrap_or_else(|| {
        (
            ((area.w as f32) * 0.6).round() as i32,
            ((area.h as f32) * 0.65).round() as i32,
        )
    });
    let w = w.clamp(120, area.w.max(120));
    let h = h.clamp(100, area.h.max(100));
    let x = area.x + (area.w - w) / 2;
    let y = area.y + (area.h - h) / 2;
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::new(0, 0, 1920, 1080)
    }

    #[test]
    fn independent_workspaces_per_monitor() {
        let mut mgr = WorkspaceManager::new();
        let cfg = DwindleConfig::default();

        mgr.insert_tiled("HDMI-A-1", None, WindowId(1), None, area(), &cfg);
        mgr.insert_tiled("DP-1", None, WindowId(2), None, area(), &cfg);

        // Switching HDMI-A-1 to workspace 2 does not affect DP-1 workspace 1.
        mgr.output_mut("HDMI-A-1")
            .switch_workspace(WorkspaceTarget::Number(2));
        assert_eq!(mgr.output("HDMI-A-1").unwrap().active_ws, 2);
        assert_eq!(mgr.output("DP-1").unwrap().active_ws, 1);
        assert!(!mgr.is_window_visible("HDMI-A-1", WindowId(1)));
        assert!(mgr.is_window_visible("DP-1", WindowId(2)));
    }

    #[test]
    fn move_window_and_cycle_existing_workspaces() {
        let mut mgr = WorkspaceManager::new();
        let cfg = DwindleConfig::default();

        mgr.insert_tiled("winit-1", None, WindowId(1), None, area(), &cfg);
        mgr.insert_tiled("winit-1", None, WindowId(2), Some(WindowId(1)), area(), &cfg);

        mgr.move_window_to_workspace("winit-1", WindowId(2), WorkspaceId::Number(4), area(), &cfg);

        let next = mgr
            .output_mut("winit-1")
            .switch_workspace(WorkspaceTarget::NextExisting);
        assert_eq!(next, 4);

        let prev = mgr
            .output_mut("winit-1")
            .switch_workspace(WorkspaceTarget::PrevExisting);
        assert_eq!(prev, 1);
    }

    #[test]
    fn special_workspace_overlay_and_float_fullscreen() {
        let mut mgr = WorkspaceManager::new();
        let cfg = DwindleConfig::default();

        mgr.insert_tiled("winit-1", None, WindowId(1), None, area(), &cfg);
        mgr.insert_tiled(
            "winit-1",
            Some(WorkspaceId::Special("magic".into())),
            WindowId(2),
            None,
            area(),
            &cfg,
        );

        assert_eq!(
            mgr.compute_visible_placements("winit-1", area(), &cfg).len(),
            1
        );

        mgr.output_mut("winit-1").toggle_special("magic");
        assert_eq!(
            mgr.compute_visible_placements("winit-1", area(), &cfg).len(),
            2
        );

        // Toggle float and fullscreen on WindowId(1)
        assert_eq!(mgr.toggle_float("winit-1", WindowId(1), area(), &cfg), Some(true));
        assert_eq!(mgr.toggle_fullscreen("winit-1", WindowId(1)), Some(true));
        let placements = mgr.compute_visible_placements("winit-1", area(), &cfg);
        assert!(placements.iter().any(|p| p.id == WindowId(1) && p.is_fullscreen));
    }

    #[test]
    fn move_window_between_monitors() {
        let mut mgr = WorkspaceManager::new();
        let cfg = DwindleConfig::default();

        mgr.insert_tiled("HDMI-A-1", None, WindowId(1), None, area(), &cfg);
        mgr.ensure_output("DP-1");

        let dst_area = Rect::new(1920, 0, 1920, 1080);
        assert!(mgr
            .move_window_to_output("HDMI-A-1", "DP-1", WindowId(1), dst_area, &cfg)
            .is_some());
        assert!(!mgr.is_window_visible("HDMI-A-1", WindowId(1)));
        assert!(mgr.is_window_visible("DP-1", WindowId(1)));
    }

    #[test]
    fn floating_windows_always_stack_above_tiled_and_respect_raise_order() {
        let mut mgr = WorkspaceManager::new();
        let cfg = DwindleConfig::default();

        mgr.insert_tiled("HDMI-A-1", None, WindowId(1), None, area(), &cfg);
        mgr.insert_floating(
            "HDMI-A-1",
            None,
            WindowId(2),
            Rect::new(100, 100, 600, 400),
        );
        mgr.insert_floating(
            "HDMI-A-1",
            None,
            WindowId(3),
            Rect::new(200, 150, 600, 400),
        );

        let ids: Vec<WindowId> = mgr
            .compute_visible_placements("HDMI-A-1", area(), &cfg)
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, vec![WindowId(1), WindowId(2), WindowId(3)]);

        mgr.output_mut("HDMI-A-1")
            .workspace_mut(&WorkspaceId::Number(1))
            .raise_floating(WindowId(2));

        let ids_after_raise: Vec<WindowId> = mgr
            .compute_visible_placements("HDMI-A-1", area(), &cfg)
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids_after_raise, vec![WindowId(1), WindowId(3), WindowId(2)]);
    }
}
