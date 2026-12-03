use smithay::{
    desktop::{layer_map_for_output, LayerSurface as DesktopLayerSurface, PopupKind},
    output::Output,
    reexports::wayland_server::protocol::wl_output::WlOutput,
    utils::SERIAL_COUNTER,
    wayland::shell::{
        wlr_layer::{
            Layer, LayerSurface as WlrLayerSurface, WlrLayerShellHandler, WlrLayerShellState,
        },
        xdg::PopupSurface,
    },
};
use tracing::{debug, warn};

use crate::state::EzwmState;

impl WlrLayerShellHandler for EzwmState {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let target_output = output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.active_output_obj().cloned())
            .or_else(|| self.outputs.first().cloned());

        let Some(output) = target_output else {
            warn!(namespace, "no output available for new layer surface");
            return;
        };

        let output_name = output.name();
        let desktop_layer = DesktopLayerSurface::new(surface, namespace.clone());
        let wl_surface = desktop_layer.wl_surface().clone();

        {
            let mut map = layer_map_for_output(&output);
            if let Err(err) = map.map_layer(&desktop_layer) {
                warn!(namespace, ?err, "failed to map layer surface");
                return;
            }
            map.arrange();
        }

        debug!(output = %output_name, namespace, "mapped new layer surface");
        self.relayout_output(&output_name);
        self.update_layer_focus_on_change(&output, Some(&wl_surface));
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        let wl_surface = surface.wl_surface().clone();
        let mut affected_output = None;

        for output in &self.outputs {
            let mut map = layer_map_for_output(output);
            let found = map
                .layers()
                .find(|l| l.wl_surface() == &wl_surface)
                .cloned();
            if let Some(layer) = found {
                map.unmap_layer(&layer);
                map.arrange();
                affected_output = Some(output.name());
                break;
            }
        }

        if self.focused_layer.as_ref() == Some(&wl_surface) {
            self.focused_layer = None;
        }

        if let Some(output_name) = affected_output {
            debug!(output = %output_name, "unmapped layer surface");
            self.relayout_output(&output_name);
            self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        }
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        if self.popup_manager.find_popup(popup.wl_surface()).is_none() {
            if let Err(err) = self.popup_manager.track_popup(PopupKind::Xdg(popup.clone())) {
                warn!(?err, "failed to track layer popup");
            }
        }
        self.unconstrain_popup(&popup);
    }
}
