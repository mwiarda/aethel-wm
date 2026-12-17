use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use calloop::generic::Generic;
use calloop::{EventLoop, Interest, Mode as CalloopMode, PostAction};
use smithay::backend::input::{
    AbsolutePositionEvent, Axis, ButtonState, InputBackend, InputEvent,
    KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
};
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::Color32F;
use smithay::backend::winit::{self, WinitEvent, WinitGraphicsBackend};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::wayland_server::Display;
use smithay::utils::{Logical, Physical, Rectangle, Size, Transform};
use smithay::wayland::socket::ListeningSocketSource;

use crate::core::Viewport;
use crate::input::{PointerButton, SeatInputEvent};
use crate::render::{
    build_cursor_overlays, default_arrow_buffer, render_scene, OutputGeometry,
};
use crate::state::{ClientState, CompositorState, OutputId, SeatId};

pub struct WinitOutput {
    backend: WinitGraphicsBackend<GlesRenderer>,
    output: Output,
    geometry: OutputGeometry,
    tracker: OutputDamageTracker,
    seat_id: SeatId,
    last_scene_rev: u64,
    last_seat_rev: u64,
    dirty: bool,
    arrow: MemoryRenderBuffer,
}

#[derive(Debug, Default)]
struct WinitControl {
    close_requested: bool,
    pending_size: Option<(i32, i32)>,
    redraw_requested: bool,
    logical_size: Size<i32, Logical>,
}

pub fn run(
    event_loop: &mut EventLoop<CompositorState>,
    state: &mut CompositorState,
    display: Display<CompositorState>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (backend, winit_event_loop) = winit::init::<GlesRenderer>()?;
    backend.window().set_transparent(false);
    backend.window().set_decorations(true);
    backend.window().set_cursor_visible(false);

    let initial_size = backend.window_size();
    let w = initial_size.w.max(1);
    let h = initial_size.h.max(1);
    let mode = Mode {
        size: Size::from((w, h)),
        refresh: 60_000,
    };

    let output = Output::new(
        "winit".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Smithay".into(),
            model: "SpatialDesktop".into(),
        },
    );
    let _global = output.create_global::<CompositorState>(&state.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);

    let geometry = OutputGeometry::new((w, h), 1.0, Transform::Flipped180)
        .ok_or("invalid initial winit output geometry")?;
    let viewport = geometry.viewport();
    let output_id = OutputId(1);
    let seat_id = state
        .create_local_seat(output_id, viewport)
        .map_err(std::io::Error::other)?;
    let tracker = OutputDamageTracker::from_output(&output);

    let mut winit_output = WinitOutput {
        backend,
        output,
        geometry,
        tracker,
        seat_id,
        last_scene_rev: u64::MAX,
        last_seat_rev: u64::MAX,
        dirty: true,
        arrow: default_arrow_buffer(),
    };
    winit_output.backend.window().set_visible(true);
    winit_output.backend.window().request_redraw();

    let listening_socket = ListeningSocketSource::new_auto()?;
    let socket_name = listening_socket.socket_name().to_string_lossy().into_owned();
    println!("WAYLAND_DISPLAY={socket_name}");
    tracing::info!(socket = %socket_name, "Wayland listening socket ready");

    let mut socket_handle = state.display_handle.clone();
    event_loop.handle().insert_source(listening_socket, move |client_stream, _, _| {
        if let Err(err) = socket_handle.insert_client(client_stream, Arc::new(ClientState::default())) {
            tracing::error!(?err, "failed to insert Wayland client");
        }
    })?;

    let display_source = Generic::new(display, Interest::READ, CalloopMode::Level);
    event_loop.handle().insert_source(display_source, |_, display_ref, state| {
        unsafe {
            match display_ref.get_mut().dispatch_clients(state) {
                Ok(_) => Ok(PostAction::Continue),
                Err(err) => {
                    tracing::error!(?err, "Wayland dispatch error");
                    Err(err)
                }
            }
        }
    })?;

    #[cfg(feature = "streaming")]
    let mut stream_host = {
        let (lan, port, host_ip) = streaming_cli_options();
        match crate::backends::stream_output::StreamHost::start(lan, port, host_ip) {
            Ok(host) => Some(host),
            Err(err) => {
                tracing::error!(%err, "failed to start streaming service; continuing local-only");
                None
            }
        }
    };
    #[cfg(feature = "streaming")]
    let stream_arrow = default_arrow_buffer();

    let control = Rc::new(RefCell::new(WinitControl {
        logical_size: Size::from((w, h)),
        ..WinitControl::default()
    }));
    let control_for_winit = Rc::clone(&control);
    event_loop.handle().insert_source(winit_event_loop, move |event, _, state| {
        match event {
            WinitEvent::CloseRequested => {
                control_for_winit.borrow_mut().close_requested = true;
            }
            WinitEvent::Resized { size, .. } => {
                let mut ctrl = control_for_winit.borrow_mut();
                ctrl.pending_size = Some((size.w.max(1), size.h.max(1)));
                ctrl.logical_size = Size::from((size.w.max(1), size.h.max(1)));
                ctrl.redraw_requested = true;
            }
            WinitEvent::Redraw => {
                control_for_winit.borrow_mut().redraw_requested = true;
            }
            WinitEvent::Input(event) => {
                let logical_size = control_for_winit.borrow().logical_size;
                let seat_id = local_seat_id(state);
                process_winit_event(state, seat_id, event, logical_size);
            }
            _ => {}
        }
    })?;

    state.running = true;
    while state.running {
        if let Err(err) = event_loop.dispatch(Duration::from_millis(16), state) {
            tracing::error!(?err, "calloop dispatch error");
        }

        let (close, pending_size, redraw) = {
            let mut ctrl = control.borrow_mut();
            (
                ctrl.close_requested,
                ctrl.pending_size.take(),
                std::mem::take(&mut ctrl.redraw_requested),
            )
        };
        if close {
            state.running = false;
        }
        if let Some((new_w, new_h)) = pending_size {
            winit_output.dirty = true;
            if let Some(geometry) = OutputGeometry::new(
                (new_w, new_h),
                1.0,
                Transform::Flipped180,
            ) {
                let viewport = geometry.viewport();
                winit_output.geometry = geometry;
                let mode = Mode {
                    size: Size::from((new_w, new_h)),
                    refresh: 60_000,
                };
                winit_output.output.change_current_state(
                    Some(mode),
                    Some(Transform::Flipped180),
                    None,
                    None,
                );
                winit_output.output.set_preferred(mode);
                winit_output.tracker = OutputDamageTracker::from_output(&winit_output.output);
                state.set_seat_viewport(winit_output.seat_id, viewport);
            }
        }
        if redraw {
            winit_output.dirty = true;
        }

        #[cfg(feature = "streaming")]
        if let Some(host) = stream_host.as_mut() {
            host.poll_offers(state, &mut winit_output.backend);
            host.poll_sessions(state);
        }

        if let Err(err) = render_local(&mut winit_output, state) {
            tracing::warn!(%err, "local winit render failed; skipping frame");
        }

        #[cfg(feature = "streaming")]
        if let Some(host) = stream_host.as_mut() {
            host.render_sessions(state, &mut winit_output.backend, &stream_arrow);
        }

        let _ = state.display_handle.flush_clients();
    }
    Ok(())
}

#[cfg(feature = "streaming")]
fn streaming_cli_options() -> (bool, u16, Option<std::net::Ipv4Addr>) {
    let mut lan = false;
    let mut port: u16 = 3000;
    let mut host_ip = None;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lan" => lan = true,
            "--stream-port" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    port = value.parse::<u16>().unwrap_or(3000);
                }
            }
            "--host-ip" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    host_ip = value.parse::<std::net::Ipv4Addr>().ok();
                }
            }
            _ => {}
        }
        i += 1;
    }
    (lan, port, host_ip)
}

fn local_seat_id(state: &CompositorState) -> SeatId {
    state
        .local_seat_id
        .or_else(|| state.seat_by_name("local"))
        .unwrap_or(SeatId(0))
}

fn process_winit_event<I: InputBackend>(
    state: &mut CompositorState,
    seat_id: SeatId,
    event: InputEvent<I>,
    logical_size: Size<i32, Logical>,
) {
    match event {
        InputEvent::Keyboard { event, .. } => {
            let pressed = matches!(event.state(), smithay::backend::input::KeyState::Pressed);
            let keycode: u32 = event.key_code().into();
            state.handle_seat_input(seat_id, SeatInputEvent::Key { keycode, pressed });
        }
        InputEvent::PointerAxis { event, .. } => {
            let amount = event
                .amount(Axis::Vertical)
                .or_else(|| event.amount_v120(Axis::Vertical).map(|v| v / 120.0))
                .unwrap_or(0.0);
            if amount.is_finite() && amount != 0.0 {
                state.handle_seat_input(
                    seat_id,
                    SeatInputEvent::Wheel {
                        dx: 0.0,
                        dy: amount,
                    },
                );
            }
        }
        InputEvent::PointerMotionAbsolute { event, .. } => {
            let pos = event.position_transformed(logical_size);
            state.handle_seat_input(
                seat_id,
                SeatInputEvent::PointerMotion {
                    x: pos.x,
                    y: pos.y,
                },
            );
        }
        InputEvent::PointerButton { event, .. } => {
            let pressed = matches!(event.state(), ButtonState::Pressed);
            let button = PointerButton::from_evdev_code(event.button_code());
            state.handle_seat_input(
                seat_id,
                SeatInputEvent::PointerButton { button, pressed },
            );
        }
        _ => {}
    }
}

fn render_local(
    winit_output: &mut WinitOutput,
    state: &mut CompositorState,
) -> Result<(), String> {
    let WinitOutput {
        backend,
        output,
        geometry,
        tracker,
        seat_id,
        last_scene_rev,
        last_seat_rev,
        dirty,
        arrow,
    } = winit_output;

    let scene_rev = state.scene.revision();
    let Some(seat_info) = state.seat_render_info(*seat_id) else {
        return Ok(());
    };
    if !*dirty && scene_rev == *last_scene_rev && seat_info.revision == *last_seat_rev {
        return Ok(());
    }
    *last_scene_rev = scene_rev;
    *last_seat_rev = seat_info.revision;
    *dirty = false;

    let width = geometry.physical_size().0;
    let height = geometry.physical_size().1;

    let outcome = {
        let (renderer, mut framebuffer) = backend
            .bind()
            .map_err(|err| format!("winit bind failed: {err:?}"))?;
        let overlays = build_cursor_overlays(
            renderer,
            geometry,
            seat_info.pointer_pos,
            &seat_info.cursor,
            arrow,
        );
        let outcome = render_scene(
            renderer,
            &mut framebuffer,
            &state.scene,
            &seat_info.camera,
            geometry,
            tracker,
            &state.windows,
            overlays,
            Color32F::new(0.06, 0.07, 0.10, 1.0),
            0,
        )
        .map_err(|err| format!("render_scene failed: {err}"))?;
        if let Err(err) = outcome.sync.wait() {
            tracing::warn!(?err, "winit sync wait interrupted");
        }
        outcome.damaged
    };

    if outcome {
        let damage = Rectangle::<i32, Physical>::from_size(Size::from((width, height)));
        backend
            .submit(Some(&[damage]))
            .map_err(|err| format!("winit submit failed: {err:?}"))?;
        let output_ref: &Output = output;
        let elapsed = state.start_time.elapsed();
        for window in state.windows.values() {
            window.send_frame(output_ref, elapsed, Some(Duration::ZERO), |_, _| {
                Some(output_ref.clone())
            });
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn _assert_viewport(_: Viewport) {}
