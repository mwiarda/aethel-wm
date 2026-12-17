# Single calloop loop with a revision-driven external render host

Compositor state owns only the pure `CanvasScene`, Wayland protocol state, and the per-seat `SeatContext` map; outputs, renderer targets, damage trackers, offscreen stream targets, and streaming workers live in the backend/render-host layer outside `CompositorState`. One synchronous calloop loop drives Wayland display/socket sources and winit input, then renders dirty outputs by comparing `CanvasScene::revision()` and per-seat revisions; streaming's tokio runtime is confined inside `StreamingService` and communicates through bounded synchronous channels.

## Considered Options

- Keeping output/damage/renderer state in `CompositorState` (the old scaffold) — rejected because per-output state, streaming encoders, and tokio handles would couple the model and protocol callbacks to backend lifetimes.
- A separate thread or async runtime driving rendering — rejected because the single winit `GlesRenderer` and all `GlesTexture` targets are `!Send` and must remain on the calloop thread.
- Sharing per-output dirty flags in state — rejected in favor of scene/seat revisions plus explicit `WinitControl`/stream bridge signals, keeping `CompositorState` output-agnostic.

## Consequences

Handlers never borrow outputs or renderers; they mutate the scene/seat state and bump revisions. The main loop coordinates local and stream rendering sequentially on the calloop thread and owns all winit/stream lifecycle signals. Module exports move into `src/lib.rs` so the binary and tests share one library surface, and stale global routing/damage scaffolding is removed.
