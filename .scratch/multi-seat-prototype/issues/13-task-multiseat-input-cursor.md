# Task: Implement multi-seat input routing, interaction, and per-seat cursor

Type: task
Status: resolved
Blocked by: 07, 12

## Question

Implement the decided seat/input/cursor model:

- `SeatId`/`SeatContext` map with per-seat camera, keyboard focus, pointer focus/grab, and cursor state; remove global camera/grabbed-window state and route winit input to the local seat.
- Seat-agnostic input pipeline: absolute pointer mapping through the owning seat's camera, wheel zoom-at-cursor, middle-drag pan, left-drag window move with world-space hit-testing, raise/focus rules, pointer button forwarding and keyboard focus/input.
- Per-seat cursor image handling and rendering into each seat's output (local winit output now; offscreen stream output hook for the streaming task), with no panics in event paths.
- Tests/verification for two seats with independent cameras and focus over one scene where feasible (e.g. simulated/injected seat events), and clean clippy/tests.

## Answer

Implemented seat-agnostic input and per-seat cursor model in `src/input.rs`, `src/state.rs`, `src/handlers/seat.rs`, and `src/render/cursor.rs`: opaque `SeatId`/`SeatContext` map with independent camera, View-Space pointer, focus, per-seat `PanGrab`/`WindowMoveGrab`, embedded default-arrow `Named` cursor and client `Surface` cursor snapshot/hotspot handling; wheel zoom, middle pan, left-drag move/focus/raise, hover/right buttons/keyboard forwarding, serials/time, deterministic cascade placement without focus stealing, and destructive window/seat cleanup. Synthetic two-seat tests verify independent pointer/camera/pan/zoom/lifecycle; remote input injection validated through live headless Firefox selftest; clippy/tests pass.
