const std = @import("std");
const c = @import("c");
const cfg = @import("config.zig");
const dwindle = @import("dwindle.zig");

const alloc = std.heap.c_allocator;

const ZLayer = enum(usize) {
    background = 0,
    bottom = 1,
    tile = 2,
    float = 3,
    top = 4,
    fullscreen = 5,
    overlay = 6,
};

const CursorMode = enum { passthrough, move, resize };

const SceneTag = enum { client, layer };
const SceneData = struct {
    tag: SceneTag,
    ptr: *anyopaque,
};

const Server = struct {
    display: *c.wl_display,
    event_loop: *c.wl_event_loop,
    backend: *c.wlr_backend,
    session: ?*c.wlr_session = null,
    renderer: *c.wlr_renderer,
    allocator: *c.wlr_allocator,
    compositor: *c.wlr_compositor,
    scene: *c.wlr_scene,
    scene_layout: *c.wlr_scene_output_layout,
    output_layout: *c.wlr_output_layout,
    layers: [7]*c.wlr_scene_tree,

    xdg_shell: *c.wlr_xdg_shell,
    layer_shell: *c.wlr_layer_shell_v1,
    xwayland: ?*c.wlr_xwayland = null,
    ext_ws_mgr: *c.wlr_ext_workspace_manager_v1,
    foreign_mgr: *c.wlr_foreign_toplevel_manager_v1,
    xdg_decor_mgr: *c.wlr_xdg_decoration_manager_v1,
    cursor_shape_mgr: *c.wlr_cursor_shape_manager_v1,
    activation: *c.wlr_xdg_activation_v1,

    seat: *c.wlr_seat,
    cursor: *c.wlr_cursor,
    cursor_mgr: *c.wlr_xcursor_manager,
    cursor_mode: CursorMode = .passthrough,
    grab_client: ?*Client = null,
    grab_x: f64 = 0,
    grab_y: f64 = 0,
    grab_box: dwindle.Rect = .{ .x = 0, .y = 0, .w = 0, .h = 0 },
    resize_edges: u32 = 0,

    nested: bool = false,
    monitors: std.ArrayList(*Monitor) = .empty,
    clients: std.ArrayList(*Client) = .empty,
    layer_surfaces: std.ArrayList(*LayerSurface) = .empty,
    keyboards: std.ArrayList(*Keyboard) = .empty,
    active_monitor: ?*Monitor = null,
    focused_client: ?*Client = null,
    exclusive_layer: ?*LayerSurface = null,

    // Listeners
    new_output: c.wl_listener = undefined,
    layout_change: c.wl_listener = undefined,
    new_xdg_toplevel: c.wl_listener = undefined,
    new_xdg_popup: c.wl_listener = undefined,
    new_layer_surface: c.wl_listener = undefined,
    new_xdg_decor: c.wl_listener = undefined,
    request_activate: c.wl_listener = undefined,
    xwayland_ready: c.wl_listener = undefined,
    new_xwayland_surface: c.wl_listener = undefined,
    ext_ws_commit: c.wl_listener = undefined,
    new_input: c.wl_listener = undefined,
    cursor_motion: c.wl_listener = undefined,
    cursor_motion_abs: c.wl_listener = undefined,
    cursor_button: c.wl_listener = undefined,
    cursor_axis: c.wl_listener = undefined,
    cursor_frame: c.wl_listener = undefined,
    request_cursor: c.wl_listener = undefined,
    request_set_selection: c.wl_listener = undefined,
    request_set_primary: c.wl_listener = undefined,
    request_cursor_shape: c.wl_listener = undefined,
};

const Monitor = struct {
    server: *Server,
    wlr_output: *c.wlr_output,
    scene_output: *c.wlr_scene_output,
    bg_rect: *c.wlr_scene_rect,
    full_area: dwindle.Rect = .{ .x = 0, .y = 0, .w = 0, .h = 0 },
    usable_area: dwindle.Rect = .{ .x = 0, .y = 0, .w = 0, .h = 0 },
    active_ws: usize = 0,
    trees: [cfg.workspace_count]dwindle.Tree = @splat(.{}),
    ws_group: *c.wlr_ext_workspace_group_handle_v1,
    ws_handles: [cfg.workspace_count]*c.wlr_ext_workspace_handle_v1 = undefined,

    frame: c.wl_listener = undefined,
    request_state: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
};

const ClientKind = union(enum) {
    xdg: *c.wlr_xdg_toplevel,
    xwayland: *c.wlr_xwayland_surface,
};

const Client = struct {
    server: *Server,
    kind: ClientKind,
    monitor: ?*Monitor = null,
    workspace: usize = 0,
    mapped: bool = false,
    floating: bool = false,
    fullscreen: bool = false,
    unmanaged: bool = false,

    geom: dwindle.Rect = .{ .x = 0, .y = 0, .w = 600, .h = 400 },
    saved_geom: dwindle.Rect = .{ .x = 0, .y = 0, .w = 600, .h = 400 },

    scene_tree: ?*c.wlr_scene_tree = null,
    surface_tree: ?*c.wlr_scene_tree = null,
    borders: [4]?*c.wlr_scene_rect = .{ null, null, null, null },
    scene_data: SceneData = undefined,
    foreign: ?*c.wlr_foreign_toplevel_handle_v1 = null,
    decor: ?*c.wlr_xdg_toplevel_decoration_v1 = null,

    // Common listeners
    map: c.wl_listener = undefined,
    unmap: c.wl_listener = undefined,
    commit: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
    request_fullscreen: c.wl_listener = undefined,
    request_move: c.wl_listener = undefined,
    request_resize: c.wl_listener = undefined,
    set_title: c.wl_listener = undefined,
    set_app_id: c.wl_listener = undefined,
    // XWayland extra listeners
    associate: c.wl_listener = undefined,
    dissociate: c.wl_listener = undefined,
    request_configure: c.wl_listener = undefined,
    request_activate: c.wl_listener = undefined,
    // Foreign toplevel listeners
    foreign_activate: c.wl_listener = undefined,
    foreign_close: c.wl_listener = undefined,
    surface_listeners_attached: bool = false,

    fn id(self: *const Client) usize {
        return @intFromPtr(self);
    }

    fn wlrSurface(self: *const Client) ?*c.wlr_surface {
        return switch (self.kind) {
            .xdg => |t| t.base.*.surface,
            .xwayland => |x| x.surface,
        };
    }

    fn appId(self: *const Client) []const u8 {
        const ptr: ?[*:0]const u8 = switch (self.kind) {
            .xdg => |t| t.app_id,
            .xwayland => |x| x.class,
        };
        return if (ptr) |p| std.mem.span(p) else "";
    }

    fn title(self: *const Client) []const u8 {
        const ptr: ?[*:0]const u8 = switch (self.kind) {
            .xdg => |t| t.title,
            .xwayland => |x| x.title,
        };
        return if (ptr) |p| std.mem.span(p) else "";
    }
};

const LayerSurface = struct {
    server: *Server,
    wlr_layer: *c.wlr_layer_surface_v1,
    scene_layer: *c.wlr_scene_layer_surface_v1,
    monitor: *Monitor,
    scene_data: SceneData = undefined,
    mapped: bool = false,

    map: c.wl_listener = undefined,
    unmap: c.wl_listener = undefined,
    commit: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
    new_popup: c.wl_listener = undefined,
};

const Popup = struct {
    xdg_popup: *c.wlr_xdg_popup,
    commit: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
};

const XdgDecor = struct {
    server: *Server,
    wlr_decor: *c.wlr_xdg_toplevel_decoration_v1,
    request_mode: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
};

const Keyboard = struct {
    server: *Server,
    wlr_keyboard: *c.wlr_keyboard,
    modifiers: c.wl_listener = undefined,
    key: c.wl_listener = undefined,
    destroy: c.wl_listener = undefined,
};

fn addListener(sig: *c.wl_signal, listener: *c.wl_listener, cb: *const fn ([*c]c.wl_listener, ?*anyopaque) callconv(.c) void) void {
    listener.notify = cb;
    c.wl_signal_add(sig, listener);
}

fn spawnCommand(cmd: [:0]const u8) void {
    const pid = c.fork();
    if (pid == 0) {
        _ = c.setsid();
        _ = c.execl("/bin/sh", "/bin/sh", "-c", cmd.ptr, @as(?[*:0]const u8, null));
        c._exit(127);
    }
}

fn sigchldHandler(_: c_int) callconv(.c) void {
    while (c.waitpid(-1, null, c.WNOHANG) > 0) {}
}

// ============================================================================
// Monitors & Layout
// ============================================================================

fn monitorAtCursor(server: *Server) ?*Monitor {
    const out = c.wlr_output_layout_output_at(server.output_layout, server.cursor.x, server.cursor.y);
    if (out != null and out.*.data != null) return @ptrCast(@alignCast(out.*.data));
    if (server.active_monitor) |m| return m;
    return if (server.monitors.items.len > 0) server.monitors.items[0] else null;
}

fn updateMonitorGeometry(mon: *Monitor) void {
    var box: c.wlr_box = undefined;
    c.wlr_output_layout_get_box(mon.server.output_layout, mon.wlr_output, &box);
    mon.full_area = .{ .x = box.x, .y = box.y, .w = box.width, .h = box.height };
    mon.usable_area = mon.full_area;

    c.wlr_scene_node_set_position(&mon.bg_rect.node, box.x, box.y);
    c.wlr_scene_rect_set_size(mon.bg_rect, @max(1, box.width), @max(1, box.height));
}

fn arrangeLayers(mon: *Monitor) void {
    var full = c.wlr_box{
        .x = mon.full_area.x,
        .y = mon.full_area.y,
        .width = mon.full_area.w,
        .height = mon.full_area.h,
    };
    var usable = full;

    // First pass: exclusive surfaces, second pass: non-exclusive surfaces
    const passes = [_]bool{ true, false };
    for (passes) |exclusive_only| {
        for (mon.server.layer_surfaces.items) |ls| {
            if (ls.monitor != mon or !ls.wlr_layer.initialized) continue;
            const is_excl = ls.wlr_layer.current.exclusive_zone > 0;
            if (is_excl != exclusive_only) continue;
            c.wlr_scene_layer_surface_v1_configure(ls.scene_layer, &full, &usable);
        }
    }

    mon.usable_area = .{ .x = usable.x, .y = usable.y, .w = usable.width, .h = usable.height };
    arrangeMonitor(mon);
}

fn setClientBorder(cl: *Client, focused: bool) void {
    if (cl.unmanaged) return;
    const color = if (focused) cfg.active_border else cfg.inactive_border;
    const show = !cl.fullscreen and cfg.border_px > 0;
    for (cl.borders) |maybe_r| {
        if (maybe_r) |r| {
            c.wlr_scene_node_set_enabled(&r.node, show);
            c.wlr_scene_rect_set_color(r, &color);
        }
    }
}

fn applyClientGeometry(cl: *Client, rect: dwindle.Rect) void {
    cl.geom = rect;
    const tree = cl.scene_tree orelse return;
    c.wlr_scene_node_set_position(&tree.node, rect.x, rect.y);

    const bp: i32 = if (cl.fullscreen or cl.unmanaged or rect.w <= cfg.border_px * 2 or rect.h <= cfg.border_px * 2) 0 else cfg.border_px;
    const cw = @max(1, rect.w - bp * 2);
    const ch = @max(1, rect.h - bp * 2);

    var geo_x: i32 = 0;
    var geo_y: i32 = 0;
    if (cl.kind == .xdg) {
        const g = cl.kind.xdg.base.*.geometry;
        geo_x = g.x;
        geo_y = g.y;
    }

    if (cl.surface_tree) |st| {
        c.wlr_scene_node_set_position(&st.node, bp - geo_x, bp - geo_y);
        if (!cl.unmanaged) {
            if (cl.fullscreen) {
                c.wlr_scene_subsurface_tree_set_clip(&st.node, null);
            } else {
                var clip = c.wlr_box{ .x = geo_x, .y = geo_y, .width = cw, .height = ch };
                c.wlr_scene_subsurface_tree_set_clip(&st.node, &clip);
            }
        }
    }

    // 0: top, 1: bottom, 2: left, 3: right
    if (!cl.unmanaged) {
        for (cl.borders) |maybe_r| {
            if (maybe_r) |r| c.wlr_scene_node_set_enabled(&r.node, bp > 0);
        }
        if (bp > 0) {
            if (cl.borders[0]) |r| {
                c.wlr_scene_node_set_position(&r.node, 0, 0);
                c.wlr_scene_rect_set_size(r, rect.w, bp);
            }
            if (cl.borders[1]) |r| {
                c.wlr_scene_node_set_position(&r.node, 0, rect.h - bp);
                c.wlr_scene_rect_set_size(r, rect.w, bp);
            }
            if (cl.borders[2]) |r| {
                c.wlr_scene_node_set_position(&r.node, 0, bp);
                c.wlr_scene_rect_set_size(r, bp, ch);
            }
            if (cl.borders[3]) |r| {
                c.wlr_scene_node_set_position(&r.node, rect.w - bp, bp);
                c.wlr_scene_rect_set_size(r, bp, ch);
            }
        }
    }

    switch (cl.kind) {
        .xdg => |tl| {
            if (tl.base.*.initialized) {
                const tiled_edges: u32 = if (!cl.floating and !cl.fullscreen)
                    (c.WLR_EDGE_TOP | c.WLR_EDGE_BOTTOM | c.WLR_EDGE_LEFT | c.WLR_EDGE_RIGHT)
                else
                    0;
                _ = c.wlr_xdg_toplevel_set_tiled(tl, tiled_edges);
                _ = c.wlr_xdg_toplevel_set_size(tl, cw, ch);
            }
        },
        .xwayland => |xs| {
            c.wlr_xwayland_surface_configure(xs, @intCast(rect.x + bp), @intCast(rect.y + bp), @intCast(cw), @intCast(ch));
        },
    }
}

fn findClientById(server: *Server, id: usize) ?*Client {
    for (server.clients.items) |cl| {
        if (cl.id() == id) return cl;
    }
    return null;
}

fn syncExtWorkspaces(mon: *Monitor) void {
    var occupied: [cfg.workspace_count]bool = @splat(false);
    for (mon.server.clients.items) |cl| {
        if (cl.mapped and !cl.unmanaged and cl.monitor == mon and cl.workspace < cfg.workspace_count) {
            occupied[cl.workspace] = true;
        }
    }
    for (0..cfg.workspace_count) |ws| {
        const active = (ws == mon.active_ws);
        c.wlr_ext_workspace_handle_v1_set_active(mon.ws_handles[ws], active);
        c.wlr_ext_workspace_handle_v1_set_hidden(mon.ws_handles[ws], !active and !occupied[ws]);
    }
}

fn arrangeMonitor(mon: *Monitor) void {
    const server = mon.server;

    // Update visibility & layer placement for clients on this monitor
    for (server.clients.items) |cl| {
        if (cl.monitor != mon or !cl.mapped) continue;
        const tree = cl.scene_tree orelse continue;
        const visible = cl.unmanaged or cl.workspace == mon.active_ws;
        c.wlr_scene_node_set_enabled(&tree.node, visible);
        if (!visible) continue;

        if (cl.fullscreen) {
            c.wlr_scene_node_reparent(&tree.node, server.layers[@intFromEnum(ZLayer.fullscreen)]);
            applyClientGeometry(cl, mon.full_area);
        } else if (cl.unmanaged) {
            c.wlr_scene_node_reparent(&tree.node, server.layers[@intFromEnum(ZLayer.top)]);
        } else if (cl.floating) {
            c.wlr_scene_node_reparent(&tree.node, server.layers[@intFromEnum(ZLayer.float)]);
            applyClientGeometry(cl, cl.geom);
        } else {
            c.wlr_scene_node_reparent(&tree.node, server.layers[@intFromEnum(ZLayer.tile)]);
        }
    }

    // Compute dwindle layout for active workspace
    var rects = mon.trees[mon.active_ws].computeGeometries(
        alloc,
        mon.usable_area,
        cfg.gaps_in,
        cfg.gaps_out,
    ) catch return;
    defer rects.deinit(alloc);

    for (rects.items) |cr| {
        if (findClientById(server, cr.id)) |cl| {
            if (cl.mapped and !cl.floating and !cl.fullscreen and !cl.unmanaged) {
                applyClientGeometry(cl, cr.rect);
            }
        }
    }
    syncExtWorkspaces(mon);
}

fn switchWorkspace(mon: *Monitor, ws: usize) void {
    if (ws >= cfg.workspace_count or mon.active_ws == ws) return;
    mon.active_ws = ws;
    arrangeMonitor(mon);

    // Focus top client on the new workspace if any
    var next_focus: ?*Client = null;
    var i = mon.server.clients.items.len;
    while (i > 0) {
        i -= 1;
        const cl = mon.server.clients.items[i];
        if (cl.mapped and !cl.unmanaged and cl.monitor == mon and cl.workspace == ws) {
            next_focus = cl;
            break;
        }
    }
    focusClient(mon.server, next_focus);
}

// ============================================================================
// Focus & Keyboard/Pointer Routing
// ============================================================================

fn setClientActivated(cl: *Client, active: bool) void {
    switch (cl.kind) {
        .xdg => |tl| {
            if (tl.base.*.initialized) _ = c.wlr_xdg_toplevel_set_activated(tl, active);
        },
        .xwayland => |xs| c.wlr_xwayland_surface_activate(xs, active),
    }
    if (cl.foreign) |f| c.wlr_foreign_toplevel_handle_v1_set_activated(f, active);
    setClientBorder(cl, active);
}

fn focusClient(server: *Server, maybe_cl: ?*Client) void {
    if (server.exclusive_layer != null) return;

    if (server.focused_client) |prev| {
        if (maybe_cl == prev) return;
        setClientActivated(prev, false);
    }

    server.focused_client = maybe_cl;
    const cl = maybe_cl orelse {
        c.wlr_seat_keyboard_clear_focus(server.seat);
        return;
    };

    if (cl.monitor) |m| server.active_monitor = m;
    if (cl.scene_tree) |t| c.wlr_scene_node_raise_to_top(&t.node);
    setClientActivated(cl, true);

    const surface = cl.wlrSurface() orelse return;
    const kbd = c.wlr_seat_get_keyboard(server.seat);
    if (kbd != null) {
        c.wlr_seat_keyboard_notify_enter(
            server.seat,
            surface,
            &kbd.*.keycodes,
            kbd.*.num_keycodes,
            &kbd.*.modifiers,
        );
    } else {
        c.wlr_seat_keyboard_notify_enter(server.seat, surface, null, 0, null);
    }
}

fn focusLayer(server: *Server, ls: *LayerSurface) void {
    const surface = ls.wlr_layer.surface orelse return;
    const kbd = c.wlr_seat_get_keyboard(server.seat);
    if (kbd != null) {
        c.wlr_seat_keyboard_notify_enter(
            server.seat,
            surface,
            &kbd.*.keycodes,
            kbd.*.num_keycodes,
            &kbd.*.modifiers,
        );
    } else {
        c.wlr_seat_keyboard_notify_enter(server.seat, surface, null, 0, null);
    }
}

fn sceneDataAt(server: *Server, lx: f64, ly: f64, sx: *f64, sy: *f64) struct { surface: ?*c.wlr_surface, data: ?*SceneData } {
    const node = c.wlr_scene_node_at(&server.scene.tree.node, lx, ly, sx, sy) orelse
        return .{ .surface = null, .data = null };
    if (node.*.type != c.WLR_SCENE_NODE_BUFFER)
        return .{ .surface = null, .data = null };

    const buf = c.wlr_scene_buffer_from_node(node);
    const scene_surf = c.wlr_scene_surface_try_from_buffer(buf);
    const surface: ?*c.wlr_surface = if (scene_surf != null) scene_surf.*.surface else null;

    var cur: ?*c.wlr_scene_tree = node.*.parent;
    while (cur) |tree| {
        if (tree.node.data != null) {
            return .{ .surface = surface, .data = @ptrCast(@alignCast(tree.node.data)) };
        }
        cur = tree.node.parent;
    }
    return .{ .surface = surface, .data = null };
}

// ============================================================================
// Actions
// ============================================================================

fn applyWindowRules(cl: *Client) void {
    const aid = cl.appId();
    const ttl = cl.title();
    for (cfg.rules) |rule| {
        if (rule.app_id) |pat| {
            if (std.mem.indexOf(u8, aid, pat) == null) continue;
        }
        if (rule.title) |pat| {
            if (std.mem.indexOf(u8, ttl, pat) == null) continue;
        }
        if (rule.floating) cl.floating = true;
        if (rule.workspace) |ws| {
            if (ws < cfg.workspace_count) cl.workspace = ws;
        }
        if (rule.size) |sz| {
            if (sz[0] > 0) cl.geom.w = sz[0];
            if (sz[1] > 0) cl.geom.h = sz[1];
        }
    }
}

fn setFullscreen(cl: *Client, fs: bool) void {
    if (cl.fullscreen == fs) return;
    cl.fullscreen = fs;
    switch (cl.kind) {
        .xdg => |tl| {
            if (tl.base.*.initialized) _ = c.wlr_xdg_toplevel_set_fullscreen(tl, fs);
        },
        .xwayland => |xs| c.wlr_xwayland_surface_set_fullscreen(xs, fs),
    }
    if (cl.foreign) |f| c.wlr_foreign_toplevel_handle_v1_set_fullscreen(f, fs);
    if (fs) {
        cl.saved_geom = cl.geom;
    } else if (cl.floating) {
        cl.geom = cl.saved_geom;
    }
    setClientBorder(cl, cl.server.focused_client == cl);
    if (cl.monitor) |m| arrangeMonitor(m);
}

fn toggleFloat(cl: *Client) void {
    const mon = cl.monitor orelse return;
    if (cl.fullscreen) setFullscreen(cl, false);
    cl.floating = !cl.floating;
    if (cl.floating) {
        _ = mon.trees[cl.workspace].remove(alloc, cl.id());
        cl.geom.w = @max(320, @min(cl.geom.w, mon.usable_area.w - 40));
        cl.geom.h = @max(240, @min(cl.geom.h, mon.usable_area.h - 40));
        cl.geom.x = mon.usable_area.x + @divTrunc(mon.usable_area.w - cl.geom.w, 2);
        cl.geom.y = mon.usable_area.y + @divTrunc(mon.usable_area.h - cl.geom.h, 2);
    } else {
        mon.trees[cl.workspace].insert(alloc, cl.id(), null, mon.usable_area) catch {};
    }
    arrangeMonitor(mon);
}

fn focusOrSwapDir(server: *Server, dir: cfg.Dir, do_swap: bool) void {
    const cl = server.focused_client orelse return;
    const mon = cl.monitor orelse return;
    if (cl.floating or cl.fullscreen) return;

    var rects = mon.trees[mon.active_ws].computeGeometries(
        alloc,
        mon.usable_area,
        cfg.gaps_in,
        cfg.gaps_out,
    ) catch return;
    defer rects.deinit(alloc);

    const neighbor_id = dwindle.findNeighbor(cl.id(), dir, rects.items) orelse return;
    if (do_swap) {
        _ = mon.trees[mon.active_ws].swap(cl.id(), neighbor_id);
        arrangeMonitor(mon);
    } else if (findClientById(server, neighbor_id)) |target| {
        focusClient(server, target);
    }
}

fn moveFocusedToWorkspace(server: *Server, target_ws: usize) void {
    if (target_ws >= cfg.workspace_count) return;
    const cl = server.focused_client orelse return;
    const mon = cl.monitor orelse return;
    if (cl.workspace == target_ws) return;

    if (!cl.floating) {
        _ = mon.trees[cl.workspace].remove(alloc, cl.id());
        mon.trees[target_ws].insert(alloc, cl.id(), null, mon.usable_area) catch {};
    }
    cl.workspace = target_ws;
    arrangeMonitor(mon);

    // Pick another client on current workspace to focus
    var next: ?*Client = null;
    for (server.clients.items) |other| {
        if (other != cl and other.mapped and !other.unmanaged and other.monitor == mon and other.workspace == mon.active_ws) {
            next = other;
            break;
        }
    }
    focusClient(server, next);
}

fn dispatchAction(server: *Server, action: cfg.Action) void {
    switch (action) {
        .spawn => |cmd| spawnCommand(cmd),
        .close => {
            const cl = server.focused_client orelse return;
            switch (cl.kind) {
                .xdg => |tl| c.wlr_xdg_toplevel_send_close(tl),
                .xwayland => |xs| c.wlr_xwayland_surface_close(xs),
            }
        },
        .fullscreen => {
            if (server.focused_client) |cl| setFullscreen(cl, !cl.fullscreen);
        },
        .toggle_float => {
            if (server.focused_client) |cl| toggleFloat(cl);
        },
        .toggle_split => {
            const cl = server.focused_client orelse return;
            const mon = cl.monitor orelse return;
            if (!cl.floating and mon.trees[cl.workspace].toggleSplit(cl.id())) {
                arrangeMonitor(mon);
            }
        },
        .focus_dir => |d| focusOrSwapDir(server, d, false),
        .swap_dir => |d| focusOrSwapDir(server, d, true),
        .workspace => |ws| {
            if (monitorAtCursor(server)) |m| switchWorkspace(m, ws);
        },
        .move_to_workspace => |ws| moveFocusedToWorkspace(server, ws),
        .quit => c.wl_display_terminate(server.display),
    }
}

// ============================================================================
// Client Lifecycle (Unified XDG + XWayland)
// ============================================================================

fn initClientVisuals(cl: *Client, parent_layer: *c.wlr_scene_tree) void {
    const tree = c.wlr_scene_tree_create(parent_layer) orelse return;
    cl.scene_tree = tree;
    cl.scene_data = .{ .tag = .client, .ptr = cl };
    tree.*.node.data = &cl.scene_data;

    switch (cl.kind) {
        .xdg => |tl| {
            cl.surface_tree = c.wlr_scene_xdg_surface_create(tree, tl.base);
            tl.base.*.data = cl.surface_tree;
        },
        .xwayland => |xs| {
            if (xs.surface != null) {
                cl.surface_tree = c.wlr_scene_subsurface_tree_create(tree, xs.surface);
            }
        },
    }

    if (!cl.unmanaged) {
        for (0..4) |i| {
            cl.borders[i] = c.wlr_scene_rect_create(tree, 1, 1, &cfg.inactive_border);
        }
    }
}

fn attachForeignToplevel(cl: *Client) void {
    if (cl.unmanaged) return;
    const handle = c.wlr_foreign_toplevel_handle_v1_create(cl.server.foreign_mgr) orelse return;
    cl.foreign = handle;
    const aid = cl.appId();
    const ttl = cl.title();
    if (aid.len > 0) c.wlr_foreign_toplevel_handle_v1_set_app_id(handle, aid.ptr);
    if (ttl.len > 0) c.wlr_foreign_toplevel_handle_v1_set_title(handle, ttl.ptr);
    if (cl.monitor) |m| c.wlr_foreign_toplevel_handle_v1_output_enter(handle, m.wlr_output);
    addListener(&handle.*.events.request_activate, &cl.foreign_activate, onForeignActivate);
    addListener(&handle.*.events.request_close, &cl.foreign_close, onForeignClose);
}

fn mapClient(cl: *Client) void {
    const server = cl.server;
    const mon = monitorAtCursor(server) orelse return;
    cl.monitor = mon;
    cl.workspace = mon.active_ws;
    cl.mapped = true;

    if (cl.unmanaged) {
        const xs = cl.kind.xwayland;
        cl.geom = .{ .x = xs.x, .y = xs.y, .w = @max(1, xs.width), .h = @max(1, xs.height) };
        if (cl.scene_tree == null) initClientVisuals(cl, server.layers[@intFromEnum(ZLayer.top)]);
        applyClientGeometry(cl, cl.geom);
        if (cl.scene_tree) |t| c.wlr_scene_node_set_enabled(&t.node, true);
        if (xs.surface != null and c.wlr_xwayland_surface_override_redirect_wants_focus(xs)) {
            focusClient(server, cl);
        }
        return;
    }

    // Check if transient/dialog -> float by default
    switch (cl.kind) {
        .xdg => |tl| {
            if (tl.parent != null) cl.floating = true;
            if (tl.requested.fullscreen) cl.fullscreen = true;
        },
        .xwayland => |xs| {
            if (xs.parent != null) cl.floating = true;
            if (xs.width > 0 and xs.height > 0) {
                cl.geom.w = xs.width;
                cl.geom.h = xs.height;
            }
            if (xs.fullscreen) cl.fullscreen = true;
        },
    }

    applyWindowRules(cl);

    if (cl.scene_tree == null) {
        const layer = if (cl.floating) ZLayer.float else ZLayer.tile;
        initClientVisuals(cl, server.layers[@intFromEnum(layer)]);
    }

    if (cl.floating) {
        cl.geom.w = @max(200, @min(cl.geom.w, mon.usable_area.w - 40));
        cl.geom.h = @max(150, @min(cl.geom.h, mon.usable_area.h - 40));
        cl.geom.x = mon.usable_area.x + @divTrunc(mon.usable_area.w - cl.geom.w, 2);
        cl.geom.y = mon.usable_area.y + @divTrunc(mon.usable_area.h - cl.geom.h, 2);
    } else {
        const focused_id: ?usize = if (server.focused_client) |fc|
            if (fc.monitor == mon and fc.workspace == cl.workspace and !fc.floating and !fc.unmanaged) fc.id() else null
        else
            null;
        mon.trees[cl.workspace].insert(alloc, cl.id(), focused_id, mon.usable_area) catch {};
    }

    attachForeignToplevel(cl);
    arrangeMonitor(mon);
    if (cl.workspace == mon.active_ws) focusClient(server, cl);
}

fn unmapClient(cl: *Client) void {
    const server = cl.server;
    if (!cl.mapped) return;
    cl.mapped = false;

    if (server.grab_client == cl) {
        server.cursor_mode = .passthrough;
        server.grab_client = null;
    }

    if (cl.foreign) |f| {
        c.wl_list_remove(&cl.foreign_activate.link);
        c.wl_list_remove(&cl.foreign_close.link);
        c.wlr_foreign_toplevel_handle_v1_destroy(f);
        cl.foreign = null;
    }

    if (cl.monitor) |mon| {
        if (!cl.floating and !cl.unmanaged) {
            _ = mon.trees[cl.workspace].remove(alloc, cl.id());
        }
        if (cl.scene_tree) |t| c.wlr_scene_node_set_enabled(&t.node, false);
        arrangeMonitor(mon);

        if (server.focused_client == cl) {
            var next: ?*Client = null;
            var i = server.clients.items.len;
            while (i > 0) {
                i -= 1;
                const cand = server.clients.items[i];
                if (cand != cl and cand.mapped and !cand.unmanaged and cand.monitor == mon and cand.workspace == mon.active_ws) {
                    next = cand;
                    break;
                }
            }
            focusClient(server, next);
        }
    } else if (server.focused_client == cl) {
        focusClient(server, null);
    }
}

fn removeClientFromList(server: *Server, cl: *Client) void {
    for (server.clients.items, 0..) |item, idx| {
        if (item == cl) {
            _ = server.clients.swapRemove(idx);
            break;
        }
    }
}

fn onForeignActivate(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("foreign_activate", @as(*c.wl_listener, @ptrCast(listener)));
    if (cl.monitor) |m| {
        if (m.active_ws != cl.workspace) switchWorkspace(m, cl.workspace);
    }
    focusClient(cl.server, cl);
}

fn onForeignClose(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("foreign_close", @as(*c.wl_listener, @ptrCast(listener)));
    switch (cl.kind) {
        .xdg => |tl| c.wlr_xdg_toplevel_send_close(tl),
        .xwayland => |xs| c.wlr_xwayland_surface_close(xs),
    }
}

// ============================================================================
// XDG Shell Handlers
// ============================================================================

fn onNewXdgToplevel(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_xdg_toplevel", @as(*c.wl_listener, @ptrCast(listener)));
    const toplevel: *c.wlr_xdg_toplevel = @ptrCast(@alignCast(data orelse return));

    const cl = alloc.create(Client) catch return;
    cl.* = .{ .server = server, .kind = .{ .xdg = toplevel } };
    server.clients.append(alloc, cl) catch {
        alloc.destroy(cl);
        return;
    };

    const surf = toplevel.base.*.surface;
    addListener(&surf.*.events.map, &cl.map, onXdgMap);
    addListener(&surf.*.events.unmap, &cl.unmap, onXdgUnmap);
    addListener(&surf.*.events.commit, &cl.commit, onXdgCommit);
    addListener(&toplevel.events.destroy, &cl.destroy, onXdgDestroy);
    addListener(&toplevel.events.request_fullscreen, &cl.request_fullscreen, onXdgRequestFullscreen);
    addListener(&toplevel.events.request_move, &cl.request_move, onClientRequestMove);
    addListener(&toplevel.events.request_resize, &cl.request_resize, onXdgRequestResize);
    addListener(&toplevel.events.set_title, &cl.set_title, onClientTitleChange);
    addListener(&toplevel.events.set_app_id, &cl.set_app_id, onClientAppIdChange);
}

fn onXdgMap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("map", @as(*c.wl_listener, @ptrCast(listener)));
    mapClient(cl);
}

fn onXdgUnmap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("unmap", @as(*c.wl_listener, @ptrCast(listener)));
    unmapClient(cl);
}

fn onXdgCommit(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("commit", @as(*c.wl_listener, @ptrCast(listener)));
    const tl = cl.kind.xdg;
    if (tl.base.*.initial_commit) {
        if (cl.decor) |d| {
            _ = c.wlr_xdg_toplevel_decoration_v1_set_mode(d, c.WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE);
        }
        _ = c.wlr_xdg_toplevel_set_size(tl, 0, 0);
    } else if (cl.mapped and !cl.unmanaged) {
        if (cl.surface_tree) |st| {
            const bp: i32 = if (cl.fullscreen or cl.geom.w <= cfg.border_px * 2 or cl.geom.h <= cfg.border_px * 2) 0 else cfg.border_px;
            const g = tl.base.*.geometry;
            c.wlr_scene_node_set_position(&st.node, bp - g.x, bp - g.y);
            if (!cl.fullscreen) {
                const cw = @max(1, cl.geom.w - bp * 2);
                const ch = @max(1, cl.geom.h - bp * 2);
                var clip = c.wlr_box{ .x = g.x, .y = g.y, .width = cw, .height = ch };
                c.wlr_scene_subsurface_tree_set_clip(&st.node, &clip);
            }
        }
    }
}

fn onXdgDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    unmapClient(cl);
    c.wl_list_remove(&cl.map.link);
    c.wl_list_remove(&cl.unmap.link);
    c.wl_list_remove(&cl.commit.link);
    c.wl_list_remove(&cl.destroy.link);
    c.wl_list_remove(&cl.request_fullscreen.link);
    c.wl_list_remove(&cl.request_move.link);
    c.wl_list_remove(&cl.request_resize.link);
    c.wl_list_remove(&cl.set_title.link);
    c.wl_list_remove(&cl.set_app_id.link);
    if (cl.scene_tree) |t| c.wlr_scene_node_destroy(&t.node);
    removeClientFromList(cl.server, cl);
    alloc.destroy(cl);
}

fn onXdgRequestFullscreen(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_fullscreen", @as(*c.wl_listener, @ptrCast(listener)));
    setFullscreen(cl, cl.kind.xdg.requested.fullscreen);
}

fn onClientRequestMove(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_move", @as(*c.wl_listener, @ptrCast(listener)));
    beginInteractive(cl, .move, 0);
}

fn onXdgRequestResize(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_resize", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_xdg_toplevel_resize_event = @ptrCast(@alignCast(data orelse return));
    beginInteractive(cl, .resize, ev.edges);
}

fn onClientTitleChange(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("set_title", @as(*c.wl_listener, @ptrCast(listener)));
    if (cl.foreign) |f| {
        const ttl = cl.title();
        if (ttl.len > 0) c.wlr_foreign_toplevel_handle_v1_set_title(f, ttl.ptr);
    }
}

fn onClientAppIdChange(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("set_app_id", @as(*c.wl_listener, @ptrCast(listener)));
    if (cl.foreign) |f| {
        const aid = cl.appId();
        if (aid.len > 0) c.wlr_foreign_toplevel_handle_v1_set_app_id(f, aid.ptr);
    }
}

fn onNewXdgPopup(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_xdg_popup", @as(*c.wl_listener, @ptrCast(listener)));
    const xdg_popup: *c.wlr_xdg_popup = @ptrCast(@alignCast(data orelse return));

    const parent_tree: *c.wlr_scene_tree = blk: {
        if (xdg_popup.parent) |ps| {
            if (c.wlr_xdg_surface_try_from_wlr_surface(ps)) |pxdg| {
                if (pxdg.*.data != null) break :blk @ptrCast(@alignCast(pxdg.*.data));
            }
        }
        break :blk server.layers[@intFromEnum(ZLayer.overlay)];
    };

    const ptree = c.wlr_scene_xdg_surface_create(parent_tree, xdg_popup.base);
    xdg_popup.base.*.data = ptree;

    const popup = alloc.create(Popup) catch return;
    popup.* = .{ .xdg_popup = xdg_popup };
    addListener(&xdg_popup.base.*.surface.*.events.commit, &popup.commit, onPopupCommit);
    addListener(&xdg_popup.events.destroy, &popup.destroy, onPopupDestroy);
}

fn onPopupCommit(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const popup: *Popup = @fieldParentPtr("commit", @as(*c.wl_listener, @ptrCast(listener)));
    if (popup.xdg_popup.base.*.initial_commit) {
        _ = c.wlr_xdg_surface_schedule_configure(popup.xdg_popup.base);
    }
}

fn onPopupDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const popup: *Popup = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    c.wl_list_remove(&popup.commit.link);
    c.wl_list_remove(&popup.destroy.link);
    alloc.destroy(popup);
}

fn onNewXdgDecor(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_xdg_decor", @as(*c.wl_listener, @ptrCast(listener)));
    const decor: *c.wlr_xdg_toplevel_decoration_v1 = @ptrCast(@alignCast(data orelse return));

    for (server.clients.items) |cl| {
        if (cl.kind == .xdg and cl.kind.xdg == decor.toplevel) {
            cl.decor = decor;
            break;
        }
    }

    const xd = alloc.create(XdgDecor) catch return;
    xd.* = .{ .server = server, .wlr_decor = decor };
    addListener(&decor.events.request_mode, &xd.request_mode, onXdgDecorRequestMode);
    addListener(&decor.events.destroy, &xd.destroy, onXdgDecorDestroy);

    if (decor.toplevel.*.base.*.initialized) {
        _ = c.wlr_xdg_toplevel_decoration_v1_set_mode(decor, c.WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE);
    }
}

fn onXdgDecorRequestMode(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const xd: *XdgDecor = @fieldParentPtr("request_mode", @as(*c.wl_listener, @ptrCast(listener)));
    if (xd.wlr_decor.toplevel.*.base.*.initialized) {
        _ = c.wlr_xdg_toplevel_decoration_v1_set_mode(xd.wlr_decor, c.WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE);
    }
}

fn onXdgDecorDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const xd: *XdgDecor = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    for (xd.server.clients.items) |cl| {
        if (cl.decor == xd.wlr_decor) {
            cl.decor = null;
            break;
        }
    }
    c.wl_list_remove(&xd.request_mode.link);
    c.wl_list_remove(&xd.destroy.link);
    alloc.destroy(xd);
}

fn onRequestActivate(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("request_activate", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_xdg_activation_v1_request_activate_event = @ptrCast(@alignCast(data orelse return));
    const surf = ev.surface orelse return;
    for (server.clients.items) |cl| {
        if (cl.mapped and cl.wlrSurface() == surf) {
            if (cl.monitor) |m| {
                if (m.active_ws != cl.workspace) switchWorkspace(m, cl.workspace);
            }
            focusClient(server, cl);
            break;
        }
    }
}

// ============================================================================
// XWayland Handlers (Steam / Wine / X11)
// ============================================================================

fn onXwaylandReady(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("xwayland_ready", @as(*c.wl_listener, @ptrCast(listener)));
    const xwl = server.xwayland orelse return;
    c.wlr_xwayland_set_seat(xwl, server.seat);
    _ = c.setenv("DISPLAY", xwl.display_name, 1);
}

fn onNewXwaylandSurface(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_xwayland_surface", @as(*c.wl_listener, @ptrCast(listener)));
    const xs: *c.wlr_xwayland_surface = @ptrCast(@alignCast(data orelse return));

    const cl = alloc.create(Client) catch return;
    cl.* = .{
        .server = server,
        .kind = .{ .xwayland = xs },
        .unmanaged = xs.override_redirect,
    };
    server.clients.append(alloc, cl) catch {
        alloc.destroy(cl);
        return;
    };

    addListener(&xs.events.associate, &cl.associate, onXwlAssociate);
    addListener(&xs.events.dissociate, &cl.dissociate, onXwlDissociate);
    addListener(&xs.events.destroy, &cl.destroy, onXwlDestroy);
    addListener(&xs.events.request_configure, &cl.request_configure, onXwlRequestConfigure);
    addListener(&xs.events.request_fullscreen, &cl.request_fullscreen, onXwlRequestFullscreen);
    addListener(&xs.events.request_activate, &cl.request_activate, onXwlRequestActivate);
    addListener(&xs.events.request_move, &cl.request_move, onClientRequestMove);
    addListener(&xs.events.set_title, &cl.set_title, onClientTitleChange);
    addListener(&xs.events.set_class, &cl.set_app_id, onClientAppIdChange);
}

fn onXwlAssociate(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("associate", @as(*c.wl_listener, @ptrCast(listener)));
    const xs = cl.kind.xwayland;
    const surf = xs.surface orelse return;
    cl.unmanaged = xs.override_redirect;
    addListener(&surf.*.events.map, &cl.map, onXwlMap);
    addListener(&surf.*.events.unmap, &cl.unmap, onXwlUnmap);
    cl.surface_listeners_attached = true;
}

fn onXwlDissociate(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("dissociate", @as(*c.wl_listener, @ptrCast(listener)));
    unmapClient(cl);
    if (cl.surface_listeners_attached) {
        c.wl_list_remove(&cl.map.link);
        c.wl_list_remove(&cl.unmap.link);
        cl.surface_listeners_attached = false;
    }
    if (cl.scene_tree) |t| {
        c.wlr_scene_node_destroy(&t.node);
        cl.scene_tree = null;
        cl.surface_tree = null;
        cl.borders = .{ null, null, null, null };
    }
}

fn onXwlMap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("map", @as(*c.wl_listener, @ptrCast(listener)));
    mapClient(cl);
}

fn onXwlUnmap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("unmap", @as(*c.wl_listener, @ptrCast(listener)));
    unmapClient(cl);
}

fn onXwlRequestConfigure(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_configure", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_xwayland_surface_configure_event = @ptrCast(@alignCast(data orelse return));
    const xs = cl.kind.xwayland;
    if (cl.unmanaged or cl.floating or !cl.mapped) {
        c.wlr_xwayland_surface_configure(xs, ev.x, ev.y, ev.width, ev.height);
        if (cl.unmanaged) {
            cl.geom = .{ .x = ev.x, .y = ev.y, .w = ev.width, .h = ev.height };
            if (cl.scene_tree) |t| c.wlr_scene_node_set_position(&t.node, ev.x, ev.y);
        }
    } else {
        applyClientGeometry(cl, cl.geom);
    }
}

fn onXwlRequestFullscreen(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_fullscreen", @as(*c.wl_listener, @ptrCast(listener)));
    if (!cl.unmanaged) setFullscreen(cl, cl.kind.xwayland.fullscreen);
}

fn onXwlRequestActivate(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("request_activate", @as(*c.wl_listener, @ptrCast(listener)));
    if (!cl.mapped or cl.unmanaged) return;
    if (cl.monitor) |m| {
        if (m.active_ws == cl.workspace) focusClient(cl.server, cl);
    }
}

fn onXwlDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const cl: *Client = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    unmapClient(cl);
    if (cl.surface_listeners_attached) {
        c.wl_list_remove(&cl.map.link);
        c.wl_list_remove(&cl.unmap.link);
    }
    c.wl_list_remove(&cl.associate.link);
    c.wl_list_remove(&cl.dissociate.link);
    c.wl_list_remove(&cl.destroy.link);
    c.wl_list_remove(&cl.request_configure.link);
    c.wl_list_remove(&cl.request_fullscreen.link);
    c.wl_list_remove(&cl.request_activate.link);
    c.wl_list_remove(&cl.request_move.link);
    c.wl_list_remove(&cl.set_title.link);
    c.wl_list_remove(&cl.set_app_id.link);
    if (cl.scene_tree) |t| c.wlr_scene_node_destroy(&t.node);
    removeClientFromList(cl.server, cl);
    alloc.destroy(cl);
}

// ============================================================================
// Layer Shell Handlers (Noctalia / Waybar / Launchers)
// ============================================================================

fn layerToZLayer(layer: c.enum_zwlr_layer_shell_v1_layer) ZLayer {
    return switch (layer) {
        c.ZWLR_LAYER_SHELL_V1_LAYER_BACKGROUND => .background,
        c.ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM => .bottom,
        c.ZWLR_LAYER_SHELL_V1_LAYER_TOP => .top,
        c.ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY => .overlay,
        else => .top,
    };
}

fn onNewLayerSurface(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_layer_surface", @as(*c.wl_listener, @ptrCast(listener)));
    const wlr_layer: *c.wlr_layer_surface_v1 = @ptrCast(@alignCast(data orelse return));

    if (wlr_layer.output == null) {
        const m = monitorAtCursor(server) orelse {
            c.wlr_layer_surface_v1_destroy(wlr_layer);
            return;
        };
        wlr_layer.output = m.wlr_output;
    }

    const mon: *Monitor = @ptrCast(@alignCast(wlr_layer.output.*.data orelse {
        c.wlr_layer_surface_v1_destroy(wlr_layer);
        return;
    }));

    const parent = server.layers[@intFromEnum(layerToZLayer(wlr_layer.pending.layer))];
    const scene_layer = c.wlr_scene_layer_surface_v1_create(parent, wlr_layer) orelse {
        c.wlr_layer_surface_v1_destroy(wlr_layer);
        return;
    };

    const ls = alloc.create(LayerSurface) catch {
        c.wlr_layer_surface_v1_destroy(wlr_layer);
        return;
    };
    ls.* = .{
        .server = server,
        .wlr_layer = wlr_layer,
        .scene_layer = scene_layer,
        .monitor = mon,
    };
    ls.scene_data = .{ .tag = .layer, .ptr = ls };
    scene_layer.*.tree.*.node.data = &ls.scene_data;

    server.layer_surfaces.append(alloc, ls) catch {
        alloc.destroy(ls);
        c.wlr_layer_surface_v1_destroy(wlr_layer);
        return;
    };

    addListener(&wlr_layer.surface.*.events.map, &ls.map, onLayerMap);
    addListener(&wlr_layer.surface.*.events.unmap, &ls.unmap, onLayerUnmap);
    addListener(&wlr_layer.surface.*.events.commit, &ls.commit, onLayerCommit);
    addListener(&wlr_layer.events.destroy, &ls.destroy, onLayerDestroy);
    addListener(&wlr_layer.events.new_popup, &ls.new_popup, onLayerNewPopup);
}

fn onLayerMap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const ls: *LayerSurface = @fieldParentPtr("map", @as(*c.wl_listener, @ptrCast(listener)));
    ls.mapped = true;
    arrangeLayers(ls.monitor);
    if (ls.wlr_layer.current.keyboard_interactive == c.ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_EXCLUSIVE) {
        ls.server.exclusive_layer = ls;
        focusLayer(ls.server, ls);
    }
}

fn onLayerUnmap(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const ls: *LayerSurface = @fieldParentPtr("unmap", @as(*c.wl_listener, @ptrCast(listener)));
    ls.mapped = false;
    if (ls.server.exclusive_layer == ls) {
        ls.server.exclusive_layer = null;
        focusClient(ls.server, ls.server.focused_client);
    }
    arrangeLayers(ls.monitor);
}

fn onLayerCommit(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const ls: *LayerSurface = @fieldParentPtr("commit", @as(*c.wl_listener, @ptrCast(listener)));
    if (ls.wlr_layer.initialized and (ls.wlr_layer.initial_commit or ls.wlr_layer.current.committed != 0)) {
        const target = ls.server.layers[@intFromEnum(layerToZLayer(ls.wlr_layer.current.layer))];
        c.wlr_scene_node_reparent(&ls.scene_layer.tree.*.node, target);
        arrangeLayers(ls.monitor);
        if (ls.mapped) {
            if (ls.wlr_layer.current.keyboard_interactive == c.ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_EXCLUSIVE) {
                ls.server.exclusive_layer = ls;
                focusLayer(ls.server, ls);
            } else if (ls.server.exclusive_layer == ls) {
                ls.server.exclusive_layer = null;
                focusClient(ls.server, ls.server.focused_client);
            }
        }
    }
}

fn onLayerNewPopup(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const ls: *LayerSurface = @fieldParentPtr("new_popup", @as(*c.wl_listener, @ptrCast(listener)));
    const xdg_popup: *c.wlr_xdg_popup = @ptrCast(@alignCast(data orelse return));
    const ptree = c.wlr_scene_xdg_surface_create(ls.server.layers[@intFromEnum(ZLayer.overlay)], xdg_popup.base);
    xdg_popup.base.*.data = ptree;
    const popup = alloc.create(Popup) catch return;
    popup.* = .{ .xdg_popup = xdg_popup };
    addListener(&xdg_popup.base.*.surface.*.events.commit, &popup.commit, onPopupCommit);
    addListener(&xdg_popup.events.destroy, &popup.destroy, onPopupDestroy);
}

fn onLayerDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const ls: *LayerSurface = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    if (ls.server.exclusive_layer == ls) {
        ls.server.exclusive_layer = null;
        focusClient(ls.server, ls.server.focused_client);
    }
    c.wl_list_remove(&ls.map.link);
    c.wl_list_remove(&ls.unmap.link);
    c.wl_list_remove(&ls.commit.link);
    c.wl_list_remove(&ls.destroy.link);
    c.wl_list_remove(&ls.new_popup.link);

    for (ls.server.layer_surfaces.items, 0..) |item, idx| {
        if (item == ls) {
            _ = ls.server.layer_surfaces.swapRemove(idx);
            break;
        }
    }
    arrangeLayers(ls.monitor);
    alloc.destroy(ls);
}

// ============================================================================
// Output & ext-workspace Handlers
// ============================================================================

fn findOutputMode(wlr_output: *c.wlr_output, width: i32, height: i32, hz: i32) ?*c.wlr_output_mode {
    const head = &wlr_output.modes;
    if (c.wl_list_empty(head) != 0) return null;

    const target_mhz: i32 = hz * 1000;
    var best: ?*c.wlr_output_mode = null;
    var best_diff: i64 = std.math.maxInt(i64);

    var link = head.next;
    while (link != head) : (link = link.*.next) {
        const mode: *c.wlr_output_mode = @fieldParentPtr("link", @as(*c.wl_list, @ptrCast(link)));
        if (mode.width != width or mode.height != height) continue;
        if (hz > 0) {
            const diff: i64 = @intCast(@abs(@as(i64, mode.refresh) - @as(i64, target_mhz)));
            if (diff < best_diff) {
                best_diff = diff;
                best = mode;
            }
        } else {
            if (best == null or mode.refresh > best.?.refresh) best = mode;
        }
    }
    return best;
}

fn onNewOutput(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_output", @as(*c.wl_listener, @ptrCast(listener)));
    const wlr_output: *c.wlr_output = @ptrCast(@alignCast(data orelse return));

    _ = c.wlr_output_init_render(wlr_output, server.allocator, server.renderer);

    var state: c.wlr_output_state = undefined;
    c.wlr_output_state_init(&state);
    defer c.wlr_output_state_finish(&state);
    c.wlr_output_state_set_enabled(&state, true);

    const out_name = std.mem.span(wlr_output.name);
    var matched_rule: ?cfg.MonitorRule = null;
    for (cfg.monitors) |rule| {
        if (std.mem.eql(u8, rule.name, out_name)) {
            matched_rule = rule;
            break;
        }
    }

    if (matched_rule) |rule| {
        if (rule.width > 0 and rule.height > 0) {
            if (findOutputMode(wlr_output, rule.width, rule.height, rule.hz)) |mode| {
                c.wlr_output_state_set_mode(&state, mode);
            } else if (c.wl_list_empty(&wlr_output.modes) != 0) {
                c.wlr_output_state_set_custom_mode(&state, rule.width, rule.height, rule.hz * 1000);
            } else if (c.wlr_output_preferred_mode(wlr_output)) |mode| {
                c.wlr_output_state_set_mode(&state, mode);
            }
        } else if (c.wlr_output_preferred_mode(wlr_output)) |mode| {
            c.wlr_output_state_set_mode(&state, mode);
        }
        c.wlr_output_state_set_scale(&state, rule.scale);
    } else if (c.wlr_output_preferred_mode(wlr_output)) |mode| {
        c.wlr_output_state_set_mode(&state, mode);
    } else if (wlr_output.width == 0 or wlr_output.height == 0) {
        c.wlr_output_state_set_custom_mode(&state, 1280, 720, 60000);
    }

    if (!c.wlr_output_commit_state(wlr_output, &state)) {
        if (c.wlr_output_preferred_mode(wlr_output)) |mode| {
            c.wlr_output_state_set_mode(&state, mode);
            _ = c.wlr_output_commit_state(wlr_output, &state);
        }
    }

    const layout_out = if (matched_rule) |rule| blk: {
        if (rule.pos) |p| break :blk c.wlr_output_layout_add(server.output_layout, wlr_output, p[0], p[1]);
        break :blk c.wlr_output_layout_add_auto(server.output_layout, wlr_output);
    } else c.wlr_output_layout_add_auto(server.output_layout, wlr_output);

    const scene_output = c.wlr_scene_output_create(server.scene, wlr_output) orelse return;
    c.wlr_scene_output_layout_add_output(server.scene_layout, layout_out, scene_output);

    const bg = c.wlr_scene_rect_create(server.layers[@intFromEnum(ZLayer.background)], 1, 1, &cfg.background) orelse return;
    const ws_group = c.wlr_ext_workspace_group_handle_v1_create(server.ext_ws_mgr, 0) orelse return;
    c.wlr_ext_workspace_group_handle_v1_output_enter(ws_group, wlr_output);

    const mon = alloc.create(Monitor) catch return;
    mon.* = .{
        .server = server,
        .wlr_output = wlr_output,
        .scene_output = scene_output,
        .bg_rect = bg,
        .ws_group = ws_group,
    };
    wlr_output.data = mon;

    const ws_names = [_][:0]const u8{ "1", "2", "3", "4", "5", "6", "7", "8", "9", "10" };
    for (0..cfg.workspace_count) |i| {
        mon.trees[i].default_ratio = cfg.default_split_ratio;
        const name_z: [:0]const u8 = if (i < ws_names.len) ws_names[i] else "0";
        const id_z = std.fmt.allocPrintSentinel(alloc, "{s}:{s}", .{ out_name, name_z }, 0) catch name_z;
        defer if (id_z.ptr != name_z.ptr) alloc.free(id_z);
        const wsh = c.wlr_ext_workspace_handle_v1_create(
            server.ext_ws_mgr,
            id_z.ptr,
            c.EXT_WORKSPACE_HANDLE_V1_WORKSPACE_CAPABILITIES_ACTIVATE,
        ).?;
        c.wlr_ext_workspace_handle_v1_set_name(wsh, name_z.ptr);
        c.wlr_ext_workspace_handle_v1_set_group(wsh, ws_group);
        const coord: [1]u32 = .{@intCast(i)};
        c.wlr_ext_workspace_handle_v1_set_coordinates(wsh, &coord, 1);
        c.wlr_ext_workspace_handle_v1_set_active(wsh, i == 0);
        c.wlr_ext_workspace_handle_v1_set_hidden(wsh, i != 0);
        wsh.*.data = mon;
        mon.ws_handles[i] = wsh;
    }

    server.monitors.append(alloc, mon) catch {};
    if (server.active_monitor == null) server.active_monitor = mon;

    addListener(&wlr_output.events.frame, &mon.frame, onOutputFrame);
    addListener(&wlr_output.events.request_state, &mon.request_state, onOutputRequestState);
    addListener(&wlr_output.events.destroy, &mon.destroy, onOutputDestroy);

    updateMonitorGeometry(mon);
    arrangeLayers(mon);
}

fn onOutputFrame(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const mon: *Monitor = @fieldParentPtr("frame", @as(*c.wl_listener, @ptrCast(listener)));
    _ = c.wlr_scene_output_commit(mon.scene_output, null);
    var now: c.timespec = undefined;
    _ = c.clock_gettime(c.CLOCK_MONOTONIC, &now);
    c.wlr_scene_output_send_frame_done(mon.scene_output, &now);
}

fn onOutputRequestState(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const mon: *Monitor = @fieldParentPtr("request_state", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_output_event_request_state = @ptrCast(@alignCast(data orelse return));
    _ = c.wlr_output_commit_state(mon.wlr_output, ev.state);
    updateMonitorGeometry(mon);
    arrangeLayers(mon);
}

fn onOutputDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const mon: *Monitor = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    const server = mon.server;

    c.wl_list_remove(&mon.frame.link);
    c.wl_list_remove(&mon.request_state.link);
    c.wl_list_remove(&mon.destroy.link);

    for (0..cfg.workspace_count) |i| {
        c.wlr_ext_workspace_handle_v1_destroy(mon.ws_handles[i]);
        mon.trees[i].deinit(alloc);
    }
    c.wlr_ext_workspace_group_handle_v1_destroy(mon.ws_group);
    c.wlr_scene_node_destroy(&mon.bg_rect.node);

    for (server.monitors.items, 0..) |m, idx| {
        if (m == mon) {
            _ = server.monitors.swapRemove(idx);
            break;
        }
    }
    if (server.active_monitor == mon) {
        server.active_monitor = if (server.monitors.items.len > 0) server.monitors.items[0] else null;
    }

    // Reassign orphaned clients to remaining monitor if any
    for (server.clients.items) |cl| {
        if (cl.monitor == mon) {
            cl.monitor = server.active_monitor;
            if (server.active_monitor) |dst| {
                if (cl.mapped and !cl.floating and !cl.unmanaged) {
                    dst.trees[cl.workspace].insert(alloc, cl.id(), null, dst.usable_area) catch {};
                }
            }
        }
    }
    if (server.active_monitor) |dst| arrangeMonitor(dst);
    alloc.destroy(mon);
}

fn onLayoutChange(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("layout_change", @as(*c.wl_listener, @ptrCast(listener)));
    for (server.monitors.items) |mon| {
        updateMonitorGeometry(mon);
        arrangeLayers(mon);
    }
}

fn onExtWorkspaceCommit(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("ext_ws_commit", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_ext_workspace_v1_commit_event = @ptrCast(@alignCast(data orelse return));
    const head = ev.requests orelse return;

    var link = head.*.next;
    while (link != head) : (link = link.*.next) {
        const req: *c.wlr_ext_workspace_v1_request = @fieldParentPtr("link", @as(*c.wl_list, @ptrCast(link)));
        if (req.type == c.WLR_EXT_WORKSPACE_V1_REQUEST_ACTIVATE) {
            const wsh = req.unnamed_0.activate.workspace orelse continue;
            for (server.monitors.items) |mon| {
                for (mon.ws_handles, 0..) |h, idx| {
                    if (h == wsh) {
                        switchWorkspace(mon, idx);
                        break;
                    }
                }
            }
        }
    }
}

// ============================================================================
// Input (Keyboard, Pointer, Touchpad, Seat)
// ============================================================================

fn configureLibinput(dev: *c.wlr_input_device) void {
    if (!c.wlr_input_device_is_libinput(dev)) return;
    const li = c.wlr_libinput_get_device_handle(dev) orelse return;
    const is_touchpad = c.libinput_device_config_tap_get_finger_count(li) > 0;

    if (is_touchpad) {
        _ = c.libinput_device_config_tap_set_enabled(li, if (cfg.touchpad_tap_to_click) c.LIBINPUT_CONFIG_TAP_ENABLED else c.LIBINPUT_CONFIG_TAP_DISABLED);
        _ = c.libinput_device_config_scroll_set_natural_scroll_enabled(li, if (cfg.touchpad_natural_scroll) 1 else 0);
        _ = c.libinput_device_config_click_set_method(li, if (cfg.touchpad_clickfinger) c.LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER else c.LIBINPUT_CONFIG_CLICK_METHOD_BUTTON_AREAS);
        _ = c.libinput_device_config_dwt_set_enabled(li, if (cfg.touchpad_disable_while_typing) c.LIBINPUT_CONFIG_DWT_ENABLED else c.LIBINPUT_CONFIG_DWT_DISABLED);
    } else {
        if (c.libinput_device_config_accel_is_available(li) != 0) {
            _ = c.libinput_device_config_accel_set_profile(li, if (cfg.mouse_accel_flat) c.LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT else c.LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE);
            _ = c.libinput_device_config_accel_set_speed(li, cfg.mouse_sensitivity);
        }
        if (c.libinput_device_config_scroll_has_natural_scroll(li) != 0) {
            _ = c.libinput_device_config_scroll_set_natural_scroll_enabled(li, if (cfg.mouse_natural_scroll) 1 else 0);
        }
    }
}

fn onNewInput(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("new_input", @as(*c.wl_listener, @ptrCast(listener)));
    const dev: *c.wlr_input_device = @ptrCast(@alignCast(data orelse return));

    switch (dev.type) {
        c.WLR_INPUT_DEVICE_KEYBOARD => {
            const wlr_kbd = c.wlr_keyboard_from_input_device(dev);
            const xkb_ctx = c.xkb_context_new(c.XKB_CONTEXT_NO_FLAGS);
            var rules: c.xkb_rule_names = std.mem.zeroes(c.xkb_rule_names);
            rules.layout = cfg.kb_layout.ptr;
            if (cfg.kb_variant.len > 0) rules.variant = cfg.kb_variant.ptr;
            if (cfg.kb_options.len > 0) rules.options = cfg.kb_options.ptr;
            if (c.xkb_keymap_new_from_names(xkb_ctx, &rules, c.XKB_KEYMAP_COMPILE_NO_FLAGS)) |km| {
                _ = c.wlr_keyboard_set_keymap(wlr_kbd, km);
                c.xkb_keymap_unref(km);
            }
            c.xkb_context_unref(xkb_ctx);
            c.wlr_keyboard_set_repeat_info(wlr_kbd, cfg.repeat_rate, cfg.repeat_delay);

            const kbd = alloc.create(Keyboard) catch return;
            kbd.* = .{ .server = server, .wlr_keyboard = wlr_kbd };
            addListener(&wlr_kbd.*.events.modifiers, &kbd.modifiers, onKeyboardModifiers);
            addListener(&wlr_kbd.*.events.key, &kbd.key, onKeyboardKey);
            addListener(&dev.events.destroy, &kbd.destroy, onKeyboardDestroy);
            server.keyboards.append(alloc, kbd) catch {};
            c.wlr_seat_set_keyboard(server.seat, wlr_kbd);
        },
        c.WLR_INPUT_DEVICE_POINTER => {
            configureLibinput(dev);
            c.wlr_cursor_attach_input_device(server.cursor, dev);
        },
        else => {},
    }

    var caps: u32 = c.WL_SEAT_CAPABILITY_POINTER;
    if (server.keyboards.items.len > 0) caps |= c.WL_SEAT_CAPABILITY_KEYBOARD;
    c.wlr_seat_set_capabilities(server.seat, caps);
}

fn onKeyboardModifiers(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const kbd: *Keyboard = @fieldParentPtr("modifiers", @as(*c.wl_listener, @ptrCast(listener)));
    c.wlr_seat_set_keyboard(kbd.server.seat, kbd.wlr_keyboard);
    c.wlr_seat_keyboard_notify_modifiers(kbd.server.seat, &kbd.wlr_keyboard.modifiers);
}

fn matchKeybind(server: *Server, raw_mods: u32, sym: u32) bool {
    const mask = cfg.SUPER | cfg.SHIFT | cfg.ALT | cfg.CTRL;
    const mods = raw_mods & mask;

    // VT switching (Ctrl + Alt + F1..F12)
    if (sym >= c.XKB_KEY_XF86Switch_VT_1 and sym <= c.XKB_KEY_XF86Switch_VT_12) {
        if (server.session) |sess| {
            _ = c.wlr_session_change_vt(sess, @intCast(sym - c.XKB_KEY_XF86Switch_VT_1 + 1));
        }
        return true;
    }

    for (cfg.keys) |kb| {
        if (kb.sym != sym) continue;
        if (mods == kb.mod) {
            dispatchAction(server, kb.action);
            return true;
        }
        // In nested mode, allow Alt to act as Super
        if (server.nested and (kb.mod & cfg.SUPER) != 0 and (kb.mod & cfg.ALT) == 0) {
            const alt_mod = (kb.mod & ~cfg.SUPER) | cfg.ALT;
            if (mods == alt_mod) {
                dispatchAction(server, kb.action);
                return true;
            }
        }
    }
    return false;
}

fn onKeyboardKey(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const kbd: *Keyboard = @fieldParentPtr("key", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_keyboard_key_event = @ptrCast(@alignCast(data orelse return));
    const server = kbd.server;

    var handled = false;
    if (ev.state == c.WL_KEYBOARD_KEY_STATE_PRESSED) {
        const keycode = ev.keycode + 8;
        var syms: [*c]const c.xkb_keysym_t = undefined;
        const nsyms = c.xkb_state_key_get_syms(kbd.wlr_keyboard.xkb_state, keycode, &syms);
        const mods = c.wlr_keyboard_get_modifiers(kbd.wlr_keyboard);
        var i: usize = 0;
        while (i < @as(usize, @intCast(@max(0, nsyms)))) : (i += 1) {
            if (matchKeybind(server, mods, syms[i])) {
                handled = true;
                break;
            }
        }
    }

    if (!handled) {
        c.wlr_seat_set_keyboard(server.seat, kbd.wlr_keyboard);
        c.wlr_seat_keyboard_notify_key(server.seat, ev.time_msec, ev.keycode, ev.state);
    }
}

fn onKeyboardDestroy(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const kbd: *Keyboard = @fieldParentPtr("destroy", @as(*c.wl_listener, @ptrCast(listener)));
    c.wl_list_remove(&kbd.modifiers.link);
    c.wl_list_remove(&kbd.key.link);
    c.wl_list_remove(&kbd.destroy.link);
    for (kbd.server.keyboards.items, 0..) |item, idx| {
        if (item == kbd) {
            _ = kbd.server.keyboards.swapRemove(idx);
            break;
        }
    }
    alloc.destroy(kbd);
}

fn beginInteractive(cl: *Client, mode: CursorMode, edges: u32) void {
    if (cl.fullscreen or cl.unmanaged) return;
    const server = cl.server;
    if (!cl.floating) toggleFloat(cl);
    server.grab_client = cl;
    server.cursor_mode = mode;
    server.grab_x = server.cursor.x;
    server.grab_y = server.cursor.y;
    server.grab_box = cl.geom;
    server.resize_edges = if (edges != 0) edges else (c.WLR_EDGE_BOTTOM | c.WLR_EDGE_RIGHT);
}

fn processCursorMotion(server: *Server, time: u32) void {
    if (server.cursor_mode == .move) {
        const cl = server.grab_client orelse return;
        const dx: i32 = @intFromFloat(server.cursor.x - server.grab_x);
        const dy: i32 = @intFromFloat(server.cursor.y - server.grab_y);
        applyClientGeometry(cl, .{
            .x = server.grab_box.x + dx,
            .y = server.grab_box.y + dy,
            .w = server.grab_box.w,
            .h = server.grab_box.h,
        });
        return;
    }
    if (server.cursor_mode == .resize) {
        const cl = server.grab_client orelse return;
        const dx: i32 = @intFromFloat(server.cursor.x - server.grab_x);
        const dy: i32 = @intFromFloat(server.cursor.y - server.grab_y);
        var r = server.grab_box;
        if ((server.resize_edges & c.WLR_EDGE_LEFT) != 0) {
            const nw = @max(120, r.w - dx);
            r.x += r.w - nw;
            r.w = nw;
        } else if ((server.resize_edges & c.WLR_EDGE_RIGHT) != 0) {
            r.w = @max(120, r.w + dx);
        }
        if ((server.resize_edges & c.WLR_EDGE_TOP) != 0) {
            const nh = @max(80, r.h - dy);
            r.y += r.h - nh;
            r.h = nh;
        } else if ((server.resize_edges & c.WLR_EDGE_BOTTOM) != 0) {
            r.h = @max(80, r.h + dy);
        }
        applyClientGeometry(cl, r);
        return;
    }

    var sx: f64 = 0;
    var sy: f64 = 0;
    const hit = sceneDataAt(server, server.cursor.x, server.cursor.y, &sx, &sy);
    if (hit.surface) |surf| {
        if (cfg.focus_follows_mouse) {
            if (hit.data) |sd| {
                if (sd.tag == .client) {
                    const cl: *Client = @ptrCast(@alignCast(sd.ptr));
                    if (!cl.unmanaged and cl != server.focused_client) focusClient(server, cl);
                }
            }
        }
        c.wlr_seat_pointer_notify_enter(server.seat, surf, sx, sy);
        c.wlr_seat_pointer_notify_motion(server.seat, time, sx, sy);
    } else {
        c.wlr_cursor_set_xcursor(server.cursor, server.cursor_mgr, "default");
        c.wlr_seat_pointer_clear_focus(server.seat);
    }
}

fn onCursorMotion(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("cursor_motion", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_pointer_motion_event = @ptrCast(@alignCast(data orelse return));
    c.wlr_cursor_move(server.cursor, &ev.pointer.*.base, ev.delta_x, ev.delta_y);
    processCursorMotion(server, ev.time_msec);
}

fn onCursorMotionAbs(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("cursor_motion_abs", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_pointer_motion_absolute_event = @ptrCast(@alignCast(data orelse return));
    c.wlr_cursor_warp_absolute(server.cursor, &ev.pointer.*.base, ev.x, ev.y);
    processCursorMotion(server, ev.time_msec);
}

fn superPressed(server: *Server) bool {
    const kbd = c.wlr_seat_get_keyboard(server.seat) orelse return false;
    const mods = c.wlr_keyboard_get_modifiers(kbd);
    if ((mods & cfg.SUPER) != 0) return true;
    if (server.nested and (mods & cfg.ALT) != 0) return true;
    return false;
}

fn onCursorButton(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("cursor_button", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_pointer_button_event = @ptrCast(@alignCast(data orelse return));

    if (ev.state == c.WL_POINTER_BUTTON_STATE_RELEASED) {
        if (server.cursor_mode != .passthrough) {
            server.cursor_mode = .passthrough;
            server.grab_client = null;
            return;
        }
    } else {
        var sx: f64 = 0;
        var sy: f64 = 0;
        const hit = sceneDataAt(server, server.cursor.x, server.cursor.y, &sx, &sy);
        if (hit.data) |sd| {
            switch (sd.tag) {
                .client => {
                    const cl: *Client = @ptrCast(@alignCast(sd.ptr));
                    if (!cl.unmanaged) {
                        focusClient(server, cl);
                        if (superPressed(server)) {
                            if (ev.button == 272) {
                                beginInteractive(cl, .move, 0);
                                return;
                            } else if (ev.button == 273) {
                                beginInteractive(cl, .resize, c.WLR_EDGE_BOTTOM | c.WLR_EDGE_RIGHT);
                                return;
                            }
                        }
                    }
                },
                .layer => {
                    const ls: *LayerSurface = @ptrCast(@alignCast(sd.ptr));
                    if (ls.wlr_layer.current.keyboard_interactive == c.ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_ON_DEMAND) {
                        focusLayer(server, ls);
                    }
                },
            }
        }
    }

    _ = c.wlr_seat_pointer_notify_button(server.seat, ev.time_msec, ev.button, ev.state);
}

fn onCursorAxis(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("cursor_axis", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_pointer_axis_event = @ptrCast(@alignCast(data orelse return));

    if (superPressed(server) and ev.orientation == c.WL_POINTER_AXIS_VERTICAL_SCROLL and ev.delta != 0) {
        if (monitorAtCursor(server)) |mon| {
            const next = if (ev.delta > 0)
                (mon.active_ws + 1) % cfg.workspace_count
            else
                (mon.active_ws + cfg.workspace_count - 1) % cfg.workspace_count;
            switchWorkspace(mon, next);
            return;
        }
    }

    c.wlr_seat_pointer_notify_axis(
        server.seat,
        ev.time_msec,
        ev.orientation,
        ev.delta,
        ev.delta_discrete,
        ev.source,
        ev.relative_direction,
    );
}

fn onCursorFrame(listener: [*c]c.wl_listener, _: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("cursor_frame", @as(*c.wl_listener, @ptrCast(listener)));
    c.wlr_seat_pointer_notify_frame(server.seat);
}

fn onRequestCursor(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("request_cursor", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_seat_pointer_request_set_cursor_event = @ptrCast(@alignCast(data orelse return));
    if (server.seat.pointer_state.focused_client == ev.seat_client) {
        c.wlr_cursor_set_surface(server.cursor, ev.surface, ev.hotspot_x, ev.hotspot_y);
    }
}

fn onRequestSetSelection(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("request_set_selection", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_seat_request_set_selection_event = @ptrCast(@alignCast(data orelse return));
    c.wlr_seat_set_selection(server.seat, ev.source, ev.serial);
}

fn onRequestSetPrimary(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("request_set_primary", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_seat_request_set_primary_selection_event = @ptrCast(@alignCast(data orelse return));
    c.wlr_seat_set_primary_selection(server.seat, ev.source, ev.serial);
}

fn onRequestCursorShape(listener: [*c]c.wl_listener, data: ?*anyopaque) callconv(.c) void {
    const server: *Server = @fieldParentPtr("request_cursor_shape", @as(*c.wl_listener, @ptrCast(listener)));
    const ev: *c.wlr_cursor_shape_manager_v1_request_set_shape_event = @ptrCast(@alignCast(data orelse return));
    if (server.seat.pointer_state.focused_client == ev.seat_client) {
        c.wlr_cursor_set_xcursor(server.cursor, server.cursor_mgr, c.wlr_cursor_shape_v1_name(ev.shape));
    }
}

// ============================================================================
// Entry Point
// ============================================================================

pub fn main() !void {
    c.wlr_log_init(c.WLR_ERROR, null);
    _ = c.signal(c.SIGCHLD, sigchldHandler);
    _ = c.signal(c.SIGPIPE, c.SIG_IGN);
    cfg.load(alloc);

    const nested = (c.getenv("WAYLAND_DISPLAY") != null or c.getenv("DISPLAY") != null);

    const display = c.wl_display_create() orelse return error.DisplayCreateFailed;
    defer c.wl_display_destroy(display);

    const event_loop = c.wl_display_get_event_loop(display) orelse return error.EventLoopFailed;
    var session: ?*c.wlr_session = null;
    const backend = c.wlr_backend_autocreate(event_loop, @ptrCast(&session)) orelse return error.BackendFailed;
    const renderer = c.wlr_renderer_autocreate(backend) orelse return error.RendererFailed;
    _ = c.wlr_renderer_init_wl_shm(renderer, display);
    const wlr_alloc = c.wlr_allocator_autocreate(backend, renderer) orelse return error.AllocatorFailed;

    const compositor = c.wlr_compositor_create(display, 5, renderer) orelse return error.CompositorFailed;
    _ = c.wlr_subcompositor_create(display);
    _ = c.wlr_data_device_manager_create(display);
    _ = c.wlr_data_control_manager_v1_create(display);
    _ = c.wlr_primary_selection_v1_device_manager_create(display);
    _ = c.wlr_screencopy_manager_v1_create(display);
    _ = c.wlr_viewporter_create(display);
    _ = c.wlr_single_pixel_buffer_manager_v1_create(display);
    _ = c.wlr_fractional_scale_manager_v1_create(display, 1);

    const output_layout = c.wlr_output_layout_create(display) orelse return error.OutputLayoutFailed;
    _ = c.wlr_xdg_output_manager_v1_create(display, output_layout);
    const scene = c.wlr_scene_create() orelse return error.SceneFailed;
    const scene_layout = c.wlr_scene_attach_output_layout(scene, output_layout) orelse return error.SceneLayoutFailed;

    if (c.wlr_renderer_get_texture_formats(renderer, c.WLR_BUFFER_CAP_DMABUF) != null) {
        if (c.wlr_linux_dmabuf_v1_create_with_renderer(display, 4, renderer)) |dmabuf| {
            c.wlr_scene_set_linux_dmabuf_v1(scene, dmabuf);
        }
    }
    const drm_fd = c.wlr_renderer_get_drm_fd(renderer);
    if (drm_fd >= 0 and renderer.*.features.timeline and backend.*.features.timeline) {
        _ = c.wlr_linux_drm_syncobj_manager_v1_create(display, 1, drm_fd);
    }

    var layers: [7]*c.wlr_scene_tree = undefined;
    for (0..7) |i| layers[i] = c.wlr_scene_tree_create(&scene.*.tree) orelse return error.SceneTreeFailed;

    const cursor = c.wlr_cursor_create() orelse return error.CursorFailed;
    c.wlr_cursor_attach_output_layout(cursor, output_layout);
    const cursor_mgr = c.wlr_xcursor_manager_create(null, 24) orelse return error.XcursorFailed;

    const server = try alloc.create(Server);
    server.* = .{
        .display = display,
        .event_loop = event_loop,
        .backend = backend,
        .session = session,
        .renderer = renderer,
        .allocator = wlr_alloc,
        .compositor = compositor,
        .scene = scene,
        .scene_layout = scene_layout,
        .output_layout = output_layout,
        .layers = layers,
        .xdg_shell = c.wlr_xdg_shell_create(display, 3) orelse return error.XdgShellFailed,
        .layer_shell = c.wlr_layer_shell_v1_create(display, 4) orelse return error.LayerShellFailed,
        .ext_ws_mgr = c.wlr_ext_workspace_manager_v1_create(display, 1) orelse return error.ExtWsFailed,
        .foreign_mgr = c.wlr_foreign_toplevel_manager_v1_create(display) orelse return error.ForeignFailed,
        .xdg_decor_mgr = c.wlr_xdg_decoration_manager_v1_create(display) orelse return error.XdgDecorFailed,
        .cursor_shape_mgr = c.wlr_cursor_shape_manager_v1_create(display, 1) orelse return error.CursorShapeFailed,
        .activation = c.wlr_xdg_activation_v1_create(display) orelse return error.ActivationFailed,
        .seat = c.wlr_seat_create(display, "seat0") orelse return error.SeatFailed,
        .cursor = cursor,
        .cursor_mgr = cursor_mgr,
        .nested = nested,
    };

    addListener(&backend.*.events.new_output, &server.new_output, onNewOutput);
    addListener(&output_layout.*.events.change, &server.layout_change, onLayoutChange);
    addListener(&server.xdg_shell.events.new_toplevel, &server.new_xdg_toplevel, onNewXdgToplevel);
    addListener(&server.xdg_shell.events.new_popup, &server.new_xdg_popup, onNewXdgPopup);
    addListener(&server.layer_shell.events.new_surface, &server.new_layer_surface, onNewLayerSurface);
    addListener(&server.xdg_decor_mgr.events.new_toplevel_decoration, &server.new_xdg_decor, onNewXdgDecor);
    addListener(&server.activation.events.request_activate, &server.request_activate, onRequestActivate);
    addListener(&server.ext_ws_mgr.events.commit, &server.ext_ws_commit, onExtWorkspaceCommit);

    addListener(&backend.*.events.new_input, &server.new_input, onNewInput);
    addListener(&cursor.*.events.motion, &server.cursor_motion, onCursorMotion);
    addListener(&cursor.*.events.motion_absolute, &server.cursor_motion_abs, onCursorMotionAbs);
    addListener(&cursor.*.events.button, &server.cursor_button, onCursorButton);
    addListener(&cursor.*.events.axis, &server.cursor_axis, onCursorAxis);
    addListener(&cursor.*.events.frame, &server.cursor_frame, onCursorFrame);
    addListener(&server.seat.events.request_set_cursor, &server.request_cursor, onRequestCursor);
    addListener(&server.seat.events.request_set_selection, &server.request_set_selection, onRequestSetSelection);
    addListener(&server.seat.events.request_set_primary_selection, &server.request_set_primary, onRequestSetPrimary);
    addListener(&server.cursor_shape_mgr.events.request_set_shape, &server.request_cursor_shape, onRequestCursorShape);

    if (cfg.enable_xwayland) {
        if (c.wlr_xwayland_create(display, compositor, true)) |xwl| {
            server.xwayland = xwl;
            addListener(&xwl.*.events.ready, &server.xwayland_ready, onXwaylandReady);
            addListener(&xwl.*.events.new_surface, &server.new_xwayland_surface, onNewXwaylandSurface);
            _ = c.setenv("DISPLAY", xwl.*.display_name, 1);
        }
    } else {
        _ = c.unsetenv("DISPLAY");
    }

    const socket = c.wl_display_add_socket_auto(display) orelse return error.SocketFailed;
    if (!c.wlr_backend_start(backend)) return error.BackendStartFailed;

    _ = c.setenv("WAYLAND_DISPLAY", socket, 1);
    for (cfg.env) |kv| _ = c.setenv(kv.key.ptr, kv.val.ptr, 1);
    for (cfg.exec_once) |cmd| spawnCommand(cmd);

    c.wl_display_run(display);

    if (server.xwayland) |xwl| c.wlr_xwayland_destroy(xwl);
    c.wl_display_destroy_clients(display);
    c.wlr_scene_node_destroy(&scene.*.tree.node);
    c.wlr_xcursor_manager_destroy(cursor_mgr);
    c.wlr_cursor_destroy(cursor);
    c.wlr_allocator_destroy(wlr_alloc);
    c.wlr_renderer_destroy(renderer);
    c.wlr_backend_destroy(backend);
}
