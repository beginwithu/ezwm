use std::{path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer, ImportDma},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    desktop::layer_map_for_output,
    output::{Mode as OutputMode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction},
        wayland_server::Display,
    },
    utils::{Size, Transform, SERIAL_COUNTER},
    wayland::socket::ListeningSocketSource,
};
use tracing::{error, info, warn};

use crate::{
    config::{load_config, watcher::ConfigWatcher},
    input::process_input_event,
    ipc::{handle_client as handle_ipc_client, IpcServer},
    monitors::ModeInfo,
    render::render_output_frame,
    state::{ClientState, EzwmState},
};

struct WinitData {
    state: EzwmState,
    display: Display<EzwmState>,
    backend: WinitGraphicsBackend<GlesRenderer>,
    output: Output,
    damage_tracker: OutputDamageTracker,
    first_frame: bool,
}

#[cfg(feature = "xwayland")]
crate::delegate_backend_xwayland!(WinitData);

pub fn run(config_override: Option<PathBuf>) -> Result<()> {
    let (config, config_path) = load_config(config_override.as_deref())?;

    let mut event_loop: EventLoop<WinitData> =
        EventLoop::try_new().context("failed to create calloop EventLoop")?;
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    let mut display: Display<EzwmState> =
        Display::new().context("failed to create Wayland display")?;
    let display_handle = display.handle();

    let listening_socket =
        ListeningSocketSource::new_auto().context("failed to bind Wayland listening socket")?;
    let socket_name = listening_socket.socket_name().to_os_string();
    info!(socket = ?socket_name, "listening on Wayland socket");

    let (mut backend, winit_evt_loop) =
        winit::init::<GlesRenderer>().map_err(|e| anyhow::anyhow!("winit init failed: {e:?}"))?;
    // Hide host OS cursor so ezwm's own rendered cursor (XCursor / client surface) is visible & testable.
    backend.window().set_cursor_visible(false);

    let initial_size = backend.window_size();
    let mode = OutputMode {
        size: initial_size,
        refresh: 60_000,
    };

    let output_name = "winit-1".to_string();
    let output = Output::new(
        output_name.clone(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "ezwm".into(),
            model: "winit".into(),
        },
    );
    let _output_global = output.create_global::<EzwmState>(&display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);

    let mut watch_paths = config.watched_files.clone();
    if watch_paths.is_empty() {
        if let Some(ref p) = config_path {
            watch_paths.push(p.clone());
        }
    }

    let mut state = EzwmState::new(
        display_handle.clone(),
        loop_signal,
        socket_name.clone(),
        config,
        config_path,
        output_name,
        true,
    );
    state.output_size = Size::from((initial_size.w, initial_size.h));
    state.add_output(output.clone(), (0, 0).into());
    state.set_output_modes(
        &output.name(),
        vec![ModeInfo {
            width: initial_size.w,
            height: initial_size.h,
            refresh_hz: 60.0,
            preferred: true,
        }],
    );

    match IpcServer::bind(&socket_name) {
        Ok(ipc_server) => {
            if let Err(err) = loop_handle.insert_source(ipc_server, |stream, _, data: &mut WinitData| {
                handle_ipc_client(stream, &data.state);
            }) {
                warn!(?err, "failed to register IPC server in calloop");
            }
        }
        Err(err) => warn!(?err, "failed to bind ezwm IPC socket"),
    }

    let dmabuf_formats = backend.renderer().dmabuf_formats();
    let _dmabuf_global = state
        .dmabuf_state
        .create_global::<EzwmState>(&display_handle, dmabuf_formats);

    let damage_tracker = OutputDamageTracker::from_output(&output);

    if !watch_paths.is_empty() {
        match ConfigWatcher::new(&watch_paths) {
            Ok(watcher) => {
                if let Err(err) = loop_handle.insert_source(watcher, |(), _, data| {
                    let _ = data.state.reload_config();
                }) {
                    warn!(?err, "failed to register config watcher in calloop");
                }
            }
            Err(err) => warn!(?err, "failed to initialize inotify config watcher"),
        }
    }

    loop_handle
        .insert_source(listening_socket, |client_stream, _, data| {
            if let Err(err) = data
                .display
                .handle()
                .insert_client(client_stream, Arc::new(ClientState::default()))
            {
                error!(?err, "failed to insert Wayland client");
            }
        })
        .map_err(|e| anyhow::anyhow!("failed to insert listening socket source: {e}"))?;

    let display_source = Generic::new(
        display.backend().poll_fd().try_clone_to_owned()?,
        Interest::READ,
        Mode::Level,
    );
    loop_handle
        .insert_source(display_source, |_, _, data| {
            if let Err(err) = data.display.dispatch_clients(&mut data.state) {
                error!(?err, "failed to dispatch Wayland clients");
            }
            Ok(PostAction::Continue)
        })
        .map_err(|e| anyhow::anyhow!("failed to insert display poll source: {e}"))?;

    loop_handle
        .insert_source(winit_evt_loop, |event, _, data| match event {
            WinitEvent::Resized { size, .. } => {
                let mode = OutputMode {
                    size,
                    refresh: 60_000,
                };
                data.output.change_current_state(Some(mode), None, None, None);
                data.output.set_preferred(mode);
                data.state.output_size = Size::from((size.w, size.h));
                data.state.set_output_modes(
                    &data.output.name(),
                    vec![ModeInfo {
                        width: size.w,
                        height: size.h,
                        refresh_hz: 60.0,
                        preferred: true,
                    }],
                );
                layer_map_for_output(&data.output).arrange();
                data.state.relayout_output(&data.output.name());
            }
            WinitEvent::Input(input_event) => {
                process_input_event(&mut data.state, input_event);
                if let Err(err) = data.display.flush_clients() {
                    error!(?err, "flush_clients after input failed");
                }
            }
            WinitEvent::Redraw => {
                data.state.needs_redraw = true;
                render_frame(data);
            }
            WinitEvent::CloseRequested => {
                info!("winit window closed, stopping ezwm");
                data.state.loop_signal.stop();
            }
            WinitEvent::Focus(focused) => {
                if focused {
                    data.state.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
                } else {
                    data.state.release_all_pressed_keys();
                }
            }
        })
        .map_err(|e| anyhow::anyhow!("failed to insert winit event source: {e}"))?;

    let mut data = WinitData {
        state,
        display,
        backend,
        output,
        damage_tracker,
        first_frame: true,
    };

    #[cfg(feature = "xwayland")]
    crate::handlers::xwayland::setup_xwayland(&mut data, &loop_handle);

    data.state.run_exec_once();

    info!(
        "ezwm (winit) ready! WAYLAND_DISPLAY={} (nested mode: Alt works as Super)",
        socket_name.to_string_lossy()
    );

    // Render the initial frame before entering the blocking epoll event loop.
    render_frame(&mut data);
    crate::trim_heap();

    event_loop.run(None, &mut data, |data| {
        if let Err(err) = data.display.dispatch_clients(&mut data.state) {
            error!(?err, "dispatch_clients error");
        }
        data.state.space.refresh();
        data.state.popup_manager.cleanup();

        if data.state.needs_redraw {
            render_frame(data);
        }

        if !data.state.screencopy.pending.is_empty() {
            crate::handlers::screencopy::process_screencopy_for_output(
                &data.output,
                &mut data.state,
                data.backend.renderer(),
            );
        }

        if let Err(err) = data.display.flush_clients() {
            error!(?err, "flush_clients error");
        }
    })?;

    Ok(())
}

fn render_frame(data: &mut WinitData) {
    let size = data.backend.window_size();
    if size.w <= 0 || size.h <= 0 {
        return;
    }

    data.state.space.refresh();

    let age = if data.first_frame {
        0
    } else {
        data.backend.buffer_age().unwrap_or(0)
    };
    let clear_color = data.state.config.background_color;

    let damage = {
        let (renderer, mut framebuffer) = match data.backend.bind() {
            Ok(pair) => pair,
            Err(err) => {
                error!(?err, "failed to bind winit framebuffer");
                return;
            }
        };

        match render_output_frame(
            &data.output,
            &mut data.state,
            renderer,
            &mut framebuffer,
            age,
            &mut data.damage_tracker,
            clear_color,
        ) {
            Ok(res) => res.damage.cloned(),
            Err(err) => {
                error!(?err, "render_output_frame failed");
                return;
            }
        }
    };

    data.state.send_frames_for_output(&data.output);

    if let Err(err) = data.display.flush_clients() {
        error!(?err, "flush_clients before submit failed");
    }

    if let Some(damage) = damage {
        if let Err(err) = data.backend.submit(Some(&damage)) {
            error!(?err, "winit submit failed");
        }
        data.first_frame = false;
    }

    data.state.needs_redraw = false;
}
