# ezwm

A minimal, suckless Wayland tiling window manager written in Zig on top of `wlroots-0.20` with zero third-party Zig dependencies. It uses a single dwindle binary-tree layout, per-monitor workspaces, compile-time configuration in `src/config.zig`, layer-shell support for shells like Noctalia and Waybar, and XWayland support for Steam and X11 apps.

## Installation

### Arch Linux dependencies

```sh
sudo pacman -S --needed zig wlroots0.20 wlr-protocols wayland wayland-protocols libxkbcommon libinput pixman libxcb xcb-util-wm xorg-xwayland seatd xdg-desktop-portal xdg-desktop-portal-wlr xdg-desktop-portal-gtk
```

### Build and install

```sh
git clone https://github.com/beginwithu/ezwm
cd ezwm
./install.sh
```

The installer builds the stripped release binary (`zig build -Doptimize=ReleaseFast`) and installs:

- the binary at `/usr/local/bin/ezwm`
- the Wayland session entry at `/usr/share/wayland-sessions/ezwm.desktop`
- the screenshare portal config at `~/.config/xdg-desktop-portal/ezwm-portals.conf`

You can also install to a custom prefix or uninstall later:

```sh
./install.sh --prefix "$HOME/.local"
./install.sh --uninstall
```

### Starting ezwm

- Display manager (SDDM, GDM, Ly, greetd): pick `ezwm` from the session list.
- TTY: run `ezwm` directly (requires an active `seatd` or `systemd-logind` session).
- Nested window inside an existing desktop (for testing): run `./zig-out/bin/ezwm` from a terminal. `Alt` also acts as `Super` in nested mode.

## Configuration

On first run, `ezwm` automatically creates `~/.config/ezwm/ezwm.conf` using a plain `key = value` format (no Lua or external parser dependencies). Edit `~/.config/ezwm/ezwm.conf` and restart `ezwm` to apply changes, or edit the compile-time defaults in [src/config.zig](src/config.zig) and rebuild:

```sh
zig build -Doptimize=ReleaseFast
./install.sh --no-build
```

Both `~/.config/ezwm/ezwm.conf` and `src/config.zig` control:

- gaps, border width, border colors, and background color
- keyboard layout, repeat rate/delay, mouse acceleration, and touchpad options
- `env` variables and `exec_once` startup commands (for example Noctalia or Waybar)
- optional per-monitor modes, refresh rates, scaling, and positions
- substring window rules (`app_id`, `title`, floating, workspace, size)
- keybindings and `enable_xwayland`

## Keybindings

Default keybindings in [src/config.zig](src/config.zig):

| Binding | Action |
| :--- | :--- |
| `Super + Return` | Open terminal (`foot`) |
| `Super + E` | Open file manager (`nautilus`) |
| `Super + Shift + B` | Open browser (`brave-origin`) |
| `Super + Shift + Alt + B` | Open private browser window |
| `Super + Q` | Close focused window |
| `Super + F` | Toggle fullscreen |
| `Super + T` | Toggle floating |
| `Super + J` | Toggle split direction |
| `Super + Arrow keys` | Move focus |
| `Super + Shift + Arrow keys` | Swap window |
| `Super + 1..0` | Switch workspace 1 to 10 on the active monitor |
| `Super + Shift + 1..0` | Move focused window to workspace 1 to 10 |
| `Super + Mouse wheel` | Cycle active workspaces |
| `Super + Left drag` | Move floating window |
| `Super + Right drag` | Resize floating window |
| `Super + Shift + E` | Quit `ezwm` |

## Features

- Dwindle binary split layout with smart split, floating windows, and fullscreen
- Independent workspaces 1 to 10 per monitor with `ext-workspace-v1` and `wlr-foreign-toplevel-management-v1`
- `wlr-layer-shell-v1` with exclusive zones and keyboard interactivity for Noctalia, Waybar, fuzzel, and swaybg
- XWayland support for Steam, Wine, and X11 apps (including override-redirect popups)
- Screenshots and screensharing via `wlr-screencopy-v1` and `xdg-desktop-portal-wlr`
- Clipboard support via `wlr-data-control-v1` and primary selection
- Server-side window decorations via `xdg-decoration-v1`
- Zero external Zig packages and no embedded scripting runtime

## Testing

```sh
zig build test
```

## License

[MIT](LICENSE)
