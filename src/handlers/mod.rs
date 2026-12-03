pub mod compositor;
pub mod data_device;
pub mod dmabuf;
pub mod layer_shell;
pub mod screencopy;
pub mod seat;
pub mod shell_protocols;
pub mod workspace_ext;
pub mod xdg_shell;
#[cfg(feature = "xwayland")]
pub mod xwayland;

use smithay::{
    delegate_compositor, delegate_cursor_shape, delegate_data_control, delegate_data_device,
    delegate_dmabuf, delegate_fractional_scale, delegate_idle_inhibit, delegate_layer_shell,
    delegate_output, delegate_primary_selection, delegate_seat, delegate_session_lock,
    delegate_shm, delegate_viewporter, delegate_xdg_activation, delegate_xdg_decoration,
    delegate_xdg_shell,
    wayland::output::OutputHandler,
};
#[cfg(feature = "xwayland")]
use smithay::delegate_xwayland_shell;

use crate::state::EzwmState;

impl OutputHandler for EzwmState {}

delegate_compositor!(EzwmState);
delegate_shm!(EzwmState);
delegate_dmabuf!(EzwmState);
delegate_xdg_shell!(EzwmState);
delegate_xdg_decoration!(EzwmState);
delegate_layer_shell!(EzwmState);
delegate_seat!(EzwmState);
delegate_cursor_shape!(EzwmState);
delegate_data_device!(EzwmState);
delegate_primary_selection!(EzwmState);
delegate_data_control!(EzwmState);
delegate_xdg_activation!(EzwmState);
delegate_viewporter!(EzwmState);
delegate_output!(EzwmState);
delegate_session_lock!(EzwmState);
delegate_idle_inhibit!(EzwmState);
delegate_fractional_scale!(EzwmState);
#[cfg(feature = "xwayland")]
delegate_xwayland_shell!(EzwmState);
