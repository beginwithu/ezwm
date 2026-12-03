use std::os::unix::io::OwnedFd;

use smithay::{
    input::Seat,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
    wayland::{
        selection::{
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            },
            primary_selection::{PrimarySelectionHandler, PrimarySelectionState},
            wlr_data_control::{DataControlHandler, DataControlState},
            SelectionHandler,
        },
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
    },
};

use crate::state::EzwmState;

impl SelectionHandler for EzwmState {
    type SelectionUserData = ();
}

impl DataDeviceHandler for EzwmState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for EzwmState {}

impl ServerDndGrabHandler for EzwmState {
    fn send(&mut self, _mime_type: String, _fd: OwnedFd, _seat: Seat<Self>) {}
}

impl PrimarySelectionHandler for EzwmState {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl DataControlHandler for EzwmState {
    fn data_control_state(&self) -> &DataControlState {
        &self.data_control_state
    }
}

impl XdgActivationHandler for EzwmState {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.xdg_activation_state
    }

    fn request_activation(
        &mut self,
        _token: XdgActivationToken,
        _token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        if let Some(id) = self.window_id_for_surface(&surface) {
            if let Some((out_name, ws_id)) = self.workspaces.find_window(id) {
                self.active_output = out_name.clone();
                if let crate::workspace::WorkspaceId::Number(num) = ws_id {
                    self.workspaces
                        .output_mut(&out_name)
                        .switch_workspace(crate::config::WorkspaceTarget::Number(num));
                }
                self.focused_layer = None;
                self.focus_window(Some(id), SERIAL_COUNTER.next_serial());
                self.relayout_output(&out_name);
            }
        }
    }
}
