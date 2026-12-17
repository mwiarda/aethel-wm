# Task: Implement core CanvasScene, Camera, culling, and unit tests

Type: task
Status: resolved
Blocked by: 04

## Question

Implement the decided `core/` model and camera contract:

- `CanvasScene`, `SurfaceId`, placement/metadata/z-order, world coordinate types, and scene operations.
- Per-seat `Camera` math (`world_to_screen`, `screen_to_world`, `zoom_at` with fixed cursor world point, clamping, NaN/inf guards) and viewport/frustum culling as pure functions.
- Unit tests covering world↔screen round-trip, zoom-at-cursor invariance, clamp/NaN guards, culling edge cases, and scene insertion/removal/z-order.
- Ensure `core/` has no Smithay renderer/output/allocator/display types, no mutex `.expect()` panic paths, and `cargo test` / `cargo clippy -- -D warnings` pass.

## Answer

Implemented in `src/core/` with std-only types and no Smithay imports: `geom.rs` (`WorldPos`, `WorldSize`, `WorldRect`, `ScreenPos`, `Viewport`), `camera.rs` (`Camera` center+zoom, multiplicative `zoom_at` with viewport, clamp `0.1..=5.0`, non-panicking `Option`/`Result` edges, `pan_by_screen_delta`, `visible_world_rect`), and `scene.rs` (`WindowId`, validated `WindowPlacement`, `SceneEntry`, ordered-z `CanvasScene`, inclusive culling, hit-test, revisions). Unit tests cover round-trip transforms, zoom-at-cursor invariance, clamping/invalid inputs, resizing, pan math, insertion/removal/raise/duplicate, placement/size validation, and culling edge/z-order cases; 10 core tests pass.
