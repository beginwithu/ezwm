// ============================================================================
// ezwm compile-time configuration
// Edit this file, then rebuild: zig build -Doptimize=ReleaseFast
// ============================================================================

const c = @import("c");
const dwindle = @import("dwindle.zig");

// ----------------------------------------------------------------------------
// Startup & environment
// ----------------------------------------------------------------------------

pub const exec_once = [_][:0]const u8{
    "noctalia",
};

pub const env = [_]EnvVar{
    .{ .key = "XCURSOR_SIZE",                 .val = "24" },
    .{ .key = "GDK_BACKEND",                  .val = "wayland,x11,*" },
    .{ .key = "QT_QPA_PLATFORM",              .val = "wayland;xcb" },
    .{ .key = "QT_QPA_PLATFORMTHEME",         .val = "gtk3" },
    .{ .key = "MOZ_ENABLE_WAYLAND",           .val = "1" },
    .{ .key = "ELECTRON_OZONE_PLATFORM_HINT", .val = "wayland" },
    .{ .key = "OZONE_PLATFORM",               .val = "wayland" },
    .{ .key = "XDG_SESSION_TYPE",             .val = "wayland" },
    .{ .key = "XDG_CURRENT_DESKTOP",          .val = "ezwm" },
    .{ .key = "XDG_SESSION_DESKTOP",          .val = "ezwm" },
};

// ----------------------------------------------------------------------------
// Appearance & layout
// ----------------------------------------------------------------------------

pub const gaps_in: i32             = 5;
pub const gaps_out: i32            = 10;
pub const border_px: i32           = 2;
pub const active_border            = hex("#aaadad");
pub const inactive_border          = hex("#595959aa");
pub const background               = hex("#11111b");

pub const workspace_count: usize   = 10;
pub const focus_follows_mouse      = true;
pub const enable_xwayland          = true;
pub const default_split_ratio: f32 = 0.5;

// ----------------------------------------------------------------------------
// Input
// ----------------------------------------------------------------------------

pub const kb_layout: [:0]const u8  = "us";
pub const kb_variant: [:0]const u8 = "";
pub const kb_options: [:0]const u8 = "";
pub const repeat_rate: i32         = 40;
pub const repeat_delay: i32        = 250;

pub const mouse_sensitivity: f64   = 0.0;
pub const mouse_accel_flat         = true;
pub const mouse_natural_scroll     = false;

pub const touchpad_tap_to_click         = true;
pub const touchpad_natural_scroll       = true;
pub const touchpad_clickfinger          = true;
pub const touchpad_disable_while_typing = false;

// ----------------------------------------------------------------------------
// Monitors (leave empty for automatic preferred mode & layout)
// ----------------------------------------------------------------------------

pub const monitors = [_]MonitorRule{
    .{ .name = "HDMI-A-1", .width = 1920, .height = 1080, .hz = 100, .pos = .{ 0, 0 }, .scale = 1.0 },
};

// ----------------------------------------------------------------------------
// Window rules (substring match on app_id / title)
// ----------------------------------------------------------------------------

pub const rules = [_]WindowRule{
    .{ .app_id = "org.pulseaudio.pavucontrol", .floating = true, .size = .{ 900, 600 } },
    .{ .app_id = "localsend",                  .floating = true, .size = .{ 900, 600 } },
    .{ .app_id = "org.gnome.baobab",           .floating = true, .size = .{ 900, 600 } },
};

// ----------------------------------------------------------------------------
// Keybindings
// ----------------------------------------------------------------------------

pub const keys = [_]KeyBind{
    // Applications
    bind(SUPER,               c.XKB_KEY_Return, spawn("foot")),
    bind(SUPER,               c.XKB_KEY_e,      spawn("luciole")),
    bind(SUPER | SHIFT,       c.XKB_KEY_B,      spawn("brave-origin")),
    bind(SUPER | SHIFT | ALT, c.XKB_KEY_B,      spawn("brave-origin --incognito")),
    bind(SUPER,               c.XKB_KEY_space,  spawn("noctalia msg panel-toggle launcher")),

    // Window management
    bind(SUPER,         c.XKB_KEY_q, .close),
    bind(SUPER,         c.XKB_KEY_f, .fullscreen),
    bind(SUPER,         c.XKB_KEY_t, .toggle_float),
    bind(SUPER,         c.XKB_KEY_j, .toggle_split),
    bind(SUPER | SHIFT, c.XKB_KEY_E, .quit),

    // Focus
    bind(SUPER, c.XKB_KEY_Left,  .{ .focus_dir = .left }),
    bind(SUPER, c.XKB_KEY_Right, .{ .focus_dir = .right }),
    bind(SUPER, c.XKB_KEY_Up,    .{ .focus_dir = .up }),
    bind(SUPER, c.XKB_KEY_Down,  .{ .focus_dir = .down }),

    // Swap
    bind(SUPER | SHIFT, c.XKB_KEY_Left,  .{ .swap_dir = .left }),
    bind(SUPER | SHIFT, c.XKB_KEY_Right, .{ .swap_dir = .right }),
    bind(SUPER | SHIFT, c.XKB_KEY_Up,    .{ .swap_dir = .up }),
    bind(SUPER | SHIFT, c.XKB_KEY_Down,  .{ .swap_dir = .down }),

    // Workspaces 1..10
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

    // Move focused window to workspace 1..10
    bind(SUPER | SHIFT, c.XKB_KEY_exclam,      .{ .move_to_workspace = 0 }),
    bind(SUPER | SHIFT, c.XKB_KEY_at,          .{ .move_to_workspace = 1 }),
    bind(SUPER | SHIFT, c.XKB_KEY_numbersign,  .{ .move_to_workspace = 2 }),
    bind(SUPER | SHIFT, c.XKB_KEY_dollar,      .{ .move_to_workspace = 3 }),
    bind(SUPER | SHIFT, c.XKB_KEY_percent,     .{ .move_to_workspace = 4 }),
    bind(SUPER | SHIFT, c.XKB_KEY_asciicircum, .{ .move_to_workspace = 5 }),
    bind(SUPER | SHIFT, c.XKB_KEY_ampersand,   .{ .move_to_workspace = 6 }),
    bind(SUPER | SHIFT, c.XKB_KEY_asterisk,    .{ .move_to_workspace = 7 }),
    bind(SUPER | SHIFT, c.XKB_KEY_parenleft,   .{ .move_to_workspace = 8 }),
    bind(SUPER | SHIFT, c.XKB_KEY_parenright,  .{ .move_to_workspace = 9 }),
};

// ============================================================================
// Types & helpers (no need to edit below)
// ============================================================================

pub const Dir = dwindle.Dir;

pub const SUPER: u32 = c.WLR_MODIFIER_LOGO;
pub const SHIFT: u32 = c.WLR_MODIFIER_SHIFT;
pub const ALT: u32   = c.WLR_MODIFIER_ALT;
pub const CTRL: u32  = c.WLR_MODIFIER_CTRL;

pub const EnvVar = struct {
    key: [:0]const u8,
    val: [:0]const u8,
};

pub const MonitorRule = struct {
    name: []const u8,
    width: i32 = 0,
    height: i32 = 0,
    hz: i32 = 0, // refresh rate in Hz (e.g. 60, 100, 144)
    pos: ?[2]i32 = null, // null = automatic layout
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

fn bind(mod: u32, sym: u32, action: Action) KeyBind {
    return .{ .mod = mod, .sym = sym, .action = action };
}

fn spawn(cmd: [:0]const u8) Action {
    return .{ .spawn = cmd };
}

fn hexByte(s: []const u8) u8 {
    return (hexNibble(s[0]) << 4) | hexNibble(s[1]);
}

fn hexNibble(ch: u8) u8 {
    return switch (ch) {
        '0'...'9' => ch - '0',
        'a'...'f' => ch - 'a' + 10,
        'A'...'F' => ch - 'A' + 10,
        else => @compileError("invalid hex color digit"),
    };
}

/// Parse "#RRGGBB" or "#RRGGBBAA" into wlroots RGBA floats at compile time.
pub fn hex(comptime s: []const u8) [4]f32 {
    const raw = if (s.len > 0 and s[0] == '#') s[1..] else s;
    if (raw.len != 6 and raw.len != 8) @compileError("expected #RRGGBB or #RRGGBBAA");
    const r = hexByte(raw[0..2]);
    const g = hexByte(raw[2..4]);
    const b = hexByte(raw[4..6]);
    const a: u8 = if (raw.len == 8) hexByte(raw[6..8]) else 0xff;
    return .{
        @as(f32, @floatFromInt(r)) / 255.0,
        @as(f32, @floatFromInt(g)) / 255.0,
        @as(f32, @floatFromInt(b)) / 255.0,
        @as(f32, @floatFromInt(a)) / 255.0,
    };
}
