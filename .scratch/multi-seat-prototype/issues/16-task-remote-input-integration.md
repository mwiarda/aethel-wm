# Task: Wire remote seat input/session lifecycle into the shared scene

Type: task
Status: resolved
Blocked by: 13, 15

## Question

Connect the streaming session to a real remote seat in the live compositor:

- On browser connection, create/attach a stream seat with its own `Camera`, cursor, focus, and offscreen output; on disconnect, clean up the seat/output/session without disturbing local or other seats.
- Inject DataChannel pointer (absolute normalized viewport coordinates), buttons, wheel, and keyboard events into the remote seat's input pipeline so pan/zoom/window-drag/focus/typing behave like the local seat, and stream the seat's own cursor into its frames.
- Verify scene mutations (window moves, focus/raise, z-order, new clients) are shared live across local winit and remote stream seats while cameras remain independent, with no panics on malformed/disconnected input and clean clippy/tests.

## Answer

Wired `StreamOutput`/`StreamHost` into the calloop loop and `winit::run`: `/offer` creates a remote seat + offscreen output atomically on calloop, spawns the worker thread, routes validated `RemoteInput` into `handle_seat_input` (normalized pointer → stream viewport, buttons, wheel, keycodes), renders remote camera frames/readback, returns frame credits, handles render requests/keyframes, and tears down seat/output on `SessionEnded`. Live validation with local `weston-terminal` + headless Firefox: stream frames captured the shared scene with an independent remote seat; DataChannel selftest pointer/button/wheel/key events injected into remote seat, rendered updated delta frames, and local window remained rendered; cleanup on disconnect removes session resources without affecting local output.
