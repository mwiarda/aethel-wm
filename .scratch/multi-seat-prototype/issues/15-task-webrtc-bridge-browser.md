# Task: Implement WebRTC stream bridge, signaling server, and browser page

Type: task
Status: resolved
Blocked by: 06, 14

## Question

Implement the decided streaming/browser path behind `--features streaming`:

- `src/streaming/` with all tokio/network/encoder state isolated there, a synchronous channel bridge to calloop carrying frames from the offscreen stream output and input/session events back, software encoding of 720p stream frames, and graceful session/shutdown cleanup.
- Bundled minimal signaling server plus browser page (`<video>` + DataChannel JS): serves the page, exchanges SDP/ICE over WebSocket, binds loopback by default with explicit LAN opt-in, no auth/TURN; browser receives video and can open the DataChannel.
- Channel protocol types matching the design decision for pointer/buttons/wheel/keyboard/viewport/session messages, with robust error handling and default build unaffected without the feature.
- Verify a browser can view the streamed frames (using the stream test pattern/offscreen output until input wiring lands), and run clippy/tests for both default and streaming feature builds.

## Answer

Implemented `src/streaming/` behind `--features streaming`: `axum` + tokio signaling service bound loopback HTTP by default or LAN self-signed HTTPS (`rcgen`/`rustls`), embedded single-page browser app (`page.html`) with `<video>` + `input` DataChannel JSON input, non-trickle `POST /offer` SDP JSON exchange; per-session isolated `std::thread` worker using `str0m` 0.26 + `vp8-encoder` + `yuv` with `catch_unwind`, single-mutation/drain discipline, keyframe/PLI handling, and validated bounded input parsing. Verified GET `/` 200, invalid offer 400, LAN HTTPS 200 via `curl -k`, and headless Firefox: ICE/DTLS completed, `input` DataChannel opened, VP8 keyframes and delta frames received (TWCC feedback present), keepalive eliminated repeated PLI, and all four input message types arrived at calloop. Default build tree contains no streaming deps. Remaining: libvpx fallback not wired; 30 fps on accelerated/LAN hardware still to benchmark.
