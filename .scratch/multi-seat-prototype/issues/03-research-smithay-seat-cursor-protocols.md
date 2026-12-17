# Research Smithay 0.7 per-seat cursor, input routing, and protocol lifecycle

Type: research
Status: resolved
Blocked by: none

## Question

Research Smithay 0.7 patterns needed to design seat input routing, per-seat cursors, and minimal protocol coverage:

- How a `SeatHandler` receives and stores cursor images per seat, how cursor images are rendered into each output (winit local output and offscreen stream output), and what types/helpers Smithay provides for cursor rendering and cursor hotspots/scale.
- How per-seat pointer focus, keyboard focus, pointer grabs/buttons/axis motion, serials, and seat creation/removal are intended to be driven in Smithay 0.7; what must live in `SeatContext`/user data versus `Seat`/`SeatState`.
- Minimal xdg-shell toplevel lifecycle (`new_toplevel`, configure/ack, commit via `on_commit_buffer_handler`, `Window::new_wayland_window`, surface/window destroy cleanup), plus `wl_shm`, `linux-dmabuf`, `wl_output`, and `wl_seat` wiring, highlighting pitfalls in the current scaffolding.
- Exact types/traits/events and pitfalls relevant to our design, from the local Smithay 0.7 crate source and official Smithay examples/docs (primary sources).

Produce a findings file on throwaway branch `research/smithay-seat-cursor-protocols` at `docs/research/smithay-seat-cursor-protocols.md` with concrete API notes and design implications. No implementation is required.

## Answer

Resolved by research branch `research/smithay-seat-cursor-protocols` at commit `ebade953ae471fd16111dd864c64f1350d97227b` (`ebade95`); findings are in `docs/research/smithay-seat-cursor-protocols.md` (pushed to `origin/research/smithay-seat-cursor-protocols`, no PR). The main working tree was not modified by the research subagent.

Key findings and design implications:

- **Per-seat cursor capture:** `SeatHandler::cursor_image` is the sole per-seat cursor callback (`Hidden`, `Named(CursorIcon)`, `Surface(WlSurface)`), also fired with `default_named()` on pointer leave/replace. The hotspot lives in `CursorImageSurfaceData` on the cursor surface and is client-scale-normalized; snapshot it per seat because shared surfaces can be overwritten across seats. Cursor surfaces need `on_commit_buffer_handler` on commit and explicit redraw/damage (critical for offscreen/stream outputs with no winit `Redraw` event); reset dead cursor surfaces via `surface.alive()` or `CompositorHandler::destroyed`.
- **Cursor rendering:** Smithay 0.7's `Space::render_output` does not draw cursors, and there is no named-cursor theme loader. Use custom render elements with `Kind::Cursor` (official anvil uses `xcursor` + `MemoryRenderBuffer`, and `render_elements_from_surface_tree` for client cursor surfaces). Pass custom elements into `render_output`; they draw on top because damage tracking iterates in reverse.
- **Seats and state:** per-seat state belongs in compositor-owned `SeatContext` / `Seat::user_data`, while pointer/keyboard/touch handles live on `Seat`. `SeatState` has no removal API; remove globals via `display.remove_global`, remove capabilities to notify clients, and keep seats in the owning `SeatState`. Pointer/keyboard focus, grabs, serials, and `pointer.frame()` are per-seat; use `PointerGrab`/`KeyboardGrab` instead of a global `grabbed_window`, forward axis via `AxisFrame`, and use event serials for focus/set_cursor/grab checks.
- **Smithay pitfalls:** keyboard `set_focus(None)` does not invoke `focus_changed`; `KeyboardHandle::input`'s doc comment has Forward/Intercept inverted relative to implementation.
- **Minimal xdg-shell lifecycle:** configure (immediate or first-commit); Smithay handles ack/serial validation and post-commit `last_acked -> current`; `toplevel_destroyed` must unmap from `Space` (or our equivalent scene); commits must update bbox for subsurface roots and send frame callbacks; `space.refresh()` sends output enter/leave. The current scaffolding lacks `toplevel_destroyed` / `CompositorHandler::destroyed` cleanup and frame callbacks.
- **Current scaffolding pitfalls confirmed:** hardcoded `seat0`/global camera/grab, empty cursor/focus handlers, missing axis forward/pointer frames, `wl_output` transform/damage-tracker mismatch and dual-output mapping, missing `OutputManagerState`, no `DmabufState`/delegate for client `linux-dmabuf`, unconditional GBM open, duplicate tokio runtime, and `.expect()`/`.unwrap()` in init/render paths.

No blockers; `grilling` ticket 07 (Seat, input routing, and per-seat cursor model) is unblocked once ticket 04 provides the camera contract. All three research tickets are now resolved.
