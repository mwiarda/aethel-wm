# Task: Rebuild state ownership, event loop, and Wayland handlers

Type: task
Status: open
Blocked by: 08

## Question

Replace the current state/event-loop scaffolding with the decided clean architecture:

- `CompositorState` ownership and client state, no per-output/streaming-encoder/tokio state; `src/streaming/` isolated behind the `streaming` feature.
- Remove `#[tokio::main]`/extra runtimes and DRM/GBM open from the default path; single calloop loop registering display dispatch, Wayland listening socket source (advertise printed socket name), winit source, and redraw/damage idling.
- Wayland globals and lifecycle for the prototype scope: compositor, xdg-shell toplevels (configure/ack, commit, window/surface cleanup), `wl_shm`, `linux-dmabuf`, `wl_output`, `wl_seat`; map toplevels into `CanvasScene` with no `.unwrap()`/`.expect()` panic paths in init/render/protocol callbacks.
- Keep `cargo clippy -- -D warnings` and `cargo test` clean and default winit run free of `/dev/dri` access.
