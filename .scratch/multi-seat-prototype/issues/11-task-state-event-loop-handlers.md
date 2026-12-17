# Task: Rebuild state ownership, event loop, and Wayland handlers

Type: task
Status: resolved
Blocked by: 08

## Question

Replace the current state/event-loop scaffolding with the decided clean architecture:

- `CompositorState` ownership and client state, no per-output/streaming-encoder/tokio state; `src/streaming/` isolated behind the `streaming` feature.
- Remove `#[tokio::main]`/extra runtimes and DRM/GBM open from the default path; single calloop loop registering display dispatch, Wayland listening socket source (advertise printed socket name), winit source, and redraw/damage idling.
- Wayland globals and lifecycle for the prototype scope: compositor, xdg-shell toplevels (configure/ack, commit, window/surface cleanup), `wl_shm`, `linux-dmabuf`, `wl_output`, `wl_seat`; map toplevels into `CanvasScene` with no `.unwrap()`/`.expect()` panic paths in init/render/protocol callbacks.
- Keep `cargo clippy -- -D warnings` and `cargo test` clean and default winit run free of `/dev/dri` access.

## Answer

Rebuilt `src/state.rs`, `src/handlers/*`, `src/main.rs`, and `src/backends/winit.rs`: `CompositorState` has pure scene/seat map/Wayland gaps with no output/renderer/streaming/tokio state; calloop registers Wayland display dispatch, listening socket, and winit event source; xdg-shell toplevel configure/ack/commit/destroy, shm, data-device, seat, and output handlers are implemented without non-test `.unwrap()`/`.expect()`; socket name is printed as `WAYLAND_DISPLAY=...`; DRM/GBM opens and duplicate tokio runtimes are removed. Local `weston-terminal` mapping/commit/destroy verified in smoke runs; clippy/tests clean.
