use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::buffer::BufferHandler;
use crate::state::CompositorState;

impl ShmHandler for CompositorState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl BufferHandler for CompositorState {
    fn buffer_destroyed(&mut self, _buffer: &smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer) {
        // We don't need to track specific buffer destruction yet
    }
}

smithay::delegate_shm!(CompositorState);