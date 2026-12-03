use smithay::{
    output::Output,
    reexports::wayland_server::{
        protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        Resource,
    },
    utils::{Logical, Size, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        fractional_scale::{with_fractional_scale, FractionalScaleHandler},
        idle_inhibit::IdleInhibitHandler,
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
    },
};
use tracing::info;

use crate::state::EzwmState;

impl SessionLockHandler for EzwmState {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock_state
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.session_locked {
            // Dropping `confirmation` notifies the client via `finished`.
            return;
        }
        info!("session locked via ext-session-lock-v1");
        self.session_locked = true;
        self.lock_surfaces.clear();
        self.pointer_grab = None;
        self.focused_layer = None;
        if let Some(kbd) = self.seat.get_keyboard() {
            kbd.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        confirmation.lock();
        self.needs_redraw = true;
    }

    fn unlock(&mut self) {
        info!("session unlocked via ext-session-lock-v1");
        self.session_locked = false;
        self.lock_surfaces.clear();
        self.sync_keyboard_focus(SERIAL_COUNTER.next_serial());
        self.needs_redraw = true;
    }

    fn new_surface(&mut self, surface: LockSurface, wl_output: WlOutput) {
        let Some(output) = Output::from_resource(&wl_output) else {
            return;
        };
        let out_name = output.name();
        let size = self
            .space
            .output_geometry(&output)
            .map(|g| Size::<u32, Logical>::from((g.size.w.max(1) as u32, g.size.h.max(1) as u32)))
            .unwrap_or_else(|| {
                let m = output.current_mode().map(|m| m.size).unwrap_or((1920, 1080).into());
                Size::from((m.w.max(1) as u32, m.h.max(1) as u32))
            });

        surface.with_pending_state(|state| {
            state.size = Some(size);
        });
        surface.send_configure();

        let wl_surf = surface.wl_surface().clone();
        self.lock_surfaces.insert(out_name.clone(), surface);

        if out_name == self.active_output || self.lock_surfaces.len() == 1 {
            if let Some(kbd) = self.seat.get_keyboard() {
                kbd.set_focus(self, Some(wl_surf), SERIAL_COUNTER.next_serial());
            }
        }
        self.needs_redraw = true;
    }
}

impl IdleInhibitHandler for EzwmState {
    fn inhibit(&mut self, surface: WlSurface) {
        self.idle_inhibitors.insert(surface.id());
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.idle_inhibitors.remove(&surface.id());
    }
}

impl FractionalScaleHandler for EzwmState {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self
            .active_output_obj()
            .map(|o| o.current_scale().fractional_scale())
            .unwrap_or(1.0);
        with_states(&surface, |states| {
            with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
        });
    }
}
