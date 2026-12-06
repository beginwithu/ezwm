const std = @import("std");

pub const Dir = enum { left, right, up, down };

pub const Rect = struct {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
};

pub const ClientRect = struct {
    id: usize,
    rect: Rect,
};

pub const Split = enum { horizontal, vertical };

const Node = struct {
    kind: union(enum) {
        leaf: usize,
        split: struct {
            dir: Split,
            ratio: f32,
            first: *Node,
            second: *Node,
        },
    },
};

pub const Tree = struct {
    root: ?*Node = null,
    default_ratio: f32 = 0.5,

    pub fn deinit(self: *Tree, allocator: std.mem.Allocator) void {
        if (self.root) |r| freeNode(allocator, r);
        self.root = null;
    }

    fn freeNode(allocator: std.mem.Allocator, node: *Node) void {
        switch (node.kind) {
            .leaf => {},
            .split => |s| {
                freeNode(allocator, s.first);
                freeNode(allocator, s.second);
            },
        }
        allocator.destroy(node);
    }

    pub fn contains(self: *const Tree, id: usize) bool {
        return findLeaf(self.root, id) != null;
    }

    fn findLeaf(node: ?*Node, id: usize) ?*Node {
        const n = node orelse return null;
        return switch (n.kind) {
            .leaf => |leaf_id| if (leaf_id == id) n else null,
            .split => |s| findLeaf(s.first, id) orelse findLeaf(s.second, id),
        };
    }

    const LeafTarget = struct { node: *Node, rect: Rect };

    fn findLeafAndRect(node: ?*Node, id: usize, area: Rect) ?LeafTarget {
        const n = node orelse return null;
        return switch (n.kind) {
            .leaf => |leaf_id| if (leaf_id == id) .{ .node = n, .rect = area } else null,
            .split => |s| {
                const pair = splitRect(area, s.dir, s.ratio, 0);
                return findLeafAndRect(s.first, id, pair[0]) orelse findLeafAndRect(s.second, id, pair[1]);
            },
        };
    }

    fn findRightmostLeaf(node: *Node, area: Rect) LeafTarget {
        return switch (node.kind) {
            .leaf => .{ .node = node, .rect = area },
            .split => |s| {
                const pair = splitRect(area, s.dir, s.ratio, 0);
                return findRightmostLeaf(s.second, pair[1]);
            },
        };
    }

    pub fn insert(
        self: *Tree,
        allocator: std.mem.Allocator,
        id: usize,
        focused_id: ?usize,
        area: Rect,
    ) !void {
        if (self.contains(id)) return;

        if (self.root == null) {
            const leaf = try allocator.create(Node);
            leaf.* = .{ .kind = .{ .leaf = id } };
            self.root = leaf;
            return;
        }

        const target = if (focused_id) |fid|
            findLeafAndRect(self.root, fid, area) orelse findRightmostLeaf(self.root.?, area)
        else
            findRightmostLeaf(self.root.?, area);

        const existing_id = target.node.kind.leaf;
        const first = try allocator.create(Node);
        errdefer allocator.destroy(first);
        first.* = .{ .kind = .{ .leaf = existing_id } };

        const second = try allocator.create(Node);
        second.* = .{ .kind = .{ .leaf = id } };

        // Smart split: split horizontally (side-by-side) when width >= height, else vertically
        const dir: Split = if (target.rect.w >= target.rect.h) .horizontal else .vertical;
        target.node.kind = .{
            .split = .{
                .dir = dir,
                .ratio = self.default_ratio,
                .first = first,
                .second = second,
            },
        };
    }

    pub fn remove(self: *Tree, allocator: std.mem.Allocator, id: usize) bool {
        const root = self.root orelse return false;
        switch (root.kind) {
            .leaf => |leaf_id| {
                if (leaf_id != id) return false;
                allocator.destroy(root);
                self.root = null;
                return true;
            },
            .split => return removeRec(allocator, &self.root, id),
        }
    }

    fn removeRec(allocator: std.mem.Allocator, slot: *?*Node, id: usize) bool {
        const node = slot.* orelse return false;
        switch (node.kind) {
            .leaf => return false,
            .split => |*s| {
                if (s.first.kind == .leaf and s.first.kind.leaf == id) {
                    const survivor = s.second;
                    allocator.destroy(s.first);
                    allocator.destroy(node);
                    slot.* = survivor;
                    return true;
                }
                if (s.second.kind == .leaf and s.second.kind.leaf == id) {
                    const survivor = s.first;
                    allocator.destroy(s.second);
                    allocator.destroy(node);
                    slot.* = survivor;
                    return true;
                }
                var first_opt: ?*Node = s.first;
                if (removeRec(allocator, &first_opt, id)) {
                    s.first = first_opt.?;
                    return true;
                }
                var second_opt: ?*Node = s.second;
                if (removeRec(allocator, &second_opt, id)) {
                    s.second = second_opt.?;
                    return true;
                }
                return false;
            },
        }
    }

    pub fn toggleSplit(self: *Tree, id: usize) bool {
        const root = self.root orelse return false;
        return toggleSplitRec(root, id);
    }

    fn toggleSplitRec(node: *Node, id: usize) bool {
        switch (node.kind) {
            .leaf => return false,
            .split => |*s| {
                const is_direct_child =
                    (s.first.kind == .leaf and s.first.kind.leaf == id) or
                    (s.second.kind == .leaf and s.second.kind.leaf == id);
                if (is_direct_child) {
                    s.dir = if (s.dir == .horizontal) .vertical else .horizontal;
                    return true;
                }
                return toggleSplitRec(s.first, id) or toggleSplitRec(s.second, id);
            },
        }
    }

    pub fn swap(self: *Tree, id_a: usize, id_b: usize) bool {
        if (id_a == id_b) return false;
        const a = findLeaf(self.root, id_a) orelse return false;
        const b = findLeaf(self.root, id_b) orelse return false;
        a.kind = .{ .leaf = id_b };
        b.kind = .{ .leaf = id_a };
        return true;
    }

    pub fn computeGeometries(
        self: *const Tree,
        allocator: std.mem.Allocator,
        usable: Rect,
        gaps_in: i32,
        gaps_out: i32,
    ) !std.ArrayList(ClientRect) {
        var out: std.ArrayList(ClientRect) = .empty;
        errdefer out.deinit(allocator);
        const root = self.root orelse return out;

        const inner = Rect{
            .x = usable.x + gaps_out,
            .y = usable.y + gaps_out,
            .w = @max(1, usable.w - gaps_out * 2),
            .h = @max(1, usable.h - gaps_out * 2),
        };
        try collectRec(root, inner, gaps_in, allocator, &out);
        return out;
    }

    fn collectRec(
        node: *const Node,
        area: Rect,
        gaps_in: i32,
        allocator: std.mem.Allocator,
        out: *std.ArrayList(ClientRect),
    ) !void {
        switch (node.kind) {
            .leaf => |id| try out.append(allocator, .{ .id = id, .rect = area }),
            .split => |s| {
                const pair = splitRect(area, s.dir, s.ratio, gaps_in);
                try collectRec(s.first, pair[0], gaps_in, allocator, out);
                try collectRec(s.second, pair[1], gaps_in, allocator, out);
            },
        }
    }
};

fn splitRect(area: Rect, dir: Split, ratio: f32, gap: i32) [2]Rect {
    const clamped = std.math.clamp(ratio, 0.1, 0.9);
    switch (dir) {
        .horizontal => {
            if (area.w <= 1) return .{ area, area };
            const eff_gap: i32 = if (area.w >= gap + 2) gap else 0;
            const avail: i32 = area.w - eff_gap;
            const w1: i32 = std.math.clamp(
                @as(i32, @intFromFloat(@round(@as(f32, @floatFromInt(avail)) * clamped))),
                1,
                avail - 1,
            );
            const w2: i32 = avail - w1;
            return .{
                .{ .x = area.x, .y = area.y, .w = w1, .h = area.h },
                .{ .x = area.x + w1 + eff_gap, .y = area.y, .w = w2, .h = area.h },
            };
        },
        .vertical => {
            if (area.h <= 1) return .{ area, area };
            const eff_gap: i32 = if (area.h >= gap + 2) gap else 0;
            const avail: i32 = area.h - eff_gap;
            const h1: i32 = std.math.clamp(
                @as(i32, @intFromFloat(@round(@as(f32, @floatFromInt(avail)) * clamped))),
                1,
                avail - 1,
            );
            const h2: i32 = avail - h1;
            return .{
                .{ .x = area.x, .y = area.y, .w = area.w, .h = h1 },
                .{ .x = area.x, .y = area.y + h1 + eff_gap, .w = area.w, .h = h2 },
            };
        },
    }
}

pub fn findNeighbor(focused_id: usize, dir: Dir, rects: []const ClientRect) ?usize {
    var src: ?Rect = null;
    for (rects) |cr| {
        if (cr.id == focused_id) {
            src = cr.rect;
            break;
        }
    }
    const s = src orelse return null;
    const scx = @as(f64, @floatFromInt(s.x)) + @as(f64, @floatFromInt(s.w)) * 0.5;
    const scy = @as(f64, @floatFromInt(s.y)) + @as(f64, @floatFromInt(s.h)) * 0.5;

    var best_id: ?usize = null;
    var best_score: f64 = std.math.inf(f64);

    for (rects) |cr| {
        if (cr.id == focused_id) continue;
        const r = cr.rect;
        const rcx = @as(f64, @floatFromInt(r.x)) + @as(f64, @floatFromInt(r.w)) * 0.5;
        const rcy = @as(f64, @floatFromInt(r.y)) + @as(f64, @floatFromInt(r.h)) * 0.5;

        const dx = rcx - scx;
        const dy = rcy - scy;

        const in_dir = switch (dir) {
            .left => dx < -1.0,
            .right => dx > 1.0,
            .up => dy < -1.0,
            .down => dy > 1.0,
        };
        if (!in_dir) continue;

        const primary = switch (dir) {
            .left, .right => @abs(dx),
            .up, .down => @abs(dy),
        };
        const secondary = switch (dir) {
            .left, .right => @abs(dy),
            .up, .down => @abs(dx),
        };
        // Favor aligned windows along the requested axis
        const score = primary + secondary * 2.5;
        if (score < best_score) {
            best_score = score;
            best_id = cr.id;
        }
    }
    return best_id;
}

test "dwindle insert, smart split, toggle, swap, remove" {
    const alloc = std.testing.allocator;
    var tree: Tree = .{};
    defer tree.deinit(alloc);

    const screen = Rect{ .x = 0, .y = 0, .w = 1920, .h = 1080 };

    try tree.insert(alloc, 1, null, screen);
    try tree.insert(alloc, 2, 1, screen); // wide screen -> horizontal split
    try tree.insert(alloc, 3, 2, screen); // 960x1080 -> vertical split

    var rects = try tree.computeGeometries(alloc, screen, 10, 10);
    defer rects.deinit(alloc);
    try std.testing.expectEqual(@as(usize, 3), rects.items.len);

    // Client 1 is on the left, client 2 top-right, client 3 bottom-right
    try std.testing.expectEqual(@as(i32, 10), rects.items[0].rect.x);
    try std.testing.expectEqual(@as(i32, 1060), rects.items[0].rect.h);
    try std.testing.expectEqual(@as(?usize, 2), findNeighbor(1, .right, rects.items));
    try std.testing.expectEqual(@as(?usize, 3), findNeighbor(2, .down, rects.items));
    try std.testing.expectEqual(@as(?usize, 1), findNeighbor(2, .left, rects.items));

    // Toggle split on client 2 -> flips vertical to horizontal
    try std.testing.expect(tree.toggleSplit(2));
    var toggled = try tree.computeGeometries(alloc, screen, 10, 10);
    defer toggled.deinit(alloc);
    try std.testing.expectEqual(toggled.items[1].rect.y, toggled.items[2].rect.y);

    // Swap 1 and 3
    try std.testing.expect(tree.swap(1, 3));
    var swapped = try tree.computeGeometries(alloc, screen, 10, 10);
    defer swapped.deinit(alloc);
    try std.testing.expectEqual(@as(usize, 3), swapped.items[0].id);

    // Remove all cleanly (testing.allocator checks for zero leaks)
    try std.testing.expect(tree.remove(alloc, 2));
    try std.testing.expect(tree.remove(alloc, 3));
    try std.testing.expect(tree.remove(alloc, 1));
    try std.testing.expect(tree.root == null);
}

test "dwindle never overflows screen bounds with many windows" {
    const alloc = std.testing.allocator;
    var tree: Tree = .{};
    defer tree.deinit(alloc);

    const screen = Rect{ .x = 0, .y = 0, .w = 800, .h = 600 };
    const gaps_in: i32 = 5;
    const gaps_out: i32 = 10;

    var prev: ?usize = null;
    for (1..26) |i| {
        try tree.insert(alloc, i, prev, screen);
        prev = i;
    }

    var rects = try tree.computeGeometries(alloc, screen, gaps_in, gaps_out);
    defer rects.deinit(alloc);
    try std.testing.expectEqual(@as(usize, 25), rects.items.len);

    for (rects.items) |cr| {
        const r = cr.rect;
        try std.testing.expect(r.w >= 1);
        try std.testing.expect(r.h >= 1);
        try std.testing.expect(r.x >= screen.x + gaps_out);
        try std.testing.expect(r.y >= screen.y + gaps_out);
        try std.testing.expect(r.x + r.w <= screen.x + screen.w - gaps_out);
        try std.testing.expect(r.y + r.h <= screen.y + screen.h - gaps_out);
    }
}
