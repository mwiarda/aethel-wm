# Task: Implement offscreen/headless stream output with CPU frame readback

Type: task
Status: resolved
Blocked by: 05, 12

## Question

Implement the offscreen stream output decided in the render/output architecture:

- A headless/offscreen output target (behind the appropriate feature/module) that owns its geometry/damage target, renders `CanvasScene` through a stream seat's camera via the shared `render_scene` entry point, and reads frames back to CPU in the chosen pixel format for the encoder.
- Lifecycle: create/destroy stream outputs and seats, handle resize/damage/readback errors without panicking, clean up GPU resources, and keep default winit build DRM/GBM-free with no `/dev/dri` access.
- Integration point for the streaming bridge (frame handoff/backpressure shape from the design ticket) and tests or a verifiable frame-output check (e.g. deterministic scene readback) plus clean clippy/tests.

## Answer

Implemented feature-gated offscreen stream outputs in `src/backends/stream_output.rs` and `src/render/readback.rs`: persistent per-session `GlesTexture` (`Fourcc::Abgr8888`, 1280×720, Transform::Normal), static `OutputDamageTracker`, shared winit `GlesRenderer`, demand-driven rendering with one-frame-slot credit (`FrameSlotFree`), priming burst, ~1 fps connected keepalive for browser liveness, and CPU readback to owned top-down `Frame { width, height, format: Rgba8, stride, bytes }`. Readback orientation/content was verified by decoding a dumped 720p frame capturing a live `weston-terminal` (upright, correct placement); clippy/tests clean.
