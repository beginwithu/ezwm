mod backend;
mod config;
mod handlers;
mod input;
mod ipc;
mod layout;
mod monitors;
mod render;
mod rules;
mod state;
mod workspace;

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{bail, Result};
use tracing::info;
use tracing_subscriber::EnvFilter;

pub static PINNED_EGL_VENDOR_INTERNALLY: AtomicBool = AtomicBool::new(false);

/// Returns freed glibc heap pages back to the OS kernel immediately.
#[cfg(target_env = "gnu")]
pub fn trim_heap() {
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(target_env = "gnu"))]
pub fn trim_heap() {}

/// On single-GPU systems, pins libglvnd to the active GPU's EGL vendor ICD
/// before EGL initialization so unused drivers (e.g. Mesa/LLVM on NVIDIA-only
/// hosts) are never mapped into memory. Hybrid GPU laptops are left untouched.
fn optimize_single_gpu_egl_vendor() {
    if std::env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_some() {
        return;
    }
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return;
    };
    let mut has_nvidia = false;
    let mut has_mesa = false;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        if !s.starts_with("card") || s.contains('-') {
            continue;
        }
        let Ok(target) = std::fs::read_link(entry.path().join("device/driver")) else {
            continue;
        };
        let Some(driver) = target.file_name().and_then(|d| d.to_str()) else {
            continue;
        };
        match driver {
            "nvidia" => has_nvidia = true,
            "amdgpu" | "i915" | "xe" | "radeon" | "nouveau" | "virtio-pci" => has_mesa = true,
            _ => {}
        }
    }

    let vendor_json = match (has_nvidia, has_mesa) {
        (true, false) => Some("/usr/share/glvnd/egl_vendor.d/10_nvidia.json"),
        (false, true) => Some("/usr/share/glvnd/egl_vendor.d/50_mesa.json"),
        _ => None,
    };

    if let Some(path) = vendor_json {
        if Path::new(path).exists() {
            // Safe: called once at startup before any worker threads are spawned.
            unsafe {
                std::env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", path);
            }
            PINNED_EGL_VENDOR_INTERNALLY.store(true, Ordering::Relaxed);
            info!(
                vendor = path,
                "pinned single-GPU EGL vendor to avoid loading unused ICDs"
            );
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();

    // Handle CLI query subcommands without initializing compositor logging.
    if let Some("monitors") = args.peek().map(String::as_str) {
        args.next();
        return run_monitors_cmd(args);
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let mut selected_backend = String::from("auto");
    let mut config_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--backend" | "-b" => {
                selected_backend = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--backend requires a value (auto|winit|udev)"))?;
            }
            "--config" | "-c" => {
                let p = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--config requires a file path"))?;
                config_path = Some(PathBuf::from(p));
            }
            "-v" | "--version" => {
                println!("ezwm {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            other => bail!("unknown argument: {other}"),
        }
    }

    let resolved = if selected_backend == "auto" {
        let nested = std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("DISPLAY").is_some();
        if nested {
            info!("auto-detected nested display session -> using winit backend");
            "winit"
        } else {
            info!("auto-detected bare TTY session -> using udev/DRM backend");
            "udev"
        }
    } else {
        selected_backend.as_str()
    };

    optimize_single_gpu_egl_vendor();

    match resolved {
        "winit" => {
            #[cfg(feature = "winit")]
            {
                backend::winit::run(config_path)
            }
            #[cfg(not(feature = "winit"))]
            {
                bail!("winit backend not enabled at compile time")
            }
        }
        "udev" | "drm" => {
            #[cfg(feature = "udev")]
            {
                backend::udev::run(config_path)
            }
            #[cfg(not(feature = "udev"))]
            {
                bail!("udev backend not enabled at compile time")
            }
        }
        other => bail!("unsupported backend '{other}' (supported: auto, winit, udev)"),
    }
}

fn run_monitors_cmd(args: impl Iterator<Item = String>) -> Result<()> {
    let mut json = false;
    let mut show_all = false;

    for arg in args {
        match arg.as_str() {
            "--json" | "-j" => json = true,
            "--all" | "-a" => show_all = true,
            "-h" | "--help" => {
                println!("ezwm monitors - List available monitors, modes, and config snippets");
                println!();
                println!("Usage: ezwm monitors [--all] [--json]");
                println!();
                println!("Options:");
                println!("  -a, --all   Show all supported modes for each monitor");
                println!("  -j, --json  Output machine-readable JSON");
                return Ok(());
            }
            other => bail!("unknown argument for `ezwm monitors`: {other}"),
        }
    }

    let mut ipc_cmd = String::from("monitors");
    if show_all {
        ipc_cmd.push_str(" --all");
    }
    if json {
        ipc_cmd.push_str(" --json");
    }

    // 1. Live compositor IPC (when ezwm is running)
    if let Some(live_output) = ipc::query_live_ipc(&ipc_cmd) {
        print!("{live_output}");
        return Ok(());
    }

    // 2. Direct read-only DRM probe (exact refresh rates), 3. Sysfs fallback
    let (infos, source) = match monitors::probe_drm_monitors() {
        Some(list) => (list, "drm"),
        None => (monitors::probe_sysfs_monitors(), "sysfs"),
    };

    if json {
        print!("{}", monitors::format_json(&infos, source));
    } else {
        print!("{}", monitors::format_human(&infos, source, show_all));
    }
    Ok(())
}

fn print_help() {
    println!("ezwm - Lightweight Wayland tiling window manager (dwindle)");
    println!();
    println!("Usage:");
    println!("  ezwm [--backend auto|winit|udev] [--config <path/to/ezwm.lua>]");
    println!("  ezwm monitors [--all] [--json]");
    println!();
    println!("Commands:");
    println!("  monitors    List available monitors, modes, and Lua monitor snippets");
    println!();
    println!("Options:");
    println!("  -b, --backend <auto|winit|udev>  Select graphics backend (default: auto)");
    println!("  -c, --config <path>              Path to ezwm.lua");
    println!("  -v, --version                    Print version");
    println!("  -h, --help                       Print help");
}
