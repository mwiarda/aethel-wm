use crate::state::CompositorState;
use smithay::backend::input::Axis;
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

impl SeatHandler for CompositorState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {
        // Phase 1: We will leave this empty
    }

    fn cursor_image(
        &mut self,
        _seat: &Seat<Self>,
        _image: smithay::input::pointer::CursorImageStatus,
    ) {
        // Phase 1: We will leave this empty
    }
}

smithay::delegate_seat!(CompositorState);

use smithay::backend::input::AbsolutePositionEvent;
use smithay::backend::input::{
    ButtonState, Event, InputBackend, InputEvent, KeyboardKeyEvent, PointerAxisEvent,
    PointerButtonEvent,
};
use smithay::utils::SERIAL_COUNTER;

// We use a generic InputBackend `I` here so this exact same function
// can be reused for the DRM backend in Phase 4 without modification!
pub fn process_winit_input<I: InputBackend>(
    state: &mut CompositorState,
    seat: &Seat<CompositorState>,
    event: InputEvent<I>,
) {
    match event {
        InputEvent::Keyboard { event, .. } => {
            let serial = SERIAL_COUNTER.next_serial();
            let time = Event::time_msec(&event);

            // Safely fetch the keyboard without unwrapping
            if let Some(keyboard) = seat.get_keyboard() {
                keyboard.input(
                    state,
                    event.key_code(),
                    event.state(),
                    serial,
                    time,
                    |_, _, _| smithay::input::keyboard::FilterResult::Forward::<()>,
                );
            }
        }

        InputEvent::PointerAxis { event, .. } => {
            let _source = event.source();

            // Try continuous amount first (touchpads), fallback to high-res v120 (mouse wheels)
            // We divide v120 by 12.0 to normalize the speed so both inputs feel similar
            let amount = event
                .amount(Axis::Vertical)
                .unwrap_or_else(|| event.amount_v120(Axis::Vertical).unwrap_or(0.0) / 12.0);

            if amount != 0.0 {
                // Zoom sensitivity: Adjust this multiplier to your preference
                let zoom_delta = -amount * 0.005;

                if let Some((phys_x, phys_y)) = state.camera.last_mouse_pos {
                    let cursor_pos = smithay::utils::Point::<f64, smithay::utils::Logical>::from((
                        phys_x, phys_y,
                    ));
                    state.camera.zoom_at(cursor_pos, zoom_delta);
                }
            }
        }

        InputEvent::PointerMotionAbsolute { event, .. } => {
            let serial = SERIAL_COUNTER.next_serial();
            let time = Event::time_msec(&event);

            if let Some(pointer) = seat.get_pointer() {
                let pos = event.position();
                // tracing::info!(
                //     "Pointer absolute position: physical=({:.2}, {:.2}), camera_pos=({:.3}, {:.3}), zoom={:.4}",
                //     pos.x,
                //     pos.y,
                //     state.camera.position.x,
                //     state.camera.position.y,
                //     state.camera.zoom
                // );

                // --- NEW PANNING LOGIC ---
                if state.camera.is_panning {
                    if let Some(last_pos) = state.camera.last_mouse_pos {
                        // 1. Calculate how far the physical mouse moved
                        let dx = pos.x - last_pos.0;
                        let dy = pos.y - last_pos.1;

                        // 2. Move the camera in the OPPOSITE direction of the mouse,
                        // scaled by the zoom level so panning feels 1-to-1.
                        state.camera.position.x -= dx / state.camera.zoom;
                        state.camera.position.y -= dy / state.camera.zoom;
                    }
                }

                // Always save the raw physical position for the next frame's math
                state.camera.last_mouse_pos = Some((pos.x, pos.y));
                // -------------------------

                // Map the physical screen coordinates to infinite space coordinates
                let space_x = state.camera.position.x + (pos.x / state.camera.zoom);
                let space_y = state.camera.position.y + (pos.y / state.camera.zoom);

                let logical_pos =
                    smithay::utils::Point::<f64, smithay::utils::Logical>::from((space_x, space_y));

                // --- NEW DRAGGING LOGIC ---
                if let Some((window, grab_offset)) = &state.grabbed_window {
                    // 1. Subtract the offset so the window stays locked to the mouse exactly where clicked
                    let new_location = logical_pos - *grab_offset;

                    // 2. Re-map the window in the Space.
                    // Using `map_element` on an already mapped window safely moves it!
                    state.space.inner_mut().map_element(
                        window.clone(),
                        new_location.to_i32_round(),
                        false, // don't re-center or activate, just move
                    );
                }
                // --- THE CRITICAL FIX: HIT TESTING ---
                // Find out which window is actually under the mouse pointer
                let _under = state.space.inner().element_under(logical_pos);

                // Use .and_then instead of .map because surface_under returns an Option!
                // --- THE CRITICAL FIX: HIT TESTING ---
                // We wrap this in a block to safely drop the `space` lock
                // before we need to pass `&mut state` to pointer.motion!
                let focus = {
                    let space = state.space.inner();

                    space
                        .element_under(logical_pos)
                        .and_then(|(window, window_loc)| {
                            let window_loc_f64 = window_loc.to_f64();

                            // 1. Calculate the pointer's position relative to the top-left of the window
                            let relative_pos = logical_pos - window_loc_f64;

                            // 2. Ask the window which specific WlSurface is at that relative position
                            window
                                .surface_under(
                                    relative_pos,
                                    smithay::desktop::WindowSurfaceType::all(),
                                )
                                .map(|(surface, surface_loc)| {
                                    // 3. Convert the surface-local location back to global space coordinates
                                    let surface_space_loc = window_loc_f64 + surface_loc.to_f64();
                                    (surface.clone(), surface_space_loc)
                                })
                        })
                };
                // --------------------------------------
                // --------------------------------------

                pointer.motion(
                    state,
                    focus, // Pass the new correct focus here!
                    &smithay::input::pointer::MotionEvent {
                        location: logical_pos,
                        serial,
                        time,
                    },
                );
            }
        }

        InputEvent::PointerButton { event, .. } => {
            let serial = SERIAL_COUNTER.next_serial();
            let time = Event::time_msec(&event);

            // BTN_MIDDLE (274) - Handle Camera Panning
            if event.button_code() == 0x112 {
                state.camera.is_panning = event.state() == ButtonState::Pressed;
                return; // Prevent middle-clicks from reaching clients
            }

            // BTN_LEFT (272) - Handle Window Dragging and Focus
            if event.button_code() == 0x110 {
                if event.state() == ButtonState::Pressed {
                    // --- THE FIX: Use the raw physical screen position ---
                    if let Some((phys_x, phys_y)) = state.camera.last_mouse_pos {
                        // Now we are safely mapping Physical Space -> World Space ONCE
                        let space_x = state.camera.position.x + (phys_x / state.camera.zoom);
                        let space_y = state.camera.position.y + (phys_y / state.camera.zoom);
                        let logical_pos =
                            smithay::utils::Point::<f64, smithay::utils::Logical>::from((
                                space_x, space_y,
                            ));

                        // Grab window and its location
                        let grab_target = {
                            let space = state.space.inner();
                            space
                                .element_under(logical_pos)
                                .map(|(window, window_loc)| {
                                    let loc_f64 = window_loc.to_f64();
                                    let offset = logical_pos - loc_f64;
                                    (window.clone(), offset, loc_f64)
                                })
                        };
                    
                

                    // Decide who gets focus
                    if let Some((window, offset, window_loc)) = grab_target {
                        state.grabbed_window = Some((window.clone(), offset));
                        state.space.inner_mut().raise_element(&window, true);

                        // Give it keyboard focus
                        if let Some(keyboard) = seat.get_keyboard() {
                            if let Some((surface, _)) = window.surface_under(
                                logical_pos - window_loc,
                                smithay::desktop::WindowSurfaceType::all(),
                            ) {
                                keyboard.set_focus(state, Some(surface), serial);
                            }
                        }
                    } else {
                        state.grabbed_window = None;
                        // Strip focus on empty canvas click
                        if let Some(keyboard) = seat.get_keyboard() {
                            keyboard.set_focus(state, None, serial);
                        }
                    }
                }
            
                } else if event.state() == ButtonState::Released {
                    // Drop the window
                    state.grabbed_window = None;
                }
            }

            // Forward pointer events to the client
            if let Some(pointer) = seat.get_pointer() {
                pointer.button(
                    state,
                    &smithay::input::pointer::ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial,
                        time,
                    },
                );
            }
        }

        _ => {}
    }
}
