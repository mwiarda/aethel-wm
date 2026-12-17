use calloop::EventLoop;
use smithay::reexports::wayland_server::Display;

use aethel_wm::backends;
use aethel_wm::state::CompositorState;

fn print_help() {
    println!("spatial-desktop (aethel-wm)");
    println!("Usage: aethel-wm [--backend winit]");
    #[cfg(feature = "streaming")]
    println!("Streaming flags: [--lan] [--host-ip <ipv4>] [--stream-port <port>]");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut backend_name = "winit".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_help();
                return Ok(());
            }
            "--backend" => {
                i += 1;
                if let Some(value) = args.get(i) {
                    backend_name = value.clone();
                } else {
                    return Err("--backend requires a value".into());
                }
            }
            #[cfg(feature = "streaming")]
            "--lan" => {}
            #[cfg(feature = "streaming")]
            "--host-ip" | "--stream-port" => {
                i += 1;
                if args.get(i).is_none() {
                    return Err(format!("{} requires a value", args[i - 1]).into());
                }
            }
            other => {
                return Err(format!("unknown argument: {other}").into());
            }
        }
        i += 1;
    }
    if backend_name != "winit" {
        return Err(format!(
            "unsupported backend '{backend_name}'; only --backend winit is compiled in this prototype"
        )
        .into());
    }

    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        return Err(
            "no host compositor found (neither WAYLAND_DISPLAY nor DISPLAY is set)".into(),
        );
    }

    let mut event_loop: EventLoop<CompositorState> = EventLoop::try_new()?;
    let display: Display<CompositorState> = Display::new()?;
    let display_handle = display.handle();
    let mut state = CompositorState::new(display_handle);
    backends::winit::run(&mut event_loop, &mut state, display)?;
    Ok(())
}
