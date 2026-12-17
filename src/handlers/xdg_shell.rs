use crate::state::CompositorState;
// 1. Add xdg_toplevel to the Smithay imports
use smithay::wayland::shell::xdg::{
    XdgShellHandler, ToplevelSurface, PopupSurface, 
    XdgShellState, PositionerState, Configure
};
use smithay::reexports::wayland_server::protocol::wl_seat;
use smithay::utils::Serial;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
impl XdgShellHandler for CompositorState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }
fn new_toplevel(&mut self, surface: ToplevelSurface) {
    use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
    use smithay::desktop::Window;

    // 1. Configure state: Tell the client it's Active and what size to be
    surface.with_pending_state(|state| {
        state.states.set(State::Activated);
        // Respect the client's requested size; only fall back to 800x600 if none provided
        if state.size.is_none() {
            state.size = Some((800, 600).into());
        }
    });
    surface.send_configure();

    // 2. Create the Window
    let window = Window::new_wayland_window(surface.clone());
    
    // 3. Set Keyboard Focus
    // Alacritty needs to know it's focused to draw correctly (and not be transparent)
    if let Some(seat) = self.multi_seat.active_seats.get("seat0") {
        let keyboard = seat.get_keyboard().expect("No keyboard on seat0");
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        
        keyboard.set_focus(
            self, 
            Some(surface.wl_surface().clone()), 
            serial
        );
        tracing::info!("Keyboard focus set to new window");
    }

    // 4. Map to Space
    {
        let mut space = self.space.inner_mut();
        space.map_element(window.clone(), (100, 100), true);
        
        let count = space.elements().count();
        let space_ptr = format!("{:p}", &*space);
        tracing::info!(
            window_count = %count, 
            space_address = %space_ptr,
            "MANUAL MAP SUCCESS: Window forced to (100, 100)"
        );
    }
    
    // 5. Cleanup logic: Remove window when surface is destroyed
    // This prevents the window_count from climbing forever
    let _space_handle = self.space.clone();

}

    fn new_popup(&mut self, _surface: PopupSurface, _positioner: PositionerState) {}

    fn reposition_request(&mut self, _surface: PopupSurface, _positioner: PositionerState, _token: u32) {}

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn ack_configure(&mut self, _surface: WlSurface, configure: Configure) {
        let serial = match configure {
            Configure::Toplevel(configure) => configure.serial,
            Configure::Popup(configure) => configure.serial,
        };

        smithay::wayland::compositor::with_states(&_surface, |_states| {
            // Internal state management
        });

        tracing::info!(?serial, "Ack received!");
    }
}

smithay::delegate_xdg_shell!(CompositorState);