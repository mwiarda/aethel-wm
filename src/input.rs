//! Seat-agnostic input pipeline for winit, remote DataChannel, and synthetic tests.

use smithay::backend::input::KeyState;
use smithay::input::keyboard::FilterResult;
use smithay::input::pointer::{ButtonEvent, MotionEvent};
use smithay::utils::{Logical, Point, SERIAL_COUNTER};

use crate::core::{ScreenPos, WindowId, WorldPos};
use crate::state::{CompositorState, PanGrab, SeatGrab, SeatId, WindowMoveGrab};

pub const WHEEL_ZOOM_SENSITIVITY: f64 = 0.15;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
    Other(u32),
}

impl PointerButton {
    pub fn evdev_code(self) -> u32 {
        match self {
            Self::Left => BTN_LEFT,
            Self::Middle => BTN_MIDDLE,
            Self::Right => BTN_RIGHT,
            Self::Other(code) => code,
        }
    }

    pub fn from_evdev_code(code: u32) -> Self {
        match code {
            BTN_LEFT => Self::Left,
            BTN_MIDDLE => Self::Middle,
            BTN_RIGHT => Self::Right,
            other => Self::Other(other),
        }
    }
}

/// Input event already converted into its owning seat's View Space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeatInputEvent {
    PointerMotion { x: f64, y: f64 },
    PointerButton { button: PointerButton, pressed: bool },
    Wheel { dx: f64, dy: f64 },
    Key { keycode: u32, pressed: bool },
}

/// Typed, validated input decoded from a remote browser DataChannel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RemoteInput {
    PointerMove { x: f64, y: f64 },
    PointerButton { button: PointerButton, pressed: bool },
    Wheel { dx: f64, dy: f64 },
    Key { keycode: u32, pressed: bool },
}

impl CompositorState {
    /// Route one semantic input event through the owning seat's camera, focus,
    /// grab, and cursor state. Never panics on malformed positions.
    pub fn handle_seat_input(&mut self, seat_id: SeatId, event: SeatInputEvent) {
        let Some(ctx) = self.seats.get(&seat_id) else {
            return;
        };
        let viewport = ctx.viewport;
        let camera = ctx.camera;
        let grab = ctx.grab;
        let cur_pointer = ctx.pointer_pos;
        let serial = SERIAL_COUNTER.next_serial();
        let time = self.now_msec();

        match event {
            SeatInputEvent::PointerMotion { x, y } => {
                let pos = ScreenPos::new(x, y);
                if !pos.is_finite() {
                    return;
                }
                let inside = viewport.contains(pos);
                if !inside {
                    if let Some(ctx) = self.seats.get_mut(&seat_id) {
                        if ctx.pointer_pos.is_some() {
                            ctx.pointer_pos = None;
                            ctx.bump();
                        }
                    }
                    return;
                }
                if let Some(ctx) = self.seats.get_mut(&seat_id) {
                    ctx.pointer_pos = Some(pos);
                    ctx.bump();
                }
                match grab {
                    SeatGrab::Pan(pan) => {
                        let dx = pos.x - pan.last_pointer.x;
                        let dy = pos.y - pan.last_pointer.y;
                        if let Some(ctx) = self.seats.get_mut(&seat_id) {
                            let _ = ctx.camera.pan_by_screen_delta(dx, dy);
                            ctx.grab = SeatGrab::Pan(PanGrab { last_pointer: pos });
                            ctx.bump();
                        }
                    }
                    SeatGrab::WindowMove(move_grab) => {
                        let Some(world) = camera.screen_to_world(pos, viewport) else {
                            return;
                        };
                        let origin =
                            WorldPos::new(world.x - move_grab.offset.x, world.y - move_grab.offset.y);
                        if let Err(err) = self.scene.set_origin(move_grab.window_id, origin) {
                            tracing::debug!(?err, window = move_grab.window_id.0, "window move failed");
                        }
                    }
                    SeatGrab::None => {
                        let Some(world) = camera.screen_to_world(pos, viewport) else {
                            return;
                        };
                        let Some(seat_handle) = self.seats.get(&seat_id).map(|ctx| ctx.seat.clone()) else {
                            return;
                        };
                        let Some(pointer) = seat_handle.get_pointer() else {
                            return;
                        };
                        let hit = self.scene.hit_test(world).map(|entry| entry.id);
                        let focus = hit.and_then(|id| self.pointer_focus_for(id, world));
                        let (focus, location) = match focus {
                            Some((surface, local)) => (Some((surface, Point::from((0.0, 0.0)))), local),
                            None => (None, Point::from((pos.x, pos.y))),
                        };
                        pointer.motion(
                            self,
                            focus,
                            &MotionEvent {
                                location,
                                serial,
                                time,
                            },
                        );
                        pointer.frame(self);
                    }
                }
            }
            SeatInputEvent::PointerButton { button, pressed } => {
                let Some(pos) = cur_pointer.filter(|p| viewport.contains(*p)) else {
                    // Releases of active grabs still terminate cleanly.
                    if !pressed {
                        self.finish_button_release(seat_id, button);
                    }
                    return;
                };
                if pressed {
                    if grab != SeatGrab::None {
                        return;
                    }
                    match button {
                        PointerButton::Left => {
                            let Some(world) = camera.screen_to_world(pos, viewport) else {
                                return;
                            };
                            let hit = self.scene.hit_test(world).map(|entry| entry.id);
                            match hit {
                                Some(window_id) => {
                                    let Some(entry) = self.scene.get(window_id).copied() else {
                                        return;
                                    };
                                    let offset = WorldPos::new(
                                        world.x - entry.placement.origin.x,
                                        world.y - entry.placement.origin.y,
                                    );
                                    if let Err(err) = self.scene.raise(window_id) {
                                        tracing::debug!(?err, "raise failed");
                                    }
                                    let Some(root_surface) = self.root_surface(window_id) else {
                                        return;
                                    };
                                    let Some(seat_handle) =
                                        self.seats.get(&seat_id).map(|ctx| ctx.seat.clone())
                                    else {
                                        return;
                                    };
                                    if let Some(keyboard) = seat_handle.get_keyboard() {
                                        keyboard.set_focus(self, Some(root_surface), serial);
                                    }
                                    if let Some(ctx) = self.seats.get_mut(&seat_id) {
                                        ctx.keyboard_focus = Some(window_id);
                                        ctx.grab = SeatGrab::WindowMove(WindowMoveGrab {
                                            window_id,
                                            offset,
                                        });
                                        ctx.bump();
                                    }
                                }
                                None => {
                                    let Some(seat_handle) =
                                        self.seats.get(&seat_id).map(|ctx| ctx.seat.clone())
                                    else {
                                        return;
                                    };
                                    if let Some(keyboard) = seat_handle.get_keyboard() {
                                        keyboard.set_focus(self, None, serial);
                                    }
                                    if let Some(ctx) = self.seats.get_mut(&seat_id) {
                                        ctx.keyboard_focus = None;
                                        ctx.grab = SeatGrab::None;
                                        ctx.bump();
                                    }
                                }
                            }
                        }
                        PointerButton::Middle => {
                            if let Some(ctx) = self.seats.get_mut(&seat_id) {
                                ctx.grab = SeatGrab::Pan(PanGrab { last_pointer: pos });
                                ctx.bump();
                            }
                        }
                        PointerButton::Right | PointerButton::Other(_) => {
                            self.forward_pointer_button(seat_id, button, true, serial, time);
                        }
                    }
                } else {
                    self.finish_button_release(seat_id, button);
                }
            }
            SeatInputEvent::Wheel { dx: _, dy } => {
                if !dy.is_finite() || dy == 0.0 {
                    return;
                }
                let Some(pos) = cur_pointer.filter(|p| viewport.contains(*p)) else {
                    return;
                };
                let factor = (-dy * WHEEL_ZOOM_SENSITIVITY).exp();
                if !factor.is_finite() || factor <= 0.0 {
                    return;
                }
                if let Some(ctx) = self.seats.get_mut(&seat_id) {
                    if ctx.camera.zoom_at(pos, factor, viewport).is_some() {
                        ctx.bump();
                    }
                }
            }
            SeatInputEvent::Key { keycode, pressed } => {
                let Some(seat_handle) = self.seats.get(&seat_id).map(|ctx| ctx.seat.clone()) else {
                    return;
                };
                let Some(keyboard) = seat_handle.get_keyboard() else {
                    return;
                };
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                let keycode = smithay::backend::input::Keycode::from(keycode);
                keyboard.input::<(), _>(
                    self,
                    keycode,
                    state,
                    serial,
                    time,
                    |_, _, _| FilterResult::Forward::<()>,
                );
            }
        }
    }

    fn finish_button_release(&mut self, seat_id: SeatId, button: PointerButton) {
        let Some(grab) = self.seats.get(&seat_id).map(|ctx| ctx.grab) else {
            return;
        };
        match button {
            PointerButton::Left => {
                if matches!(grab, SeatGrab::WindowMove(_)) {
                    if let Some(ctx) = self.seats.get_mut(&seat_id) {
                        ctx.grab = SeatGrab::None;
                        ctx.bump();
                    }
                }
            }
            PointerButton::Middle => {
                if matches!(grab, SeatGrab::Pan(_)) {
                    if let Some(ctx) = self.seats.get_mut(&seat_id) {
                        ctx.grab = SeatGrab::None;
                        ctx.bump();
                    }
                }
            }
            PointerButton::Right | PointerButton::Other(_) => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = self.now_msec();
                self.forward_pointer_button(seat_id, button, false, serial, time);
            }
        }
    }

    fn forward_pointer_button(
        &mut self,
        seat_id: SeatId,
        button: PointerButton,
        pressed: bool,
        serial: smithay::utils::Serial,
        time: u32,
    ) {
        let Some(seat_handle) = self.seats.get(&seat_id).map(|ctx| ctx.seat.clone()) else {
            return;
        };
        let Some(pointer) = seat_handle.get_pointer() else {
            return;
        };
        let state = if pressed {
            smithay::backend::input::ButtonState::Pressed
        } else {
            smithay::backend::input::ButtonState::Released
        };
        pointer.button(
            self,
            &ButtonEvent {
                button: button.evdev_code(),
                state,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }

    fn pointer_focus_for(
        &self,
        id: WindowId,
        world: WorldPos,
    ) -> Option<(smithay::reexports::wayland_server::protocol::wl_surface::WlSurface, Point<f64, Logical>)>
    {
        let entry = self.scene.get(id)?;
        let local = (
            (world.x - entry.placement.origin.x) / entry.placement.world_scale,
            (world.y - entry.placement.origin.y) / entry.placement.world_scale,
        );
        let (surface, surface_loc) =
            self.surface_under_window(id, Point::from(local))?;
        let pointer_local = Point::from((
            local.0 - surface_loc.x as f64,
            local.1 - surface_loc.y as f64,
        ));
        Some((surface, pointer_local))
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Viewport;
    use crate::state::{OutputId, StreamSessionId};
    use smithay::reexports::wayland_server::Display;

    fn test_state() -> CompositorState {
        let display: Display<CompositorState> = Display::new().unwrap();
        CompositorState::new(display.handle())
    }

    #[test]
    fn two_seats_have_independent_pointer_camera_and_lifecycle() {
        let mut state = test_state();
        let viewport = Viewport::new(1280.0, 720.0).unwrap();
        let local = state.create_local_seat(OutputId(1), viewport).unwrap();
        let remote = state
            .create_remote_seat(OutputId(2), viewport, StreamSessionId(1))
            .unwrap();

        state.handle_seat_input(
            local,
            SeatInputEvent::PointerMotion { x: 100.0, y: 120.0 },
        );
        state.handle_seat_input(
            remote,
            SeatInputEvent::PointerMotion { x: 900.0, y: 500.0 },
        );
        assert_eq!(
            state.seats.get(&local).unwrap().pointer_pos,
            Some(ScreenPos::new(100.0, 120.0))
        );
        assert_eq!(
            state.seats.get(&remote).unwrap().pointer_pos,
            Some(ScreenPos::new(900.0, 500.0))
        );

        // Wheel zoom on the local seat does not change the remote seat camera.
        state.handle_seat_input(local, SeatInputEvent::Wheel { dx: 0.0, dy: -1.0 });
        let local_zoom = state.seats.get(&local).unwrap().camera.zoom();
        let remote_zoom = state.seats.get(&remote).unwrap().camera.zoom();
        assert!(local_zoom > 1.0);
        assert_eq!(remote_zoom, 1.0);

        // Middle-drag pan on the remote seat moves only the remote camera.
        let local_center = state.seats.get(&local).unwrap().camera.center();
        let remote_center_before = state.seats.get(&remote).unwrap().camera.center();
        state.handle_seat_input(
            remote,
            SeatInputEvent::PointerButton {
                button: PointerButton::Middle,
                pressed: true,
            },
        );
        state.handle_seat_input(
            remote,
            SeatInputEvent::PointerMotion { x: 920.0, y: 490.0 },
        );
        state.handle_seat_input(
            remote,
            SeatInputEvent::PointerButton {
                button: PointerButton::Middle,
                pressed: false,
            },
        );
        let remote_center_after = state.seats.get(&remote).unwrap().camera.center();
        assert_ne!(remote_center_before, remote_center_after);
        assert_eq!(state.seats.get(&local).unwrap().camera.center(), local_center);
        assert!(matches!(state.seats.get(&remote).unwrap().grab, SeatGrab::None));

        // Empty-canvas left click clears keyboard focus without panicking.
        state.handle_seat_input(
            local,
            SeatInputEvent::PointerButton {
                button: PointerButton::Left,
                pressed: true,
            },
        );
        assert_eq!(state.seats.get(&local).unwrap().keyboard_focus, None);
        state.handle_seat_input(
            local,
            SeatInputEvent::PointerButton {
                button: PointerButton::Left,
                pressed: false,
            },
        );

        // Key events and removal never panic.
        state.handle_seat_input(
            local,
            SeatInputEvent::Key { keycode: 38, pressed: true },
        );
        state.remove_seat(remote);
        assert!(!state.seats.contains_key(&remote));
        assert!(state.seats.contains_key(&local));
        assert_eq!(state.local_seat_id, Some(local));
    }

    #[test]
    fn out_of_viewport_pointer_is_ignored() {
        let mut state = test_state();
        let viewport = Viewport::new(640.0, 360.0).unwrap();
        let seat = state.create_local_seat(OutputId(1), viewport).unwrap();
        state.handle_seat_input(
            seat,
            SeatInputEvent::PointerMotion { x: 5000.0, y: -20.0 },
        );
        assert_eq!(state.seats.get(&seat).unwrap().pointer_pos, None);
        state.handle_seat_input(seat, SeatInputEvent::Wheel { dx: 0.0, dy: -2.0 });
        assert_eq!(state.seats.get(&seat).unwrap().camera.zoom(), 1.0);
    }
}
