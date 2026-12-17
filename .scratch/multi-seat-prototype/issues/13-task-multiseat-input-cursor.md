# Task: Implement multi-seat input routing, interaction, and per-seat cursor

Type: task
Status: open
Blocked by: 07, 12

## Question

Implement the decided seat/input/cursor model:

- `SeatId`/`SeatContext` map with per-seat camera, keyboard focus, pointer focus/grab, and cursor state; remove global camera/grabbed-window state and route winit input to the local seat.
- Seat-agnostic input pipeline: absolute pointer mapping through the owning seat's camera, wheel zoom-at-cursor, middle-drag pan, left-drag window move with world-space hit-testing, raise/focus rules, pointer button forwarding and keyboard focus/input.
- Per-seat cursor image handling and rendering into each seat's output (local winit output now; offscreen stream output hook for the streaming task), with no panics in event paths.
- Tests/verification for two seats with independent cameras and focus over one scene where feasible (e.g. simulated/injected seat events), and clean clippy/tests.
