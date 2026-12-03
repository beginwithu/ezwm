//! Native hardware Wayland compositor backend using `libseat`, `udev`, DRM/KMS,
//! GBM, EGL (`GlesRenderer`), and `libinput`, with Direct Scanout enabled via `DrmCompositor`.

use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Instant};

use anyhow::{anyhow, Context, Result};
use smithay::{
    backend::{
        allocator::{
            dmabuf::Dmabuf,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{
            compositor::{DrmCompositor, FrameFlags},
            exporter::gbm::GbmFramebufferExporter,
            DrmDevice, DrmDeviceFd, DrmEvent, DrmNode, NodeType,
        },
        egl::{EGLContext, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{gles::GlesRenderer, ImportDma},
        session::{
            libseat::{LibSeatSession, LibSeatSessionNotifier},
            Event as SessionEvent, Session,
        },
        udev::{all_gpus, primary_gpu, UdevBackend, UdevEvent},
    },
    desktop::layer_map_for_output,
    output::{Mode as OutputMode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction},
        drm::control::{connector, crtc, Device as ControlDevice, Mode as DrmMode, ModeTypeFlags},
        input::{self as libinput, AccelProfile, ClickMethod, Libinput},
        rustix::fs::OFlags,
        wayland_server::{backend::GlobalId, Display},
    },
    utils::{DeviceFd, Point, Transform},
    wayland::{dmabuf::DmabufFeedbackBuilder, socket::ListeningSocketSource},
};
use tracing::{debug, error, info, warn};

use crate::{
    config::{load_config, watcher::ConfigWatcher, InputConfig},
    input::process_input_event,
    ipc::{handle_client as handle_ipc_client, IpcServer},
    monitors::{dedup_and_sort_modes, ModeInfo},
    render::collect_output_elements,
    state::{ClientState, EzwmState},
};

type GbmDrmCompositor = DrmCompositor<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    (),
    DrmDeviceFd,
>;

struct OutputSurface {
    output: Output,
    _output_global: GlobalId,
    compositor: GbmDrmCompositor,
    connector: connector::Handle,
    frame_pending: bool,
    needs_redraw: bool,
}

struct GpuState {
    drm: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
    surfaces: HashMap<crtc::Handle, OutputSurface>,
}

struct UdevData {
    state: EzwmState,
    display: Display<EzwmState>,
    session: LibSeatSession,
    libinput_ctx: Libinput,
    input_devices: Vec<libinput::Device>,
    gpu: Option<GpuState>,
    gpu_dev_id: Option<libc::dev_t>,
    active: bool,
}

#[cfg(feature = "xwayland")]
crate::delegate_backend_xwayland!(UdevData);

pub fn run(config_override: Option<PathBuf>) -> Result<()> {
    let boot_start = Instant::now();
    let (config, config_path) = load_config(config_override.as_deref())?;

    let mut event_loop: EventLoop<UdevData> =
        EventLoop::try_new().context("failed to create calloop EventLoop")?;
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    let (session, session_notifier): (LibSeatSession, LibSeatSessionNotifier) =
        LibSeatSession::new().context(
            "failed to open libseat session (ensure seatd or logind is active and run from a TTY)",
        )?;
    let seat_name = session.seat();
    info!(seat = %seat_name, "opened libseat session");

    let display: Display<EzwmState> =
        Display::new().context("failed to create Wayland display")?;
    let display_handle = display.handle();

    let listening_socket =
        ListeningSocketSource::new_auto().context("failed to bind Wayland listening socket")?;
    let socket_name = listening_socket.socket_name().to_os_string();
    info!(socket = ?socket_name, "listening on Wayland socket");

    let mut watch_paths = config.watched_files.clone();
    if watch_paths.is_empty() {
        if let Some(ref p) = config_path {
            watch_paths.push(p.clone());
        }
    }

    let state = EzwmState::new(
        display_handle.clone(),
        loop_signal,
        socket_name.clone(),
        config,
        config_path,
        String::new(),
        false, // bare-metal TTY uses true Super only
    );

    // Initialize libinput tied to the libseat session.
    let mut libinput_ctx = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(
        session.clone().into(),
    );
    libinput_ctx
        .udev_assign_seat(&seat_name)
        .map_err(|()| anyhow!("failed to assign seat '{seat_name}' to libinput"))?;
    let libinput_backend = LibinputInputBackend::new(libinput_ctx.clone());

    let udev_backend = UdevBackend::new(&seat_name)
        .with_context(|| format!("failed to initialize udev backend for seat '{seat_name}'"))?;

    let mut data = UdevData {
        state,
        display,
        session,
        libinput_ctx,
        input_devices: Vec::new(),
        gpu: None,
        gpu_dev_id: None,
        active: true,
    };

    // Select primary GPU (falling back to first available GPU).
    let primary_path = primary_gpu(&seat_name)
        .ok()
        .flatten()
        .or_else(|| all_gpus(&seat_name).ok().and_then(|g| g.into_iter().next()))
        .ok_or_else(|| anyhow!("no DRM GPU found for seat '{seat_name}'"))?;

    info!(gpu = %primary_path.display(), "initializing primary DRM/GBM/EGL GPU");
    init_gpu(&mut data, &primary_path, &loop_handle)?;

    // Register config hot-reload watcher.
    if !watch_paths.is_empty() {
        match ConfigWatcher::new(&watch_paths) {
            Ok(watcher) => {
                if let Err(err) = loop_handle.insert_source(watcher, |(), _, data: &mut UdevData| {
                    if data.state.reload_config().is_some() {
                        apply_config_reload(data);
                    }
                }) {
                    warn!(?err, "failed to register config watcher in calloop");
                }
            }
            Err(err) => warn!(?err, "failed to initialize inotify config watcher"),
        }
    }

    // Register lightweight IPC server for `ezwm monitors`.
    match IpcServer::bind(&socket_name) {
        Ok(ipc_server) => {
            if let Err(err) = loop_handle.insert_source(ipc_server, |stream, _, data: &mut UdevData| {
                handle_ipc_client(stream, &data.state);
            }) {
                warn!(?err, "failed to register IPC server in calloop");
            }
        }
        Err(err) => warn!(?err, "failed to bind ezwm IPC socket"),
    }

    // Register Wayland listening socket.
    loop_handle
        .insert_source(listening_socket, |client_stream, _, data: &mut UdevData| {
            if let Err(err) = data
                .display
                .handle()
                .insert_client(client_stream, Arc::new(ClientState::default()))
            {
                error!(?err, "failed to insert Wayland client");
            }
        })
        .map_err(|e| anyhow!("failed to insert listening socket source: {e}"))?;

    // Register Wayland display poll fd.
    let display_source = Generic::new(
        data.display.backend().poll_fd().try_clone_to_owned()?,
        Interest::READ,
        Mode::Level,
    );
    loop_handle
        .insert_source(display_source, |_, _, data: &mut UdevData| {
            if let Err(err) = data.display.dispatch_clients(&mut data.state) {
                error!(?err, "failed to dispatch Wayland clients");
            }
            Ok(PostAction::Continue)
        })
        .map_err(|e| anyhow!("failed to insert display poll source: {e}"))?;

    // Register libseat session pause/resume (VT switching).
    loop_handle
        .insert_source(session_notifier, |event, _, data: &mut UdevData| match event {
            SessionEvent::PauseSession => {
                info!("pausing session (VT switched away)");
                data.active = false;
                data.libinput_ctx.suspend();
                if let Some(gpu) = &mut data.gpu {
                    gpu.drm.pause();
                }
                data.state.release_all_pressed_keys();
            }
            SessionEvent::ActivateSession => {
                info!("resuming session (VT switched back)");
                data.active = true;
                if let Err(err) = data.libinput_ctx.resume() {
                    error!(?err, "failed to resume libinput");
                }
                if let Some(gpu) = &mut data.gpu {
                    if let Err(err) = gpu.drm.activate(false) {
                        error!(?err, "failed to reactivate DRM device");
                    }
                    for surf in gpu.surfaces.values_mut() {
                        surf.frame_pending = false;
                        surf.needs_redraw = true;
                        if let Err(err) = surf.compositor.reset_state() {
                            warn!(?err, "failed to reset DRM compositor state");
                        }
                    }
                }
                data.state.needs_redraw = true;
            }
        })
        .map_err(|e| anyhow!("failed to insert libseat notifier: {e}"))?;

    // Register libinput event source.
    loop_handle
        .insert_source(libinput_backend, |mut event, _, data: &mut UdevData| {
            match &mut event {
                InputEvent::DeviceAdded { device } => {
                    configure_libinput_device(device, &data.state.config.input);
                    if !data.input_devices.contains(device) {
                        data.input_devices.push(device.clone());
                    }
                }
                InputEvent::DeviceRemoved { device } => {
                    data.input_devices.retain(|d| d != device);
                }
                _ => {}
            }
            process_input_event(&mut data.state, event);

            if let Some(vt) = data.state.requested_vt.take() {
                if let Err(err) = data.session.change_vt(vt) {
                    warn!(vt, ?err, "failed to switch VT");
                }
            }
            if let Err(err) = data.display.flush_clients() {
                error!(?err, "flush_clients after libinput failed");
            }
        })
        .map_err(|e| anyhow!("failed to insert libinput backend: {e}"))?;

    // Register udev hotplug monitor.
    loop_handle
        .insert_source(udev_backend, |event, _, data: &mut UdevData| match event {
            UdevEvent::Changed { device_id } => {
                if data.gpu_dev_id == Some(device_id) {
                    info!("DRM hotplug event detected, rescanning connectors");
                    rescan_connectors(data, true);
                }
            }
            UdevEvent::Added { device_id, path } => {
                debug!(?device_id, path = %path.display(), "udev device added");
            }
            UdevEvent::Removed { device_id } => {
                debug!(?device_id, "udev device removed");
            }
        })
        .map_err(|e| anyhow!("failed to insert udev backend: {e}"))?;

    // Render initial frames immediately before spawning XWayland or exec_once apps.
    if data.active {
        if data.state.needs_redraw {
            if let Some(gpu) = &mut data.gpu {
                for surf in gpu.surfaces.values_mut() {
                    surf.needs_redraw = true;
                }
            }
            data.state.needs_redraw = false;
        }
        render_all_outputs(&mut data);
        if let Err(err) = data.display.flush_clients() {
            error!(?err, "initial flush_clients error");
        }
    }

    #[cfg(feature = "xwayland")]
    crate::handlers::xwayland::setup_xwayland(&mut data, &loop_handle);

    export_session_environment(&socket_name);
    data.state.run_exec_once();
    crate::trim_heap();
    info!(
        elapsed_ms = boot_start.elapsed().as_millis(),
        "ezwm (udev/DRM) ready! WAYLAND_DISPLAY={}",
        socket_name.to_string_lossy()
    );

    event_loop.run(None, &mut data, |data| {
        if let Err(err) = data.display.dispatch_clients(&mut data.state) {
            error!(?err, "dispatch_clients error");
        }
        data.state.space.refresh();
        data.state.popup_manager.cleanup();

        if data.state.needs_redraw {
            if let Some(gpu) = &mut data.gpu {
                for surf in gpu.surfaces.values_mut() {
                    surf.needs_redraw = true;
                }
            }
            data.state.needs_redraw = false;
        }

        if data.active {
            render_all_outputs(data);
            process_all_screencopy(data);
        }

        if let Err(err) = data.display.flush_clients() {
            error!(?err, "flush_clients error");
        }
    })?;

    Ok(())
}

fn init_gpu(
    data: &mut UdevData,
    path: &PathBuf,
    loop_handle: &smithay::reexports::calloop::LoopHandle<'_, UdevData>,
) -> Result<()> {
    let fd = data
        .session
        .open(
            path,
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
        )
        .map_err(|e| anyhow!("failed to open DRM device {}: {e}", path.display()))?;

    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let dev_id = DrmNode::from_path(path).ok().map(|n| n.dev_id());

    // Pass disable_connectors = false to avoid a redundant blank-then-modeset
    // cycle that triggers `Flip event timeout on head 0` stalls on nvidia-drm.
    let (drm, drm_notifier) =
        DrmDevice::new(drm_fd.clone(), false).context("failed to initialize DrmDevice")?;
    let gbm = GbmDevice::new(drm_fd).context("failed to initialize GbmDevice")?;

    let egl_display = unsafe { EGLDisplay::new(gbm.clone()) }
        .context("failed to initialize EGLDisplay on GBM")?;
    let egl_context = EGLContext::new(&egl_display).context("failed to create EGLContext")?;
    let renderer =
        unsafe { GlesRenderer::new(egl_context) }.context("failed to initialize GlesRenderer")?;

    // Advertise zwp_linux_dmabuf_v1 v4 with default feedback (`main_device` render node)
    // so NVIDIA & Mesa Wayland clients select hardware EGL instead of falling back to llvmpipe.
    let dmabuf_formats = renderer.dmabuf_formats();
    let render_dev_id = DrmNode::from_path(path)
        .ok()
        .and_then(|node| {
            node.node_with_type(NodeType::Render)
                .and_then(Result::ok)
                .or(Some(node))
        })
        .map(|n| n.dev_id());

    let advertised_v4 = render_dev_id
        .and_then(|render_id| {
            DmabufFeedbackBuilder::new(render_id, dmabuf_formats.clone())
                .build()
                .ok()
        })
        .map(|feedback| {
            let _dmabuf_global = data
                .state
                .dmabuf_state
                .create_global_with_default_feedback::<EzwmState>(
                    &data.display.handle(),
                    &feedback,
                );
        })
        .is_some();

    if advertised_v4 {
        info!("advertised zwp_linux_dmabuf_v1 v4 feedback for hardware GPU clients");
    } else {
        let _dmabuf_global = data
            .state
            .dmabuf_state
            .create_global::<EzwmState>(&data.display.handle(), dmabuf_formats);
    }

    loop_handle
        .insert_source(drm_notifier, |event, _, data: &mut UdevData| match event {
            DrmEvent::VBlank(crtc) => {
                if let Some(gpu) = &mut data.gpu {
                    if let Some(surf) = gpu.surfaces.get_mut(&crtc) {
                        if let Err(err) = surf.compositor.frame_submitted() {
                            warn!(?crtc, ?err, "frame_submitted failed");
                        }
                        surf.frame_pending = false;
                        data.state.send_frames_for_output(&surf.output);
                    }
                }
            }
            DrmEvent::Error(err) => {
                error!(?err, "DRM device event error");
            }
        })
        .map_err(|e| anyhow!("failed to insert DRM notifier source: {e}"))?;

    data.gpu_dev_id = dev_id;
    data.gpu = Some(GpuState {
        drm,
        gbm,
        renderer,
        surfaces: HashMap::new(),
    });

    rescan_connectors(data, false);
    Ok(())
}

fn rescan_connectors(data: &mut UdevData, force_probe: bool) {
    let Some(gpu) = &mut data.gpu else {
        return;
    };
    let Ok(res_handles) = gpu.drm.resource_handles() else {
        warn!("failed to query DRM resource handles");
        return;
    };

    // Remove disconnected connectors first.
    let mut connected_connectors = Vec::new();
    for &conn_handle in res_handles.connectors() {
        if let Ok(info) = gpu.drm.get_connector(conn_handle, force_probe) {
            if info.state() == connector::State::Connected {
                connected_connectors.push((conn_handle, info));
            }
        }
    }

    let connected_handles: Vec<connector::Handle> =
        connected_connectors.iter().map(|(h, _)| *h).collect();
    let removed_crtcs: Vec<(crtc::Handle, String)> = gpu
        .surfaces
        .iter()
        .filter(|(_, s)| !connected_handles.contains(&s.connector))
        .map(|(&c, s)| (c, s.output.name()))
        .collect();

    for (crtc_h, out_name) in removed_crtcs {
        gpu.surfaces.remove(&crtc_h);
        data.state.remove_output(&out_name);
        info!(output = %out_name, "removed disconnected output");
    }

    // Compute default horizontal X placement for newly attached outputs.
    let mut next_x: i32 = data
        .state
        .outputs
        .iter()
        .filter_map(|o| data.state.space.output_geometry(o))
        .map(|g| g.loc.x + g.size.w)
        .max()
        .unwrap_or(0);

    let dh = data.display.handle();
    let renderer_formats = gpu.renderer.dmabuf_formats();

    for (conn_handle, conn_info) in connected_connectors {
        if gpu.surfaces.values().any(|s| s.connector == conn_handle) {
            continue;
        }

        let output_name = format!("{}-{}", conn_info.interface().as_str(), conn_info.interface_id());
        let Some(drm_mode) = select_connector_mode(&conn_info, data.state.config.monitors.get(&output_name)) else {
            warn!(output = %output_name, "connector has no usable modes");
            continue;
        };

        let Some(crtc_handle) = find_free_crtc(&gpu.drm, &res_handles, &conn_info, &gpu.surfaces) else {
            warn!(output = %output_name, "no free CRTC available for connector");
            continue;
        };

        let surface = match gpu.drm.create_surface(crtc_handle, drm_mode, &[conn_handle]) {
            Ok(s) => s,
            Err(err) => {
                error!(output = %output_name, ?err, "failed to create DrmSurface");
                continue;
            }
        };

        let (phys_w, phys_h) = conn_info.size().unwrap_or((0, 0));
        let output = Output::new(
            output_name.clone(),
            PhysicalProperties {
                size: (phys_w as i32, phys_h as i32).into(),
                subpixel: Subpixel::Unknown,
                make: "ezwm".into(),
                model: output_name.clone(),
            },
        );
        let output_global = output.create_global::<EzwmState>(&dh);

        let wl_mode = OutputMode::from(drm_mode);
        output.change_current_state(Some(wl_mode), Some(Transform::Normal), None, None);
        output.set_preferred(wl_mode);

        let allocator = GbmAllocator::new(
            gpu.gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(gpu.gbm.clone(), None);
        let color_formats = [Fourcc::Argb8888, Fourcc::Xrgb8888];

        let cursor_size = gpu.drm.cursor_size();
        let compositor = match DrmCompositor::new(
            &output,
            surface,
            None,
            allocator,
            exporter,
            color_formats,
            renderer_formats.clone(),
            cursor_size,
            Some(gpu.gbm.clone()),
        ) {
            Ok(c) => c,
            Err(err) => {
                error!(output = %output_name, ?err, "failed to create DrmCompositor");
                continue;
            }
        };

        let available_modes = dedup_and_sort_modes(
            conn_info
                .modes()
                .iter()
                .map(|m| {
                    let wm = OutputMode::from(*m);
                    ModeInfo {
                        width: wm.size.w,
                        height: wm.size.h,
                        refresh_hz: wm.refresh as f32 / 1000.0,
                        preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
                    }
                })
                .collect(),
        );

        data.state.set_output_modes(&output_name, available_modes);
        data.state.add_output(output.clone(), Point::from((next_x, 0)));
        layer_map_for_output(&output).arrange();
        next_x += wl_mode.size.w;

        info!(
            output = %output_name,
            w = wl_mode.size.w,
            h = wl_mode.size.h,
            refresh_mhz = wl_mode.refresh,
            "configured DRM output"
        );

        gpu.surfaces.insert(
            crtc_handle,
            OutputSurface {
                output,
                _output_global: output_global,
                compositor,
                connector: conn_handle,
                frame_pending: false,
                needs_redraw: true,
            },
        );
    }

    data.state.needs_redraw = true;
}

fn apply_config_reload(data: &mut UdevData) {
    // 1. Re-apply libinput settings to all currently attached pointer/touchpad devices.
    for device in &mut data.input_devices {
        configure_libinput_device(device, &data.state.config.input);
    }

    // 2. Re-apply DRM monitor modes (resolution / refresh rate Hz) live.
    let mut mode_changed = false;
    if let Some(gpu) = &mut data.gpu {
        for surf in gpu.surfaces.values_mut() {
            let output_name = surf.output.name();
            let Ok(conn_info) = gpu.drm.get_connector(surf.connector, false) else {
                continue;
            };
            let Some(desired_drm_mode) =
                select_connector_mode(&conn_info, data.state.config.monitors.get(&output_name))
            else {
                continue;
            };
            let desired_wl_mode = OutputMode::from(desired_drm_mode);
            if surf.output.current_mode() == Some(desired_wl_mode) {
                continue;
            }

            match surf.compositor.use_mode(desired_drm_mode) {
                Ok(()) => {
                    surf.output
                        .change_current_state(Some(desired_wl_mode), None, None, None);
                    surf.needs_redraw = true;
                    mode_changed = true;
                    info!(
                        output = %output_name,
                        w = desired_wl_mode.size.w,
                        h = desired_wl_mode.size.h,
                        refresh_mhz = desired_wl_mode.refresh,
                        "applied new DRM monitor mode on config reload"
                    );
                }
                Err(err) => {
                    warn!(
                        output = %output_name,
                        ?err,
                        "failed to apply new DRM monitor mode on config reload"
                    );
                }
            }
        }
    }

    if mode_changed {
        data.state.apply_monitor_layout_from_config();
        data.state.relayout();
    }
    data.state.needs_redraw = true;
}

fn select_connector_mode(
    conn_info: &connector::Info,
    cfg: Option<&crate::config::MonitorConfig>,
) -> Option<DrmMode> {
    let modes = conn_info.modes();
    if let Some(mcfg) = cfg {
        if let Some(mode_str) = &mcfg.mode {
            if let Some((w, h, target_hz)) = parse_mode_str(mode_str) {
                let best = modes
                    .iter()
                    .filter(|m| {
                        let (mw, mh) = m.size();
                        mw as i32 == w && mh as i32 == h
                    })
                    .filter(|m| {
                        if target_hz <= 0.0 {
                            return true;
                        }
                        let mode_hz = OutputMode::from(**m).refresh as f32 / 1000.0;
                        (mode_hz - target_hz).abs() <= 2.0
                    })
                    .min_by(|a, b| {
                        let ha = OutputMode::from(**a).refresh as f32 / 1000.0;
                        let hb = OutputMode::from(**b).refresh as f32 / 1000.0;
                        if target_hz <= 0.0 {
                            hb.partial_cmp(&ha).unwrap_or(std::cmp::Ordering::Equal)
                        } else {
                            (ha - target_hz)
                                .abs()
                                .partial_cmp(&(hb - target_hz).abs())
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }
                    });
                if let Some(m) = best {
                    return Some(*m);
                }
            }
        }
    }

    modes
        .iter()
        .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| modes.first())
        .copied()
}

fn parse_mode_str(s: &str) -> Option<(i32, i32, f32)> {
    let (res, hz) = match s.split_once('@') {
        Some((r, h)) => (r, h.trim().parse::<f32>().ok()?),
        None => (s, 0.0),
    };
    let (w, h) = res.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?, hz))
}

fn find_free_crtc(
    drm: &DrmDevice,
    res_handles: &smithay::reexports::drm::control::ResourceHandles,
    conn_info: &connector::Info,
    used: &HashMap<crtc::Handle, OutputSurface>,
) -> Option<crtc::Handle> {
    for &enc_handle in conn_info.encoders() {
        let Ok(enc) = drm.get_encoder(enc_handle) else {
            continue;
        };
        for crtc in res_handles.filter_crtcs(enc.possible_crtcs()) {
            if !used.contains_key(&crtc) {
                return Some(crtc);
            }
        }
    }
    None
}

fn render_all_outputs(data: &mut UdevData) {
    let Some(gpu) = &mut data.gpu else {
        return;
    };
    let clear_color = data.state.config.background_color;

    for surf in gpu.surfaces.values_mut() {
        if !surf.needs_redraw || surf.frame_pending {
            continue;
        }
        let elements = collect_output_elements(&surf.output, &mut data.state, &mut gpu.renderer);
        match surf.compositor.render_frame(
            &mut gpu.renderer,
            &elements,
            clear_color,
            FrameFlags::DEFAULT, // enables primary-plane direct scanout
        ) {
            Ok(res) => {
                surf.needs_redraw = false;
                if !res.is_empty {
                    if let Err(err) = surf.compositor.queue_frame(()) {
                        warn!(output = %surf.output.name(), ?err, "queue_frame failed");
                    } else {
                        surf.frame_pending = true;
                    }
                } else {
                    data.state.send_frames_for_output(&surf.output);
                }
            }
            Err(err) => {
                warn!(output = %surf.output.name(), ?err, "DRM render_frame failed");
            }
        }
    }
}

fn process_all_screencopy(data: &mut UdevData) {
    if data.state.screencopy.pending.is_empty() {
        return;
    }
    let Some(gpu) = &mut data.gpu else {
        return;
    };
    let outputs: Vec<Output> = gpu.surfaces.values().map(|s| s.output.clone()).collect();
    for output in outputs {
        crate::handlers::screencopy::process_screencopy_for_output(
            &output,
            &mut data.state,
            &mut gpu.renderer,
        );
    }
}

fn configure_libinput_device(device: &mut libinput::Device, cfg: &InputConfig) {
    let is_touchpad = device.config_tap_finger_count() > 0;

    if device.config_accel_is_available() {
        let profile = if cfg.accel_profile.eq_ignore_ascii_case("flat") {
            AccelProfile::Flat
        } else {
            AccelProfile::Adaptive
        };
        let _ = device.config_accel_set_profile(profile);
        let _ = device.config_accel_set_speed(cfg.sensitivity.clamp(-1.0, 1.0));
    }

    if is_touchpad {
        let _ = device.config_tap_set_enabled(cfg.touchpad.tap_to_click);
        if device.config_scroll_has_natural_scroll() {
            let _ = device.config_scroll_set_natural_scroll_enabled(cfg.touchpad.natural_scroll);
        }
        if device.config_dwt_is_available() {
            let _ = device.config_dwt_set_enabled(cfg.touchpad.disable_while_typing);
        }
        if cfg.touchpad.clickfinger_behavior
            && device
                .config_click_methods()
                .contains(&ClickMethod::Clickfinger)
        {
            let _ = device.config_click_set_method(ClickMethod::Clickfinger);
        } else if !cfg.touchpad.clickfinger_behavior
            && device
                .config_click_methods()
                .contains(&ClickMethod::ButtonAreas)
        {
            let _ = device.config_click_set_method(ClickMethod::ButtonAreas);
        }
    } else if device.config_scroll_has_natural_scroll() {
        // Keep regular mouse wheel direction independent from touchpad natural scrolling.
        let _ = device.config_scroll_set_natural_scroll_enabled(cfg.natural_scroll);
    }
}

/// Exports `WAYLAND_DISPLAY` and `XDG_CURRENT_DESKTOP=ezwm` into the user D-Bus / systemd
/// activation environment so `xdg-desktop-portal` and `xdg-desktop-portal-wlr` attach cleanly.
fn export_session_environment(socket_name: &std::ffi::OsStr) {
    let mut cmd = std::process::Command::new("dbus-update-activation-environment");
    cmd.args([
        "--systemd",
        "WAYLAND_DISPLAY",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
    ])
    .env("WAYLAND_DISPLAY", socket_name)
    .env("XDG_CURRENT_DESKTOP", "ezwm")
    .env("XDG_SESSION_TYPE", "wayland")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    if let Err(err) = cmd.spawn() {
        debug!(?err, "dbus-update-activation-environment not available");
    }
}

#[allow(dead_code)]
fn _assert_dmabuf_type(_: &Dmabuf) {}
