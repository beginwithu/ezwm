#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-/usr/local}"
WAYLAND_SESSIONS_DIR="${WAYLAND_SESSIONS_DIR:-/usr/share/wayland-sessions}"
BUILD=1
FORCE_CONFIG=0
UNINSTALL=0

usage() {
    cat <<'EOF'
Usage: ./install.sh [OPTIONS]

Build and install ezwm, its Wayland session desktop entry, and the default
configuration file (~/.config/ezwm/ezwm.lua).

Options:
  --prefix DIR       Install binary under DIR/bin (default: /usr/local)
  --no-build         Skip `cargo build --release` and use existing binary
  --force-config     Overwrite an existing ~/.config/ezwm/ezwm.lua
  --uninstall        Remove the installed binary and desktop entry
  -h, --help         Show this help message

Environment variables:
  PREFIX                Same as --prefix (default: /usr/local)
  WAYLAND_SESSIONS_DIR  Desktop entry directory (default: /usr/share/wayland-sessions)
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)
            if [[ $# -lt 2 ]]; then
                echo "error: --prefix requires a directory argument" >&2
                exit 1
            fi
            PREFIX="$2"
            shift 2
            ;;
        --prefix=*)
            PREFIX="${1#*=}"
            shift
            ;;
        --no-build)
            BUILD=0
            shift
            ;;
        --force-config)
            FORCE_CONFIG=1
            shift
            ;;
        --uninstall)
            UNINSTALL=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option '$1' (run ./install.sh --help)" >&2
            exit 1
            ;;
    esac
done

needs_sudo() {
    local target="$1"
    if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        return 1
    fi
    local dir="$target"
    while [[ ! -e "$dir" && "$dir" != "/" ]]; do
        dir="$(dirname "$dir")"
    done
    [[ ! -w "$dir" ]]
}

run_priv() {
    local target="$1"
    shift
    if needs_sudo "$target"; then
        if ! command -v sudo >/dev/null 2>&1; then
            echo "error: '$target' is not writable and sudo is not installed" >&2
            exit 1
        fi
        sudo "$@"
    else
        "$@"
    fi
}

resolve_user_config_dir() {
    local target_home="$HOME"
    if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" ]]; then
        local sudo_home
        sudo_home="$(getent passwd "$SUDO_USER" | cut -d: -f6 || true)"
        if [[ -n "$sudo_home" ]]; then
            target_home="$sudo_home"
        fi
    fi

    if [[ -n "${XDG_CONFIG_HOME:-}" ]]; then
        if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && "$XDG_CONFIG_HOME" == /root* ]]; then
            printf '%s\n' "$target_home/.config"
        else
            printf '%s\n' "$XDG_CONFIG_HOME"
        fi
    else
        printf '%s\n' "$target_home/.config"
    fi
}

BIN_DST="$PREFIX/bin/ezwm"
DESKTOP_DST="$WAYLAND_SESSIONS_DIR/ezwm.desktop"
USER_CONFIG_DIR="$(resolve_user_config_dir)"
CONFIG_DST="$USER_CONFIG_DIR/ezwm/ezwm.lua"
PORTAL_DST="$USER_CONFIG_DIR/xdg-desktop-portal/ezwm-portals.conf"

if [[ "$UNINSTALL" -eq 1 ]]; then
    if [[ -f "$BIN_DST" ]]; then
        run_priv "$BIN_DST" rm -f "$BIN_DST"
        echo "Removed $BIN_DST"
    else
        echo "Skipped $BIN_DST (not found)"
    fi

    if [[ -f "$DESKTOP_DST" ]]; then
        run_priv "$DESKTOP_DST" rm -f "$DESKTOP_DST"
        echo "Removed $DESKTOP_DST"
    else
        echo "Skipped $DESKTOP_DST (not found)"
    fi

    echo "Kept user config at $CONFIG_DST (remove manually if no longer needed)"
    exit 0
fi

BIN_SRC="$SCRIPT_DIR/target/release/ezwm"
DESKTOP_SRC="$SCRIPT_DIR/contrib/ezwm.desktop"
CONFIG_SRC="$SCRIPT_DIR/config/ezwm.lua"
PORTAL_SRC="$SCRIPT_DIR/contrib/ezwm-portals.conf"

if [[ "$BUILD" -eq 1 ]]; then
    if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" ]]; then
        echo "Building ezwm release binary as $SUDO_USER..."
        sudo -u "$SUDO_USER" env PATH="$PATH" cargo build --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
    else
        if ! command -v cargo >/dev/null 2>&1; then
            echo "error: cargo not found in PATH. Install Rust via rustup first." >&2
            exit 1
        fi
        echo "Building ezwm release binary..."
        cargo build --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
    fi
fi

if [[ ! -f "$BIN_SRC" ]]; then
    echo "error: release binary not found at $BIN_SRC (run without --no-build)" >&2
    exit 1
fi

echo "Installing binary to $BIN_DST..."
run_priv "$BIN_DST" install -Dm755 "$BIN_SRC" "$BIN_DST"

echo "Installing Wayland session entry to $DESKTOP_DST..."
run_priv "$DESKTOP_DST" install -Dm644 "$DESKTOP_SRC" "$DESKTOP_DST"

if [[ -f "$CONFIG_DST" && "$FORCE_CONFIG" -eq 0 ]]; then
    echo "Kept existing config at $CONFIG_DST (use --force-config to overwrite)"
else
    echo "Installing default config to $CONFIG_DST..."
    install -Dm644 "$CONFIG_SRC" "$CONFIG_DST"
    if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" ]]; then
        chown -R "$SUDO_USER:$(id -gn "$SUDO_USER")" "$(dirname "$CONFIG_DST")"
    fi
fi

if [[ -f "$PORTAL_DST" && "$FORCE_CONFIG" -eq 0 ]]; then
    echo "Kept existing portal config at $PORTAL_DST"
else
    echo "Installing xdg-desktop-portal config to $PORTAL_DST..."
    install -Dm644 "$PORTAL_SRC" "$PORTAL_DST"
    if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" ]]; then
        chown -R "$SUDO_USER:$(id -gn "$SUDO_USER")" "$(dirname "$PORTAL_DST")"
    fi
fi

echo "ezwm installation complete."
