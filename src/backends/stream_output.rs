//! Calloop-side stream outputs and bridge to the feature-gated streaming service.

use std::net::Ipv4Addr;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::time::{Duration, Instant};

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{Bind, Color32F, Offscreen};
use smithay::backend::winit::WinitGraphicsBackend;
use smithay::utils::Transform;

use crate::core::Viewport;
use crate::input::{RemoteInput, SeatInputEvent};
use crate::render::readback::Frame;
use crate::render::{
    build_cursor_overlays, readback_frame, render_scene, OutputGeometry,
};
use crate::state::{CompositorState, OutputId, SeatId, StreamSessionId};
use crate::streaming::bridge::{FromWorker, ToWorker};
use crate::streaming::{ServiceEvent, StreamingService};

pub const STREAM_WIDTH: i32 = 1280;
pub const STREAM_HEIGHT: i32 = 720;
pub const MIN_FRAME_INTERVAL: Duration = Duration::from_millis(33);

pub struct StreamOutput {
    pub session_id: StreamSessionId,
    pub output_id: OutputId,
    pub seat_id: SeatId,
    pub geometry: OutputGeometry,
    pub target: GlesTexture,
    pub tracker: OutputDamageTracker,
    pub to_worker: SyncSender<ToWorker>,
    pub from_worker: Receiver<FromWorker>,
    pub last_scene_rev: u64,
    pub last_seat_rev: u64,
    pub dirty: bool,
    pub slot_free: bool,
    pub burst_remaining: u8,
    pub last_frame_at: Option<Instant>,
}

pub struct StreamHost {
    service: StreamingService,
    pub outputs: Vec<StreamOutput>,
    next_session_id: u64,
    next_output_id: u64,
}

impl StreamHost {
    pub fn start(lan: bool, port: u16, host_ip: Option<Ipv4Addr>) -> Result<Self, String> {
        let service = StreamingService::start(lan, port, host_ip)?;
        println!("STREAM_URL={}", service.listen_url());
        println!("STREAM_HOST_IP={}", service.host_ip());
        tracing::info!(
            url = %service.listen_url(),
            host_ip = %service.host_ip(),
            "streaming signaling ready"
        );
        Ok(Self {
            service,
            outputs: Vec::new(),
            next_session_id: 1,
            next_output_id: 2,
        })
    }

    pub fn listen_url(&self) -> &str {
        self.service.listen_url()
    }

    /// Accept any browser offers queued by the signaling server: create a remote
    /// seat + offscreen output atomically on calloop and spawn its worker thread.
    pub fn poll_offers(
        &mut self,
        state: &mut CompositorState,
        backend: &mut WinitGraphicsBackend<GlesRenderer>,
    ) {
        while let Some(ServiceEvent::Offer { offer, reply }) = self.service.try_recv_event() {
            let Some(geometry) = OutputGeometry::new(
                (STREAM_WIDTH, STREAM_HEIGHT),
                1.0,
                Transform::Normal,
            ) else {
                let _ = reply.send(Err("invalid stream output geometry".into()));
                continue;
            };
            let target_result = {
                let renderer = backend.renderer();
                Offscreen::<GlesTexture>::create_buffer(
                    renderer,
                    Fourcc::Abgr8888,
                    (STREAM_WIDTH, STREAM_HEIGHT).into(),
                )
            };
            let target = match target_result {
                Ok(target) => target,
                Err(err) => {
                    let message = format!("failed to create offscreen stream target: {err:?}");
                    tracing::error!(%message, "stream session creation failed");
                    let _ = reply.send(Err(message));
                    continue;
                }
            };

            let session_id = StreamSessionId(self.next_session_id.max(1));
            self.next_session_id = session_id.0.saturating_add(1);
            let output_id = OutputId(self.next_output_id.max(2));
            self.next_output_id = output_id.0.saturating_add(1);
            let seat_id = match state.create_remote_seat(output_id, geometry.viewport(), session_id)
            {
                Ok(seat_id) => seat_id,
                Err(err) => {
                    tracing::error!(%err, "failed to create remote seat");
                    let _ = reply.send(Err(err));
                    continue;
                }
            };

            let (to_worker_tx, to_worker_rx) = mpsc::sync_channel(2);
            let (from_worker_tx, from_worker_rx) = mpsc::channel();
            if let Err(err) = self.service.spawn_worker(
                offer,
                reply,
                to_worker_rx,
                from_worker_tx,
            ) {
                tracing::error!(%err, "failed to spawn stream worker thread");
                state.remove_seat(seat_id);
                continue;
            }

            let tracker = OutputDamageTracker::new(
                (STREAM_WIDTH, STREAM_HEIGHT),
                1.0,
                Transform::Normal,
            );
            self.outputs.push(StreamOutput {
                session_id,
                output_id,
                seat_id,
                geometry,
                target,
                tracker,
                to_worker: to_worker_tx,
                from_worker: from_worker_rx,
                last_scene_rev: u64::MAX,
                last_seat_rev: u64::MAX,
                dirty: true,
                slot_free: true,
                burst_remaining: 2,
                last_frame_at: None,
            });
            tracing::info!(
                session = session_id.0,
                seat = seat_id.0,
                "accepted stream session"
            );
        }
    }

    /// Drain worker messages: frame-slot credits, keyframe render requests,
    /// validated remote input, and session end notifications.
    pub fn poll_sessions(&mut self, state: &mut CompositorState) {
        let mut ended: Vec<(StreamSessionId, SeatId, String)> = Vec::new();
        for output in &mut self.outputs {
            let mut ended_reason: Option<String> = None;
            for _ in 0..512 {
                match output.from_worker.try_recv() {
                    Ok(FromWorker::FrameSlotFree) => output.slot_free = true,
                    Ok(FromWorker::RenderRequest) => {
                        output.dirty = true;
                        output.burst_remaining = output.burst_remaining.max(2);
                    }
                    Ok(FromWorker::Input(remote)) => {
                        let viewport = output.geometry.viewport();
                        inject_remote_input(state, output.seat_id, viewport, remote);
                    }
                    Ok(FromWorker::SessionEnded { reason }) => {
                        ended_reason = Some(reason);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended_reason = Some("worker disconnected".into());
                        break;
                    }
                }
            }
            if let Some(reason) = ended_reason {
                ended.push((output.session_id, output.seat_id, reason));
            }
        }
        if !ended.is_empty() {
            for (session, seat, reason) in &ended {
                tracing::warn!(session = session.0, %reason, "tearing down stream session");
                state.remove_seat(*seat);
            }
            self.outputs
                .retain(|output| !ended.iter().any(|(session, _, _)| *session == output.session_id));
        }
    }

    /// Render dirty stream outputs on demand, throttled to ~30 fps, with one
    /// latest-wins frame slot per session. GL resources stay on calloop.
    pub fn render_sessions(
        &mut self,
        state: &mut CompositorState,
        backend: &mut WinitGraphicsBackend<GlesRenderer>,
        arrow: &MemoryRenderBuffer,
    ) {
        let mut ended: Vec<(StreamSessionId, SeatId, String)> = Vec::new();
        for output in &mut self.outputs {
            let Some(info) = state.seat_render_info(output.seat_id) else {
                ended.push((
                    output.session_id,
                    output.seat_id,
                    "seat missing".into(),
                ));
                continue;
            };
            let scene_rev = state.scene.revision();
            if scene_rev != output.last_scene_rev || info.revision != output.last_seat_rev {
                output.last_scene_rev = scene_rev;
                output.last_seat_rev = info.revision;
                output.dirty = true;
            }
            if !output.dirty && output.last_frame_at.is_some_and(|t| t.elapsed() >= Duration::from_secs(1)) {
                output.dirty = true;
            }
            if !output.dirty || !output.slot_free {
                continue;
            }
            if let Some(last) = output.last_frame_at {
                if last.elapsed() < MIN_FRAME_INTERVAL {
                    continue;
                }
            }
            output.last_frame_at = Some(Instant::now());
            let width = output.geometry.physical_size().0;
            let height = output.geometry.physical_size().1;
            let result: Result<Option<Frame>, String> = (|| {
                let renderer = backend.renderer();
                let mut framebuffer = renderer
                    .bind(&mut output.target)
                    .map_err(|err| format!("offscreen bind failed: {err:?}"))?;
                let overlays = build_cursor_overlays(
                    renderer,
                    &output.geometry,
                    info.pointer_pos,
                    &info.cursor,
                    arrow,
                );
                let outcome = render_scene(
                    renderer,
                    &mut framebuffer,
                    &state.scene,
                    &info.camera,
                    &output.geometry,
                    &mut output.tracker,
                    &state.windows,
                    overlays,
                    Color32F::new(0.06, 0.07, 0.10, 1.0),
                    0,
                )
                .map_err(|err| err.to_string())?;
                let damaged = outcome.damaged;
                if let Err(err) = outcome.sync.wait() {
                    tracing::warn!(?err, "offscreen sync wait interrupted");
                }
                if !damaged {
                    return Ok(None);
                }
                readback_frame(renderer, &framebuffer, width, height).map(Some)
            })();

            match result {
                Ok(Some(frame)) => {
                    match output.to_worker.try_send(ToWorker::Frame(frame)) {
                    Ok(()) => {
                        output.slot_free = false;
                        if output.burst_remaining > 0 {
                            output.burst_remaining -= 1;
                            output.dirty = true;
                        } else {
                            output.dirty = false;
                        }
                    }
                    Err(TrySendError::Full(_)) => {
                        output.dirty = true;
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        ended.push((
                            output.session_id,
                            output.seat_id,
                            "worker disconnected".into(),
                        ));
                    }
                    }
                }
                Ok(None) => {
                    output.dirty = false;
                }
                Err(err) => {
                    tracing::warn!(
                        session = output.session_id.0,
                        %err,
                        "stream render/readback failed; skipping frame"
                    );
                    output.dirty = false;
                }
            }
        }
        if !ended.is_empty() {
            for (session, seat, reason) in &ended {
                tracing::warn!(session = session.0, %reason, "tearing down stream session");
                state.remove_seat(*seat);
            }
            self.outputs
                .retain(|output| !ended.iter().any(|(session, _, _)| *session == output.session_id));
        }
    }
}

impl StreamOutput {
    #[allow(dead_code)]
    pub fn output_id(&self) -> OutputId {
        self.output_id
    }
}

fn inject_remote_input(
    state: &mut CompositorState,
    seat_id: SeatId,
    viewport: Viewport,
    input: RemoteInput,
) {
    tracing::debug!(seat = seat_id.0, ?input, "injecting remote input");
    match input {
        RemoteInput::PointerMove { x, y } => {
            let pos_x = x.clamp(0.0, 1.0) * viewport.width();
            let pos_y = y.clamp(0.0, 1.0) * viewport.height();
            state.handle_seat_input(
                seat_id,
                SeatInputEvent::PointerMotion {
                    x: pos_x,
                    y: pos_y,
                },
            );
        }
        RemoteInput::PointerButton { button, pressed } => {
            state.handle_seat_input(
                seat_id,
                SeatInputEvent::PointerButton { button, pressed },
            );
        }
        RemoteInput::Wheel { dx, dy } => {
            state.handle_seat_input(seat_id, SeatInputEvent::Wheel { dx, dy });
        }
        RemoteInput::Key { keycode, pressed } => {
            state.handle_seat_input(
                seat_id,
                SeatInputEvent::Key { keycode, pressed },
            );
        }
    }
}
