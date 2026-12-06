// ============================================================================
// ezwm configuration (compile-time defaults + ~/.config/ezwm/ezwm.conf)
// ============================================================================

const std = @import("std");
const c = @import("c");
const dwindle = @import("dwindle.zig");

pub const Dir = dwindle.Dir;

pub const SUPER: u32 = c.WLR_MODIFIER_LOGO;
pub const SHIFT: u32 = c.WLR_MODIFIER_SHIFT;
pub const ALT: u32 = c.WLR_MODIFIER_ALT;
pub const CTRL: u32 = c.WLR_MODIFIER_CTRL;

pub const EnvVar = struct { key: [:0]const u8, val: [:0]const u8 };

pub const MonitorRule = struct {
    name: []const u8,
    width: i32 = 0,
    height: i32 = 0,
    hz: i32 = 0,
    pos: ?[2]i32 = null,
    scale: f32 = 1.0,
};

pub const WindowRule = struct {
    app_id: ?[]const u8 = null,
    title: ?[]const u8 = null,
    floating: bool = false,
    workspace: ?usize = null,
    size: ?[2]i32 = null,
};

pub const Action = union(enum) {
    spawn: [:0]const u8,
    close,
    fullscreen,
    toggle_float,
    toggle_split,
    focus_dir: Dir,
    swap_dir: Dir,
    workspace: usize,
    move_to_workspace: usize,
    quit,
};

pub const KeyBind = struct {
    mod: u32,
    sym: u32,
    action: Action,
};

// Runtime-overridable settings (defaults match ~/.config/ezwm/ezwm.conf)
pub var gaps_in: i32 = 5;
pub var gaps_out: i32 = 10;
pub var border_px: i32 = 2;
pub var active_border: [4]f32 = hex("#aaadad");
pub var inactive_border: [4]f32 = hex("#595959aa");
pub var background: [4]f32 = hex("#11111b");

pub const workspace_count: usize = 10;
pub var focus_follows_mouse: bool = true;
pub var enable_xwayland: bool = true;
pub var default_split_ratio: f32 = 0.5;

pub var kb_layout: [:0]const u8 = "us";
pub var kb_variant: [:0]const u8 = "";
pub var kb_options: [:0]const u8 = "";
pub var repeat_rate: i32 = 40;
pub var repeat_delay: i32 = 250;

pub var mouse_sensitivity: f64 = 0.0;
pub var mouse_accel_flat: bool = true;
pub var mouse_natural_scroll: bool = false;

pub var touchpad_tap_to_click: bool = true;
pub var touchpad_natural_scroll: bool = true;
pub var touchpad_clickfinger: bool = true;
pub var touchpad_disable_while_typing: bool = false;

pub const env = [_]EnvVar{
    .{ .key = "XCURSOR_SIZE", .val = "24" },
    .{ .key = "GDK_BACKEND", .val = "wayland,x11,*" },
    .{ .key = "QT_QPA_PLATFORM", .val = "wayland;xcb" },
    .{ .key = "QT_QPA_PLATFORMTHEME", .val = "gtk3" },
    .{ .key = "MOZ_ENABLE_WAYLAND", .val = "1" },
    .{ .key = "ELECTRON_OZONE_PLATFORM_HINT", .val = "wayland" },
    .{ .key = "OZONE_PLATFORM", .val = "wayland" },
    .{ .key = "XDG_SESSION_TYPE", .val = "wayland" },
    .{ .key = "XDG_CURRENT_DESKTOP", .val = "ezwm" },
    .{ .key = "XDG_SESSION_DESKTOP", .val = "ezwm" },
};

const default_exec_once = [_][:0]const u8{
    "noctalia",
};

const default_monitors = [_]MonitorRule{
    .{ .name = "HDMI-A-1", .width = 1920, .height = 1080, .hz = 100, .pos = .{ 0, 0 }, .scale = 1.0 },
};

const default_rules = [_]WindowRule{
    .{ .app_id = "org.pulseaudio.pavucontrol", .floating = true, .size = .{ 900, 600 } },
    .{ .app_id = "localsend", .floating = true, .size = .{ 900, 600 } },
    .{ .app_id = "org.gnome.baobab", .floating = true, .size = .{ 900, 600 } },
};

const default_keys = [_]KeyBind{
    bind(SUPER, c.XKB_KEY_Return, spawn("foot")),
    bind(SUPER, c.XKB_KEY_e, spawn("luciole")),
    bind(SUPER | SHIFT, c.XKB_KEY_B, spawn("brave-origin")),
    bind(SUPER | SHIFT | ALT, c.XKB_KEY_B, spawn("brave-origin --incognito")),
    bind(SUPER, c.XKB_KEY_space, spawn("noctalia msg panel-toggle launcher")),

    bind(SUPER, c.XKB_KEY_q, .close),
    bind(SUPER, c.XKB_KEY_f, .fullscreen),
    bind(SUPER, c.XKB_KEY_t, .toggle_float),
    bind(SUPER, c.XKB_KEY_j, .toggle_split),
    bind(SUPER | SHIFT, c.XKB_KEY_E, .quit),

    bind(SUPER, c.XKB_KEY_Left, .{ .focus_dir = .left }),
    bind(SUPER, c.XKB_KEY_Right, .{ .focus_dir = .right }),
    bind(SUPER, c.XKB_KEY_Up, .{ .focus_dir = .up }),
    bind(SUPER, c.XKB_KEY_Down, .{ .focus_dir = .down }),

    bind(SUPER | SHIFT, c.XKB_KEY_Left, .{ .swap_dir = .left }),
    bind(SUPER | SHIFT, c.XKB_KEY_Right, .{ .swap_dir = .right }),
    bind(SUPER | SHIFT, c.XKB_KEY_Up, .{ .swap_dir = .up }),
    bind(SUPER | SHIFT, c.XKB_KEY_Down, .{ .swap_dir = .down }),

    bind(SUPER, c.XKB_KEY_1, .{ .workspace = 0 }),
    bind(SUPER, c.XKB_KEY_2, .{ .workspace = 1 }),
    bind(SUPER, c.XKB_KEY_3, .{ .workspace = 2 }),
    bind(SUPER, c.XKB_KEY_4, .{ .workspace = 3 }),
    bind(SUPER, c.XKB_KEY_5, .{ .workspace = 4 }),
    bind(SUPER, c.XKB_KEY_6, .{ .workspace = 5 }),
    bind(SUPER, c.XKB_KEY_7, .{ .workspace = 6 }),
    bind(SUPER, c.XKB_KEY_8, .{ .workspace = 7 }),
    bind(SUPER, c.XKB_KEY_9, .{ .workspace = 8 }),
    bind(SUPER, c.XKB_KEY_0, .{ .workspace = 9 }),

    bind(SUPER | SHIFT, c.XKB_KEY_exclam, .{ .move_to_workspace = 0 }),
    bind(SUPER | SHIFT, c.XKB_KEY_at, .{ .move_to_workspace = 1 }),
    bind(SUPER | SHIFT, c.XKB_KEY_numbersign, .{ .move_to_workspace = 2 }),
    bind(SUPER | SHIFT, c.XKB_KEY_dollar, .{ .move_to_workspace = 3 }),
    bind(SUPER | SHIFT, c.XKB_KEY_percent, .{ .move_to_workspace = 4 }),
    bind(SUPER | SHIFT, c.XKB_KEY_asciicircum, .{ .move_to_workspace = 5 }),
    bind(SUPER | SHIFT, c.XKB_KEY_ampersand, .{ .move_to_workspace = 6 }),
    bind(SUPER | SHIFT, c.XKB_KEY_asterisk, .{ .move_to_workspace = 7 }),
    bind(SUPER | SHIFT, c.XKB_KEY_parenleft, .{ .move_to_workspace = 8 }),
    bind(SUPER | SHIFT, c.XKB_KEY_parenright, .{ .move_to_workspace = 9 }),
};

pub var exec_once: []const [:0]const u8 = &default_exec_once;
pub var monitors: []const MonitorRule = &default_monitors;
pub var rules: []const WindowRule = &default_rules;
pub var keys: []const KeyBind = &default_keys;

const default_conf_text =
    \\# ezwm configuration (~/.config/ezwm/ezwm.conf)
    \\# Restart ezwm after editing.
    \\
    \\# Startup
    \\exec_once = noctalia
    \\
    \\# Appearance & layout
    \\gaps_in = 5
    \\gaps_out = 10
    \\border_px = 2
    \\active_border = #aaadad
    \\inactive_border = #595959aa
    \\background = #11111b
    \\focus_follows_mouse = true
    \\enable_xwayland = true
    \\default_split_ratio = 0.5
    \\
    \\# Input
    \\kb_layout = us
    \\repeat_rate = 40
    \\repeat_delay = 250
    \\mouse_sensitivity = 0.0
    \\mouse_accel_flat = true
    \\mouse_natural_scroll = false
    \\touchpad_tap_to_click = true
    \\touchpad_natural_scroll = true
    \\touchpad_clickfinger = true
    \\touchpad_disable_while_typing = false
    \\
    \\# Monitors: name, WxH@Hz, XxY (or auto), scale
    \\monitor = HDMI-A-1, 1920x1080@100, 0x0, 1.0
    \\
    \\# Window rules: app_id, float|tile, WxH (or auto)
    \\rule = org.pulseaudio.pavucontrol, float, 900x600
    \\rule = localsend, float, 900x600
    \\rule = org.gnome.baobab, float, 900x600
    \\
    \\# Keybindings: MODS + KEY, action
    \\bind = SUPER + Return, exec foot
    \\bind = SUPER + e, exec luciole
    \\bind = SUPER + SHIFT + B, exec brave-origin
    \\bind = SUPER + SHIFT + ALT + B, exec brave-origin --incognito
    \\bind = SUPER + space, exec noctalia msg panel-toggle launcher
    \\
    \\bind = SUPER + q, close
    \\bind = SUPER + f, fullscreen
    \\bind = SUPER + t, toggle_float
    \\bind = SUPER + j, toggle_split
    \\bind = SUPER + SHIFT + E, quit
    \\
    \\bind = SUPER + Left, focus left
    \\bind = SUPER + Right, focus right
    \\bind = SUPER + Up, focus up
    \\bind = SUPER + Down, focus down
    \\
    \\bind = SUPER + SHIFT + Left, swap left
    \\bind = SUPER + SHIFT + Right, swap right
    \\bind = SUPER + SHIFT + Up, swap up
    \\bind = SUPER + SHIFT + Down, swap down
    \\
    \\bind = SUPER + 1, workspace 1
    \\bind = SUPER + 2, workspace 2
    \\bind = SUPER + 3, workspace 3
    \\bind = SUPER + 4, workspace 4
    \\bind = SUPER + 5, workspace 5
    \\bind = SUPER + 6, workspace 6
    \\bind = SUPER + 7, workspace 7
    \\bind = SUPER + 8, workspace 8
    \\bind = SUPER + 9, workspace 9
    \\bind = SUPER + 0, workspace 10
    \\
    \\bind = SUPER + SHIFT + exclam, move_to_workspace 1
    \\bind = SUPER + SHIFT + at, move_to_workspace 2
    \\bind = SUPER + SHIFT + numbersign, move_to_workspace 3
    \\bind = SUPER + SHIFT + dollar, move_to_workspace 4
    \\bind = SUPER + SHIFT + percent, move_to_workspace 5
    \\bind = SUPER + SHIFT + asciicircum, move_to_workspace 6
    \\bind = SUPER + SHIFT + ampersand, move_to_workspace 7
    \\bind = SUPER + SHIFT + asterisk, move_to_workspace 8
    \\bind = SUPER + SHIFT + parenleft, move_to_workspace 9
    \\bind = SUPER + SHIFT + parenright, move_to_workspace 10
    \\
;

fn bind(mod: u32, sym: u32, action: Action) KeyBind {
    return .{ .mod = mod, .sym = sym, .action = action };
}

fn spawn(cmd: [:0]const u8) Action {
    return .{ .spawn = cmd };
}

fn hexNibbleRuntime(ch: u8) ?u8 {
    return switch (ch) {
        '0'...'9' => ch - '0',
        'a'...'f' => ch - 'a' + 10,
        'A'...'F' => ch - 'A' + 10,
        else => null,
    };
}

fn parseHexRuntime(s: []const u8) ?[4]f32 {
    const raw = if (s.len > 0 and s[0] == '#') s[1..] else s;
    if (raw.len != 6 and raw.len != 8) return null;
    const r = ((hexNibbleRuntime(raw[0]) orelse return null) << 4) | (hexNibbleRuntime(raw[1]) orelse return null);
    const g = ((hexNibbleRuntime(raw[2]) orelse return null) << 4) | (hexNibbleRuntime(raw[3]) orelse return null);
    const b = ((hexNibbleRuntime(raw[4]) orelse return null) << 4) | (hexNibbleRuntime(raw[5]) orelse return null);
    const a: u8 = if (raw.len == 8)
        ((hexNibbleRuntime(raw[6]) orelse return null) << 4) | (hexNibbleRuntime(raw[7]) orelse return null)
    else
        0xff;
    return .{
        @as(f32, @floatFromInt(r)) / 255.0,
        @as(f32, @floatFromInt(g)) / 255.0,
        @as(f32, @floatFromInt(b)) / 255.0,
        @as(f32, @floatFromInt(a)) / 255.0,
    };
}

pub fn hex(comptime s: []const u8) [4]f32 {
    return parseHexRuntime(s) orelse @compileError("expected #RRGGBB or #RRGGBBAA");
}

fn parseBool(s: []const u8) ?bool {
    if (std.mem.eql(u8, s, "true") or std.mem.eql(u8, s, "1") or std.mem.eql(u8, s, "yes")) return true;
    if (std.mem.eql(u8, s, "false") or std.mem.eql(u8, s, "0") or std.mem.eql(u8, s, "no")) return false;
    return null;
}

fn dupeZ(alloc: std.mem.Allocator, s: []const u8) ![:0]u8 {
    const out = try alloc.allocSentinel(u8, s.len, 0);
    @memcpy(out, s);
    return out;
}

fn trim(s: []const u8) []const u8 {
    return std.mem.trim(u8, s, " \t\r\n");
}

fn parseMonitorLine(alloc: std.mem.Allocator, val: []const u8) ?MonitorRule {
    var it = std.mem.splitScalar(u8, val, ',');
    const name = trim(it.next() orelse return null);
    if (name.len == 0) return null;
    var mr = MonitorRule{ .name = alloc.dupe(u8, name) catch return null };

    if (it.next()) |mode_raw| {
        const mode = trim(mode_raw);
        if (!std.mem.eql(u8, mode, "auto") and mode.len > 0) {
            var at_it = std.mem.splitScalar(u8, mode, '@');
            const wh = trim(at_it.next() orelse "");
            if (at_it.next()) |hz_s| mr.hz = std.fmt.parseInt(i32, trim(hz_s), 10) catch 0;
            var x_it = std.mem.splitScalar(u8, wh, 'x');
            mr.width = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch 0;
            mr.height = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch 0;
        }
    }
    if (it.next()) |pos_raw| {
        const pos = trim(pos_raw);
        if (!std.mem.eql(u8, pos, "auto") and pos.len > 0) {
            var x_it = std.mem.splitScalar(u8, pos, 'x');
            const px = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch null;
            const py = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch null;
            if (px != null and py != null) mr.pos = .{ px.?, py.? };
        }
    }
    if (it.next()) |scale_raw| {
        mr.scale = std.fmt.parseFloat(f32, trim(scale_raw)) catch 1.0;
    }
    return mr;
}

fn parseRuleLine(alloc: std.mem.Allocator, val: []const u8) ?WindowRule {
    var it = std.mem.splitScalar(u8, val, ',');
    const aid = trim(it.next() orelse return null);
    if (aid.len == 0) return null;
    var wr = WindowRule{ .app_id = alloc.dupe(u8, aid) catch return null };
    if (it.next()) |mode_raw| {
        wr.floating = std.mem.eql(u8, trim(mode_raw), "float");
    }
    if (it.next()) |sz_raw| {
        const sz = trim(sz_raw);
        if (!std.mem.eql(u8, sz, "auto") and sz.len > 0) {
            var x_it = std.mem.splitScalar(u8, sz, 'x');
            const w = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch 0;
            const h = std.fmt.parseInt(i32, trim(x_it.next() orelse ""), 10) catch 0;
            if (w > 0 and h > 0) wr.size = .{ w, h };
        }
    }
    return wr;
}

fn parseBindLine(alloc: std.mem.Allocator, val: []const u8) ?KeyBind {
    const comma = std.mem.indexOfScalar(u8, val, ',') orelse return null;
    const lhs = trim(val[0..comma]);
    const rhs = trim(val[comma + 1 ..]);
    if (lhs.len == 0 or rhs.len == 0) return null;

    var mods: u32 = 0;
    var key_name: []const u8 = "";
    var parts = std.mem.splitScalar(u8, lhs, '+');
    while (parts.next()) |raw_p| {
        const p = trim(raw_p);
        if (std.ascii.eqlIgnoreCase(p, "SUPER") or std.ascii.eqlIgnoreCase(p, "LOGO") or std.ascii.eqlIgnoreCase(p, "MOD4")) {
            mods |= SUPER;
        } else if (std.ascii.eqlIgnoreCase(p, "SHIFT")) {
            mods |= SHIFT;
        } else if (std.ascii.eqlIgnoreCase(p, "ALT") or std.ascii.eqlIgnoreCase(p, "MOD1")) {
            mods |= ALT;
        } else if (std.ascii.eqlIgnoreCase(p, "CTRL") or std.ascii.eqlIgnoreCase(p, "CONTROL")) {
            mods |= CTRL;
        } else {
            key_name = p;
        }
    }
    if (key_name.len == 0) return null;
    const key_z = dupeZ(alloc, key_name) catch return null;
    defer alloc.free(key_z);
    const sym = c.xkb_keysym_from_name(key_z.ptr, c.XKB_KEYSYM_NO_FLAGS);
    if (sym == c.XKB_KEY_NoSymbol) return null;

    const action: Action = if (std.mem.startsWith(u8, rhs, "exec ")) blk: {
        const cmd = trim(rhs[5..]);
        break :blk .{ .spawn = dupeZ(alloc, cmd) catch return null };
    } else if (std.mem.eql(u8, rhs, "close"))
        .close
    else if (std.mem.eql(u8, rhs, "fullscreen"))
        .fullscreen
    else if (std.mem.eql(u8, rhs, "toggle_float"))
        .toggle_float
    else if (std.mem.eql(u8, rhs, "toggle_split"))
        .toggle_split
    else if (std.mem.eql(u8, rhs, "quit"))
        .quit
    else if (std.mem.startsWith(u8, rhs, "focus ")) blk: {
        const d = trim(rhs[6..]);
        if (std.mem.eql(u8, d, "left")) break :blk .{ .focus_dir = .left };
        if (std.mem.eql(u8, d, "right")) break :blk .{ .focus_dir = .right };
        if (std.mem.eql(u8, d, "up")) break :blk .{ .focus_dir = .up };
        if (std.mem.eql(u8, d, "down")) break :blk .{ .focus_dir = .down };
        return null;
    } else if (std.mem.startsWith(u8, rhs, "swap ")) blk: {
        const d = trim(rhs[5..]);
        if (std.mem.eql(u8, d, "left")) break :blk .{ .swap_dir = .left };
        if (std.mem.eql(u8, d, "right")) break :blk .{ .swap_dir = .right };
        if (std.mem.eql(u8, d, "up")) break :blk .{ .swap_dir = .up };
        if (std.mem.eql(u8, d, "down")) break :blk .{ .swap_dir = .down };
        return null;
    } else if (std.mem.startsWith(u8, rhs, "workspace ")) blk: {
        const n = std.fmt.parseInt(usize, trim(rhs[10..]), 10) catch return null;
        if (n < 1 or n > workspace_count) return null;
        break :blk .{ .workspace = n - 1 };
    } else if (std.mem.startsWith(u8, rhs, "move_to_workspace ")) blk: {
        const n = std.fmt.parseInt(usize, trim(rhs[18..]), 10) catch return null;
        if (n < 1 or n > workspace_count) return null;
        break :blk .{ .move_to_workspace = n - 1 };
    } else return null;

    return .{ .mod = mods, .sym = sym, .action = action };
}

/// Auto-create ~/.config/ezwm/ezwm.conf if missing, then load overrides.
pub fn load(alloc: std.mem.Allocator) void {
    const dir_z: [:0]u8 = blk: {
        if (c.getenv("XDG_CONFIG_HOME")) |xdg| {
            const s = std.mem.span(xdg);
            if (s.len > 0) break :blk std.fmt.allocPrintSentinel(alloc, "{s}/ezwm", .{s}, 0) catch return;
        }
        if (c.getenv("HOME")) |home| {
            const s = std.mem.span(home);
            if (s.len > 0) {
                const cfg_root = std.fmt.allocPrintSentinel(alloc, "{s}/.config", .{s}, 0) catch return;
                defer alloc.free(cfg_root);
                _ = c.mkdir(cfg_root.ptr, 0o755);
                break :blk std.fmt.allocPrintSentinel(alloc, "{s}/.config/ezwm", .{s}, 0) catch return;
            }
        }
        return;
    };
    defer alloc.free(dir_z);

    _ = c.mkdir(dir_z.ptr, 0o755);
    const path_z = std.fmt.allocPrintSentinel(alloc, "{s}/ezwm.conf", .{dir_z}, 0) catch return;
    defer alloc.free(path_z);

    // Auto-generate default config if it does not exist yet
    if (c.access(path_z.ptr, c.F_OK) != 0) {
        if (c.fopen(path_z.ptr, "w")) |fp| {
            _ = c.fwrite(default_conf_text.ptr, 1, default_conf_text.len, fp);
            _ = c.fclose(fp);
        }
        return;
    }

    const fp = c.fopen(path_z.ptr, "r") orelse return;
    defer _ = c.fclose(fp);
    if (c.fseek(fp, 0, c.SEEK_END) != 0) return;
    const fsize = c.ftell(fp);
    if (fsize <= 0 or fsize > 1024 * 1024) return;
    _ = c.fseek(fp, 0, c.SEEK_SET);

    const buf = alloc.alloc(u8, @intCast(fsize)) catch return;
    defer alloc.free(buf);
    const nread = c.fread(buf.ptr, 1, buf.len, fp);
    const text = buf[0..nread];

    var new_exec: std.ArrayList([:0]const u8) = .empty;
    var new_mons: std.ArrayList(MonitorRule) = .empty;
    var new_rules: std.ArrayList(WindowRule) = .empty;
    var new_keys: std.ArrayList(KeyBind) = .empty;

    var lines = std.mem.splitScalar(u8, text, '\n');
    while (lines.next()) |raw_line| {
        const line = trim(raw_line);
        if (line.len == 0 or line[0] == '#') continue;
        const eq = std.mem.indexOfScalar(u8, line, '=') orelse continue;
        const key = trim(line[0..eq]);
        const val = trim(line[eq + 1 ..]);

        if (std.mem.eql(u8, key, "gaps_in")) {
            gaps_in = std.fmt.parseInt(i32, val, 10) catch gaps_in;
        } else if (std.mem.eql(u8, key, "gaps_out")) {
            gaps_out = std.fmt.parseInt(i32, val, 10) catch gaps_out;
        } else if (std.mem.eql(u8, key, "border_px")) {
            border_px = std.fmt.parseInt(i32, val, 10) catch border_px;
        } else if (std.mem.eql(u8, key, "active_border")) {
            if (parseHexRuntime(val)) |col| active_border = col;
        } else if (std.mem.eql(u8, key, "inactive_border")) {
            if (parseHexRuntime(val)) |col| inactive_border = col;
        } else if (std.mem.eql(u8, key, "background")) {
            if (parseHexRuntime(val)) |col| background = col;
        } else if (std.mem.eql(u8, key, "focus_follows_mouse")) {
            if (parseBool(val)) |b| focus_follows_mouse = b;
        } else if (std.mem.eql(u8, key, "enable_xwayland")) {
            if (parseBool(val)) |b| enable_xwayland = b;
        } else if (std.mem.eql(u8, key, "default_split_ratio")) {
            default_split_ratio = std.fmt.parseFloat(f32, val) catch default_split_ratio;
        } else if (std.mem.eql(u8, key, "kb_layout")) {
            kb_layout = dupeZ(alloc, val) catch kb_layout;
        } else if (std.mem.eql(u8, key, "kb_variant")) {
            kb_variant = dupeZ(alloc, val) catch kb_variant;
        } else if (std.mem.eql(u8, key, "kb_options")) {
            kb_options = dupeZ(alloc, val) catch kb_options;
        } else if (std.mem.eql(u8, key, "repeat_rate")) {
            repeat_rate = std.fmt.parseInt(i32, val, 10) catch repeat_rate;
        } else if (std.mem.eql(u8, key, "repeat_delay")) {
            repeat_delay = std.fmt.parseInt(i32, val, 10) catch repeat_delay;
        } else if (std.mem.eql(u8, key, "mouse_sensitivity")) {
            mouse_sensitivity = std.fmt.parseFloat(f64, val) catch mouse_sensitivity;
        } else if (std.mem.eql(u8, key, "mouse_accel_flat")) {
            if (parseBool(val)) |b| mouse_accel_flat = b;
        } else if (std.mem.eql(u8, key, "mouse_natural_scroll")) {
            if (parseBool(val)) |b| mouse_natural_scroll = b;
        } else if (std.mem.eql(u8, key, "touchpad_tap_to_click")) {
            if (parseBool(val)) |b| touchpad_tap_to_click = b;
        } else if (std.mem.eql(u8, key, "touchpad_natural_scroll")) {
            if (parseBool(val)) |b| touchpad_natural_scroll = b;
        } else if (std.mem.eql(u8, key, "touchpad_clickfinger")) {
            if (parseBool(val)) |b| touchpad_clickfinger = b;
        } else if (std.mem.eql(u8, key, "touchpad_disable_while_typing")) {
            if (parseBool(val)) |b| touchpad_disable_while_typing = b;
        } else if (std.mem.eql(u8, key, "exec_once")) {
            if (val.len > 0) new_exec.append(alloc, dupeZ(alloc, val) catch continue) catch {};
        } else if (std.mem.eql(u8, key, "monitor")) {
            if (parseMonitorLine(alloc, val)) |mr| new_mons.append(alloc, mr) catch {};
        } else if (std.mem.eql(u8, key, "rule")) {
            if (parseRuleLine(alloc, val)) |wr| new_rules.append(alloc, wr) catch {};
        } else if (std.mem.eql(u8, key, "bind")) {
            if (parseBindLine(alloc, val)) |kb| new_keys.append(alloc, kb) catch {};
        }
    }

    exec_once = new_exec.items;
    if (new_mons.items.len > 0) monitors = new_mons.items;
    if (new_rules.items.len > 0) rules = new_rules.items;
    if (new_keys.items.len > 0) keys = new_keys.items;
}
