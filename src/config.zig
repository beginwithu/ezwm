const c = @import("c");
const dwindle = @import("dwindle.zig");

pub const Dir = dwindle.Dir;

pub fn rgba(hex: u32) [4]f32 {
    return .{
        @as(f32, @floatFromInt((hex >> 24) & 0xff)) / 255.0,
        @as(f32, @floatFromInt((hex >> 16) & 0xff)) / 255.0,
        @as(f32, @floatFromInt((hex >> 8) & 0xff)) / 255.0,
        @as(f32, @floatFromInt(hex & 0xff)) / 255.0,
    };
}

// Appearance & layout
pub const gaps_in: i32 = 5;
pub const gaps_out: i32 = 10;
pub const border_px: i32 = 2;
pub const active_border = rgba(0xaaadadff);
pub const inactive_border = rgba(0x595959aa);
pub const background = rgba(0x11111bff);

// Core behavior
pub const workspace_count: usize = 10;
pub const focus_follows_mouse: bool = true;
pub const enable_xwayland: bool = true;
pub const default_split_ratio: f32 = 0.5;

// Keyboard & pointer input
pub const kb_layout: [:0]const u8 = "us";
pub const kb_variant: [:0]const u8 = "";
pub const kb_options: [:0]const u8 = "";
pub const repeat_rate: i32 = 40;
pub const repeat_delay: i32 = 250;

pub const mouse_sensitivity: f64 = 0.0;
pub const mouse_accel_flat: bool = true;
pub const mouse_natural_scroll: bool = false;

pub const touchpad_tap_to_click: bool = true;
pub const touchpad_natural_scroll: bool = true;
pub const touchpad_clickfinger: bool = true;
pub const touchpad_disable_while_typing: bool = false;

// Session environment variables
pub const EnvVar = struct { key: [:0]const u8, val: [:0]const u8 };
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

// Startup commands (run once via /bin/sh -c)
pub const exec_once = [_][:0]const u8{
    "noctalia",
};

// Optional monitor overrides (leave empty for automatic preferred mode & layout)
pub const MonitorRule = struct {
    name: []const u8,
    width: i32 = 0,
    height: i32 = 0,
    refresh_mhz: i32 = 0, // e.g. 100000 for 100Hz
    x: i32 = 0,
    y: i32 = 0,
    scale: f32 = 1.0,
    auto_pos: bool = true,
};

pub const monitors = [_]MonitorRule{
    .{ .name = "HDMI-A-1", .width = 1920, .height = 1080, .refresh_mhz = 100000, .x = 0, .y = 0, .scale = 1.0, .auto_pos = false },
};

// Window rules (simple substring match on app_id / title; null matches any)
pub const WindowRule = struct {
    app_id: ?[]const u8 = null,
    title: ?[]const u8 = null,
    floating: bool = false,
    workspace: ?usize = null, // 0..9
    width: i32 = 0,
    height: i32 = 0,
};

pub const rules = [_]WindowRule{
    .{ .app_id = "org.pulseaudio.pavucontrol", .floating = true, .width = 900, .height = 600 },
    .{ .app_id = "localsend", .floating = true, .width = 900, .height = 600 },
    .{ .app_id = "org.gnome.baobab", .floating = true, .width = 900, .height = 600 },
};

// Keybindings
pub const MOD_SUPER: u32 = c.WLR_MODIFIER_LOGO;
pub const MOD_SHIFT: u32 = c.WLR_MODIFIER_SHIFT;
pub const MOD_ALT: u32 = c.WLR_MODIFIER_ALT;
pub const MOD_CTRL: u32 = c.WLR_MODIFIER_CTRL;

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

pub const keys = [_]KeyBind{
    // Applications
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_Return, .action = .{ .spawn = "foot" } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_e, .action = .{ .spawn = "dolphin" } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_B, .action = .{ .spawn = "brave-origin" } },
    .{ .mod = MOD_SUPER | MOD_SHIFT | MOD_ALT, .sym = c.XKB_KEY_B, .action = .{ .spawn = "brave-origin --incognito" } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_space, .action = .{ .spawn = "noctalia msg panel-toggle launcher" } },

    // Window management
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_q, .action = .close },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_f, .action = .fullscreen },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_t, .action = .toggle_float },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_j, .action = .toggle_split },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_E, .action = .quit },

    // Directional focus
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_Left, .action = .{ .focus_dir = .left } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_Right, .action = .{ .focus_dir = .right } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_Up, .action = .{ .focus_dir = .up } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_Down, .action = .{ .focus_dir = .down } },

    // Directional swap
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_Left, .action = .{ .swap_dir = .left } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_Right, .action = .{ .swap_dir = .right } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_Up, .action = .{ .swap_dir = .up } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_Down, .action = .{ .swap_dir = .down } },

    // Switch workspace 1..10
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_1, .action = .{ .workspace = 0 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_2, .action = .{ .workspace = 1 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_3, .action = .{ .workspace = 2 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_4, .action = .{ .workspace = 3 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_5, .action = .{ .workspace = 4 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_6, .action = .{ .workspace = 5 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_7, .action = .{ .workspace = 6 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_8, .action = .{ .workspace = 7 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_9, .action = .{ .workspace = 8 } },
    .{ .mod = MOD_SUPER, .sym = c.XKB_KEY_0, .action = .{ .workspace = 9 } },

    // Move focused window to workspace 1..10
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_exclam, .action = .{ .move_to_workspace = 0 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_at, .action = .{ .move_to_workspace = 1 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_numbersign, .action = .{ .move_to_workspace = 2 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_dollar, .action = .{ .move_to_workspace = 3 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_percent, .action = .{ .move_to_workspace = 4 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_asciicircum, .action = .{ .move_to_workspace = 5 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_ampersand, .action = .{ .move_to_workspace = 6 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_asterisk, .action = .{ .move_to_workspace = 7 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_parenleft, .action = .{ .move_to_workspace = 8 } },
    .{ .mod = MOD_SUPER | MOD_SHIFT, .sym = c.XKB_KEY_parenright, .action = .{ .move_to_workspace = 9 } },
};
