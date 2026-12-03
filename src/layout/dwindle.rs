//! Pure-Rust Dwindle (binary space partitioning spiral) layout engine.
//!
//! Kept independent from Wayland/Smithay types so layout behavior can be
//! verified exhaustively with fast unit tests.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x as f32 + (self.w as f32 * 0.5)
    }

    pub fn center_y(&self) -> f32 {
        self.y as f32 + (self.h as f32 * 0.5)
    }

    pub fn inset(&self, amount: i32) -> Self {
        let a = amount.max(0);
        let w = (self.w - 2 * a).max(1);
        let h = (self.h - 2 * a).max(1);
        Self {
            x: self.x + a,
            y: self.y + a,
            w,
            h,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDir {
    /// Left / Right split (vertical divider).
    Horizontal,
    /// Top / Bottom split (horizontal divider).
    Vertical,
}

impl SplitDir {
    pub const fn toggle(self) -> Self {
        match self {
            SplitDir::Horizontal => SplitDir::Vertical,
            SplitDir::Vertical => SplitDir::Horizontal,
        }
    }

    pub const fn from_rect(rect: Rect) -> Self {
        if rect.w >= rect.h {
            SplitDir::Horizontal
        } else {
            SplitDir::Vertical
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy)]
pub struct DwindleConfig {
    pub default_split_ratio: f32,
    pub preserve_split: bool,
    pub smart_split: bool,
    pub gaps_in: i32,
    pub gaps_out: i32,
}

impl Default for DwindleConfig {
    fn default() -> Self {
        Self {
            default_split_ratio: 0.5,
            preserve_split: true,
            smart_split: true,
            gaps_in: 5,
            gaps_out: 10,
        }
    }
}

#[derive(Debug, Clone)]
enum Node {
    Leaf {
        id: WindowId,
        pseudo: bool,
    },
    Split {
        dir: SplitDir,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

impl Node {
    fn contains(&self, target: WindowId) -> bool {
        match self {
            Node::Leaf { id, .. } => *id == target,
            Node::Split { first, second, .. } => first.contains(target) || second.contains(target),
        }
    }

    fn first_leaf(&self) -> WindowId {
        match self {
            Node::Leaf { id, .. } => *id,
            Node::Split { first, .. } => first.first_leaf(),
        }
    }

    fn last_leaf(&self) -> WindowId {
        match self {
            Node::Leaf { id, .. } => *id,
            Node::Split { second, .. } => second.last_leaf(),
        }
    }

    fn collect_ids(&self, out: &mut Vec<WindowId>) {
        match self {
            Node::Leaf { id, .. } => out.push(*id),
            Node::Split { first, second, .. } => {
                first.collect_ids(out);
                second.collect_ids(out);
            }
        }
    }

    fn split_rects(area: Rect, dir: SplitDir, ratio: f32, gaps_in: i32) -> (Rect, Rect) {
        let gap = gaps_in.max(0);
        let ratio = ratio.clamp(0.1, 0.9);
        match dir {
            SplitDir::Horizontal => {
                let usable = (area.w - gap).max(2);
                let first_w = ((usable as f32) * ratio).round() as i32;
                let first_w = first_w.clamp(1, (usable - 1).max(1));
                let second_w = (usable - first_w).max(1);
                let first = Rect::new(area.x, area.y, first_w, area.h.max(1));
                let second = Rect::new(area.x + first_w + gap, area.y, second_w, area.h.max(1));
                (first, second)
            }
            SplitDir::Vertical => {
                let usable = (area.h - gap).max(2);
                let first_h = ((usable as f32) * ratio).round() as i32;
                let first_h = first_h.clamp(1, (usable - 1).max(1));
                let second_h = (usable - first_h).max(1);
                let first = Rect::new(area.x, area.y, area.w.max(1), first_h);
                let second = Rect::new(area.x, area.y + first_h + gap, area.w.max(1), second_h);
                (first, second)
            }
        }
    }

    fn compute_geometries(&self, area: Rect, gaps_in: i32, out: &mut Vec<(WindowId, Rect)>) {
        match self {
            Node::Leaf { id, .. } => {
                out.push((*id, area));
            }
            Node::Split {
                dir,
                ratio,
                first,
                second,
            } => {
                let (r1, r2) = Self::split_rects(area, *dir, *ratio, gaps_in);
                first.compute_geometries(r1, gaps_in, out);
                second.compute_geometries(r2, gaps_in, out);
            }
        }
    }

    fn insert_at(
        &mut self,
        target: WindowId,
        new_id: WindowId,
        area: Rect,
        parent_dir: Option<SplitDir>,
        cfg: &DwindleConfig,
    ) -> bool {
        match self {
            Node::Leaf { id, pseudo } => {
                if *id != target {
                    return false;
                }
                let dir = if cfg.smart_split {
                    SplitDir::from_rect(area)
                } else {
                    parent_dir
                        .map(SplitDir::toggle)
                        .unwrap_or(SplitDir::Horizontal)
                };
                let existing = Node::Leaf {
                    id: *id,
                    pseudo: *pseudo,
                };
                let added = Node::Leaf {
                    id: new_id,
                    pseudo: false,
                };
                *self = Node::Split {
                    dir,
                    ratio: cfg.default_split_ratio.clamp(0.1, 0.9),
                    first: Box::new(existing),
                    second: Box::new(added),
                };
                true
            }
            Node::Split {
                dir,
                ratio,
                first,
                second,
            } => {
                let (r1, r2) = Self::split_rects(area, *dir, *ratio, cfg.gaps_in);
                if first.insert_at(target, new_id, r1, Some(*dir), cfg) {
                    true
                } else {
                    second.insert_at(target, new_id, r2, Some(*dir), cfg)
                }
            }
        }
    }

    /// Removes `target` from a subtree.
    /// Returns `(found, replacement_node_if_self_should_be_replaced, suggested_next_focus)`.
    fn remove_recursive(
        self,
        target: WindowId,
        preserve_split: bool,
    ) -> (bool, Option<Node>, Option<WindowId>) {
        match self {
            Node::Leaf { id, pseudo } => {
                if id == target {
                    (true, None, None)
                } else {
                    (false, Some(Node::Leaf { id, pseudo }), None)
                }
            }
            Node::Split {
                dir,
                ratio,
                first,
                second,
            } => {
                if first.contains(target) {
                    let (found, new_first, focus) = first.remove_recursive(target, preserve_split);
                    debug_assert!(found);
                    match new_first {
                        Some(f) => (
                            true,
                            Some(Node::Split {
                                dir,
                                ratio,
                                first: Box::new(f),
                                second,
                            }),
                            focus,
                        ),
                        None => {
                            let next_focus = Some(second.first_leaf());
                            let mut promoted = *second;
                            if !preserve_split {
                                if let Node::Split { dir: ref mut d, .. } = promoted {
                                    *d = dir;
                                }
                            }
                            (true, Some(promoted), next_focus)
                        }
                    }
                } else if second.contains(target) {
                    let (found, new_second, focus) =
                        second.remove_recursive(target, preserve_split);
                    debug_assert!(found);
                    match new_second {
                        Some(s) => (
                            true,
                            Some(Node::Split {
                                dir,
                                ratio,
                                first,
                                second: Box::new(s),
                            }),
                            focus,
                        ),
                        None => {
                            let next_focus = Some(first.last_leaf());
                            let mut promoted = *first;
                            if !preserve_split {
                                if let Node::Split { dir: ref mut d, .. } = promoted {
                                    *d = dir;
                                }
                            }
                            (true, Some(promoted), next_focus)
                        }
                    }
                } else {
                    (
                        false,
                        Some(Node::Split {
                            dir,
                            ratio,
                            first,
                            second,
                        }),
                        None,
                    )
                }
            }
        }
    }

    fn toggle_parent_split(&mut self, target: WindowId) -> bool {
        match self {
            Node::Leaf { .. } => false,
            Node::Split {
                dir,
                first,
                second,
                ..
            } => {
                let direct_child = matches!(first.as_ref(), Node::Leaf { id, .. } if *id == target)
                    || matches!(second.as_ref(), Node::Leaf { id, .. } if *id == target);
                if direct_child {
                    *dir = dir.toggle();
                    true
                } else {
                    first.toggle_parent_split(target) || second.toggle_parent_split(target)
                }
            }
        }
    }

    fn adjust_parent_ratio(&mut self, target: WindowId, delta: f32) -> bool {
        match self {
            Node::Leaf { .. } => false,
            Node::Split {
                ratio,
                first,
                second,
                ..
            } => {
                if matches!(first.as_ref(), Node::Leaf { id, .. } if *id == target) {
                    *ratio = (*ratio + delta).clamp(0.1, 0.9);
                    true
                } else if matches!(second.as_ref(), Node::Leaf { id, .. } if *id == target) {
                    *ratio = (*ratio - delta).clamp(0.1, 0.9);
                    true
                } else {
                    first.adjust_parent_ratio(target, delta)
                        || second.adjust_parent_ratio(target, delta)
                }
            }
        }
    }

    fn swap_ids(&mut self, a: WindowId, b: WindowId) {
        match self {
            Node::Leaf { id, .. } => {
                if *id == a {
                    *id = b;
                } else if *id == b {
                    *id = a;
                }
            }
            Node::Split { first, second, .. } => {
                first.swap_ids(a, b);
                second.swap_ids(a, b);
            }
        }
    }

    fn toggle_pseudo(&mut self, target: WindowId) -> Option<bool> {
        match self {
            Node::Leaf { id, pseudo } => {
                if *id == target {
                    *pseudo = !*pseudo;
                    Some(*pseudo)
                } else {
                    None
                }
            }
            Node::Split { first, second, .. } => first
                .toggle_pseudo(target)
                .or_else(|| second.toggle_pseudo(target)),
        }
    }

    fn is_pseudo(&self, target: WindowId) -> bool {
        match self {
            Node::Leaf { id, pseudo } => *id == target && *pseudo,
            Node::Split { first, second, .. } => {
                first.is_pseudo(target) || second.is_pseudo(target)
            }
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct DwindleTree {
    root: Option<Node>,
}

#[allow(dead_code)]
impl DwindleTree {
    pub fn new() -> Self {
        Self { root: None }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.root.as_ref().is_some_and(|n| n.contains(id))
    }

    pub fn window_ids(&self) -> Vec<WindowId> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_ids(&mut out);
        }
        out
    }

    pub fn len(&self) -> usize {
        self.window_ids().len()
    }

    /// Inserts a new window by splitting the currently focused window (or the last leaf).
    pub fn insert(
        &mut self,
        id: WindowId,
        focused: Option<WindowId>,
        workspace_area: Rect,
        cfg: &DwindleConfig,
    ) {
        if self.contains(id) {
            return;
        }
        let inner_area = workspace_area.inset(cfg.gaps_out);
        match &mut self.root {
            None => {
                self.root = Some(Node::Leaf { id, pseudo: false });
            }
            Some(root) => {
                let target = focused
                    .filter(|f| root.contains(*f))
                    .unwrap_or_else(|| root.last_leaf());
                let inserted = root.insert_at(target, id, inner_area, None, cfg);
                debug_assert!(inserted);
            }
        }
    }

    /// Removes `id` from the tree, returning `(was_present, suggested_next_focus)`.
    pub fn remove(&mut self, id: WindowId, preserve_split: bool) -> (bool, Option<WindowId>) {
        let Some(root) = self.root.take() else {
            return (false, None);
        };
        let (found, new_root, next_focus) = root.remove_recursive(id, preserve_split);
        self.root = new_root;
        (found, next_focus)
    }

    /// Computes final tiled rectangles for all windows in this workspace.
    pub fn compute_geometries(&self, workspace_area: Rect, cfg: &DwindleConfig) -> Vec<(WindowId, Rect)> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            let inner = workspace_area.inset(cfg.gaps_out);
            root.compute_geometries(inner, cfg.gaps_in, &mut out);
        }
        out
    }

    pub fn toggle_split(&mut self, focused: WindowId) -> bool {
        self.root
            .as_mut()
            .is_some_and(|r| r.toggle_parent_split(focused))
    }

    pub fn adjust_split_ratio(&mut self, focused: WindowId, delta: f32) -> bool {
        self.root
            .as_mut()
            .is_some_and(|r| r.adjust_parent_ratio(focused, delta))
    }

    pub fn toggle_pseudo(&mut self, id: WindowId) -> Option<bool> {
        self.root.as_mut().and_then(|r| r.toggle_pseudo(id))
    }

    pub fn is_pseudo(&self, id: WindowId) -> bool {
        self.root.as_ref().is_some_and(|r| r.is_pseudo(id))
    }

    /// Finds the nearest neighbor window in the given spatial direction.
    pub fn focus_direction(
        &self,
        focused: WindowId,
        dir: Direction,
        workspace_area: Rect,
        cfg: &DwindleConfig,
    ) -> Option<WindowId> {
        let geoms = self.compute_geometries(workspace_area, cfg);
        let (_, cur) = geoms.iter().find(|(id, _)| *id == focused)?;

        let mut best: Option<(WindowId, i64)> = None;
        for &(cand_id, cand) in &geoms {
            if cand_id == focused {
                continue;
            }
            let score = directional_score(*cur, cand, dir);
            if let Some(s) = score {
                if best.is_none_or(|(_, best_s)| s < best_s) {
                    best = Some((cand_id, s));
                }
            }
        }
        best.map(|(id, _)| id)
    }

    pub fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        if let Some(root) = &mut self.root {
            root.swap_ids(a, b);
            true
        } else {
            false
        }
    }

    pub fn swap_direction(
        &mut self,
        focused: WindowId,
        dir: Direction,
        workspace_area: Rect,
        cfg: &DwindleConfig,
    ) -> bool {
        if let Some(target) = self.focus_direction(focused, dir, workspace_area, cfg) {
            self.swap_windows(focused, target)
        } else {
            false
        }
    }
}

/// Scores a candidate rectangle in `dir` relative to `cur`.
/// Lower score is better. Returns `None` if candidate is not in `dir`.
fn directional_score(cur: Rect, cand: Rect, dir: Direction) -> Option<i64> {
    let (primary_dist, overlap, perp_dist) = match dir {
        Direction::Left => {
            if cand.center_x() >= cur.center_x() {
                return None;
            }
            let dist = (cur.x - cand.right()).max(0) as i64;
            let ov = (cur.bottom().min(cand.bottom()) - cur.y.max(cand.y)).max(0) as i64;
            let pd = (cur.center_y() - cand.center_y()).abs() as i64;
            (dist, ov, pd)
        }
        Direction::Right => {
            if cand.center_x() <= cur.center_x() {
                return None;
            }
            let dist = (cand.x - cur.right()).max(0) as i64;
            let ov = (cur.bottom().min(cand.bottom()) - cur.y.max(cand.y)).max(0) as i64;
            let pd = (cur.center_y() - cand.center_y()).abs() as i64;
            (dist, ov, pd)
        }
        Direction::Up => {
            if cand.center_y() >= cur.center_y() {
                return None;
            }
            let dist = (cur.y - cand.bottom()).max(0) as i64;
            let ov = (cur.right().min(cand.right()) - cur.x.max(cand.x)).max(0) as i64;
            let pd = (cur.center_x() - cand.center_x()).abs() as i64;
            (dist, ov, pd)
        }
        Direction::Down => {
            if cand.center_y() <= cur.center_y() {
                return None;
            }
            let dist = (cand.y - cur.bottom()).max(0) as i64;
            let ov = (cur.right().min(cand.right()) - cur.x.max(cand.x)).max(0) as i64;
            let pd = (cur.center_x() - cand.center_x()).abs() as i64;
            (dist, ov, pd)
        }
    };

    // Strongly prefer candidates that share an edge / overlap along the perpendicular axis.
    let overlap_penalty = if overlap > 0 { 0 } else { 100_000 };
    Some(overlap_penalty + primary_dist * 100 + perp_dist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_1080p() -> Rect {
        Rect::new(0, 0, 1920, 1080)
    }

    #[test]
    fn single_window_fills_workspace_minus_outer_gaps() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 5,
            gaps_out: 10,
            ..Default::default()
        };
        tree.insert(WindowId(1), None, area_1080p(), &cfg);

        let geoms = tree.compute_geometries(area_1080p(), &cfg);
        assert_eq!(geoms, vec![(WindowId(1), Rect::new(10, 10, 1900, 1060))]);
    }

    #[test]
    fn spiral_dwindle_three_windows() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 10,
            gaps_out: 0,
            default_split_ratio: 0.5,
            smart_split: true,
            preserve_split: true,
        };
        let area = Rect::new(0, 0, 1010, 1010);

        // 1st window fills entire area (1010x1010 -> w >= h -> splits horizontally)
        tree.insert(WindowId(1), None, area, &cfg);
        // 2nd splits horizontally: left=500x1010, right=500x1010
        tree.insert(WindowId(2), Some(WindowId(1)), area, &cfg);
        // 3rd focuses window 2 (500x1010 -> h > w -> splits vertically)
        tree.insert(WindowId(3), Some(WindowId(2)), area, &cfg);

        let geoms = tree.compute_geometries(area, &cfg);
        assert_eq!(geoms.len(), 3);
        assert_eq!(geoms[0], (WindowId(1), Rect::new(0, 0, 500, 1010)));
        assert_eq!(geoms[1], (WindowId(2), Rect::new(510, 0, 500, 500)));
        assert_eq!(geoms[2], (WindowId(3), Rect::new(510, 510, 500, 500)));
    }

    #[test]
    fn remove_promotes_sibling_and_suggests_focus() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 0,
            gaps_out: 0,
            ..Default::default()
        };
        let area = Rect::new(0, 0, 1000, 1000);
        tree.insert(WindowId(1), None, area, &cfg);
        tree.insert(WindowId(2), Some(WindowId(1)), area, &cfg);
        tree.insert(WindowId(3), Some(WindowId(2)), area, &cfg);

        let (found, next) = tree.remove(WindowId(3), true);
        assert!(found);
        assert_eq!(next, Some(WindowId(2)));
        assert_eq!(tree.len(), 2);

        let geoms = tree.compute_geometries(area, &cfg);
        assert_eq!(geoms[0], (WindowId(1), Rect::new(0, 0, 500, 1000)));
        assert_eq!(geoms[1], (WindowId(2), Rect::new(500, 0, 500, 1000)));
    }

    #[test]
    fn directional_focus_and_swap() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 10,
            gaps_out: 0,
            ..Default::default()
        };
        let area = Rect::new(0, 0, 1010, 1010);
        tree.insert(WindowId(1), None, area, &cfg);
        tree.insert(WindowId(2), Some(WindowId(1)), area, &cfg);
        tree.insert(WindowId(3), Some(WindowId(2)), area, &cfg);

        assert_eq!(
            tree.focus_direction(WindowId(1), Direction::Right, area, &cfg),
            Some(WindowId(2))
        );
        assert_eq!(
            tree.focus_direction(WindowId(2), Direction::Down, area, &cfg),
            Some(WindowId(3))
        );
        assert_eq!(
            tree.focus_direction(WindowId(3), Direction::Up, area, &cfg),
            Some(WindowId(2))
        );
        assert_eq!(
            tree.focus_direction(WindowId(3), Direction::Left, area, &cfg),
            Some(WindowId(1))
        );
        assert_eq!(
            tree.focus_direction(WindowId(1), Direction::Left, area, &cfg),
            None
        );

        assert!(tree.swap_direction(WindowId(1), Direction::Right, area, &cfg));
        let geoms = tree.compute_geometries(area, &cfg);
        assert_eq!(geoms[0].0, WindowId(2));
        assert_eq!(geoms[1].0, WindowId(1));
    }

    #[test]
    fn toggle_split_and_adjust_ratio() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 0,
            gaps_out: 0,
            ..Default::default()
        };
        let area = Rect::new(0, 0, 1000, 1000);
        tree.insert(WindowId(1), None, area, &cfg);
        tree.insert(WindowId(2), Some(WindowId(1)), area, &cfg);

        assert!(tree.toggle_split(WindowId(1)));
        let geoms = tree.compute_geometries(area, &cfg);
        assert_eq!(geoms[0], (WindowId(1), Rect::new(0, 0, 1000, 500)));
        assert_eq!(geoms[1], (WindowId(2), Rect::new(0, 500, 1000, 500)));

        assert!(tree.adjust_split_ratio(WindowId(1), 0.1));
        let geoms = tree.compute_geometries(area, &cfg);
        assert_eq!(geoms[0], (WindowId(1), Rect::new(0, 0, 1000, 600)));
        assert_eq!(geoms[1], (WindowId(2), Rect::new(0, 600, 1000, 400)));
    }

    #[test]
    fn tiny_area_never_panics_or_goes_negative() {
        let mut tree = DwindleTree::new();
        let cfg = DwindleConfig {
            gaps_in: 20,
            gaps_out: 50,
            ..Default::default()
        };
        let tiny = Rect::new(0, 0, 10, 10);
        for i in 1..=5 {
            tree.insert(WindowId(i), Some(WindowId(i - 1)), tiny, &cfg);
        }
        let geoms = tree.compute_geometries(tiny, &cfg);
        assert_eq!(geoms.len(), 5);
        for (_, r) in geoms {
            assert!(r.w >= 1 && r.h >= 1);
        }
    }
}
