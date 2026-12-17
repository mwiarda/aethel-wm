//! Compositor state: pure canvas model + Wayland protocol handles + per-seat context.
//!
//! Outputs, renderers, encoders, and tokio runtimes are intentionally absent here.

use std::collections::HashMap;
use std::time::Instant;

use smithay::desktop::Window;
use smithay::input::{Seat, SeatState};
use smithay::reexports::wayland_server::backend::{
    ClientData, ClientId, DisconnectReason,
};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::utils::{Logical, Point};
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::compositor::{
    CompositorClientState, CompositorState as SmithayCompositorState,
};
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shm::ShmState;

use crate::core::{Camera, CanvasScene, ScreenPos, Viewport, WindowId, WindowPlacement, WorldPos, WorldSize};
use crate::render::CursorSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SeatId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OutputId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamSessionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    LocalWinit,
    Remote(StreamSessionId),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanGrab {
    pub last_pointer: ScreenPos,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowMoveGrab {
    pub window_id: WindowId,
    pub offset: WorldPos,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeatGrab {
    None,
    Pan(PanGrab),
    WindowMove(WindowMoveGrab),
}

pub struct SeatContext {
    pub seat: Seat<CompositorState>,
    pub camera: Camera,
    pub viewport: Viewport,
    pub output_id: Option<OutputId>,
    pub pointer_pos: Option<ScreenPos>,
    pub keyboard_focus: Option<WindowId>,
    pub grab: SeatGrab,
    pub cursor: CursorSnapshot,
    pub input_source: InputSource,
    pub revision: u64,
}

impl SeatContext {
    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

#[derive(Debug, Clone)]
pub struct SeatRenderInfo {
    pub camera: Camera,
    pub viewport: Viewport,
    pub pointer_pos: Option<ScreenPos>,
    pub cursor: CursorSnapshot,
    pub revision: u64,
}

pub struct CompositorState {
    pub scene: CanvasScene,
    pub windows: HashMap<WindowId, Window>,
    pub surface_windows: HashMap<WlSurface, WindowId>,
    pub seats: HashMap<SeatId, SeatContext>,
    pub seat_state: SeatState<Self>,
    pub compositor_state: SmithayCompositorState,
    pub xdg_shell_state: XdgShellState,
    pub shm_state: ShmState,
    pub data_device_state: DataDeviceState,
    pub display_handle: DisplayHandle,
    pub local_seat_id: Option<SeatId>,
    pub next_seat_id: u64,
    pub next_window_id: u64,
    pub cascade_index: usize,
    pub running: bool,
    pub start_time: Instant,
}

impl CompositorState {
    pub fn new(display_handle: DisplayHandle) -> Self {
        let compositor_state = SmithayCompositorState::new::<Self>(&display_handle);
        let xdg_shell_state = XdgShellState::new::<Self>(&display_handle);
        let shm_state = ShmState::new::<Self>(&display_handle, vec![]);
        let data_device_state = DataDeviceState::new::<Self>(&display_handle);
        Self {
            scene: CanvasScene::new(),
            windows: HashMap::new(),
            surface_windows: HashMap::new(),
            seats: HashMap::new(),
            seat_state: SeatState::new(),
            compositor_state,
            xdg_shell_state,
            shm_state,
            data_device_state,
            display_handle,
            local_seat_id: None,
            next_seat_id: 1,
            next_window_id: 1,
            cascade_index: 0,
            running: true,
            start_time: Instant::now(),
        }
    }

    pub fn create_local_seat(
        &mut self,
        output_id: OutputId,
        viewport: Viewport,
    ) -> Result<SeatId, String> {
        let id = self.create_seat("local", Some(output_id), viewport, InputSource::LocalWinit)?;
        self.local_seat_id = Some(id);
        Ok(id)
    }

    pub fn create_remote_seat(
        &mut self,
        output_id: OutputId,
        viewport: Viewport,
        session_id: StreamSessionId,
    ) -> Result<SeatId, String> {
        let next_id = self.next_seat_id.max(1);
        let name = format!("remote-{next_id}");
        self.create_seat(&name, Some(output_id), viewport, InputSource::Remote(session_id))
    }

    fn create_seat(
        &mut self,
        name: &str,
        output_id: Option<OutputId>,
        viewport: Viewport,
        source: InputSource,
    ) -> Result<SeatId, String> {
        let mut seat = self.seat_state.new_wl_seat(&self.display_handle, name);
        seat.add_pointer();
        if let Err(err) = seat.add_keyboard(Default::default(), 200, 25) {
            tracing::error!(?err, name, "failed to add keyboard capability");
            return Err(format!("failed to initialize keyboard for seat {name}: {err}"));
        }
        let id = SeatId(self.next_seat_id.max(1));
        self.next_seat_id = id.0.saturating_add(1);
        let context = SeatContext {
            seat,
            camera: Camera::default(),
            viewport,
            output_id,
            pointer_pos: None,
            keyboard_focus: None,
            grab: SeatGrab::None,
            cursor: CursorSnapshot::default(),
            input_source: source,
            revision: 0,
        };
        self.seats.insert(id, context);
        tracing::info!(seat = %id.0, %name, "created seat");
        Ok(id)
    }

    pub fn remove_seat(&mut self, seat_id: SeatId) {
        let Some(mut ctx) = self.seats.remove(&seat_id) else {
            return;
        };
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        if let Some(keyboard) = ctx.seat.get_keyboard() {
            keyboard.set_focus(self, None, serial);
        }
        ctx.seat.remove_pointer();
        ctx.seat.remove_keyboard();
        ctx.seat.remove_touch();
        if let Some(global) = ctx.seat.global() {
            self.display_handle.remove_global::<Self>(global);
        }
        if self.local_seat_id == Some(seat_id) {
            self.local_seat_id = None;
        }
        tracing::info!(seat = seat_id.0, "removed seat");
    }

    pub fn set_seat_viewport(&mut self, seat_id: SeatId, viewport: Viewport) {
        if let Some(ctx) = self.seats.get_mut(&seat_id) {
            if ctx.viewport != viewport {
                ctx.viewport = viewport;
                ctx.bump();
            }
        }
    }

    pub fn seat_output(&self, seat_id: SeatId) -> Option<OutputId> {
        self.seats.get(&seat_id).and_then(|ctx| ctx.output_id)
    }

    pub fn seat_render_info(&self, seat_id: SeatId) -> Option<SeatRenderInfo> {
        let ctx = self.seats.get(&seat_id)?;
        Some(SeatRenderInfo {
            camera: ctx.camera,
            viewport: ctx.viewport,
            pointer_pos: ctx.pointer_pos,
            cursor: ctx.cursor.clone(),
            revision: ctx.revision,
        })
    }

    pub fn seat_by_name(&self, name: &str) -> Option<SeatId> {
        self.seats
            .iter()
            .find_map(|(id, ctx)| (ctx.seat.name() == name).then_some(*id))
    }

    pub fn seat_for_smithay(&self, seat: &Seat<Self>) -> Option<SeatId> {
        self.seats
            .iter()
            .find_map(|(id, ctx)| (ctx.seat == *seat).then_some(*id))
    }

    pub fn now_msec(&self) -> u32 {
        self.start_time
            .elapsed()
            .as_millis()
            .min(u32::MAX as u128) as u32
    }

    pub fn allocate_window_id(&mut self) -> WindowId {
        let id = WindowId::new(self.next_window_id.max(1));
        self.next_window_id = id.0.saturating_add(1);
        id
    }

    /// Deterministic seat-independent cascade origin (step 40, wrap 8).
    pub fn next_cascade_origin(&mut self) -> WorldPos {
        let step = (self.cascade_index % 8) as f64 * 40.0;
        self.cascade_index = self.cascade_index.wrapping_add(1);
        WorldPos::new(step, step)
    }

    pub fn insert_window(&mut self, surface: WlSurface, window: Window) -> Option<WindowId> {
        let id = self.allocate_window_id();
        let origin = self.next_cascade_origin();
        let placement = match WindowPlacement::new(origin, 1.0) {
            Ok(placement) => placement,
            Err(err) => {
                tracing::error!(?err, "invalid cascade placement");
                return None;
            }
        };
        if let Err(err) = self.scene.insert(id, placement, WorldSize::new(1.0, 1.0)) {
            tracing::error!(?err, "failed to insert window into scene");
            return None;
        }
        self.surface_windows.insert(surface, id);
        self.windows.insert(id, window);
        Some(id)
    }

    pub fn update_window_size(&mut self, surface: &WlSurface, width: i32, height: i32) {
        let Some(id) = self.surface_windows.get(surface).copied() else {
            return;
        };
        if width <= 0 || height <= 0 {
            return;
        }
        if let Err(err) =
            self.scene
                .set_logical_size(id, WorldSize::new(width as f64, height as f64))
        {
            tracing::warn!(?err, window = id.0, "failed to update logical size");
        }
    }

    pub fn remove_window_by_surface(&mut self, surface: &WlSurface) {
        let Some(id) = self.surface_windows.remove(surface) else {
            return;
        };
        self.windows.remove(&id);
        let _ = self.scene.remove(id);
        for ctx in self.seats.values_mut() {
            let mut changed = false;
            if ctx.keyboard_focus == Some(id) {
                ctx.keyboard_focus = None;
                changed = true;
            }
            match ctx.grab {
                SeatGrab::WindowMove(grab) if grab.window_id == id => {
                    ctx.grab = SeatGrab::None;
                    changed = true;
                }
                _ => {}
            }
            if changed {
                ctx.bump();
            }
        }
        tracing::info!(window = id.0, "removed window from scene");
    }

    /// Resolve the root WlSurface for a scene window for keyboard focus.
    pub fn root_surface(&self, id: WindowId) -> Option<WlSurface> {
        let window = self.windows.get(&id)?;
        window.wl_surface().map(|surface| surface.into_owned())
    }

    pub fn surface_under_window(
        &self,
        id: WindowId,
        window_logical_point: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<i32, Logical>)> {
        let window = self.windows.get(&id)?;
        let (surface, loc) = window.surface_under(
            window_logical_point,
            smithay::desktop::WindowSurfaceType::TOPLEVEL
                | smithay::desktop::WindowSurfaceType::SUBSURFACE,
        )?;
        Some((surface, loc))
    }

    /// Clear any cursor snapshot that points to a destroyed surface.
    pub fn handle_surface_destroyed(&mut self, surface: &WlSurface) {
        for ctx in self.seats.values_mut() {
            if let smithay::input::pointer::CursorImageStatus::Surface(current) = &ctx.cursor.status {
                if current == surface {
                    ctx.cursor = CursorSnapshot::default();
                    ctx.bump();
                }
            }
        }
    }

}

impl OutputHandler for CompositorState {}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, client_id: ClientId) {
        tracing::info!(?client_id, "Wayland client connected");
    }

    fn disconnected(&self, client_id: ClientId, reason: DisconnectReason) {
        tracing::warn!(?client_id, ?reason, "Wayland client disconnected");
    }
}

use smithay::delegate_output;
use smithay::wayland::output::OutputHandler;

delegate_output!(CompositorState);
