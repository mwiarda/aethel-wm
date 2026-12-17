use std::sync::Arc;
use std::time::Duration;

use calloop::generic::Generic;
use calloop::{EventLoop, Interest, Mode, PostAction};
use smithay::backend::allocator::Fourcc;
use smithay::backend::allocator::dmabuf::{Dmabuf, DmabufFlags};
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{Bind, Color32F, Frame, Offscreen, Renderer};
use smithay::backend::winit::{self, WinitEvent, WinitGraphicsBackend};
use smithay::reexports::wayland_server::Display;
use smithay::utils::{Rectangle, Size, Transform};
use smithay::wayland::dmabuf;
use smithay::wayland::socket::ListeningSocketSource;
use smithay::backend::renderer::ExportMem;
use crate::state::{ClientState, CompositorState, StreamController};
use smithay::backend::allocator::gbm::GbmBufferFlags;
use std::os::unix::io::AsRawFd;
pub fn run(
    event_loop: &mut EventLoop<CompositorState>,
    state: &mut CompositorState,
    display: Display<CompositorState>,
) -> Result<(), Box<dyn std::error::Error>> {
    tracing::info!("--- WINIT BOOT SEQUENCE START ---");

    let (mut backend, winit_event_loop) = winit::init::<GlesRenderer>()?;

    // --- Backend & Window Configuration ---
    backend.window().set_transparent(false);
    backend.window().set_decorations(true);
    
    let size = backend.window_size();
    let mode = smithay::output::Mode { size, refresh: 60_000 };
    let (width, height) = (size.w, size.h);

    // --- WebRTC Frame Consumer ---
let (frame_tx, mut frame_rx) = tokio::sync::mpsc::channel::<Dmabuf>(10);
    tokio::spawn(async move {
        tracing::info!("WebRTC Frame Consumer started");
        while let Some(frame) = frame_rx.recv().await {
            drop(frame); // H.264 encoder hook
        }
    });

    state.stream_controller = Some(StreamController {
        frame_tx,
        size: (width, height),
        previous_texture: None,
        damage_tracker: smithay::backend::renderer::damage::OutputDamageTracker::new(
            (width, height),
            1.0,
            Transform::Flipped180,
        ),
    });

    // --- 1. THE WAYLAND OUTPUT ---
    let wayland_output = smithay::output::Output::new(
        "wayland".into(),
        smithay::output::PhysicalProperties {
            size: (1280, 720).into(),
            subpixel: smithay::output::Subpixel::Unknown,
            make: "Smithay".into(),
            model: "Virtual".into(),
        },
    );
    wayland_output.add_mode(mode);
    wayland_output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(smithay::output::Scale::Integer(1)),
        Some((0, 0).into()),
    );
    state.space.inner_mut().map_output(&wayland_output, (0, 0));
    state.wayland_output = Some(wayland_output);

    let _global = state.wayland_output.as_ref().unwrap()
        .create_global::<CompositorState>(&state.display_handle);

    // --- 2. THE CAMERA OUTPUT (Offscreen) ---
    let camera_output = smithay::output::Output::new(
        "camera".into(),
        smithay::output::PhysicalProperties {
            size: (1280, 720).into(),
            subpixel: smithay::output::Subpixel::Unknown,
            make: "Smithay".into(),
            model: "Viewport".into(),
        },
    );
    let transform = Transform::Flipped180;
    camera_output.add_mode(mode);
    camera_output.change_current_state(Some(mode), Some(transform), None, Some((0, 0).into()));
    state.space.inner_mut().map_output(&camera_output, (0, 0));

    state.damage_tracker = smithay::backend::renderer::damage::OutputDamageTracker::new(
        size,
        1.0,
        transform,
    );

    // --- SOCKET SETUP ---
    let listening_socket = ListeningSocketSource::new_auto()
        .expect("Failed to create listening socket");
    let socket_name = listening_socket.socket_name().to_string_lossy().into_owned();

    println!("--- NESTED COMPOSITOR READY ---");
    println!("WAYLAND_DISPLAY={}", socket_name);

    let mut socket_handle = state.display_handle.clone();
    event_loop.handle().insert_source(listening_socket, move |client_stream, _, _| {
        if let Err(err) = socket_handle.insert_client(client_stream, Arc::new(ClientState::default())) {
            tracing::error!(?err, "Failed to insert Wayland client");
        }
    })?;

    let display_source = Generic::new(display, Interest::READ, Mode::Level);
    event_loop.handle().insert_source(display_source, |_, display_ref, state| {
        unsafe {
            match display_ref.get_mut().dispatch_clients(state) {
                Ok(_) => Ok(PostAction::Continue),
                Err(e) => {
                    tracing::error!("Wayland dispatch error: {:?}", e);
                    Err(e)
                }
            }
        }
    })?;

    // --- WINIT EVENT SOURCE ---
    event_loop.handle().insert_source(winit_event_loop, |event, _, state| {
        match event {
            WinitEvent::CloseRequested => state.running = false,
            WinitEvent::Input(event) => {
                if let Some(seat) = state.multi_seat.active_seats.get("seat0").cloned() {
                    crate::handlers::seat::process_winit_input(state, &seat, event);
                } else {
                    tracing::error!("CRITICAL: Received input, but 'seat0' is missing!");
                }
            }
            WinitEvent::Resized { size, .. } => {
                if size.w > 0 && size.h > 0 {
                    state.is_configured = true;
                    state.needs_render = true;
                    if let Some(output) = state.wayland_output.as_ref() {
                        output.change_current_state(Some(smithay::output::Mode { size, refresh: 60_000 }), None, None, None);
                    }
                } else {
                    state.is_configured = false;
                }
            }
            WinitEvent::Redraw => state.needs_render = true,
            _ => {}
        }
    })?;

    // Start-up sequence
    state.is_configured = true;
    state.needs_render = true;
    backend.window().set_visible(true);
    backend.window().request_redraw();

    tracing::info!("Step 5: Entering Main Loop");
    while state.running {
        if let Err(e) = event_loop.dispatch(Duration::from_millis(16), state) {
            tracing::error!("Dispatch error: {:?}", e);
        }

        if state.needs_render && state.is_configured {
            state.needs_render = false;
            let current_size = backend.window_size();
            tracing::warn!("DEBUG: Attempting render at {}x{}", current_size.w, current_size.h);
            if let Err(err) = render_space(&mut backend, state) {
                tracing::warn!(?err, "Render loop failed. Waiting for Wayland remap...");
            }
            backend.window().request_redraw();
        }

        let _ = state.display_handle.flush_clients();
    }
    Ok(())
}

fn render_space(
    backend: &mut WinitGraphicsBackend<GlesRenderer>,
    state: &mut CompositorState,
) -> Result<(), Box<dyn std::error::Error>> {
    let (renderer, mut framebuffer) = backend.bind().map_err(|e| {
        tracing::error!("FAILED TO BIND BACKEND: {:?}", e);
        e
    })?;    
    
    let space_guard = state.space.inner(); 
    let output = space_guard.outputs().next().expect("No output mapped");

    // We need an array of &Space, not &&Space.
    // By using *space_guard, we get the Space, and & gets us the single reference.
    let space_ref: &smithay::desktop::Space<smithay::desktop::Window> = &*space_guard;

    smithay::desktop::space::render_output::<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>, _, _>(
        output,
        renderer,
        &mut framebuffer,
        1.0,
        0,
        [space_ref], // Pass the array directly; it implements IntoIterator
        &[],
        &mut state.damage_tracker,
        [1.0, 0.0, 1.0, 1.0], // Bright Magenta
    )?;

    // --- FIX: Drop the immutable borrow before mutably borrowing `state` below ---
    drop(space_guard); 
    
    drop(framebuffer); // Ensure framebuffer is dropped before sending frame data
    
    render_to_webrtc(renderer, state)?; // Now this mutable borrow will succeed
    backend.submit(None);
    
    Ok(())
}

use smithay::backend::allocator::Buffer;
use smithay::backend::renderer::{ImportDma};
use smithay::backend::allocator::dmabuf::AsDmabuf; // <-- Required for .export()
use smithay::backend::allocator::Allocator;
use smithay::backend::allocator::gbm::{GbmAllocator};
use smithay::backend::allocator::Modifier;

fn render_to_webrtc(
    renderer: &mut GlesRenderer,
    state: &mut CompositorState,
) -> Result<(), Box<dyn std::error::Error>> {
    let stream_ctrl = state.stream_controller.as_mut().unwrap();
    let size = stream_ctrl.size;
    let format = Fourcc::Abgr8888;

    // 1. Query the renderer for all supported formats, and filter for our specific format
    let mut modifiers: Vec<Modifier> = renderer
        .dmabuf_formats()
        .into_iter()
        .filter(|fmt| fmt.code == format)
        .map(|fmt| fmt.modifier)
        .collect();

    // Fallback to an implicit/invalid modifier if the driver doesn't enumerate explicit ones
    if modifiers.is_empty() {
        modifiers.push(Modifier::Invalid);
    }

    // 2. Allocate using the driver-supported modifiers
    let buffer = state.allocator.create_buffer(
        size.0 as u32, 
        size.1 as u32,
        format,
        &modifiers 
    ).expect("GBM allocation failed");

    // 3. Export to Dmabuf 
    let dmabuf = buffer.export()
        .map_err(|e| format!("Failed to export Dmabuf: {:?}", e))?;

    // 4. Import and Bind (should succeed now!)
    let mut texture = renderer.import_dmabuf(&dmabuf, None)
        .map_err(|e| format!("Failed to import Dmabuf: {:?}", e))?;
    let mut offscreen_target = renderer.bind(&mut texture)
        .map_err(|e| format!("Failed to bind offscreen texture: {:?}", e))?;

    // 5. Render output
    let space_guard = state.space.inner();
    let space_ref: &smithay::desktop::Space<smithay::desktop::Window> = &*space_guard;

    smithay::desktop::space::render_output::<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>, _, _>(
        state.wayland_output.as_ref().unwrap(),
        renderer,
        &mut offscreen_target, 
        1.0,
        0,
        [space_ref],
        &[],
        &mut stream_ctrl.damage_tracker,
        [0.0, 0.0, 0.0, 1.0],
    ).map_err(|e| format!("Render output failed: {:?}", e))?;

    drop(offscreen_target);

    // 6. Send frame
    let _ = stream_ctrl.frame_tx.try_send(dmabuf);

    Ok(())
}