# Task: Implement offscreen/headless stream output with CPU frame readback

Type: task
Status: open
Blocked by: 05, 12

## Question

Implement the offscreen stream output decided in the render/output architecture:

- A headless/offscreen output target (behind the appropriate feature/module) that owns its geometry/damage target, renders `CanvasScene` through a stream seat's camera via the shared `render_scene` entry point, and reads frames back to CPU in the chosen pixel format for the encoder.
- Lifecycle: create/destroy stream outputs and seats, handle resize/damage/readback errors without panicking, clean up GPU resources, and keep default winit build DRM/GBM-free with no `/dev/dri` access.
- Integration point for the streaming bridge (frame handoff/backpressure shape from the design ticket) and tests or a verifiable frame-output check (e.g. deterministic scene readback) plus clean clippy/tests.
