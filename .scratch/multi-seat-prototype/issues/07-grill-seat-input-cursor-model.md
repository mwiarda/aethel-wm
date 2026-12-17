# Grilling: Seat, input routing, and per-seat cursor model

Type: grilling
Status: resolved
Blocked by: 03, 04

## Question

Using the seat/cursor research findings and the canvas/camera contract, decide the seat design:

- `SeatId` / `SeatContext` ownership for an arbitrary number of seats: per-seat camera, keyboard focus, pointer focus, pointer grab state, cursor image/status, and optional view/output reference; local winit seat plus remote stream seat creation/removal.
- Seat-agnostic input pipeline fed by winit and DataChannel: absolute pointer mapping through the owning seat's camera, wheel zoom-at-cursor, middle-drag pan, left-drag window move, button/keyboard forwarding, serials/time, and focus rules.
- Window interaction/hit-testing in world space using the owning seat's camera, initial placement/focus policy for new toplevels, and z-order/raise semantics.
- Per-seat cursor rendering into each seat's output (local and offscreen stream) from Smithay cursor image status; no global grabbed window/camera.
- How a seat acquires input devices / multiple sources (local + remote) and N-seat verification strategy.

Update `AGENTS.md` when contracts change. HITL: use `grilling` and `domain-modeling`.

## Answer

Resolved with the human through a grilling round; all seven decisions accepted and recorded in `AGENTS.md` (Architecture Contract 3 and the Contract 4 overlay wording), `GLOSSARY.md`, and `docs/adr/0004-seat-input-compositor-gestures-cursor.md`.

- **Seat identity/ownership/binding:** opaque monotonic `SeatId(u64)` plus unique name (`local`, `remote-<id>`; never reused). Compositor-owned `SeatContext` map in `CompositorState` holds Smithay `Seat` handle, `Camera`, optional `OutputId` binding (1:1 local winit output or session stream output), optional pointer View-Space position, keyboard/pointer focus and grab bookkeeping, cursor snapshot, and input-source binding. No global camera/grabbed window/target state; output targets stay outside. Smithay seats stay in `SeatState` with callback lookup/user-data marker; teardown removes capabilities/global and drops context, documenting retained internal entry.
- **Input sources/pipeline:** explicit source→seat binding (winit→local seat, each session's `RemoteInput`→its remote seat); one source per seat in prototype, merging deferred; arbitrary N seats never assume `seat0`. Seat-agnostic `handle_seat_input(seat_id, SeatInputEvent)`; verification injects synthetic events for two seats over one scene plus local/remote integration.
- **Pointer and hit-testing:** store optional pointer position only in seat View Space logical coords; derive world point on demand via seat camera/viewport; input sources convert to View Space first; ignore gestures when absent/outside. Hit-test front-to-back z-order for topmost window whose `world_rect` contains world point; resolve surface-local focus via window surface tree using inverse placement scale; keyboard focus root toplevel, pointer hover surface under pointer. No fake initial pointer/cursor until first pointer event.
- **Compositor gesture arbitration/forwarding:** absolute pointer motion updates seat pointer; vertical wheel/axis zooms at pointer multiplicatively (up in/down out), horizontal ignored, consumed; middle press starts per-seat `PanGrab` moving camera by screen delta/zoom; left press on window raises to top, focuses root toplevel with press serial, starts per-seat `WindowMoveGrab` preserving world offset under pointer while updating window origin; empty-canvas left press clears keyboard focus and cancels grab. Left/middle/wheel consumed; hover/motion and right/extra buttons forward to surface under pointer; keyboard forwards to focused client on default XKB with no compositor shortcuts yet. Fresh serial and monotonic ms time for forwarded events; focus bookkeeping explicit (not relying on `focus_changed(None)`); no client-initiated xdg move/resize.
- **Initial placement/focus/lifecycle:** new toplevel at deterministic seat-independent cascade anchored at world origin (step 40, wrap 8), `world_scale = 1.0`, inserted top of z-order; never changes seat camera/focus; click-to-focus per seat. Commits update `logical_size` preserving origin; destruction removes scene entry and clears all seat focus/pointer/grab references. Every seat defaults camera `center=(0,0)`, `zoom=1.0`.
- **Per-seat cursor:** `SeatHandler::cursor_image` snapshots `(status, hotspot)` per seat; cursor surface commits dirty only owning seat's output; dead surface resets to default named. Render top overlay via shared `render_scene` in both local winit and stream outputs, hiding host winit cursor. Fixed screen size (scale by `output_scale` only, not camera zoom), hotspot same; draw only with pointer position and non-Hidden status. All `Named` icons use embedded default-arrow RGBA in prototype (no xcursor theme/`wp_cursor_shape_v1`); `Surface` routes `render_elements_from_surface_tree` with `Kind::Cursor` and stable identity. Each output uses its own seat's snapshot/pointer.
- **Seat lifecycle/verification:** local seat at startup bound 1:1 to `WinitOutput`; remote seat + `StreamOutput` created atomically on calloop when session accepted; session end/worker failure tears down seat/output on calloop (cancel grabs, clear focus, remove capabilities/global, drop context); names monotonic never reused, `SeatState` retained entry documented. Unit tests inject synthetic two-seat events for independent cameras/focus/drags/zoom/pan/cursors plus stream-seat create/remove lifecycle; no single-seat assumptions.

This resolves the seat/cursor grilling ticket and unblocks `Grilling: Composition state, event loop, and feature/module boundaries` together with resolved render-pipeline and streaming tickets.
