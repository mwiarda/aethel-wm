use smithay::desktop::Window;
use smithay::reexports::wayland_server::protocol::wl_seat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::Serial;
use smithay::wayland::shell::xdg::{
    Configure, PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
};

use crate::core::{WorldSize};
use crate::state::CompositorState;

impl XdgShellHandler for CompositorState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;

        surface.with_pending_state(|state| {
            state.states.set(State::Activated);
            if state.size.is_none() {
                state.size = Some((800, 600).into());
            }
        });
        surface.send_configure();

        let window = Window::new_wayland_window(surface.clone());
        let root_surface = surface.wl_surface().clone();
        if let Some(id) = self.insert_window(root_surface, window) {
            let _ = self
                .scene
                .set_logical_size(id, WorldSize::new(800.0, 600.0));
            tracing::info!(window = id.0, "mapped new xdg toplevel");
        } else {
            tracing::error!("failed to map xdg toplevel into scene");
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let root = surface.wl_surface().clone();
        self.remove_window_by_surface(&root);
    }

    fn new_popup(&mut self, _surface: PopupSurface, _positioner: PositionerState) {
        tracing::debug!("ignoring xdg popup (out of prototype scope)");
    }

    fn reposition_request(&mut self, _surface: PopupSurface, _positioner: PositionerState, _token: u32) {}

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn ack_configure(&mut self, _surface: WlSurface, _configure: Configure) {}
}

smithay::delegate_xdg_shell!(CompositorState);
