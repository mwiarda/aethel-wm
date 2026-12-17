use crate::core::{Camera, CanvasSpace, MultiSeatState};
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::wayland::compositor::CompositorState as SmithayCompositorState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::wayland::compositor::CompositorClientState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::utils::{Clock, Monotonic};
use smithay::delegate_output;
use smithay::wayland::output::OutputHandler;
use smithay::utils::Transform;
use smithay::backend::allocator::gbm::GbmDevice;
// state.rs
use smithay::backend::allocator::dmabuf::Dmabuf;
use std::fs::{File, OpenOptions};
use smithay::backend::renderer::gles::GlesTexture;
use smithay::backend::allocator::gbm::GbmAllocator;
use smithay::backend::allocator::gbm::GbmBufferFlags;
use smithay::backend::allocator::Swapchain;
pub struct StreamController {
    pub frame_tx: tokio::sync::mpsc::Sender<Dmabuf>,
    pub size: (i32, i32),
    pub previous_texture: Option<smithay::backend::renderer::gles::GlesTexture>, 
    // Add the dedicated stream tracker
    pub damage_tracker: smithay::backend::renderer::damage::OutputDamageTracker, 
}
// In your state definition

pub struct CompositorState {
    pub space: CanvasSpace,
    pub camera: Camera,
    pub compositor_state: SmithayCompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,          
    pub data_device_state: DataDeviceState, 
    pub display_handle: DisplayHandle,
    pub running: bool,
    pub seat_state: smithay::input::SeatState<Self>,
    pub multi_seat: MultiSeatState,
    pub damage_tracker: smithay::backend::renderer::damage::OutputDamageTracker,
    pub clock: Clock<Monotonic>,
    pub grabbed_window: Option<(
        smithay::desktop::Window, 
        smithay::utils::Point<f64, smithay::utils::Logical>
    )>,
    pub stream_controller: Option<StreamController>,
    pub needs_render: bool,
    pub is_configured: bool,
    pub wayland_output: Option<smithay::output::Output>,
    pub allocator: GbmAllocator<File>,
    
}

impl CompositorState {
    pub fn new(display_handle: DisplayHandle) -> Self {
        tracing::info!("--- Initializing CompositorState (Stage 1) ---");

        // 1. Initialize core Wayland globals
        let compositor_state = SmithayCompositorState::new::<Self>(&display_handle);
        let xdg_shell_state = XdgShellState::new::<Self>(&display_handle);
        let shm_state = ShmState::new::<Self>(&display_handle, vec![]);
        let data_device_state = DataDeviceState::new::<Self>(&display_handle);

        // 2. Prepare seat structures but don't bind them to the display yet
        let seat_state = smithay::input::SeatState::new();
        let multi_seat = MultiSeatState::new();
        let damage_tracker = smithay::backend::renderer::damage::OutputDamageTracker::new((1280, 720), 1.0, Transform::Normal);
        tracing::info!("--- Stage 1 Ready (Core Globals Registered) ---");
// 1. Open the DRM Render Node
        let drm_node = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/dri/renderD128")
            .expect("Failed to open /dev/dri/renderD128. Check 'render' group permissions.");

        // 2. Wrap it in GBM
            let gbm = GbmDevice::new(drm_node).expect("Failed to create GBM Device");
            let allocator = GbmAllocator::new(
                gbm,
                GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
            );
        Self {
            space: CanvasSpace::new(),
            camera: Camera::default(),
            seat_state,
            multi_seat,
            compositor_state,
            xdg_shell_state,
            shm_state,
            data_device_state,
            display_handle,
            running: true,
            damage_tracker,
            clock: Clock::new(),
            grabbed_window: None,
            stream_controller: None,
            needs_render: true,
            is_configured: false,
            wayland_output: None,
            allocator: allocator,
        }
    }

    /// Finishes initialization by setting up the seat.
    /// Call this in main.rs before entering the event loop.
    pub fn post_init(&mut self) {
        tracing::info!("--- Stage 2: Initializing Seat ---");
        self.multi_seat.add_seat("seat0", &mut self.seat_state, &self.display_handle);
        tracing::info!("--- Stage 2 Ready ---");
    }
}

impl OutputHandler for CompositorState {}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, client_id: ClientId) {
        tracing::info!("Wayland client connected: {:?}", client_id);
    }

    fn disconnected(&self, client_id: ClientId, reason: DisconnectReason) {
        tracing::warn!("Wayland client disconnected: {:?} (Reason: {:?})", client_id, reason);
    }
}

delegate_output!(CompositorState);