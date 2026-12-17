# Grilling: Composition state, event loop, and feature/module boundaries

Type: grilling
Status: resolved
Blocked by: 05, 06, 07

## Question

Decide the clean rewrite's module/state/ownership map and execution seams:

- `CompositorState` fields and ownership: core model, seat map, Wayland globals/handles, client state, and no per-output, encoder, or tokio state; where outputs/renderers/stream sessions actually live and how handlers reach them.
- Single calloop event loop topology: display dispatch, Wayland socket source, winit source, redraw idling, offscreen/stream frame readiness, and channel bridge from `src/streaming/`.
- Feature and module layout (`core/`, `handlers/`, `backends/`, `render/`, `streaming/`), compile-time isolation, and invalidation of stale scaffolding (`StreamController`, global damage trackers, hardcoded sizes/flags).
- Panic/error policy, borrow-checker-friendly state access, and how the implementation task tickets split into reviewable steps with `AGENTS.md` kept current.

HITL: use `grilling` and `domain-modeling`.

## Answer

Resolved against the accepted contracts and implemented as the prototype's seam architecture (see `AGENTS.md` Contract 6 and `docs/adr/0005-state-event-loop-seams.md`):

- `CompositorState` owns only pure `CanvasScene`, `WindowId -> smithay::desktop::Window` + root `WlSurface -> WindowId`, `SeatId -> SeatContext`, `SeatState`, Wayland globals/handles, counters, `running`, and `start_time`; no outputs/renderers/stream state/tokio.
- Backend/render-host layer owns `WinitOutput` and feature-gated `StreamHost`/`StreamOutput`; shared `render_scene` in `src/render/` renders both. Winit control signals go through `Rc<RefCell<WinitControl>>`; dirtiness derives from `CanvasScene::revision` and `SeatContext::revision`.
- One calloop loop registers display, listening-socket, and winit sources; dispatches with a 16 ms timeout, then processes deferred winit control, streaming bridge events, local/stream renders, and Wayland flush. `main.rs` has no tokio runtime.
- `src/lib.rs` exposes modules for binary/tests. Stale scaffolding (`core/space.rs`, `core/multi_seat.rs`, old handlers, global trackers, `StreamController`, duplicate runtime, `glow`/`gbm` direct deps) is removed. Non-test code has no `.unwrap()`/`.expect()` panic paths; both clippy configurations are clean.
