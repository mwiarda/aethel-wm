# Task: Implement winit local output and shared render_scene path

Type: task
Status: resolved
Blocked by: 05, 10, 11

## Question

Implement the local nested winit output against the decided render/output architecture:

- Per-output state (`DamageTracker`, size, scale, transform, `wl_output`, renderer target/swapchain) owned by the winit backend/output, derived from the actual window size with no hardcoded output dimensions.
- Shared `render_scene` entry point applying the owning seat's camera as a render transform over `CanvasScene`, rendering client buffers at native resolution with damage-only redraw.
- Map/update `wl_output` on resize and render xdg-shell clients inside the nested window; pan/zoom camera effect must keep world-under-cursor fixed (input wiring completed in the input ticket).
- Verify a test Wayland client (e.g. `weston-terminal` / `alacritty`, `foot` if installed) appears in the nested window, `cargo clippy -- -D warnings` and `cargo test` pass, and default winit never touches `/dev/dri`.

## Answer

Implemented `WinitOutput` in `src/backends/winit.rs` (owned winit backend/renderer, single matched Wayland `Output` with Transform Flipped180, geometry, `OutputDamageTracker::from_output`, single local `wl_output` global) and shared concrete-`GlesRenderer` `render_scene` in `src/render/scene.rs` with `OutputGeometry` in `src/render/geometry.rs`. Camera zoom is applied as render transform (`world_scale * zoom * output_scale`), client buffers stay native-resolution, z-order and per-seat cursor overlays draw on top, and damage-only rendering drives submit/frame callbacks. Verified weston-terminal appears in local output and in offscreen readback frames (upright after fixing readback row order); default build has no DRM/GBM features and clippy/tests pass.
