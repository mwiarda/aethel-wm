# Task: Implement core CanvasScene, Camera, culling, and unit tests

Type: task
Status: open
Blocked by: 04

## Question

Implement the decided `core/` model and camera contract:

- `CanvasScene`, `SurfaceId`, placement/metadata/z-order, world coordinate types, and scene operations.
- Per-seat `Camera` math (`world_to_screen`, `screen_to_world`, `zoom_at` with fixed cursor world point, clamping, NaN/inf guards) and viewport/frustum culling as pure functions.
- Unit tests covering world↔screen round-trip, zoom-at-cursor invariance, clamp/NaN guards, culling edge cases, and scene insertion/removal/z-order.
- Ensure `core/` has no Smithay renderer/output/allocator/display types, no mutex `.expect()` panic paths, and `cargo test` / `cargo clippy -- -D warnings` pass.
