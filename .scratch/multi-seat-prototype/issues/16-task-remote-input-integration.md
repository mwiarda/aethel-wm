# Task: Wire remote seat input/session lifecycle into the shared scene

Type: task
Status: open
Blocked by: 13, 15

## Question

Connect the streaming session to a real remote seat in the live compositor:

- On browser connection, create/attach a stream seat with its own `Camera`, cursor, focus, and offscreen output; on disconnect, clean up the seat/output/session without disturbing local or other seats.
- Inject DataChannel pointer (absolute normalized viewport coordinates), buttons, wheel, and keyboard events into the remote seat's input pipeline so pan/zoom/window-drag/focus/typing behave like the local seat, and stream the seat's own cursor into its frames.
- Verify scene mutations (window moves, focus/raise, z-order, new clients) are shared live across local winit and remote stream seats while cameras remain independent, with no panics on malformed/disconnected input and clean clippy/tests.
