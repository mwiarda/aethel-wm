use smithay::wayland::selection::data_device::{DataDeviceHandler, DataDeviceState, ClientDndGrabHandler, ServerDndGrabHandler};
use smithay::wayland::selection::SelectionHandler;
use crate::state::CompositorState;

impl DataDeviceHandler for CompositorState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

// These are required by DataDeviceHandler in Smithay 0.7
impl SelectionHandler for CompositorState {
    type SelectionUserData = ();
}
impl ClientDndGrabHandler for CompositorState {}
impl ServerDndGrabHandler for CompositorState {}

smithay::delegate_data_device!(CompositorState);