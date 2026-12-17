mod backends;
mod core;
mod handlers;
mod render;
mod state;

use calloop::EventLoop;
use smithay::reexports::wayland_server::Display;
use crate::state::CompositorState;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter(); // Keep this alive for the duration of the app
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // DIAGNOSTIC: Check if we can actually see the host
    let host_wayland = std::env::var("WAYLAND_DISPLAY");
    let host_x11 = std::env::var("DISPLAY");
    let runtime_dir = std::env::var("XDG_RUNTIME_DIR");

    tracing::info!(
        ?host_wayland, 
        ?host_x11, 
        ?runtime_dir, 
        "Checking host environment variables"
    );

    if host_wayland.is_err() && host_x11.is_err() {
        return Err("No host compositor found (neither WAYLAND_DISPLAY nor DISPLAY is set). \
                    Are you running this from a TTY or a broken terminal session?".into());
    }


    let mut event_loop: EventLoop<CompositorState> = EventLoop::try_new()?;
    let display: Display<CompositorState> = Display::new()?;
    let display_handle = display.handle();

    let mut state = CompositorState::new(display_handle.clone());
    state.post_init(); 

    // We do NOT set WAYLAND_DISPLAY here. 
    // We let the winit backend initialize first so it uses the HOST's variables.
    tracing::info!("LOG: 8. Starting Winit backend...");
    backends::winit::run(&mut event_loop, &mut state, display)?;

    Ok(())
}