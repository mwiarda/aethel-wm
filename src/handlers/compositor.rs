use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Client;
use smithay::wayland::compositor::{
    CompositorHandler, CompositorState as SmithayCompositorState,
};
use std::sync::OnceLock;

use crate::state::{ClientState, CompositorState};

static FALLBACK_CLIENT_STATE: OnceLock<ClientState> = OnceLock::new();

impl CompositorHandler for CompositorState {
    fn compositor_state(&mut self) -> &mut SmithayCompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a smithay::wayland::compositor::CompositorClientState {
        if let Some(state) = client.get_data::<ClientState>() {
            return &state.compositor_state;
        }
        tracing::error!("Wayland client has no ClientState; using inert fallback");
        &FALLBACK_CLIENT_STATE
            .get_or_init(ClientState::default)
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);

        let root_window = self
            .surface_windows
            .get(surface)
            .copied()
            .and_then(|id| self.windows.get(&id).cloned());
        if let Some(window) = root_window {
            window.on_commit();
            let size = window.geometry().size;
            self.update_window_size(surface, size.w, size.h);
            self.scene.touch();
        } else {
            // Subsurface/cursor commits still need explicit damage/redraw in this
            // compositor (there is no Space::refresh or winit Redraw guarantee).
            let mut is_cursor = false;
            for ctx in self.seats.values() {
                if let smithay::input::pointer::CursorImageStatus::Surface(current) = &ctx.cursor.status {
                    if current == surface {
                        is_cursor = true;
                        break;
                    }
                }
            }
            if is_cursor {
                // Identify seats showing this surface and bump their revision.
                let seat_ids: Vec<_> = self
                    .seats
                    .iter()
                    .filter_map(|(id, ctx)| {
                        match &ctx.cursor.status {
                            smithay::input::pointer::CursorImageStatus::Surface(current)
                                if current == surface =>
                            {
                                Some(*id)
                            }
                            _ => None,
                        }
                    })
                    .collect();
                for id in seat_ids {
                    if let Some(ctx) = self.seats.get_mut(&id) {
                        ctx.bump();
                    }
                }
            } else {
                self.scene.touch();
            }
        }
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.handle_surface_destroyed(surface);
        if self.surface_windows.contains_key(surface) {
            self.remove_window_by_surface(surface);
        }
    }
}

smithay::delegate_compositor!(CompositorState);
