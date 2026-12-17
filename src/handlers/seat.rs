use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData};
use smithay::input::Seat;
use smithay::input::{SeatHandler, SeatState};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point};

use crate::render::CursorSnapshot;
use crate::state::CompositorState;

impl SeatHandler for CompositorState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let _ = seat;
        // Data-device focus bookkeeping follows keyboard focus when available.
        let client = focused.and_then(|surface| {
            use smithay::reexports::wayland_server::Resource;
            surface.client()
        });
        smithay::wayland::selection::data_device::set_data_device_focus(
            &self.display_handle,
            seat,
            client,
        );
    }

    fn cursor_image(&mut self, seat: &Seat<Self>, image: CursorImageStatus) {
        let Some(seat_id) = self.seat_for_smithay(seat) else {
            return;
        };
        let hotspot: Point<i32, Logical> = match &image {
            CursorImageStatus::Surface(surface) => {
                smithay::wayland::compositor::with_states(surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .and_then(|data| data.lock().ok().map(|attrs| attrs.hotspot))
                })
                .unwrap_or_else(|| Point::from((0, 0)))
            }
            _ => Point::from((0, 0)),
        };
        if let Some(ctx) = self.seats.get_mut(&seat_id) {
            ctx.cursor = CursorSnapshot { status: image, hotspot };
            ctx.bump();
        }
    }
}

smithay::delegate_seat!(CompositorState);
