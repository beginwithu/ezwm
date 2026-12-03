-- ============================================================================
-- ezwm configuration (~/.config/ezwm/ezwm.lua)
-- ============================================================================
-- Saving this file (or any included file) hot-reloads settings live.
-- The Lua VM is dropped immediately after loading (0 bytes runtime overhead).

return {
  -- --------------------------------------------------------------------------
  -- Startup and environment
  -- --------------------------------------------------------------------------
  include = {
    -- "custom/monitors.lua",
    -- "custom/binds.lua",
    -- "custom/rules.lua",
  },

  exec_once = {
    -- "waybar",
  },

  env = {
    -- Cursor
    XCURSOR_SIZE                 = "24",

    -- Toolkits and browsers
    GDK_BACKEND                  = "wayland,x11,*",
    QT_QPA_PLATFORM              = "wayland;xcb",
    QT_QPA_PLATFORMTHEME         = "gtk3",
    MOZ_ENABLE_WAYLAND           = "1",
    ELECTRON_OZONE_PLATFORM_HINT = "wayland",
    OZONE_PLATFORM               = "wayland",

    -- Session identity
    XDG_SESSION_TYPE             = "wayland",
    XDG_CURRENT_DESKTOP          = "ezwm",
    XDG_SESSION_DESKTOP          = "ezwm",
  },

  -- --------------------------------------------------------------------------
  -- Appearance and layout
  -- --------------------------------------------------------------------------
  general = {
    layout              = "dwindle",
    gaps_in             = 5,
    gaps_out            = 10,

    border_size         = 2,
    active_border       = "#aaadad",
    inactive_border     = "#595959aa",
    background          = "#11111b",

    focus_follows_mouse = true,
    resize_on_border    = false,
    allow_tearing       = false,
    xwayland            = false, -- set true when you need X11/Steam/Wine apps
  },

  dwindle = {
    preserve_split      = true,
    smart_split         = true,
    default_split_ratio = 0.5,
  },

  -- --------------------------------------------------------------------------
  -- Input
  -- --------------------------------------------------------------------------
  input = {
    -- Keyboard
    kb_layout          = "us",
    kb_variant         = "",
    kb_options         = "",
    repeat_rate        = 40,
    repeat_delay       = 250,
    numlock_by_default = true,

    -- Mouse
    sensitivity        = 0.0,
    accel_profile      = "flat", -- "flat" or "adaptive"
    natural_scroll     = false,  -- regular mouse wheel direction

    touchpad = {
      natural_scroll       = true,
      tap_to_click         = true,
      clickfinger_behavior = true,
      disable_while_typing = false,
      scroll_factor        = 0.4,
    },
  },

  -- --------------------------------------------------------------------------
  -- Monitors
  -- --------------------------------------------------------------------------
  -- Run `ezwm monitors` to list ports, modes, and ready-to-paste lines.
  monitors = {
    -- ["HDMI-A-1"] = { mode = "1920x1080@100", position = "0x0", scale = 1.0 },
  },

  -- --------------------------------------------------------------------------
  -- Window rules
  -- --------------------------------------------------------------------------
  window_rules = {
    { name = "suppress-maximize", match_class = ".*",                               suppress_maximize = true },
    { name = "fix-xwayland-drag", match_class = "^$", match_title = "^$",           match_xwayland = true, match_float = true, no_focus = true },
    { name = "float-pavucontrol", match_class = "^org\\.pulseaudio\\.pavucontrol$", float = true, size = { 900, 600 } },
    { name = "float-localsend",   match_class = "^localsend$",                      float = true, size = { 900, 600 } },
    { name = "float-baobab",      match_class = "^org\\.gnome\\.baobab$",           float = true, size = { 900, 600 } },
  },

  -- --------------------------------------------------------------------------
  -- Keybindings
  -- --------------------------------------------------------------------------

  local terminal        = "foot"
  local file_manager    = "nautilus" 
  local browser         = "brave-origin"
  local browser_private = "brave-origin --incognito"
  
  binds = {
    -- Applications
    ["SUPER + RETURN"]          = "exec " .. terminal,
    ["SUPER + E"]               = "exec " .. file_manager,
    ["SUPER + SHIFT + B"]       = "exec " .. browser,
    ["SUPER + SHIFT + ALT + B"] = "exec " .. browser_private,

    -- Window management
    ["SUPER + Q"]               = "close",
    ["SUPER + F"]               = "fullscreen",
    ["SUPER + T"]               = "toggle_float",
    ["SUPER + P"]               = "toggle_pseudo",
    ["SUPER + J"]               = "toggle_split",
    ["SUPER + SHIFT + E"]       = "quit",

    -- Focus
    ["SUPER + Left"]            = "focus left",
    ["SUPER + Right"]           = "focus right",
    ["SUPER + Up"]              = "focus up",
    ["SUPER + Down"]            = "focus down",

    -- Move windows
    ["SUPER + SHIFT + Left"]    = "move left",
    ["SUPER + SHIFT + Right"]   = "move right",
    ["SUPER + SHIFT + Up"]      = "move up",
    ["SUPER + SHIFT + Down"]    = "move down",

    -- Workspaces (independent per monitor)
    ["SUPER + 1"]               = "workspace 1",
    ["SUPER + 2"]               = "workspace 2",
    ["SUPER + 3"]               = "workspace 3",
    ["SUPER + 4"]               = "workspace 4",
    ["SUPER + 5"]               = "workspace 5",
    ["SUPER + 6"]               = "workspace 6",
    ["SUPER + 7"]               = "workspace 7",
    ["SUPER + 8"]               = "workspace 8",
    ["SUPER + 9"]               = "workspace 9",
    ["SUPER + 0"]               = "workspace 10",

    -- Move window to workspace
    ["SUPER + SHIFT + 1"]       = "move_to_workspace 1",
    ["SUPER + SHIFT + 2"]       = "move_to_workspace 2",
    ["SUPER + SHIFT + 3"]       = "move_to_workspace 3",
    ["SUPER + SHIFT + 4"]       = "move_to_workspace 4",
    ["SUPER + SHIFT + 5"]       = "move_to_workspace 5",
    ["SUPER + SHIFT + 6"]       = "move_to_workspace 6",
    ["SUPER + SHIFT + 7"]       = "move_to_workspace 7",
    ["SUPER + SHIFT + 8"]       = "move_to_workspace 8",
    ["SUPER + SHIFT + 9"]       = "move_to_workspace 9",
    ["SUPER + SHIFT + 0"]       = "move_to_workspace 10",

    -- Scratchpad and mouse
    ["SUPER + SHIFT + S"]       = "toggle_special magic",
    ["SUPER + mouse_down"]      = "workspace e+1",
    ["SUPER + mouse_up"]        = "workspace e-1",
    ["SUPER + mouse:272"]       = "mouse_drag",
    ["SUPER + mouse:273"]       = "mouse_resize",

    -- Optional bind syntax with extra flags (locked / repeat_key):
    -- ["XF86AudioMicMute"] = { action = "exec wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle", locked = true, repeat_key = true },
  },
}
