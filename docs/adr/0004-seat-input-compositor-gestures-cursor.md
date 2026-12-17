# Seat input, compositor gestures, and per-seat cursor

Each seat is an independent opaque `SeatId` context bound 1:1 to an output and one input source in the prototype, storing only its pointer position in View Space logical coordinates and deriving world positions through its own camera. Navigation is compositor-first: wheel zoom-at-pointer, middle-drag pan, and left-drag window move/focus/raise are consumed by per-seat grabs, while pointer hover/motion, right/extra buttons, and keyboard forward to clients. Cursors are snapshotted per seat and rendered as fixed-screen-size `Kind::Cursor` overlays in both local and stream outputs, with the host winit cursor hidden and an embedded default arrow for named icons.

## Considered Options

- Client-first pointer interaction with modifier-held navigation gestures — deferred; the prototype destination needs pan, zoom, window dragging, and keyboard focus, not in-window clicks or popups.
- Storing pointer positions in world space — rejected because camera pan/zoom would leave shipped world positions stale.
- Host winit cursor for the local seat and rendered cursor only for stream outputs — rejected so both output kinds share one deterministic cursor path and tests.
- Scaling cursor size with camera zoom — rejected; a cursor is a fixed-size screen-space UI overlay, scaled only by output scale.
- Auto-focusing newly mapped windows on every seat — rejected because focus is per-seat and mapping must not steal focus across seats.
- XCursor themes and `wp_cursor_shape_v1` — deferred; an embedded default arrow covers named icons for the prototype while client cursor surfaces remain supported.

## Consequences

New windows appear without stealing focus and each seat clicks to focus; left-click does not reach clients in this prototype, and client-initiated xdg move/resize is unsupported. Cursor rendering is uniform across local and remote outputs, and pointer/gesture logic is testable with synthetic seat events without a backend. Single-source-per-seat and Smithay's retained `SeatState` entries are documented prototype limitations.
