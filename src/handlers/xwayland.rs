use std::{os::unix::net::UnixStream, process::Stdio};

use smithay::{
    desktop::Window,
    reexports::{
        calloop::LoopHandle,
        wayland_server::{protocol::wl_surface::WlSurface, Client},
    },
    utils::{Logical, Rectangle},
    wayland::xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    xwayland::{
        xwm::{Reorder, ResizeEdge, X11Wm, XwmId},
        X11Surface, XWayland, XWaylandEvent, XwmHandler,
    },
};
use tracing::{debug, error, info, warn};

use crate::state::EzwmState;

pub trait HasEzwmState {
    fn ezwm_state(&mut self) -> &mut EzwmState;
}

/// Spawns XWayland asynchronously on the calloop event loop when enabled in `ezwm.lua`.
/// When `general.xwayland = false` (the default), nothing is spawned (0 MB overhead).
pub fn setup_xwayland<D>(data: &mut D, loop_handle: &LoopHandle<'static, D>)
where
    D: HasEzwmState + XwmHandler + XWaylandShellHandler + 'static,
{
    let (enabled, dh) = {
        let state = data.ezwm_state();
        (state.config.general.xwayland, state.display_handle.clone())
    };
    if !enabled {
        info!("XWayland disabled via ezwm.lua (general.xwayland = false)");
        return;
    }

    let (xwayland, client) = match XWayland::spawn(
        &dh,
        None,
        std::iter::empty::<(String, String)>(),
        true,
        Stdio::null(),
        Stdio::null(),
        |_| {},
    ) {
        Ok(pair) => pair,
        Err(err) => {
            warn!(?err, "failed to spawn Xwayland (is xorg-xwayland installed?)");
            return;
        }
    };

    let handle_clone = loop_handle.clone();
    if let Err(err) = loop_handle.insert_source(xwayland, move |event, _, data: &mut D| match event {
        XWaylandEvent::Ready {
            x11_socket,
            display_number,
        } => {
            start_xwm(data, &handle_clone, x11_socket, client.clone(), display_number);
        }
        XWaylandEvent::Error => {
            error!("XWayland exited unexpectedly during startup");
        }
    }) {
        error!(?err, "failed to insert XWayland event source into calloop");
    }
}

fn start_xwm<D>(
    data: &mut D,
    loop_handle: &LoopHandle<'static, D>,
    x11_socket: UnixStream,
    client: Client,
    display_number: u32,
) where
    D: HasEzwmState + XwmHandler + XWaylandShellHandler + 'static,
{
    match X11Wm::start_wm(loop_handle.clone(), x11_socket, client) {
        Ok(wm) => {
            let disp = format!(":{display_number}");
            info!(display = %disp, "XWayland ready (X11Wm started)");
            let state = data.ezwm_state();
            state.xwm = Some(wm);
            state.x11_display = Some(disp);
        }
        Err(err) => {
            error!(?err, "failed to start X11Wm");
        }
    }
}

impl XWaylandShellHandler for EzwmState {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }

    fn surface_associated(&mut self, _xwm: XwmId, wl_surface: WlSurface, surface: X11Surface) {
        self.associate_x11_surface(wl_surface, surface);
    }
}

impl XwmHandler for EzwmState {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        self.xwm.as_mut().expect("X11Wm not initialized")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, window: X11Surface) {
        if let Err(err) = window.set_mapped(true) {
            warn!(?err, "failed to map X11 window");
            return;
        }
        self.register_x11_window(window);
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let loc = window.geometry().loc;
        let x11_id = window.window_id();
        let win = Window::new_x11_window(window);
        self.space.map_element(win.clone(), loc, false);
        self.override_redirect_windows.insert(x11_id, win);
        self.needs_redraw = true;
    }

    fn unmapped_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let x11_id = window.window_id();
        if let Some(or_win) = self.override_redirect_windows.remove(&x11_id) {
            self.space.unmap_elem(&or_win);
            self.needs_redraw = true;
            return;
        }
        self.unregister_x11_window(x11_id);
        let _ = window.set_mapped(false);
    }

    fn destroyed_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let x11_id = window.window_id();
        if let Some(or_win) = self.override_redirect_windows.remove(&x11_id) {
            self.space.unmap_elem(&or_win);
            self.needs_redraw = true;
            return;
        }
        self.unregister_x11_window(x11_id);
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        let mut geo = window.geometry();
        if window.is_override_redirect() {
            if let Some(x) = x {
                geo.loc.x = x;
            }
            if let Some(y) = y {
                geo.loc.y = y;
            }
            if let Some(w) = w {
                geo.size.w = w as i32;
            }
            if let Some(h) = h {
                geo.size.h = h as i32;
            }
            let _ = window.configure(geo);
        } else {
            // For managed windows, re-assert compositor geometry (floating or tiled).
            let _ = window.configure(None);
        }
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<u32>,
    ) {
        if window.is_override_redirect() {
            if let Some(or_win) = self.override_redirect_windows.get(&window.window_id()).cloned() {
                self.space.map_element(or_win, geometry.loc, false);
                self.needs_redraw = true;
            }
        }
        debug!(id = window.window_id(), ?geometry, "x11 configure_notify");
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        self.handle_x11_fullscreen_request(window.window_id(), true);
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        self.handle_x11_fullscreen_request(window.window_id(), false);
    }

    fn resize_request(
        &mut self,
        _xwm: XwmId,
        _window: X11Surface,
        _button: u32,
        _resize_edge: ResizeEdge,
    ) {
        self.start_mouse_resize();
    }

    fn move_request(&mut self, _xwm: XwmId, _window: X11Surface, _button: u32) {
        self.start_mouse_drag();
    }
}

/// Forwards `XwmHandler` and `XWaylandShellHandler` from a backend's calloop data struct
/// straight to its inner `EzwmState`.
#[macro_export]
macro_rules! delegate_backend_xwayland {
    ($ty:ty) => {
        impl $crate::handlers::xwayland::HasEzwmState for $ty {
            fn ezwm_state(&mut self) -> &mut $crate::state::EzwmState {
                &mut self.state
            }
        }

        impl smithay::wayland::xwayland_shell::XWaylandShellHandler for $ty {
            fn xwayland_shell_state(
                &mut self,
            ) -> &mut smithay::wayland::xwayland_shell::XWaylandShellState {
                self.state.xwayland_shell_state()
            }

            fn surface_associated(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                wl_surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
                surface: smithay::xwayland::X11Surface,
            ) {
                self.state.surface_associated(xwm, wl_surface, surface);
            }
        }

        impl smithay::xwayland::XwmHandler for $ty {
            fn xwm_state(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
            ) -> &mut smithay::xwayland::X11Wm {
                self.state.xwm_state(xwm)
            }

            fn new_window(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.new_window(xwm, window);
            }

            fn new_override_redirect_window(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.new_override_redirect_window(xwm, window);
            }

            fn map_window_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.map_window_request(xwm, window);
            }

            fn mapped_override_redirect_window(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.mapped_override_redirect_window(xwm, window);
            }

            fn unmapped_window(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.unmapped_window(xwm, window);
            }

            fn destroyed_window(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.destroyed_window(xwm, window);
            }

            fn configure_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
                x: Option<i32>,
                y: Option<i32>,
                w: Option<u32>,
                h: Option<u32>,
                reorder: Option<smithay::xwayland::xwm::Reorder>,
            ) {
                self.state
                    .configure_request(xwm, window, x, y, w, h, reorder);
            }

            fn configure_notify(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
                geometry: smithay::utils::Rectangle<i32, smithay::utils::Logical>,
                above: Option<u32>,
            ) {
                self.state.configure_notify(xwm, window, geometry, above);
            }

            fn fullscreen_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.fullscreen_request(xwm, window);
            }

            fn unfullscreen_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
            ) {
                self.state.unfullscreen_request(xwm, window);
            }

            fn resize_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
                button: u32,
                resize_edge: smithay::xwayland::xwm::ResizeEdge,
            ) {
                self.state
                    .resize_request(xwm, window, button, resize_edge);
            }

            fn move_request(
                &mut self,
                xwm: smithay::xwayland::xwm::XwmId,
                window: smithay::xwayland::X11Surface,
                button: u32,
            ) {
                self.state.move_request(xwm, window, button);
            }
        }
    };
}
