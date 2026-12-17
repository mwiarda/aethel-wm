use std::collections::HashMap;
use smithay::input::{Seat, SeatState};
use smithay::reexports::wayland_server::DisplayHandle;

use crate::state::CompositorState;

#[derive(Debug, Default)]
pub struct MultiSeatState {
    /// Active seats keyed by their unique identifier (e.g., "seat0", "remote-1").
    pub active_seats: HashMap<String, Seat<CompositorState>>,
}

impl MultiSeatState {
    pub fn new() -> Self {
        Self::default()
    }




    /// Safely registers a new seat with the Wayland display and tracks it.
    pub fn add_seat(
        &mut self,
        name: &str,
        seat_state: &mut SeatState<CompositorState>,
        display_handle: &DisplayHandle,
    ) {
        // 1. Tell Smithay's SeatState to register a new seat over the Wayland socket
        let mut new_seat = seat_state.new_wl_seat(display_handle, name);
        
        // 2. Attach input capabilities to this seat. 
        // For Phase 1, we assume every seat gets a pointer and keyboard.
        // In Phase 4, you could conditionally add these based on stream permissions.
        new_seat.add_pointer();
        
        // add_keyboard expects XKB configuration. Default layout is standard US English.
        if let Err(err) = new_seat.add_keyboard(Default::default(), 200, 25) {
            tracing::error!(?err, "Failed to initialize keyboard for seat: {}", name);
        }

        // 3. Store the handle so we can route inputs to it later
        self.active_seats.insert(name.to_string(), new_seat);
        tracing::info!("Initialized new multi-seat: {}", name);
    }

}