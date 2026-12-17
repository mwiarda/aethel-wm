# Task: Implement winit local output and shared render_scene path

Type: task
Status: open
Blocked by: 05, 10, 11

## Question

Implement the local nested winit output against the decided render/output architecture:

- Per-output state (`DamageTracker`, size, scale, transform, `wl_output`, renderer target/swapchain) owned by the winit backend/output, derived from the actual window size with no hardcoded output dimensions.
- Shared `render_scene` entry point applying the owning seat's camera as a render transform over `CanvasScene`, rendering client buffers at native resolution with damage-only redraw.
- Map/update `wl_output` on resize and render xdg-shell clients inside the nested window; pan/zoom camera effect must keep world-under-cursor fixed (input wiring completed in the input ticket).
- Verify a test Wayland client (e.g. `weston-terminal` / `alacritty`, `foot` if installed) appears in the nested window, `cargo clippy -- -D warnings` and `cargo test` pass, and default winit never touches `/dev/dri`.
