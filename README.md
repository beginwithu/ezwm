# EZWM

A Wayland tiling window manager written in Rust on top of Smithay 0.7. It uses a dwindle layout, independent workspaces per monitor, a single TOML configuration file at `~/.config/ezwm/ezwm.toml` with optional `include` splitting, and hot-reload through Linux `inotify`.

## Features

- Dwindle binary split layout with aspect-ratio splitting (`smart_split`), `preserve_split`, split toggling, ratio resizing, pseudo-tiling, floating windows, and fullscreen.
- Single-file TOML configuration (`~/.config/ezwm/ezwm.toml`) with `[vars]`, `[env]`, `exec_once`, `[general]`, `[dwindle]`, `[input]`, `[monitors]`, `[window_rules]`, `[binds]`, and recursive `include = [...]`. Saving the main file or any included file reloads settings live through `inotify` inside `calloop`.
- Independent workspaces 1 through 10 per monitor, named scratchpad workspaces (`toggle_special`), and wheel cycling (`e+1` / `e-1`).
- Wayland protocols for daily desktop use: `xdg-shell`, `xdg-decoration` (server-side decorations), `wlr-layer-shell` with exclusive zones (Waybar, fuzzel, wofi, swaybg, mako), `zwp_linux_dmabuf_v1`, `wl_data_device`, `zwp_primary_selection_v1`, `wlr-data-control`, `xdg-activation`, `wp-viewporter`, and `wp-cursor-shape-v1`.
- Optional XWayland support for X11 apps, Steam, and Wine. Set `xwayland = false` under `[general]` to disable it completely.
- Two graphics backends: `winit` for nested testing inside an existing desktop session, and `udev` (DRM/KMS, GBM, EGL, `libinput`, `libseat`) for running directly from a TTY with direct scanout, VT switching (`Ctrl+Alt+F1..F12`), and monitor hotplug.
- Built-in `ezwm monitors` command to list connected displays, supported modes, and ready-to-paste `[monitors]` lines.

## Arch Linux dependencies

```bash
sudo pacman -S --needed rustup seatd wayland libinput libxkbcommon mesa libdrm systemd-libs xorg-xwayland
rustup default stable
```

## Build and install

Run the installer script to build the release binary and install `ezwm`, its Wayland session entry, and the default configuration file (`~/.config/ezwm/ezwm.toml` if it does not exist yet):

```bash
./install.sh
```

The script asks for `sudo` only when writing to system directories (`/usr/local/bin` and `/usr/share/wayland-sessions`). Existing user configuration files are never overwritten unless you pass `--force-config`.

Useful options:

```bash
./install.sh --prefix "$HOME/.local"   # Install binary to ~/.local/bin
./install.sh --no-build                # Install an already built target/release/ezwm
./install.sh --uninstall               # Remove binary and desktop entry (keeps your config)
```

To build without installing:

```bash
cargo build --release
```

## Usage

```bash
# Auto-detect backend (winit inside an existing desktop, udev/DRM on a TTY)
ezwm

# Run nested inside a desktop session (Alt also acts as Super)
ezwm --backend winit --config config/ezwm.toml

# Run directly from a TTY (requires active seatd or systemd-logind)
ezwm --backend udev

# List available monitors, modes, and [monitors] config snippets
ezwm monitors
ezwm monitors --all
ezwm monitors --json
```

## Configuration

On first launch without `--config`, `ezwm` writes the default configuration to `~/.config/ezwm/ezwm.toml` automatically if the file does not exist yet. Existing files are never overwritten.

See [config/ezwm.toml](config/ezwm.toml) for all available options. To split the configuration into separate files, list them in `include`:

```toml
include = [
  "custom/input.toml",
  "custom/binds.toml",
  "custom/rules.toml",
]
```

The `inotify` watcher monitors the main config file and every file loaded through `include`.

## License

Licensed under the [MIT License](LICENSE).
