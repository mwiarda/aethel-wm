# Task: Implement WebRTC stream bridge, signaling server, and browser page

Type: task
Status: open
Blocked by: 06, 14

## Question

Implement the decided streaming/browser path behind `--features streaming`:

- `src/streaming/` with all tokio/network/encoder state isolated there, a synchronous channel bridge to calloop carrying frames from the offscreen stream output and input/session events back, software encoding of 720p stream frames, and graceful session/shutdown cleanup.
- Bundled minimal signaling server plus browser page (`<video>` + DataChannel JS): serves the page, exchanges SDP/ICE over WebSocket, binds loopback by default with explicit LAN opt-in, no auth/TURN; browser receives video and can open the DataChannel.
- Channel protocol types matching the design decision for pointer/buttons/wheel/keyboard/viewport/session messages, with robust error handling and default build unaffected without the feature.
- Verify a browser can view the streamed frames (using the stream test pattern/offscreen output until input wiring lands), and run clippy/tests for both default and streaming feature builds.
