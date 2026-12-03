# ezwm

A lightweight Wayland tiling window manager written in Rust on top of Smithay. It uses a dwindle layout, per-monitor workspaces, and a plain Lua configuration file that reloads automatically whenever you save it.

## Installation

### Arch Linux dependencies

```sh
sudo pacman -S --needed rustup seatd wayland libinput libxkbcommon mesa libdrm systemd-libs xorg-xwayland xdg-desktop-portal xdg-desktop-portal-wlr xdg-desktop-portal-gtk
rustup default stable
```

### Build and install

```sh
git clone https://github.com/beginwithu/ezwm
cd ezwm
./install.sh
```

The installer builds the release binary and places:

- the binary at `/usr/local/bin/ezwm`
- the Wayland session entry at `/usr/share/wayland-sessions/ezwm.desktop`
- the default config at `~/.config/ezwm/ezwm.lua` (skipped if you already have one)
- the screenshare portal config at `~/.config/xdg-desktop-portal/ezwm-portals.conf`

You can also install to a custom prefix or uninstall later:

```sh
./install.sh --prefix "$HOME/.local"
./install.sh --uninstall
```

### Starting ezwm

- Display manager (SDDM, GDM, Ly, greetd): pick `ezwm` from the session list.
- TTY: run `ezwm` directly (requires an active `seatd` or `systemd-logind` session).
- Nested window inside an existing desktop (for testing): run `ezwm` from a terminal; `Alt` also acts as `Super` in nested mode.

## Configuration

On first run, `ezwm` creates `~/.config/ezwm/ezwm.lua` automatically. Edit the file and save it to apply changes immediately, including monitor refresh rates, borders, gaps, keybindings, and input settings.

### Quick example

```lua
local terminal = "foot"

return {
  exec_once = {
    "waybar",
  },

  general = {
    gaps_in = 5,
    gaps_out = 10,
    border_size = 2,
    active_border = "#aaadad",
    inactive_border = "#595959aa",
    xwayland = false, -- set true if you need X11, Steam, or Wine apps
  },

  monitors = {
    ["HDMI-A-1"] = { mode = "1920x1080@100", position = "0x0", scale = 1.0 },
  },

  binds = {
    ["SUPER + RETURN"] = "exec " .. terminal,
    ["SUPER + Q"]      = "close",
    ["SUPER + T"]      = "toggle_float",
    ["SUPER + F"]      = "fullscreen",
  },
}
```

See [config/ezwm.lua](config/ezwm.lua) for the full default configuration.

### Splitting your config

To split settings across multiple files, add them to `include` in `~/.config/ezwm/ezwm.lua`. Every included file is also watched for live reload.

```lua
return {
  include = {
    "custom/monitors.lua",
    "custom/binds.lua",
    "custom/rules.lua",
  },
}
```

### Setting up monitors

Run `ezwm monitors` to see your connected displays, supported refresh rates, and ready-to-paste lines for the `monitors` table:

```sh
ezwm monitors        # connected monitors and top modes
ezwm monitors --all  # include disconnected ports and every mode
ezwm monitors --json # JSON output for scripts
```

## Keybindings

Default keybindings (editable in `~/.config/ezwm/ezwm.lua`):

| Binding | Action |
| :--- | :--- |
| `Super + Return` | Open terminal (`foot`) |
| `Super + E` | Open file manager (`nautilus`) |
| `Super + Shift + B` | Open browser |
| `Super + Shift + Alt + B` | Open private browser window |
| `Super + Q` | Close focused window |
| `Super + F` | Toggle fullscreen |
| `Super + T` | Toggle floating |
| `Super + P` | Toggle pseudo-tiling |
| `Super + J` | Toggle split direction |
| `Super + Arrow keys` | Move focus |
| `Super + Shift + Arrow keys` | Swap window |
| `Super + 1..0` | Switch workspace 1 to 10 on the active monitor |
| `Super + Shift + 1..0` | Move focused window to workspace 1 to 10 |
| `Super + Shift + S` | Toggle scratchpad workspace (`magic`) |
| `Super + Mouse wheel` | Cycle active workspaces |
| `Super + Left drag` | Move floating window |
| `Super + Right drag` | Resize floating window |
| `Super + Shift + E` | Quit `ezwm` |

## Features

- Dwindle binary split layout with smart split, pseudo-tiling, floating windows, and fullscreen
- Independent workspaces 1 to 10 per monitor plus named scratchpad workspaces
- Lua 5.4 config with instant live reload on save and zero idle Lua memory overhead
- Multi-monitor support with hotplug, custom refresh rates, scaling, and `ezwm monitors`
- Works with Wayland shells, bars, launchers, lockscreens, and clipboards (Noctalia, Waybar, fuzzel, wofi, swaybg, mako, cliphist)
- Screensharing and screenshots via `xdg-desktop-portal-wlr` (`zwlr-screencopy-v1`) and `grim`
- Optional XWayland support (`xwayland = true`) for X11 apps, Steam, and Wine
- 0% idle CPU usage and low memory footprint
- Built-in nested mode (`winit`) for testing without leaving your current desktop

## License

[MIT](LICENSE)
