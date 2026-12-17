# Grilling: Composition state, event loop, and feature/module boundaries

Type: grilling
Status: claimed
Blocked by: 05, 06, 07

## Question

Decide the clean rewrite's module/state/ownership map and execution seams:

- `CompositorState` fields and ownership: core model, seat map, Wayland globals/handles, client state, and no per-output, encoder, or tokio state; where outputs/renderers/stream sessions actually live and how handlers reach them.
- Single calloop event loop topology: display dispatch, Wayland socket source, winit source, redraw idling, offscreen/stream frame readiness, and channel bridge from `src/streaming/`.
- Feature and module layout (`core/`, `handlers/`, `backends/`, `render/`, `streaming/`), compile-time isolation, and invalidation of stale scaffolding (`StreamController`, global damage trackers, hardcoded sizes/flags).
- Panic/error policy, borrow-checker-friendly state access, and how the implementation task tickets split into reviewable steps with `AGENTS.md` kept current.

HITL: use `grilling` and `domain-modeling`.
