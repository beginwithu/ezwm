use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::layer_map_for_output,
    reexports::wayland_server::{
        protocol::{wl_buffer, wl_surface::WlSurface},
        Client,
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, with_states, CompositorClientState, CompositorHandler,
            CompositorState,
        },
        shell::{
            wlr_layer::LayerSurfaceData,
            xdg::XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::state::{ClientState, EzwmState};

impl BufferHandler for EzwmState {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for EzwmState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl CompositorHandler for EzwmState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        #[cfg(feature = "xwayland")]
        if let Some(xwl) = client.get_data::<smithay::xwayland::XWaylandClientData>() {
            return &xwl.compositor_state;
        }
        &client
            .get_data::<ClientState>()
            .expect("missing ClientState")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);

        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(id) = self.window_id_for_surface(&root) {
                self.try_apply_window_rules_on_commit(id);
                if let Some(window) = self.windows.get(&id).cloned() {
                    window.on_commit();
                    ensure_initial_configure(&window);
                }
            } else {
                self.handle_layer_surface_commit(&root);
            }
        }

        self.popup_manager.commit(surface);
        self.ensure_popup_initial_configure(surface);
        self.needs_redraw = true;
    }
}

impl EzwmState {
    fn handle_layer_surface_commit(&mut self, surface: &WlSurface) {
        let mut matched_output = None;
        let mut zone_changed = false;

        for output in &self.outputs {
            let mut map = layer_map_for_output(output);
            if let Some(layer) = map.layer_for_surface(surface, smithay::desktop::WindowSurfaceType::TOPLEVEL).cloned() {
                let before_zone = map.non_exclusive_zone();
                let initial_configure_sent = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<LayerSurfaceData>()
                        .is_some_and(|d| d.lock().unwrap().initial_configure_sent)
                });
                map.arrange();
                if !initial_configure_sent {
                    layer.layer_surface().send_configure();
                }
                let after_zone = map.non_exclusive_zone();
                zone_changed = before_zone != after_zone;
                matched_output = Some(output.clone());
                break;
            }
        }

        if let Some(output) = matched_output {
            if zone_changed {
                self.relayout_output(&output.name());
            }
            self.update_layer_focus_on_change(&output, Some(surface));
        }
    }
}

fn ensure_initial_configure(window: &smithay::desktop::Window) {
    let Some(toplevel) = window.toplevel() else {
        return;
    };
    let initial_configure_sent = with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .is_some_and(|data| data.lock().unwrap().initial_configure_sent)
    });
    if !initial_configure_sent {
        toplevel.send_configure();
    }
}
