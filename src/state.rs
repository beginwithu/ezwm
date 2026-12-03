use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        input::KeyState,
        renderer::element::solid::SolidColorRenderElement,
    },
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output, PopupKind,
        PopupManager, Space, Window, WindowSurfaceType,
    },
    input::{
        keyboard::{FilterResult, Keycode, XkbConfig},
        pointer::CursorImageStatus,
        Seat, SeatState,
    },
    output::{Output, Scale as OutputScale},
    reexports::{
        calloop::LoopSignal,
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason, ObjectId},
            protocol::wl_surface::WlSurface,
            DisplayHandle, Resource,
        },
    },
    utils::{Logical, Point, Rectangle, Scale, Serial, Size, SERIAL_COUNTER},
    wayland::{
        compositor::{with_states, CompositorClientState, CompositorState},
        cursor_shape::CursorShapeManagerState,
        dmabuf::DmabufState,
        fractional_scale::{with_fractional_scale, FractionalScaleManagerState},
        idle_inhibit::IdleInhibitManagerState,
        output::OutputManagerState,
        selection::{
            data_device::DataDeviceState,
            primary_selection::PrimarySelectionState,
            wlr_data_control::DataControlState,
        },
        session_lock::{LockSurface, SessionLockManagerState},
        shell::{
            wlr_layer::{
                KeyboardInteractivity, Layer, LayerSurfaceCachedState, WlrLayerShellState,
            },
            xdg::{
                decoration::XdgDecorationState, PopupSurface, ToplevelSurface, XdgShellState,
                XdgToplevelSurfaceData,
            },
        },
        shm::ShmState,
        viewporter::ViewporterState,
        xdg_activation::XdgActivationState,
    },
};
#[cfg(feature = "xwayland")]
use smithay::{
    wayland::{seat::WaylandFocus, xwayland_shell::XWaylandShellState},
    xwayland::{xwm::X11Wm, X11Surface},
};
use tracing::{debug, info, warn};

use crate::{
    config::{
        load_from_file, parse_monitor_position, Action, Config, MonitorTarget, WorkspaceTarget,
    },
    handlers::{screencopy::ScreencopyState, workspace_ext::ExtWorkspaceState},
    layout::{Direction, Rect, WindowId},
    monitors::{sort_monitors, ModeInfo, MonitorInfo},
    render::{CursorManager, WindowBorder},
    rules::{evaluate_rules, WindowMeta},
    workspace::{default_floating_rect, WorkspaceId, WorkspaceManager},
};

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

#[derive(Debug, Clone)]
pub enum PointerGrab {
    Move {
        win_id: WindowId,
        output_name: String,
        start_pointer: Point<f64, Logical>,
        start_rect: Rect,
    },
    ResizeFloat {
        win_id: WindowId,
        output_name: String,
        start_pointer: Point<f64, Logical>,
        start_rect: Rect,
    },
    ResizeTiled {
        win_id: WindowId,
        output_name: String,
        last_pointer: Point<f64, Logical>,
    },
}

pub struct EzwmState {
    pub start_time: Instant,
    pub display_handle: DisplayHandle,
    pub loop_signal: LoopSignal,
    pub socket_name: OsString,

    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub alt_as_super: bool,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    #[allow(dead_code)]
    pub xdg_decoration_state: XdgDecorationState,
    pub layer_shell_state: WlrLayerShellState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    #[allow(dead_code)]
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    #[allow(dead_code)]
    pub cursor_shape_state: CursorShapeManagerState,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    pub data_control_state: DataControlState,
    pub xdg_activation_state: XdgActivationState,
    #[allow(dead_code)]
    pub viewporter_state: ViewporterState,
    pub session_lock_state: SessionLockManagerState,
    pub session_locked: bool,
    pub lock_surfaces: HashMap<String, LockSurface>,
    #[allow(dead_code)]
    pub idle_inhibit_state: IdleInhibitManagerState,
    pub idle_inhibitors: HashSet<ObjectId>,
    #[allow(dead_code)]
    pub fractional_scale_state: FractionalScaleManagerState,
    pub ext_workspace: ExtWorkspaceState,
    pub screencopy: ScreencopyState,
    #[cfg(feature = "xwayland")]
    pub xwayland_shell_state: XWaylandShellState,
    #[cfg(feature = "xwayland")]
    pub xwm: Option<X11Wm>,
    #[cfg(feature = "xwayland")]
    pub x11_display: Option<String>,
    #[cfg(feature = "xwayland")]
    pub x11_window_to_id: HashMap<u32, WindowId>,
    #[cfg(feature = "xwayland")]
    pub override_redirect_windows: HashMap<u32, Window>,

    pub space: Space<Window>,
    pub popup_manager: PopupManager,
    pub seat: Seat<Self>,

    pub outputs: Vec<Output>,
    pub output_modes: HashMap<String, Vec<ModeInfo>>,
    pub active_output: String,
    #[allow(dead_code)]
    pub requested_vt: Option<i32>,

    next_window_id: u64,
    pub windows: HashMap<WindowId, Window>,
    pub borders: HashMap<WindowId, WindowBorder>,
    surface_to_id: HashMap<ObjectId, WindowId>,
    rules_evaluated: HashSet<WindowId>,
    suppress_maximize: HashSet<WindowId>,

    pub workspaces: WorkspaceManager,
    visible_borders_by_output: HashMap<String, HashSet<WindowId>>,
    pub focused_window: Option<WindowId>,
    pub focused_layer: Option<WlSurface>,
    pub suppressed_keys: HashSet<Keycode>,
    pub pointer_grab: Option<PointerGrab>,

    pub pointer_location: Point<f64, Logical>,
    pointer_initialized: bool,
    pub cursor_status: CursorImageStatus,
    pub cursor_manager: CursorManager,
    pub output_size: Size<i32, Logical>,
    pub needs_redraw: bool,
}

impl EzwmState {
    pub fn new(
        display_handle: DisplayHandle,
        loop_signal: LoopSignal,
        socket_name: OsString,
        config: Config,
        config_path: Option<PathBuf>,
        active_output: String,
        alt_as_super: bool,
    ) -> Self {
        let compositor_state = CompositorState::new::<Self>(&display_handle);
        let xdg_shell_state = XdgShellState::new::<Self>(&display_handle);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&display_handle);
        let layer_shell_state = WlrLayerShellState::new::<Self>(&display_handle);
        let shm_state = ShmState::new::<Self>(&display_handle, vec![]);
        let dmabuf_state = DmabufState::new();
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&display_handle);
        let data_device_state = DataDeviceState::new::<Self>(&display_handle);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&display_handle);
        let data_control_state =
            DataControlState::new::<Self, _>(&display_handle, Some(&primary_selection_state), |_| {
                true
            });
        let xdg_activation_state = XdgActivationState::new::<Self>(&display_handle);
        let viewporter_state = ViewporterState::new::<Self>(&display_handle);
        let session_lock_state = SessionLockManagerState::new::<Self, _>(&display_handle, |_| true);
        let idle_inhibit_state = IdleInhibitManagerState::new::<Self>(&display_handle);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(&display_handle);
        let ext_workspace = ExtWorkspaceState::new(&display_handle);
        let screencopy = ScreencopyState::new(&display_handle);
        #[cfg(feature = "xwayland")]
        let xwayland_shell_state = XWaylandShellState::new::<Self>(&display_handle);

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&display_handle, "seat-0");
        let cursor_shape_state = CursorShapeManagerState::new::<Self>(&display_handle);
        let cursor_manager = CursorManager::from_config_env(&config.env);

        let xkb = XkbConfig {
            rules: "",
            model: "",
            layout: &config.input.kb_layout,
            variant: &config.input.kb_variant,
            options: (!config.input.kb_options.is_empty()).then(|| config.input.kb_options.clone()),
        };
        seat.add_keyboard(xkb, config.input.repeat_delay, config.input.repeat_rate)
            .expect("failed to initialize keyboard");
        seat.add_pointer();

        let mut workspaces = WorkspaceManager::new();
        workspaces.ensure_output(&active_output);

        Self {
            start_time: Instant::now(),
            display_handle,
            loop_signal,
            socket_name,
            config,
            config_path,
            alt_as_super,
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            layer_shell_state,
            shm_state,
            dmabuf_state,
            output_manager_state,
            seat_state,
            cursor_shape_state,
            data_device_state,
            primary_selection_state,
            data_control_state,
            xdg_activation_state,
            viewporter_state,
            session_lock_state,
            session_locked: false,
            lock_surfaces: HashMap::new(),
            idle_inhibit_state,
            idle_inhibitors: HashSet::new(),
            fractional_scale_state,
            ext_workspace,
            screencopy,
            #[cfg(feature = "xwayland")]
            xwayland_shell_state,
            #[cfg(feature = "xwayland")]
            xwm: None,
            #[cfg(feature = "xwayland")]
            x11_display: None,
            #[cfg(feature = "xwayland")]
            x11_window_to_id: HashMap::new(),
            #[cfg(feature = "xwayland")]
            override_redirect_windows: HashMap::new(),
            space: Space::default(),
            popup_manager: PopupManager::default(),
            seat,
            outputs: Vec::new(),
            output_modes: HashMap::new(),
            active_output,
            requested_vt: None,
            next_window_id: 1,
            windows: HashMap::new(),
            borders: HashMap::new(),
            surface_to_id: HashMap::new(),
            rules_evaluated: HashSet::new(),
            suppress_maximize: HashSet::new(),
            workspaces,
            visible_borders_by_output: HashMap::new(),
            focused_window: None,
            focused_layer: None,
            suppressed_keys: HashSet::new(),
            pointer_grab: None,
            pointer_location: Point::from((0.0, 0.0)),
            pointer_initialized: false,
            cursor_status: CursorImageStatus::default_named(),
            cursor_manager,
            output_size: Size::from((1280, 720)),
            needs_redraw: true,
        }
    }

    pub fn set_cursor_image(&mut self, image: CursorImageStatus) {
        if self.cursor_status != image {
            self.cursor_status = image;
            self.needs_redraw = true;
        }
    }

    pub fn add_output(&mut self, output: Output, default_location: Point<i32, Logical>) {
        let name = output.name();
        let mut loc = default_location;

        if let Some(mcfg) = self.config.monitors.get(&name) {
            if let Some(pos_str) = &mcfg.position {
                if let Some((x, y)) = parse_monitor_position(pos_str) {
                    loc = Point::from((x, y));
                }
            }
            if mcfg.scale > 0.0 {
                output.change_current_state(
                    None,
                    None,
                    Some(OutputScale::Fractional(mcfg.scale)),
                    Some(loc),
                );
            } else {
                output.change_current_state(None, None, None, Some(loc));
            }
        } else {
            output.change_current_state(None, None, None, Some(loc));
        }

        self.space.map_output(&output, loc);
        self.workspaces.ensure_output(&name);
        if !self.pointer_initialized {
            if let Some(geo) = self.space.output_geometry(&output) {
                self.pointer_location = Point::from((
                    geo.loc.x as f64 + geo.size.w as f64 * 0.5,
                    geo.loc.y as f64 + geo.size.h as f64 * 0.5,
                ));
                self.pointer_initialized = true;
            }
        }
        if !self.outputs.iter().any(|o| o.name() == name) {
            self.outputs.push(output);
        }
        if self.active_output.is_empty() {
            self.active_output = name.clone();
        }
        self.relayout_output(&name);
        self.sync_ext_workspaces();
    }

    #[allow(dead_code)]
    pub fn remove_output(&mut self, output_name: &str) {
        if let Some(idx) = self.outputs.iter().position(|o| o.name() == output_name) {
            let output = self.outputs.remove(idx);
            self.space.unmap_output(&output);
        }
        self.visible_borders_by_output.remove(output_name);
        self.output_modes.remove(output_name);
        self.lock_surfaces.remove(output_name);
        if self.active_output == output_name {
            self.active_output = self
                .outputs
                .first()
                .map(|o| o.name())
                .unwrap_or_default();
        }
        self.relayout();
        self.sync_ext_workspaces();
    }

    pub fn apply_monitor_layout_from_config(&mut self) {
        let outputs = self.outputs.clone();
        for output in outputs {
            let name = output.name();
            let current_loc = self
                .space
                .output_geometry(&output)
                .map(|g| g.loc)
                .unwrap_or_else(|| Point::from((0, 0)));

            let (loc, scale) = if let Some(mcfg) = self.config.monitors.get(&name) {
                let loc = mcfg
                    .position
                    .as_deref()
                    .and_then(parse_monitor_position)
                    .map(Point::from)
                    .unwrap_or(current_loc);
                let scale = if mcfg.scale > 0.0 { mcfg.scale } else { 1.0 };
                (loc, scale)
            } else {
                (current_loc, 1.0)
            };

            output.change_current_state(
                None,
                None,
                Some(OutputScale::Fractional(scale)),
                Some(loc),
            );
            self.space.map_output(&output, loc);
            layer_map_for_output(&output).arrange();

            for win in self.space.elements() {
                if let Some(surf) = win.wl_surface() {
                    with_states(&surf, |states| {
                        with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
                    });
                }
            }
        }
    }

    pub fn output_by_name(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|o| o.name() == name)
    }

    pub fn set_output_modes(&mut self, output_name: &str, modes: Vec<ModeInfo>) {
        self.output_modes.insert(output_name.to_string(), modes);
    }

    pub fn collect_monitor_infos(&self) -> Vec<MonitorInfo> {
        let mut infos = Vec::with_capacity(self.outputs.len());
        for out in &self.outputs {
            let name = out.name();
            let current_mode = out.current_mode().map(|m| ModeInfo {
                width: m.size.w,
                height: m.size.h,
                refresh_hz: m.refresh as f32 / 1000.0,
                preferred: out.preferred_mode() == Some(m),
            });
            let position = self
                .space
                .output_geometry(out)
                .map(|g| (g.loc.x, g.loc.y));
            let scale = Some(out.current_scale().fractional_scale());
            let phys = out.physical_properties().size;
            let physical_mm = (phys.w > 0 && phys.h > 0).then_some((phys.w, phys.h));
            let active_workspace = self.workspaces.output(&name).map(|o| o.active_ws);
            let focused = Some(self.active_output == name);
            let mut modes = self
                .output_modes
                .get(&name)
                .cloned()
                .unwrap_or_default();
            if modes.is_empty() {
                if let Some(ref cur) = current_mode {
                    modes.push(cur.clone());
                }
            }

            infos.push(MonitorInfo {
                name,
                connected: true,
                current_mode,
                position,
                scale,
                physical_mm,
                active_workspace,
                focused,
                modes,
            });
        }
        sort_monitors(&mut infos);
        infos
    }

    pub fn active_output_obj(&self) -> Option<&Output> {
        self.output_by_name(&self.active_output)
            .or_else(|| self.outputs.first())
    }

    pub fn update_active_output_from_pointer(&mut self) {
        if let Some(out) = self.space.output_under(self.pointer_location).next() {
            let name = out.name();
            if name != self.active_output {
                self.active_output = name;
            }
        }
    }

    /// Computes the usable workspace area (global logical coordinates) for `output_name`,
    /// automatically excluding layer-shell exclusive zones (Waybar, Noctalia, panels).
    pub fn workspace_area_for_output(&self, output_name: &str) -> Rect {
        if let Some(output) = self.output_by_name(output_name) {
            if let Some(out_geo) = self.space.output_geometry(output) {
                let map = layer_map_for_output(output);
                let zone = map.non_exclusive_zone();
                if zone.size.w > 0 && zone.size.h > 0 {
                    return Rect::new(
                        out_geo.loc.x + zone.loc.x,
                        out_geo.loc.y + zone.loc.y,
                        zone.size.w,
                        zone.size.h,
                    );
                }
                return Rect::new(
                    out_geo.loc.x,
                    out_geo.loc.y,
                    out_geo.size.w.max(1),
                    out_geo.size.h.max(1),
                );
            }
        }
        Rect::new(0, 0, self.output_size.w.max(1), self.output_size.h.max(1))
    }

    pub fn run_exec_once(&self) {
        for cmd in &self.config.exec_once {
            self.spawn_command(cmd);
        }
    }

    pub fn spawn_command(&self, cmd: &str) {
        let mut command = Command::new("sh");
        command.arg("-c").arg(cmd);
        command.env("WAYLAND_DISPLAY", &self.socket_name);
        if crate::PINNED_EGL_VENDOR_INTERNALLY.load(std::sync::atomic::Ordering::Relaxed)
            && !self.config.env.contains_key("__EGL_VENDOR_LIBRARY_FILENAMES")
        {
            command.env_remove("__EGL_VENDOR_LIBRARY_FILENAMES");
        }
        #[cfg(feature = "xwayland")]
        if let Some(ref disp) = self.x11_display {
            command.env("DISPLAY", disp);
        }
        for (k, v) in &self.config.env {
            command.env(k, v);
        }
        match command.spawn() {
            Ok(_) => info!(cmd, socket = ?self.socket_name, "spawned command"),
            Err(err) => warn!(cmd, ?err, "failed to spawn command"),
        }
    }

    pub fn reload_config(&mut self) -> Option<Vec<PathBuf>> {
        let path = self.config_path.clone()?;
        if !path.exists() {
            return None;
        }
        match load_from_file(&path) {
            Ok(new_cfg) => {
                let watched = new_cfg.watched_files.clone();
                let kb_changed = new_cfg.input.kb_layout != self.config.input.kb_layout
                    || new_cfg.input.kb_variant != self.config.input.kb_variant
                    || new_cfg.input.kb_options != self.config.input.kb_options
                    || new_cfg.input.repeat_rate != self.config.input.repeat_rate
                    || new_cfg.input.repeat_delay != self.config.input.repeat_delay;

                let cursor_changed = new_cfg.env.get("XCURSOR_THEME")
                    != self.config.env.get("XCURSOR_THEME")
                    || new_cfg.env.get("XCURSOR_SIZE") != self.config.env.get("XCURSOR_SIZE");

                self.config = new_cfg;

                if cursor_changed {
                    self.cursor_manager = CursorManager::from_config_env(&self.config.env);
                }

                if kb_changed {
                    let layout = self.config.input.kb_layout.clone();
                    let variant = self.config.input.kb_variant.clone();
                    let options = (!self.config.input.kb_options.is_empty())
                        .then(|| self.config.input.kb_options.clone());
                    let repeat_rate = self.config.input.repeat_rate;
                    let repeat_delay = self.config.input.repeat_delay;

                    if let Some(kbd) = self.seat.get_keyboard() {
                        let xkb = XkbConfig {
                            rules: "",
                            model: "",
                            layout: &layout,
                            variant: &variant,
                            options,
                        };
                        if let Err(err) = kbd.set_xkb_config(self, xkb) {
                            warn!(?err, "failed to update xkb config on reload");
                        }
                        kbd.change_repeat_info(repeat_rate, repeat_delay);
                    }
                }

                info!(
                    path = %path.display(),
                    binds = self.config.binds.len(),
                    rules = self.config.window_rules.len(),
                    "hot-reloaded ezwm.lua"
                );
                self.apply_monitor_layout_from_config();
                self.relayout();
                self.needs_redraw = true;
                crate::trim_heap();
                Some(watched)
            }
            Err(err) => {
                warn!(path = %path.display(), ?err, "config reload failed; keeping previous config");
                None
            }
        }
    }

    pub fn register_toplevel(&mut self, toplevel: ToplevelSurface) -> WindowId {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;

        let wl_surface_id = toplevel.wl_surface().id();
        let (app_id, title) = read_toplevel_meta(&toplevel);
        let rules = evaluate_rules(
            &self.config.window_rules,
            &WindowMeta {
                app_id: &app_id,
                title: &title,
                is_xwayland: false,
                is_floating: false,
            },
        );

        let window = Window::new_wayland_window(toplevel);
        let output_name = self.active_output.clone();
        let area = self.workspace_area_for_output(&output_name);
        let dcfg = self.config.dwindle_config();
        let target_ws = rules.workspace.map(WorkspaceId::Number);

        if rules.float == Some(true) {
            let mut rect = default_floating_rect(area, rules.size);
            if let Some((x, y)) = rules.position {
                rect.x = area.x + x;
                rect.y = area.y + y;
            }
            self.workspaces
                .insert_floating(&output_name, target_ws, id, rect);
        } else {
            self.workspaces.insert_tiled(
                &output_name,
                target_ws,
                id,
                self.focused_window,
                area,
                &dcfg,
            );
        }

        if rules.suppress_maximize {
            self.suppress_maximize.insert(id);
        }
        if !app_id.is_empty() || !title.is_empty() {
            self.rules_evaluated.insert(id);
        }

        self.windows.insert(id, window);
        self.borders
            .insert(id, WindowBorder::new(self.config.active_border_color));
        self.surface_to_id.insert(wl_surface_id, id);

        info!(?id, output = %output_name, app_id, total = self.windows.len(), "mapped new toplevel");

        if !rules.no_focus && self.workspaces.is_window_visible(&output_name, id) {
            self.focused_layer = None;
            self.focused_window = Some(id);
        }
        self.relayout_output(&output_name);
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        id
    }

    pub fn try_apply_window_rules_on_commit(&mut self, id: WindowId) {
        if self.rules_evaluated.contains(&id) {
            return;
        }
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let (app_id, title) = read_toplevel_meta(toplevel);
        if app_id.is_empty() && title.is_empty() {
            return;
        }
        self.rules_evaluated.insert(id);

        let Some((output_name, ws_id)) = self.workspaces.find_window(id) else {
            return;
        };
        let is_floating = self
            .workspaces
            .output(&output_name)
            .and_then(|o| o.workspace(&ws_id))
            .is_some_and(|ws| ws.is_floating(id));

        let effects = evaluate_rules(
            &self.config.window_rules,
            &WindowMeta {
                app_id: &app_id,
                title: &title,
                is_xwayland: false,
                is_floating,
            },
        );

        let mut changed = false;
        let area = self.workspace_area_for_output(&output_name);
        let dcfg = self.config.dwindle_config();

        if effects.suppress_maximize {
            self.suppress_maximize.insert(id);
        }
        if effects.float == Some(true)
            && !is_floating
            && self
                .workspaces
                .toggle_float(&output_name, id, area, &dcfg)
                == Some(true)
        {
            let mut rect = default_floating_rect(area, effects.size);
            if let Some((x, y)) = effects.position {
                rect.x = area.x + x;
                rect.y = area.y + y;
            }
            self.workspaces
                .output_mut(&output_name)
                .workspace_mut(&ws_id)
                .set_floating_rect(id, rect);
            changed = true;
        }
        if let Some(ws_num) = effects.workspace {
            self.workspaces.move_window_to_workspace(
                &output_name,
                id,
                WorkspaceId::Number(ws_num),
                area,
                &dcfg,
            );
            changed = true;
        }
        if changed {
            debug!(?id, app_id, ?effects, "applied deferred window rules");
            self.relayout_output(&output_name);
        }
    }

    pub fn unregister_surface(&mut self, surface: &WlSurface) {
        let Some(id) = self.surface_to_id.remove(&surface.id()) else {
            return;
        };
        if let Some(window) = self.windows.remove(&id) {
            self.space.unmap_elem(&window);
        }
        self.borders.remove(&id);
        self.rules_evaluated.remove(&id);
        self.suppress_maximize.remove(&id);

        if matches!(
            self.pointer_grab,
            Some(PointerGrab::Move { win_id, .. })
                | Some(PointerGrab::ResizeFloat { win_id, .. })
                | Some(PointerGrab::ResizeTiled { win_id, .. })
                if win_id == id
        ) {
            self.pointer_grab = None;
        }

        let removed = self
            .workspaces
            .remove_window(id, self.config.dwindle.preserve_split);

        info!(?id, remaining = self.windows.len(), "unmapped toplevel");

        let output_name = removed
            .as_ref()
            .map(|(o, _, _)| o.clone())
            .unwrap_or_else(|| self.active_output.clone());

        if self.focused_window == Some(id) {
            let suggested = removed.and_then(|(_, _, next)| next);
            let fallback = suggested.or_else(|| {
                self.workspaces
                    .output(&output_name)
                    .and_then(|o| o.active_workspace().any_window())
            });
            self.focused_window = fallback;
        }
        self.relayout_output(&output_name);
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
    }

    pub fn window_id_for_surface(&self, surface: &WlSurface) -> Option<WindowId> {
        self.surface_to_id.get(&surface.id()).copied()
    }

    /// Constrains an `xdg_popup` within the bounds of its root output using its `xdg_positioner`.
    pub fn unconstrain_popup(&self, popup: &PopupSurface) {
        let popup_kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&popup_kind) else {
            return;
        };

        let target = if let Some(id) = self.window_id_for_surface(&root) {
            let Some(window) = self.windows.get(&id) else {
                return;
            };
            let Some(elem_loc) = self.space.element_location(window) else {
                return;
            };
            let output = self
                .space
                .outputs_for_element(window)
                .into_iter()
                .next()
                .or_else(|| {
                    let center = Point::<f64, Logical>::from((
                        elem_loc.x as f64 + window.geometry().size.w as f64 * 0.5,
                        elem_loc.y as f64 + window.geometry().size.h as f64 * 0.5,
                    ));
                    self.space.output_under(center).next().cloned()
                })
                .or_else(|| self.active_output_obj().cloned());
            let Some(output) = output else {
                return;
            };
            let Some(mut out_geo) = self.space.output_geometry(&output) else {
                return;
            };
            out_geo.loc -= elem_loc;
            out_geo.loc -= get_popup_toplevel_coords(&popup_kind);
            out_geo
        } else {
            let mut layer_target = None;
            for output in &self.outputs {
                let map = layer_map_for_output(output);
                if let Some(layer) = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL) {
                    if let (Some(out_geo), Some(layer_geo)) =
                        (self.space.output_geometry(output), map.layer_geometry(layer))
                    {
                        let mut target = Rectangle::from_size(out_geo.size);
                        target.loc -= layer_geo.loc;
                        target.loc -= get_popup_toplevel_coords(&popup_kind);
                        layer_target = Some(target);
                        break;
                    }
                }
            }
            let Some(target) = layer_target else {
                return;
            };
            target
        };

        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// Sends the initial `xdg_popup.configure` + `xdg_surface.configure` after the client's
    /// initial commit (and again if an unmapped popup is re-mapped).
    pub fn ensure_popup_initial_configure(&mut self, surface: &WlSurface) {
        if let Some(PopupKind::Xdg(popup)) = self.popup_manager.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                self.unconstrain_popup(&popup);
                if let Err(err) = popup.send_configure() {
                    warn!(?err, "failed to send initial xdg_popup configure");
                }
            }
        }
    }

    #[cfg(feature = "xwayland")]
    pub fn register_x11_window(&mut self, x11: X11Surface) -> WindowId {
        let x11_id = x11.window_id();
        if let Some(&existing) = self.x11_window_to_id.get(&x11_id) {
            return existing;
        }

        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;

        let app_id = x11.class();
        let title = x11.title();
        let wants_float = x11.is_popup()
            || x11.is_transient_for().is_some()
            || x11
                .size_hints()
                .is_some_and(|h| h.min_size.is_some() && h.min_size == h.max_size);

        let rules = evaluate_rules(
            &self.config.window_rules,
            &WindowMeta {
                app_id: &app_id,
                title: &title,
                is_xwayland: true,
                is_floating: wants_float,
            },
        );

        let output_name = self.active_output.clone();
        let area = self.workspace_area_for_output(&output_name);
        let dcfg = self.config.dwindle_config();
        let target_ws = rules.workspace.map(WorkspaceId::Number);
        let should_float = rules.float.unwrap_or(wants_float);

        if should_float {
            let mut rect = default_floating_rect(area, rules.size);
            if let Some((x, y)) = rules.position {
                rect.x = area.x + x;
                rect.y = area.y + y;
            }
            self.workspaces
                .insert_floating(&output_name, target_ws, id, rect);
        } else {
            self.workspaces.insert_tiled(
                &output_name,
                target_ws,
                id,
                self.focused_window,
                area,
                &dcfg,
            );
        }

        if let Some(wl_surf) = x11.wl_surface() {
            self.surface_to_id.insert(wl_surf.id(), id);
        }
        let window = Window::new_x11_window(x11);
        self.windows.insert(id, window);
        self.borders
            .insert(id, WindowBorder::new(self.config.active_border_color));
        self.x11_window_to_id.insert(x11_id, id);

        info!(?id, x11_id, class = %app_id, float = should_float, "mapped new X11 window");

        if !rules.no_focus && self.workspaces.is_window_visible(&output_name, id) {
            self.focused_layer = None;
            self.focused_window = Some(id);
        }
        self.relayout_output(&output_name);
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        id
    }

    #[cfg(feature = "xwayland")]
    pub fn associate_x11_surface(&mut self, wl_surface: WlSurface, surface: X11Surface) {
        if let Some(&id) = self.x11_window_to_id.get(&surface.window_id()) {
            self.surface_to_id.insert(wl_surface.id(), id);
            if self.focused_window == Some(id) {
                self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
            }
        }
        self.needs_redraw = true;
    }

    #[cfg(feature = "xwayland")]
    pub fn unregister_x11_window(&mut self, x11_id: u32) {
        let Some(id) = self.x11_window_to_id.remove(&x11_id) else {
            return;
        };
        if let Some(window) = self.windows.remove(&id) {
            if let Some(surf) = window.wl_surface() {
                self.surface_to_id.remove(&surf.id());
            }
            self.space.unmap_elem(&window);
        }
        self.borders.remove(&id);
        self.rules_evaluated.remove(&id);
        self.suppress_maximize.remove(&id);

        let removed = self
            .workspaces
            .remove_window(id, self.config.dwindle.preserve_split);
        let output_name = removed
            .as_ref()
            .map(|(o, _, _)| o.clone())
            .unwrap_or_else(|| self.active_output.clone());

        if self.focused_window == Some(id) {
            let suggested = removed.and_then(|(_, _, next)| next);
            self.focused_window = suggested.or_else(|| {
                self.workspaces
                    .output(&output_name)
                    .and_then(|o| o.active_workspace().any_window())
            });
        }
        self.relayout_output(&output_name);
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
    }

    #[cfg(feature = "xwayland")]
    pub fn handle_x11_fullscreen_request(&mut self, x11_id: u32, fullscreen: bool) {
        let Some(&id) = self.x11_window_to_id.get(&x11_id) else {
            return;
        };
        let Some((output_name, ws_id)) = self.workspaces.find_window(id) else {
            return;
        };
        self.workspaces
            .output_mut(&output_name)
            .workspace_mut(&ws_id)
            .fullscreen = if fullscreen { Some(id) } else { None };
        self.relayout_output(&output_name);
    }

    pub fn handle_maximize_request(&mut self, toplevel: &ToplevelSurface) {
        if let Some(id) = self.window_id_for_surface(toplevel.wl_surface()) {
            if self.suppress_maximize.contains(&id) {
                debug!(?id, "suppressed maximize request via window_rules");
                toplevel.send_configure();
                return;
            }
        }
        toplevel.send_configure();
    }

    pub fn handle_fullscreen_request(&mut self, toplevel: &ToplevelSurface, fullscreen: bool) {
        let Some(id) = self.window_id_for_surface(toplevel.wl_surface()) else {
            return;
        };
        let Some((output_name, ws_id)) = self.workspaces.find_window(id) else {
            return;
        };
        let ws = self
            .workspaces
            .output_mut(&output_name)
            .workspace_mut(&ws_id);
        ws.fullscreen = if fullscreen { Some(id) } else { None };
        self.relayout_output(&output_name);
    }

    /// Grants keyboard focus to an Overlay/Top layer surface that requested exclusive interactivity
    /// (e.g. fuzzel, wofi, Noctalia launcher).
    pub fn update_layer_focus_on_change(&mut self, output: &Output, hint: Option<&WlSurface>) {
        let exclusive_surface = {
            let map = layer_map_for_output(output);
            let find_exclusive = |layer: Layer| {
                map.layers_on(layer)
                    .rev()
                    .find(|l| {
                        let kb = with_states(l.wl_surface(), |states| {
                            states
                                .cached_state
                                .get::<LayerSurfaceCachedState>()
                                .current()
                                .keyboard_interactivity
                        });
                        kb == KeyboardInteractivity::Exclusive
                    })
                    .map(|l| l.wl_surface().clone())
            };
            find_exclusive(Layer::Overlay).or_else(|| find_exclusive(Layer::Top))
        };

        if let Some(excl) = exclusive_surface {
            self.focused_layer = Some(excl);
            self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        } else if let Some(h) = hint {
            if self.focused_layer.as_ref() == Some(h) {
                self.focused_layer = None;
                self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
            }
        }
    }

    pub fn focus_layer_surface(&mut self, surface: WlSurface, serial: Serial) {
        self.focused_layer = Some(surface);
        self.sync_keyboard_focus(serial);
    }

    pub fn focus_window(&mut self, target: Option<WindowId>, serial: Serial) {
        self.focused_layer = None;
        let changed = self.focused_window != target;

        if changed {
            if let Some(prev_id) = self.focused_window {
                if let Some(prev_win) = self.windows.get(&prev_id) {
                    prev_win.set_activated(false);
                    if let Some(toplevel) = prev_win.toplevel() {
                        toplevel.send_pending_configure();
                    }
                }
                if let Some(border) = self.borders.get_mut(&prev_id) {
                    border.set_color(self.config.inactive_border_color);
                }
            }
            self.focused_window = target;
        }

        if let Some(id) = target {
            let mut restack_output: Option<String> = None;
            if let Some((out_name, ws_id)) = self.workspaces.find_window(id) {
                self.active_output = out_name.clone();
                let ws = self
                    .workspaces
                    .output_mut(&out_name)
                    .workspace_mut(&ws_id);
                ws.last_focused = Some(id);
                if ws.is_floating(id) {
                    ws.raise_floating(id);
                    restack_output = Some(out_name);
                }
            }
            if let Some(win) = self.windows.get(&id) {
                win.set_activated(true);
                if changed {
                    if let Some(toplevel) = win.toplevel() {
                        toplevel.send_pending_configure();
                    }
                }
            }
            if let Some(border) = self.borders.get_mut(&id) {
                border.set_color(self.config.active_border_color);
            }
            if let Some(out_name) = restack_output {
                self.restack_output_windows(&out_name);
            }
        }

        self.sync_keyboard_focus(serial);
        if changed {
            self.needs_redraw = true;
        }
    }

    pub fn sync_keyboard_focus(&mut self, serial: Serial) {
        if let Some(layer_surf) = self.focused_layer.clone() {
            if layer_surf.is_alive() {
                if let Some(keyboard) = self.seat.get_keyboard() {
                    if keyboard.current_focus().as_ref() != Some(&layer_surf) {
                        keyboard.set_focus(self, Some(layer_surf), serial);
                    }
                }
                return;
            } else {
                self.focused_layer = None;
            }
        }

        let valid_focus = self
            .focused_window
            .filter(|id| {
                self.workspaces
                    .find_window(*id)
                    .is_some_and(|(o, _)| self.workspaces.is_window_visible(&o, *id))
            })
            .or_else(|| {
                self.workspaces
                    .output(&self.active_output)
                    .and_then(|o| o.active_workspace().any_window())
            });
        self.focused_window = valid_focus;

        let target_surface = valid_focus.and_then(|id| {
            let win = self.windows.get(&id)?;
            if let Some(t) = win.toplevel() {
                return Some(t.wl_surface().clone());
            }
            #[cfg(feature = "xwayland")]
            if let Some(x11) = win.x11_surface() {
                return x11.wl_surface();
            }
            None
        });

        if let Some(keyboard) = self.seat.get_keyboard() {
            if keyboard.current_focus().as_ref() != target_surface.as_ref() {
                keyboard.set_focus(self, target_surface, serial);
            }
        }
    }

    pub fn release_all_pressed_keys(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let pressed: Vec<Keycode> = keyboard.pressed_keys().into_iter().collect();
        self.suppressed_keys.clear();
        self.pointer_grab = None;
        if pressed.is_empty() {
            return;
        }
        let time = self.start_time.elapsed().as_millis() as u32;
        for keycode in pressed {
            keyboard.input::<(), _>(
                self,
                keycode,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Forward,
            );
        }
    }

    pub fn relayout(&mut self) {
        let output_names: Vec<String> = if self.outputs.is_empty() {
            vec![self.active_output.clone()]
        } else {
            self.outputs.iter().map(|o| o.name()).collect()
        };
        for name in output_names {
            self.relayout_output(&name);
        }
    }

    pub fn relayout_output(&mut self, output_name: &str) {
        let area = self.workspace_area_for_output(output_name);
        let dcfg = self.config.dwindle_config();
        let border_size = self.config.general.border_size.max(0);

        let placements = self
            .workspaces
            .compute_visible_placements(output_name, area, &dcfg);
        let visible_ids: HashSet<WindowId> = placements.iter().map(|p| p.id).collect();

        // Unmap windows belonging to `output_name` that are not currently visible.
        let to_unmap: Vec<Window> = self
            .windows
            .iter()
            .filter_map(|(&id, win)| {
                if visible_ids.contains(&id) {
                    return None;
                }
                let belongs = self
                    .workspaces
                    .find_window(id)
                    .is_some_and(|(o, _)| o == output_name);
                belongs.then(|| win.clone())
            })
            .collect();
        for win in to_unmap {
            self.space.unmap_elem(&win);
        }

        let mut visible_borders = HashSet::with_capacity(placements.len());
        debug!(output = %output_name, count = placements.len(), ?area, "applying output relayout");

        for p in &placements {
            let Some(window) = self.windows.get(&p.id).cloned() else {
                continue;
            };
            let is_focused = self.focused_window == Some(p.id);
            let border_color = if is_focused {
                self.config.active_border_color
            } else {
                self.config.inactive_border_color
            };

            let effective_border = if p.is_fullscreen { 0 } else { border_size };
            let inner_rect = p.outer_rect.inset(effective_border);

            self.borders
                .entry(p.id)
                .or_insert_with(|| WindowBorder::new(border_color))
                .update(p.outer_rect, effective_border, border_color);
            if effective_border > 0 {
                visible_borders.insert(p.id);
            }

            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| {
                    state.size = Some(Size::from((inner_rect.w, inner_rect.h)));
                    if p.is_fullscreen {
                        state.states.set(xdg_toplevel::State::Fullscreen);
                        state.states.unset(xdg_toplevel::State::TiledLeft);
                        state.states.unset(xdg_toplevel::State::TiledRight);
                        state.states.unset(xdg_toplevel::State::TiledTop);
                        state.states.unset(xdg_toplevel::State::TiledBottom);
                    } else if p.is_floating {
                        state.states.unset(xdg_toplevel::State::Fullscreen);
                        state.states.unset(xdg_toplevel::State::TiledLeft);
                        state.states.unset(xdg_toplevel::State::TiledRight);
                        state.states.unset(xdg_toplevel::State::TiledTop);
                        state.states.unset(xdg_toplevel::State::TiledBottom);
                    } else {
                        state.states.unset(xdg_toplevel::State::Fullscreen);
                        state.states.set(xdg_toplevel::State::TiledLeft);
                        state.states.set(xdg_toplevel::State::TiledRight);
                        state.states.set(xdg_toplevel::State::TiledTop);
                        state.states.set(xdg_toplevel::State::TiledBottom);
                    }
                    if is_focused {
                        state.states.set(xdg_toplevel::State::Activated);
                    } else {
                        state.states.unset(xdg_toplevel::State::Activated);
                    }
                });
                toplevel.send_pending_configure();
            }

            #[cfg(feature = "xwayland")]
            if let Some(x11) = window.x11_surface() {
                let rect = Rectangle::new(
                    Point::from((inner_rect.x, inner_rect.y)),
                    Size::from((inner_rect.w, inner_rect.h)),
                );
                let _ = x11.configure(rect);
                let _ = x11.set_fullscreen(p.is_fullscreen);
                let _ = x11.set_activated(is_focused);
            }

            self.space
                .map_element(window, (inner_rect.x, inner_rect.y), false);
        }

        self.visible_borders_by_output
            .insert(output_name.to_string(), visible_borders);

        // Enforce strict bottom-to-top Z-order: tiled -> floating (raised order) -> special -> fullscreen -> X11 OR popups.
        for p in &placements {
            if let Some(win) = self.windows.get(&p.id) {
                self.space.raise_element(win, false);
            }
        }
        #[cfg(feature = "xwayland")]
        for or_win in self.override_redirect_windows.values() {
            self.space.raise_element(or_win, false);
        }
        self.sync_ext_workspaces();
        self.needs_redraw = true;
    }

    /// Re-applies strict bottom-to-top stacking (tiled below floating, focused floating on top)
    /// for `output_name` without reconfiguring client sizes.
    fn restack_output_windows(&mut self, output_name: &str) {
        let area = self.workspace_area_for_output(output_name);
        let dcfg = self.config.dwindle_config();
        let placements = self
            .workspaces
            .compute_visible_placements(output_name, area, &dcfg);
        for p in &placements {
            if let Some(win) = self.windows.get(&p.id) {
                self.space.raise_element(win, false);
            }
        }
        #[cfg(feature = "xwayland")]
        for or_win in self.override_redirect_windows.values() {
            self.space.raise_element(or_win, false);
        }
        self.needs_redraw = true;
    }

    pub fn window_id_for_window(&self, window: &Window) -> Option<WindowId> {
        window
            .wl_surface()
            .and_then(|s| self.surface_to_id.get(&s.id()).copied())
    }

    pub fn border_render_elements_for_window(
        &self,
        output_name: &str,
        window: &Window,
        output_origin: Point<i32, Logical>,
        scale: Scale<f64>,
        out: &mut Vec<SolidColorRenderElement>,
    ) {
        let Some(visible) = self.visible_borders_by_output.get(output_name) else {
            return;
        };
        let Some(id) = self.window_id_for_window(window) else {
            return;
        };
        if !visible.contains(&id) {
            return;
        }
        if let Some(border) = self.borders.get(&id) {
            border.render_elements(output_origin, scale, out);
        }
    }

    pub fn send_frames_for_output(&self, output: &Output) {
        let elapsed = self.start_time.elapsed();
        for window in self.space.elements() {
            window.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
        let map = layer_map_for_output(output);
        for layer in map.layers() {
            layer.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
        if let Some(lock_surf) = self.lock_surfaces.get(&output.name()) {
            smithay::desktop::utils::send_frames_surface_tree(
                lock_surf.wl_surface(),
                output,
                elapsed,
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
        if let CursorImageStatus::Surface(ref surf) = self.cursor_status {
            smithay::desktop::utils::send_frames_surface_tree(
                surf,
                output,
                elapsed,
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
    }

    pub fn execute_action(&mut self, action: Action) {
        match action {
            Action::Exec(cmd) => self.spawn_command(&cmd),
            Action::Close => self.close_focused_window(),
            Action::Fullscreen => {
                if let Some(id) = self.focused_window {
                    let out = self.active_output.clone();
                    if self.workspaces.toggle_fullscreen(&out, id).is_some() {
                        self.relayout_output(&out);
                    }
                }
            }
            Action::ToggleFloat => {
                if let Some(id) = self.focused_window {
                    let out = self.active_output.clone();
                    let area = self.workspace_area_for_output(&out);
                    let dcfg = self.config.dwindle_config();
                    if self.workspaces.toggle_float(&out, id, area, &dcfg).is_some() {
                        self.relayout_output(&out);
                    }
                }
            }
            Action::TogglePseudo => {
                if let Some(id) = self.focused_window {
                    let out = self.active_output.clone();
                    let area = self.workspace_area_for_output(&out);
                    if self.workspaces.toggle_pseudo(&out, id, area).is_some() {
                        self.relayout_output(&out);
                    }
                }
            }
            Action::ToggleSplit => self.toggle_focused_split(),
            Action::ResizeRatio(delta) => {
                if let Some(id) = self.focused_window {
                    let out = self.active_output.clone();
                    if self.workspaces.adjust_split_ratio(&out, id, delta) {
                        self.relayout_output(&out);
                    }
                }
            }
            Action::Focus(dir) => self.focus_direction(dir),
            Action::Move(dir) => self.swap_direction(dir),
            Action::Workspace(target) => self.switch_workspace(target),
            Action::MoveToWorkspace(num) => {
                self.move_focused_to_workspace(WorkspaceId::Number(num));
            }
            Action::FocusMonitor(target) => self.focus_monitor(target),
            Action::MoveToMonitor(target) => self.move_focused_to_monitor(target),
            Action::ToggleSpecial(name) => {
                let out = self.active_output.clone();
                let opened = self.workspaces.output_mut(&out).toggle_special(&name);
                info!(output = %out, special = %name, opened, "toggled special workspace");
                self.focused_layer = None;
                self.focused_window = self
                    .workspaces
                    .output(&out)
                    .and_then(|o| o.active_workspace().any_window());
                self.relayout_output(&out);
                self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
            }
            Action::MoveToSpecial(name) => {
                self.move_focused_to_workspace(WorkspaceId::Special(name));
            }
            Action::MouseDrag => self.start_mouse_drag(),
            Action::MouseResize => self.start_mouse_resize(),
            Action::ReloadConfig => {
                let _ = self.reload_config();
            }
            Action::Quit => {
                info!("quit action triggered");
                self.loop_signal.stop();
            }
        }
    }

    pub fn switch_workspace(&mut self, target: WorkspaceTarget) {
        let out = self.active_output.clone();
        self.switch_workspace_inner(&out, target);
    }

    pub fn switch_workspace_on_output(&mut self, output_name: &str, ws_num: u32) {
        if self.output_by_name(output_name).is_none() {
            return;
        }
        self.active_output = output_name.to_string();
        self.switch_workspace_inner(output_name, WorkspaceTarget::Number(ws_num));
    }

    fn switch_workspace_inner(&mut self, out: &str, target: WorkspaceTarget) {
        let next = self.workspaces.output_mut(out).switch_workspace(target);
        debug!(output = %out, workspace = next, "switched workspace");
        self.pointer_grab = None;
        self.focused_layer = None;
        self.focused_window = self
            .workspaces
            .output(out)
            .and_then(|o| o.active_workspace().any_window());
        self.relayout_output(out);
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
    }

    pub fn lock_surface_under_pointer(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        let out = self.active_output_obj()?;
        let lock_surf = self.lock_surfaces.get(&out.name())?;
        let geo = self.space.output_geometry(out)?;
        Some((lock_surf.wl_surface().clone(), geo.loc.to_f64()))
    }

    pub fn move_focused_to_workspace(&mut self, target: WorkspaceId) {
        let Some(id) = self.focused_window else {
            return;
        };
        let out = self.active_output.clone();
        let area = self.workspace_area_for_output(&out);
        let dcfg = self.config.dwindle_config();
        if let Some(suggested) =
            self.workspaces
                .move_window_to_workspace(&out, id, target.clone(), area, &dcfg)
        {
            debug!(?id, output = %out, ?target, "moved window to workspace");
            self.focused_window = suggested;
            self.relayout_output(&out);
            self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        }
    }

    fn resolve_target_monitor(&self, target: MonitorTarget) -> Option<String> {
        if self.outputs.len() <= 1 {
            return None;
        }
        let cur_idx = self
            .outputs
            .iter()
            .position(|o| o.name() == self.active_output)
            .unwrap_or(0);

        match target {
            MonitorTarget::Next => Some(self.outputs[(cur_idx + 1) % self.outputs.len()].name()),
            MonitorTarget::Prev => {
                Some(self.outputs[(cur_idx + self.outputs.len() - 1) % self.outputs.len()].name())
            }
            MonitorTarget::Direction(dir) => {
                let cur_geo = self.space.output_geometry(&self.outputs[cur_idx])?;
                let cur_cx = cur_geo.loc.x + cur_geo.size.w / 2;
                let cur_cy = cur_geo.loc.y + cur_geo.size.h / 2;

                let mut best: Option<(String, i64)> = None;
                for out in &self.outputs {
                    if out.name() == self.active_output {
                        continue;
                    }
                    let Some(geo) = self.space.output_geometry(out) else {
                        continue;
                    };
                    let cx = geo.loc.x + geo.size.w / 2;
                    let cy = geo.loc.y + geo.size.h / 2;
                    let dx = (cx - cur_cx) as i64;
                    let dy = (cy - cur_cy) as i64;

                    let valid = match dir {
                        Direction::Left => dx < 0,
                        Direction::Right => dx > 0,
                        Direction::Up => dy < 0,
                        Direction::Down => dy > 0,
                    };
                    if valid {
                        let dist = dx * dx + dy * dy;
                        if best.as_ref().is_none_or(|(_, b)| dist < *b) {
                            best = Some((out.name(), dist));
                        }
                    }
                }
                best.map(|(n, _)| n)
            }
        }
    }

    pub fn focus_monitor(&mut self, target: MonitorTarget) {
        let Some(next_output) = self.resolve_target_monitor(target) else {
            return;
        };
        self.active_output = next_output.clone();
        let next_win = self
            .workspaces
            .output(&next_output)
            .and_then(|o| o.active_workspace().any_window());
        self.focus_window(next_win, SERIAL_COUNTER.next_serial());
    }

    pub fn move_focused_to_monitor(&mut self, target: MonitorTarget) {
        let Some(id) = self.focused_window else {
            return;
        };
        let Some(dst_output) = self.resolve_target_monitor(target) else {
            return;
        };
        let src_output = self.active_output.clone();
        let dst_area = self.workspace_area_for_output(&dst_output);
        let dcfg = self.config.dwindle_config();

        if self
            .workspaces
            .move_window_to_output(&src_output, &dst_output, id, dst_area, &dcfg)
            .is_some()
        {
            self.active_output = dst_output.clone();
            self.relayout_output(&src_output);
            self.relayout_output(&dst_output);
            self.focus_window(Some(id), SERIAL_COUNTER.next_serial());
        }
    }

    pub fn start_mouse_drag(&mut self) {
        let Some(id) = self.window_id_under_pointer().or(self.focused_window) else {
            return;
        };
        self.focus_window(Some(id), SERIAL_COUNTER.next_serial());

        let Some((output_name, _)) = self.workspaces.find_window(id) else {
            return;
        };
        let area = self.workspace_area_for_output(&output_name);
        let dcfg = self.config.dwindle_config();

        let already_floating = self
            .workspaces
            .output(&output_name)
            .and_then(|o| o.find_window_workspace(id).and_then(|w| o.workspace(&w)))
            .is_some_and(|ws| ws.is_floating(id));

        if !already_floating {
            self.workspaces
                .toggle_float(&output_name, id, area, &dcfg);
            self.relayout_output(&output_name);
        }

        let start_rect = self
            .workspaces
            .output(&output_name)
            .and_then(|o| o.find_window_workspace(id).and_then(|w| o.workspace(&w)))
            .and_then(|ws| ws.floating_rect(id));

        if let Some(rect) = start_rect {
            self.pointer_grab = Some(PointerGrab::Move {
                win_id: id,
                output_name,
                start_pointer: self.pointer_location,
                start_rect: rect,
            });
        }
    }

    pub fn start_mouse_resize(&mut self) {
        let Some(id) = self.window_id_under_pointer().or(self.focused_window) else {
            return;
        };
        self.focus_window(Some(id), SERIAL_COUNTER.next_serial());

        let Some((output_name, _)) = self.workspaces.find_window(id) else {
            return;
        };
        let float_rect = self
            .workspaces
            .output(&output_name)
            .and_then(|o| o.find_window_workspace(id).and_then(|w| o.workspace(&w)))
            .and_then(|ws| ws.floating_rect(id));

        if let Some(rect) = float_rect {
            self.pointer_grab = Some(PointerGrab::ResizeFloat {
                win_id: id,
                output_name,
                start_pointer: self.pointer_location,
                start_rect: rect,
            });
        } else {
            self.pointer_grab = Some(PointerGrab::ResizeTiled {
                win_id: id,
                output_name,
                last_pointer: self.pointer_location,
            });
        }
    }

    pub fn update_pointer_grab(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(grab) = self.pointer_grab.clone() else {
            return false;
        };
        match grab {
            PointerGrab::Move {
                win_id,
                output_name,
                start_pointer,
                start_rect,
            } => {
                let dx = (pos.x - start_pointer.x).round() as i32;
                let dy = (pos.y - start_pointer.y).round() as i32;
                let new_rect =
                    Rect::new(start_rect.x + dx, start_rect.y + dy, start_rect.w, start_rect.h);
                if let Some(ws_id) = self
                    .workspaces
                    .output(&output_name)
                    .and_then(|o| o.find_window_workspace(win_id))
                {
                    self.workspaces
                        .output_mut(&output_name)
                        .workspace_mut(&ws_id)
                        .set_floating_rect(win_id, new_rect);
                    self.relayout_output(&output_name);
                }
            }
            PointerGrab::ResizeFloat {
                win_id,
                output_name,
                start_pointer,
                start_rect,
            } => {
                let dx = (pos.x - start_pointer.x).round() as i32;
                let dy = (pos.y - start_pointer.y).round() as i32;
                let new_rect = Rect::new(
                    start_rect.x,
                    start_rect.y,
                    (start_rect.w + dx).max(160),
                    (start_rect.h + dy).max(120),
                );
                if let Some(ws_id) = self
                    .workspaces
                    .output(&output_name)
                    .and_then(|o| o.find_window_workspace(win_id))
                {
                    self.workspaces
                        .output_mut(&output_name)
                        .workspace_mut(&ws_id)
                        .set_floating_rect(win_id, new_rect);
                    self.relayout_output(&output_name);
                }
            }
            PointerGrab::ResizeTiled {
                win_id,
                output_name,
                last_pointer,
            } => {
                let area = self.workspace_area_for_output(&output_name);
                let dx = pos.x - last_pointer.x;
                let dy = pos.y - last_pointer.y;
                let delta = if dx.abs() >= dy.abs() {
                    (dx / area.w.max(1) as f64) as f32
                } else {
                    (dy / area.h.max(1) as f64) as f32
                };
                if delta.abs() > 0.005 {
                    self.pointer_grab = Some(PointerGrab::ResizeTiled {
                        win_id,
                        output_name: output_name.clone(),
                        last_pointer: pos,
                    });
                    if self
                        .workspaces
                        .adjust_split_ratio(&output_name, win_id, delta)
                    {
                        self.relayout_output(&output_name);
                    }
                }
            }
        }
        true
    }

    pub fn close_focused_window(&mut self) {
        if let Some(id) = self.focused_window {
            if let Some(window) = self.windows.get(&id) {
                if let Some(toplevel) = window.toplevel() {
                    toplevel.send_close();
                } else {
                    #[cfg(feature = "xwayland")]
                    if let Some(x11) = window.x11_surface() {
                        let _ = x11.close();
                    }
                }
            }
        }
    }

    pub fn toggle_focused_split(&mut self) {
        if let Some(id) = self.focused_window {
            let out = self.active_output.clone();
            if self.workspaces.toggle_split(&out, id) {
                self.relayout_output(&out);
            }
        }
    }

    pub fn focus_direction(&mut self, dir: Direction) {
        let Some(focused) = self.focused_window else {
            self.focus_monitor(MonitorTarget::Direction(dir));
            return;
        };
        let out = self.active_output.clone();
        let area = self.workspace_area_for_output(&out);
        let dcfg = self.config.dwindle_config();
        if let Some(next) = self
            .workspaces
            .focus_direction(&out, focused, dir, area, &dcfg)
        {
            self.focus_window(Some(next), SERIAL_COUNTER.next_serial());
        } else {
            // Crossing the monitor edge seamlessly moves focus to the neighboring monitor.
            self.focus_monitor(MonitorTarget::Direction(dir));
        }
    }

    pub fn swap_direction(&mut self, dir: Direction) {
        let Some(focused) = self.focused_window else {
            return;
        };
        let out = self.active_output.clone();
        let area = self.workspace_area_for_output(&out);
        let dcfg = self.config.dwindle_config();
        if self
            .workspaces
            .swap_direction(&out, focused, dir, area, &dcfg)
        {
            self.relayout_output(&out);
        }
    }

    /// Hit-tests layer surfaces in strict Wayland Z-order:
    /// Overlay -> Top -> Space windows -> Bottom -> Background.
    /// Returns `(wl_surface, surface_origin, is_layer_interactive)`.
    pub fn surface_under_pointer_detailed(&self) -> Option<(WlSurface, Point<f64, Logical>, bool)> {
        let output = self
            .space
            .output_under(self.pointer_location)
            .next()
            .cloned()
            .or_else(|| self.active_output_obj().cloned());

        if let Some(ref output) = output {
            if let Some(out_geo) = self.space.output_geometry(output) {
                let rel_to_out = self.pointer_location - out_geo.loc.to_f64();
                let map = layer_map_for_output(output);

                for layer_kind in [Layer::Overlay, Layer::Top] {
                    if let Some(layer) = map.layer_under(layer_kind, rel_to_out) {
                        if let Some(layer_geo) = map.layer_geometry(layer) {
                            let rel_to_layer = rel_to_out - layer_geo.loc.to_f64();
                            if let Some((surf, surf_loc)) =
                                layer.surface_under(rel_to_layer, WindowSurfaceType::ALL)
                            {
                                let origin = (out_geo.loc + layer_geo.loc + surf_loc).to_f64();
                                let interactive = layer_is_keyboard_interactive(layer.wl_surface());
                                return Some((surf, origin, interactive));
                            }
                        }
                    }
                }
            }
        }

        // Window popups always sit above space window toplevels in Z-order.
        for window in self.space.elements().rev() {
            let Some(elem_loc) = self.space.element_location(window) else {
                continue;
            };
            let render_loc = elem_loc - window.geometry().loc;
            let rel = self.pointer_location - render_loc.to_f64();
            if let Some((surface, surf_loc)) = window.surface_under(
                rel,
                WindowSurfaceType::POPUP | WindowSurfaceType::SUBSURFACE,
            ) {
                return Some((surface, (render_loc + surf_loc).to_f64(), false));
            }
        }

        if let Some((window, win_loc)) = self.space.element_under(self.pointer_location) {
            let rel = self.pointer_location - win_loc.to_f64();
            if let Some((surface, surf_loc)) =
                window.surface_under(rel, WindowSurfaceType::ALL)
            {
                return Some((surface, (win_loc + surf_loc).to_f64(), false));
            }
        }

        if let Some(ref output) = output {
            if let Some(out_geo) = self.space.output_geometry(output) {
                let rel_to_out = self.pointer_location - out_geo.loc.to_f64();
                let map = layer_map_for_output(output);

                for layer_kind in [Layer::Bottom, Layer::Background] {
                    if let Some(layer) = map.layer_under(layer_kind, rel_to_out) {
                        if let Some(layer_geo) = map.layer_geometry(layer) {
                            let rel_to_layer = rel_to_out - layer_geo.loc.to_f64();
                            if let Some((surf, surf_loc)) =
                                layer.surface_under(rel_to_layer, WindowSurfaceType::ALL)
                            {
                                let origin = (out_geo.loc + layer_geo.loc + surf_loc).to_f64();
                                let interactive = layer_is_keyboard_interactive(layer.wl_surface());
                                return Some((surf, origin, interactive));
                            }
                        }
                    }
                }
            }
        }

        None
    }

    pub fn surface_under_pointer(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.surface_under_pointer_detailed()
            .map(|(s, loc, _)| (s, loc))
    }

    pub fn window_id_under_pointer(&self) -> Option<WindowId> {
        for window in self.space.elements().rev() {
            let Some(elem_loc) = self.space.element_location(window) else {
                continue;
            };
            let render_loc = elem_loc - window.geometry().loc;
            let rel = self.pointer_location - render_loc.to_f64();
            if window
                .surface_under(rel, WindowSurfaceType::POPUP | WindowSurfaceType::SUBSURFACE)
                .is_some()
            {
                return self.window_id_for_window(window);
            }
        }
        let (window, _) = self.space.element_under(self.pointer_location)?;
        if let Some(toplevel) = window.toplevel() {
            return self.window_id_for_surface(toplevel.wl_surface());
        }
        #[cfg(feature = "xwayland")]
        if let Some(x11) = window.x11_surface() {
            return self.x11_window_to_id.get(&x11.window_id()).copied();
        }
        None
    }

    pub fn clamp_pointer_to_outputs(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for out in &self.outputs {
            if let Some(geo) = self.space.output_geometry(out) {
                min_x = min_x.min(geo.loc.x);
                min_y = min_y.min(geo.loc.y);
                max_x = max_x.max(geo.loc.x + geo.size.w);
                max_y = max_y.max(geo.loc.y + geo.size.h);
            }
        }

        if min_x < max_x && min_y < max_y {
            Point::from((
                pos.x.clamp(min_x as f64, (max_x - 1).max(min_x) as f64),
                pos.y.clamp(min_y as f64, (max_y - 1).max(min_y) as f64),
            ))
        } else {
            Point::from((
                pos.x.clamp(0.0, (self.output_size.w - 1).max(0) as f64),
                pos.y.clamp(0.0, (self.output_size.h - 1).max(0) as f64),
            ))
        }
    }
}

fn layer_is_keyboard_interactive(surface: &WlSurface) -> bool {
    with_states(surface, |states| {
        let kb = states
            .cached_state
            .get::<LayerSurfaceCachedState>()
            .current()
            .keyboard_interactivity;
        matches!(
            kb,
            KeyboardInteractivity::Exclusive | KeyboardInteractivity::OnDemand
        )
    })
}

fn read_toplevel_meta(toplevel: &ToplevelSurface) -> (String, String) {
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .map(|data| {
                let guard = data.lock().unwrap();
                (
                    guard.app_id.clone().unwrap_or_default(),
                    guard.title.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::{
        input::pointer::CursorIcon,
        output::{Mode as OutputMode, PhysicalProperties, Subpixel},
        reexports::{calloop::EventLoop, wayland_server::Display},
    };

    fn make_test_state() -> (Display<EzwmState>, EventLoop<'static, ()>, EzwmState) {
        let event_loop: EventLoop<()> = EventLoop::try_new().unwrap();
        let display: Display<EzwmState> = Display::new().unwrap();
        let cfg = crate::config::parse_lua_str(crate::config::DEFAULT_CONFIG_LUA).unwrap();
        let state = EzwmState::new(
            display.handle(),
            event_loop.get_signal(),
            OsString::from("wayland-test"),
            cfg,
            None,
            "HDMI-A-1".to_string(),
            false,
        );
        (display, event_loop, state)
    }

    #[test]
    fn cursor_status_updates_and_marks_redraw() {
        let (_display, _el, mut state) = make_test_state();
        assert_eq!(state.cursor_status, CursorImageStatus::default_named());

        state.needs_redraw = false;
        state.set_cursor_image(CursorImageStatus::Named(CursorIcon::Text));
        assert_eq!(
            state.cursor_status,
            CursorImageStatus::Named(CursorIcon::Text)
        );
        assert!(state.needs_redraw);

        state.needs_redraw = false;
        state.set_cursor_image(CursorImageStatus::Hidden);
        assert_eq!(state.cursor_status, CursorImageStatus::Hidden);
        assert!(state.needs_redraw);
    }

    #[test]
    fn initial_output_centers_pointer_and_preserves_on_second_output() {
        let (_display, _el, mut state) = make_test_state();

        let out1 = Output::new(
            "HDMI-A-1".to_string(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "m1".into(),
            },
        );
        out1.change_current_state(
            Some(OutputMode {
                size: (1920, 1080).into(),
                refresh: 60_000,
            }),
            None,
            None,
            Some((0, 0).into()),
        );
        state.add_output(out1, (0, 0).into());
        assert_eq!(state.pointer_location, Point::from((960.0, 540.0)));

        // Adding a second monitor must not teleport the pointer.
        let out2 = Output::new(
            "DP-1".to_string(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "m2".into(),
            },
        );
        out2.change_current_state(
            Some(OutputMode {
                size: (1920, 1080).into(),
                refresh: 60_000,
            }),
            None,
            None,
            Some((1920, 0).into()),
        );
        state.add_output(out2, (1920, 0).into());
        assert_eq!(state.pointer_location, Point::from((960.0, 540.0)));
    }

    #[test]
    fn headless_foot_binds_cursor_shape_and_ssd_without_cursor_warning() {
        if std::process::Command::new("foot")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        use smithay::{
            reexports::calloop::{generic::Generic, Interest, Mode, PostAction},
            wayland::socket::ListeningSocketSource,
        };
        use std::{sync::Arc, time::Duration};

        struct Headless {
            state: EzwmState,
            display: Display<EzwmState>,
        }

        let mut event_loop: EventLoop<Headless> = EventLoop::try_new().unwrap();
        let handle = event_loop.handle();
        let signal = event_loop.get_signal();

        let mut display: Display<EzwmState> = Display::new().unwrap();
        let dh = display.handle();

        let socket = ListeningSocketSource::new_auto().unwrap();
        let socket_name = socket.socket_name().to_os_string();

        let cfg = crate::config::parse_lua_str(crate::config::DEFAULT_CONFIG_LUA).unwrap();
        let mut state = EzwmState::new(
            dh.clone(),
            signal,
            socket_name.clone(),
            cfg,
            None,
            "headless-1".to_string(),
            false,
        );

        let output = Output::new(
            "headless-1".to_string(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "ezwm".into(),
                model: "headless".into(),
            },
        );
        let _og = output.create_global::<EzwmState>(&dh);
        output.change_current_state(
            Some(OutputMode {
                size: (1280, 720).into(),
                refresh: 60_000,
            }),
            None,
            None,
            Some((0, 0).into()),
        );
        state.add_output(output, (0, 0).into());

        handle
            .insert_source(socket, |stream, _, data: &mut Headless| {
                data.display
                    .handle()
                    .insert_client(stream, Arc::new(ClientState::default()))
                    .unwrap();
            })
            .unwrap();
        let fd = display.backend().poll_fd().try_clone_to_owned().unwrap();
        handle
            .insert_source(
                Generic::new(fd, Interest::READ, Mode::Level),
                |_, _, data: &mut Headless| {
                    data.display.dispatch_clients(&mut data.state).unwrap();
                    Ok(PostAction::Continue)
                },
            )
            .unwrap();

        let mut data = Headless { state, display };

        let mut child = Command::new("foot")
            .env("WAYLAND_DISPLAY", &socket_name)
            .env("WAYLAND_DEBUG", "1")
            .arg("-e")
            .arg("sh")
            .arg("-c")
            .arg("sleep 1")
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let start = Instant::now();
        let mut moved_pointer = false;
        while start.elapsed() < Duration::from_millis(600) {
            event_loop
                .dispatch(Some(Duration::from_millis(15)), &mut data)
                .unwrap();
            data.display.dispatch_clients(&mut data.state).unwrap();
            data.state.space.refresh();

            // Move pointer over mapped foot window so foot sets its server-side cursor shape.
            if !moved_pointer && !data.state.windows.is_empty() {
                moved_pointer = true;
                let under = data.state.surface_under_pointer();
                if let Some(pointer) = data.state.seat.get_pointer() {
                    let pos = data.state.pointer_location;
                    pointer.motion(
                        &mut data.state,
                        under,
                        &smithay::input::pointer::MotionEvent {
                            location: pos,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: 10,
                        },
                    );
                    pointer.frame(&mut data.state);
                }
            }
            data.display.flush_clients().unwrap();
        }

        let _ = child.kill();
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            stderr.contains("wp_cursor_shape_manager_v1"),
            "foot must see and bind wp_cursor_shape_manager_v1; stderr:\n{stderr}"
        );
        for global in [
            "ext_workspace_manager_v1",
            "ext_session_lock_manager_v1",
            "zwp_idle_inhibit_manager_v1",
            "wp_fractional_scale_manager_v1",
            "zwlr_screencopy_manager_v1",
        ] {
            assert!(
                stderr.contains(global),
                "client registry must advertise {global}; stderr:\n{stderr}"
            );
        }
        assert!(
            !stderr.contains("does not implement server-side cursors"),
            "foot must NOT complain about missing server-side cursors; stderr:\n{stderr}"
        );
        assert!(
            !stderr.contains("no decoration manager available"),
            "foot must use SSD; stderr:\n{stderr}"
        );
        assert!(
            !stderr.contains("primary selection"),
            "foot must see primary selection; stderr:\n{stderr}"
        );
        assert!(
            !stderr.contains("XDG activation"),
            "foot must see xdg-activation; stderr:\n{stderr}"
        );
    }

    #[test]
    fn xdg_popup_initial_configure_unconstrains_and_marks_redraw_on_destroy() {
        use std::{
            io::{Read, Write},
            os::unix::net::UnixStream,
            sync::Arc,
        };

        fn send_msg(sock: &mut UnixStream, obj: u32, opcode: u16, payload: &[u8]) {
            let size = (8 + payload.len()) as u16;
            let mut buf = Vec::with_capacity(size as usize);
            buf.extend_from_slice(&obj.to_ne_bytes());
            let word1 = ((size as u32) << 16) | (opcode as u32);
            buf.extend_from_slice(&word1.to_ne_bytes());
            buf.extend_from_slice(payload);
            sock.write_all(&buf).unwrap();
        }

        fn wl_str(s: &str) -> Vec<u8> {
            let len = (s.len() + 1) as u32;
            let padded = ((len as usize) + 3) & !3;
            let mut out = Vec::with_capacity(4 + padded);
            out.extend_from_slice(&len.to_ne_bytes());
            out.extend_from_slice(s.as_bytes());
            out.resize(4 + padded, 0);
            out
        }

        fn drain_events(sock: &mut UnixStream) -> Vec<(u32, u16, Vec<u8>)> {
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match sock.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) => panic!("socket read failed: {e}"),
                }
            }
            let mut events = Vec::new();
            let mut off = 0;
            while off + 8 <= raw.len() {
                let obj = u32::from_ne_bytes(raw[off..off + 4].try_into().unwrap());
                let word1 = u32::from_ne_bytes(raw[off + 4..off + 8].try_into().unwrap());
                let size = (word1 >> 16) as usize;
                let opcode = (word1 & 0xffff) as u16;
                assert!(size >= 8 && off + size <= raw.len());
                events.push((obj, opcode, raw[off + 8..off + size].to_vec()));
                off += size;
            }
            events
        }

        let (mut display, _el, mut state) = make_test_state();
        let output = Output::new(
            "HDMI-A-1".to_string(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "m1".into(),
            },
        );
        let _og = output.create_global::<EzwmState>(&display.handle());
        output.change_current_state(
            Some(OutputMode {
                size: (1280, 720).into(),
                refresh: 60_000,
            }),
            None,
            None,
            Some((0, 0).into()),
        );
        state.add_output(output, (0, 0).into());

        let (server_sock, mut client_sock) = UnixStream::pair().unwrap();
        client_sock.set_nonblocking(true).unwrap();
        display
            .handle()
            .insert_client(server_sock, Arc::new(ClientState::default()))
            .unwrap();

        // 1. Get registry (id 2) and discover wl_compositor + xdg_wm_base.
        send_msg(&mut client_sock, 1, 1, &2u32.to_ne_bytes());
        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();

        let mut compositor_global = None;
        let mut xdg_wm_base_global = None;
        for (obj, opcode, payload) in drain_events(&mut client_sock) {
            if obj == 2 && opcode == 0 && payload.len() >= 8 {
                let name = u32::from_ne_bytes(payload[0..4].try_into().unwrap());
                let slen = u32::from_ne_bytes(payload[4..8].try_into().unwrap()) as usize;
                let iface = std::str::from_utf8(&payload[8..8 + slen - 1]).unwrap();
                match iface {
                    "wl_compositor" => compositor_global = Some(name),
                    "xdg_wm_base" => xdg_wm_base_global = Some(name),
                    _ => {}
                }
            }
        }
        let comp_name = compositor_global.expect("wl_compositor global");
        let xdg_name = xdg_wm_base_global.expect("xdg_wm_base global");

        // Bind wl_compositor -> id 3 (v4), xdg_wm_base -> id 4 (v3).
        let mut p = Vec::new();
        p.extend_from_slice(&comp_name.to_ne_bytes());
        p.extend_from_slice(&wl_str("wl_compositor"));
        p.extend_from_slice(&4u32.to_ne_bytes());
        p.extend_from_slice(&3u32.to_ne_bytes());
        send_msg(&mut client_sock, 2, 0, &p);

        p.clear();
        p.extend_from_slice(&xdg_name.to_ne_bytes());
        p.extend_from_slice(&wl_str("xdg_wm_base"));
        p.extend_from_slice(&3u32.to_ne_bytes());
        p.extend_from_slice(&4u32.to_ne_bytes());
        send_msg(&mut client_sock, 2, 0, &p);

        // 2. Create toplevel: wl_surface(5) -> xdg_surface(6) -> xdg_toplevel(7), commit.
        send_msg(&mut client_sock, 3, 0, &5u32.to_ne_bytes());
        let mut args = [0u8; 8];
        args[0..4].copy_from_slice(&6u32.to_ne_bytes());
        args[4..8].copy_from_slice(&5u32.to_ne_bytes());
        send_msg(&mut client_sock, 4, 2, &args);
        send_msg(&mut client_sock, 6, 1, &7u32.to_ne_bytes());
        send_msg(&mut client_sock, 5, 6, &[]);

        display.dispatch_clients(&mut state).unwrap();
        state.space.refresh();
        display.flush_clients().unwrap();
        let _ = drain_events(&mut client_sock);
        assert_eq!(state.windows.len(), 1);

        // 3. Create popup: wl_surface(8) -> xdg_surface(9) -> xdg_popup(11) with positioner(10).
        // Place anchor near the bottom of the 1280x720 output with FlipY so unconstraining flips it up.
        send_msg(&mut client_sock, 3, 0, &8u32.to_ne_bytes());
        args[0..4].copy_from_slice(&9u32.to_ne_bytes());
        args[4..8].copy_from_slice(&8u32.to_ne_bytes());
        send_msg(&mut client_sock, 4, 2, &args);
        send_msg(&mut client_sock, 4, 1, &10u32.to_ne_bytes());

        // set_size(200, 150)
        args[0..4].copy_from_slice(&200i32.to_ne_bytes());
        args[4..8].copy_from_slice(&150i32.to_ne_bytes());
        send_msg(&mut client_sock, 10, 1, &args);

        // set_anchor_rect(100, 620, 100, 30)
        let mut rect_args = [0u8; 16];
        rect_args[0..4].copy_from_slice(&100i32.to_ne_bytes());
        rect_args[4..8].copy_from_slice(&620i32.to_ne_bytes());
        rect_args[8..12].copy_from_slice(&100i32.to_ne_bytes());
        rect_args[12..16].copy_from_slice(&30i32.to_ne_bytes());
        send_msg(&mut client_sock, 10, 2, &rect_args);

        // set_anchor(bottom_left = 6), set_gravity(bottom_right = 8), set_constraint_adjustment(flip_y = 8)
        send_msg(&mut client_sock, 10, 3, &6u32.to_ne_bytes());
        send_msg(&mut client_sock, 10, 4, &8u32.to_ne_bytes());
        send_msg(&mut client_sock, 10, 5, &8u32.to_ne_bytes());

        // xdg_surface(9).get_popup(id=11, parent=6, positioner=10)
        let mut popup_args = [0u8; 12];
        popup_args[0..4].copy_from_slice(&11u32.to_ne_bytes());
        popup_args[4..8].copy_from_slice(&6u32.to_ne_bytes());
        popup_args[8..12].copy_from_slice(&10u32.to_ne_bytes());
        send_msg(&mut client_sock, 9, 2, &popup_args);

        // Initial empty wl_surface.commit on popup surface(8)
        send_msg(&mut client_sock, 8, 6, &[]);

        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();

        let mut popup_configure: Option<(i32, i32, i32, i32)> = None;
        let mut xdg_surface_configured = false;
        for (obj, opcode, payload) in drain_events(&mut client_sock) {
            if obj == 11 && opcode == 0 && payload.len() == 16 {
                let x = i32::from_ne_bytes(payload[0..4].try_into().unwrap());
                let y = i32::from_ne_bytes(payload[4..8].try_into().unwrap());
                let w = i32::from_ne_bytes(payload[8..12].try_into().unwrap());
                let h = i32::from_ne_bytes(payload[12..16].try_into().unwrap());
                popup_configure = Some((x, y, w, h));
            } else if obj == 9 && opcode == 0 && payload.len() == 4 {
                xdg_surface_configured = true;
            }
        }

        let (px, py, pw, ph) =
            popup_configure.expect("xdg_popup must receive initial configure event");
        assert!(
            xdg_surface_configured,
            "xdg_surface for popup must receive configure serial"
        );
        assert_eq!((px, pw, ph), (100, 200, 150));
        assert!(
            py < 620,
            "popup near bottom edge should flip upward via unconstrain_popup; got y={py}"
        );

        // 4. Destroy popup and verify compositor schedules redraw and cleans up.
        state.needs_redraw = false;
        send_msg(&mut client_sock, 11, 0, &[]);
        display.dispatch_clients(&mut state).unwrap();
        assert!(
            state.needs_redraw,
            "destroying an xdg_popup must schedule a redraw"
        );
        let root_surf = state.windows.values().next().unwrap().wl_surface().unwrap().into_owned();
        assert_eq!(PopupManager::popups_for_surface(&root_surf).count(), 0);
    }
}
