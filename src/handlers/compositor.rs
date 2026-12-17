use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Client;
use smithay::wayland::compositor::{
    with_states, CompositorClientState, CompositorHandler, SurfaceAttributes,
    CompositorState as SmithayCompositorState,
};

use crate::state::{ClientState, CompositorState};

impl CompositorHandler for CompositorState {
    fn compositor_state(&mut self) -> &mut SmithayCompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn new_surface(&mut self, _surface: &WlSurface) {}

    fn commit(&mut self, surface: &WlSurface) {
        // 1. Let Smithay process the attached pixel buffers into textures
        on_commit_buffer_handler::<Self>(surface);

        // 2. Find the window that owns this surface and tell it to update its geometry
        let window = self.space.inner().elements().find(|window| {
            window.toplevel()
                .map(|t| t.wl_surface() == surface)
                .unwrap_or(false)
        }).cloned();

        if let Some(window) = window {
            window.on_commit();
        }

        // 3. Your existing logging logic
        let has_buffer = with_states(surface, |states| {
            states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer
                .is_some()
        });

        if has_buffer {
            // Check if the surface is a toplevel window
            let is_toplevel = self.space.inner().elements().any(|w| {
                w.toplevel()
                    .map(|t| t.wl_surface() == surface)
                    .unwrap_or(false)
            });

            if is_toplevel {
                tracing::info!("Main window surface committed with a buffer!");
            }
        }
    }
}

// CRITICAL: This macro generates the GlobalDispatch implementations needed for State.
// Without this at the end of the file, you will get the E0277 trait bound errors.
smithay::delegate_compositor!(CompositorState);