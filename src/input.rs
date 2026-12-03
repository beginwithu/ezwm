use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::{
        keyboard::{keysyms, FilterResult, ModifiersState},
        pointer::{AxisFrame, ButtonEvent, CursorImageStatus, MotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};
use tracing::debug;

use crate::{
    config::{normalize_keysym, Action, BindTrigger},
    state::EzwmState,
};

pub fn process_input_event<B: InputBackend>(state: &mut EzwmState, event: InputEvent<B>) {
    match event {
        InputEvent::Keyboard { event } => handle_keyboard::<B>(state, event),
        InputEvent::PointerMotion { event } => handle_pointer_motion::<B>(state, event),
        InputEvent::PointerMotionAbsolute { event } => {
            handle_pointer_motion_absolute::<B>(state, event)
        }
        InputEvent::PointerButton { event } => handle_pointer_button::<B>(state, event),
        InputEvent::PointerAxis { event } => handle_pointer_axis::<B>(state, event),
        _ => {}
    }
}

fn handle_keyboard<B: InputBackend>(state: &mut EzwmState, event: B::KeyboardKeyEvent) {
    let serial = SERIAL_COUNTER.next_serial();
    let time = Event::time_msec(&event);
    let key_state = event.state();
    let keycode = event.key_code();

    let Some(keyboard) = state.seat.get_keyboard() else {
        return;
    };

    if !state.session_locked
        && !keyboard.is_grabbed()
        && (state.focused_window.is_some() || state.focused_layer.is_some())
    {
        state.sync_keyboard_focus(serial);
    }

    let action = keyboard.input::<Option<Action>, _>(
        state,
        keycode,
        key_state,
        serial,
        time,
        |state, modifiers, handle| {
            let modified_sym = normalize_keysym(handle.modified_sym());
            let raw_syms: Vec<_> = handle.raw_syms().iter().copied().map(normalize_keysym).collect();

            debug!(
                raw_code = keycode.raw(),
                ?key_state,
                ?modifiers,
                ?modified_sym,
                ?raw_syms,
                focused = ?state.focused_window,
                "keyboard event"
            );

            if key_state == KeyState::Released {
                if state.suppressed_keys.remove(&keycode) {
                    return FilterResult::Intercept(None);
                }
                return FilterResult::Forward;
            }

            // Bare-metal VT switching (Ctrl+Alt+F1..F12 -> XF86Switch_VT_1..12)
            let raw = modified_sym.raw();
            if (keysyms::KEY_XF86Switch_VT_1..=keysyms::KEY_XF86Switch_VT_12).contains(&raw) {
                let vt = (raw - keysyms::KEY_XF86Switch_VT_1 + 1) as i32;
                state.requested_vt = Some(vt);
                state.suppressed_keys.insert(keycode);
                return FilterResult::Intercept(None);
            }

            if let Some(act) = match_key_bind(state, *modifiers, modified_sym, &raw_syms) {
                state.suppressed_keys.insert(keycode);
                FilterResult::Intercept(Some(act))
            } else {
                FilterResult::Forward
            }
        },
    );

    if let Some(Some(act)) = action {
        state.execute_action(act);
    }
}

fn match_key_bind(
    state: &EzwmState,
    mods: ModifiersState,
    modified_sym: smithay::input::keyboard::Keysym,
    raw_syms: &[smithay::input::keyboard::Keysym],
) -> Option<Action> {
    let alt_as_super = state.alt_as_super;
    let locked_only = state.session_locked;
    for bind in &state.config.binds {
        if locked_only && !bind.locked {
            continue;
        }
        if let BindTrigger::Key(target_sym) = bind.trigger {
            if !bind.mods.matches(mods, alt_as_super) {
                continue;
            }
            if target_sym == modified_sym || raw_syms.contains(&target_sym) {
                return Some(bind.action.clone());
            }
        }
    }
    None
}

fn match_mouse_bind(state: &EzwmState, mods: ModifiersState, trigger: BindTrigger) -> Option<Action> {
    let alt_as_super = state.alt_as_super;
    for bind in &state.config.binds {
        if bind.trigger == trigger && bind.mods.matches(mods, alt_as_super) {
            return Some(bind.action.clone());
        }
    }
    None
}

fn current_modifiers(state: &EzwmState) -> ModifiersState {
    state
        .seat
        .get_keyboard()
        .map(|k| k.modifier_state())
        .unwrap_or_default()
}

fn handle_pointer_motion<B: InputBackend>(
    state: &mut EzwmState,
    event: B::PointerMotionEvent,
) {
    let delta = event.delta();
    let new_pos = state.clamp_pointer_to_outputs(Point::<f64, Logical>::from((
        state.pointer_location.x + delta.x,
        state.pointer_location.y + delta.y,
    )));
    apply_pointer_position(state, new_pos, event.time_msec());
}

fn handle_pointer_motion_absolute<B: InputBackend>(
    state: &mut EzwmState,
    event: B::PointerMotionAbsoluteEvent,
) {
    let pos = event.position_transformed(state.output_size);
    apply_pointer_position(state, pos, event.time_msec());
}

fn apply_pointer_position(state: &mut EzwmState, pos: Point<f64, Logical>, time_msec: u32) {
    let serial = SERIAL_COUNTER.next_serial();
    state.pointer_location = pos;
    state.needs_redraw = true;
    state.update_active_output_from_pointer();

    if state.session_locked {
        let under = state.lock_surface_under_pointer();
        if under.is_none() {
            state.set_cursor_image(CursorImageStatus::default_named());
        }
        if let Some(pointer) = state.seat.get_pointer() {
            pointer.motion(
                state,
                under,
                &MotionEvent {
                    location: pos,
                    serial,
                    time: time_msec,
                },
            );
            pointer.frame(state);
        }
        return;
    }

    if state.update_pointer_grab(pos) {
        return;
    }

    let pointer_grabbed = state
        .seat
        .get_pointer()
        .is_some_and(|p| p.is_grabbed());

    if !pointer_grabbed
        && state.config.general.focus_follows_mouse
        && state.focused_layer.is_none()
    {
        if let Some(win_id) = state.window_id_under_pointer() {
            if state.focused_window != Some(win_id) {
                state.focus_window(Some(win_id), serial);
            }
        }
    }

    let under = state.surface_under_pointer();
    if under.is_none() {
        state.set_cursor_image(CursorImageStatus::default_named());
    }
    if let Some(pointer) = state.seat.get_pointer() {
        pointer.motion(
            state,
            under,
            &MotionEvent {
                location: pos,
                serial,
                time: time_msec,
            },
        );
        pointer.frame(state);
    }
}

fn handle_pointer_button<B: InputBackend>(state: &mut EzwmState, event: B::PointerButtonEvent) {
    let serial = SERIAL_COUNTER.next_serial();
    let button = event.button_code();
    let button_state = event.state();

    if button_state == ButtonState::Released && state.pointer_grab.is_some() {
        state.pointer_grab = None;
        return;
    }

    let pointer_grabbed = state
        .seat
        .get_pointer()
        .is_some_and(|p| p.is_grabbed());

    if button_state == ButtonState::Pressed && !pointer_grabbed && !state.session_locked {
        let mods = current_modifiers(state);
        if let Some(action) = match_mouse_bind(state, mods, BindTrigger::MouseButton(button)) {
            state.execute_action(action);
            return;
        }

        if let Some((surf, _, is_interactive_layer)) = state.surface_under_pointer_detailed() {
            if is_interactive_layer {
                state.focus_layer_surface(surf, serial);
            } else if let Some(win_id) = state.window_id_under_pointer() {
                state.focus_window(Some(win_id), serial);
            }
        } else if let Some(win_id) = state.window_id_under_pointer() {
            state.focus_window(Some(win_id), serial);
        }
    }

    if let Some(pointer) = state.seat.get_pointer() {
        pointer.button(
            state,
            &ButtonEvent {
                button,
                state: button_state,
                serial,
                time: event.time_msec(),
            },
        );
        pointer.frame(state);
    }
}

fn scale_scroll_amount(amount: f64, source: AxisSource, scroll_factor: f64) -> f64 {
    if source == AxisSource::Finger {
        amount * scroll_factor.clamp(0.05, 10.0)
    } else {
        amount
    }
}

fn handle_pointer_axis<B: InputBackend>(state: &mut EzwmState, event: B::PointerAxisEvent) {
    let source = event.source();
    let scroll_factor = state.config.input.touchpad.scroll_factor;
    let horizontal_amount = scale_scroll_amount(
        event.amount(Axis::Horizontal).unwrap_or_else(|| {
            event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.0
        }),
        source,
        scroll_factor,
    );
    let vertical_amount = scale_scroll_amount(
        event.amount(Axis::Vertical).unwrap_or_else(|| {
            event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0
        }),
        source,
        scroll_factor,
    );

    if vertical_amount != 0.0 {
        let mods = current_modifiers(state);
        let trigger = if vertical_amount > 0.0 {
            BindTrigger::MouseWheelDown
        } else {
            BindTrigger::MouseWheelUp
        };
        if let Some(action) = match_mouse_bind(state, mods, trigger) {
            state.execute_action(action);
            return;
        }
    }

    let mut frame = AxisFrame::new(event.time_msec()).source(source);
    if horizontal_amount != 0.0 {
        frame = frame.value(Axis::Horizontal, horizontal_amount);
    }
    if vertical_amount != 0.0 {
        frame = frame.value(Axis::Vertical, vertical_amount);
    }
    if source == AxisSource::Finger {
        if event.amount(Axis::Horizontal) == Some(0.0) {
            frame = frame.stop(Axis::Horizontal);
        }
        if event.amount(Axis::Vertical) == Some(0.0) {
            frame = frame.stop(Axis::Vertical);
        }
    }

    if let Some(pointer) = state.seat.get_pointer() {
        pointer.axis(state, frame);
        pointer.frame(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_scroll_amount_applies_only_to_touchpad_finger_and_clamps() {
        assert!((scale_scroll_amount(10.0, AxisSource::Finger, 1.5) - 15.0).abs() < 1e-9);
        assert!((scale_scroll_amount(10.0, AxisSource::Wheel, 1.5) - 10.0).abs() < 1e-9);
        assert!((scale_scroll_amount(10.0, AxisSource::Finger, 0.0) - 0.5).abs() < 1e-9);
        assert!((scale_scroll_amount(10.0, AxisSource::Finger, 99.0) - 100.0).abs() < 1e-9);
    }
}
