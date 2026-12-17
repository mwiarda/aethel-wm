# Grilling: Streaming bridge, WebRTC stack, and browser protocol

Type: grilling
Status: resolved
Blocked by: 02

## Question

Using the Rust WebRTC research findings, decide the streaming/browser design:

- Chosen WebRTC crate(s), software codec/encoder, pixel format conversion, frame handoff and backpressure between render loop and encoder, and how frames from the offscreen stream output reach the video track.
- Module boundary between synchronous calloop and the tokio/network streaming module behind `--features streaming`; channel messages, shutdown, reconnection/cleanup, and keeping async/encoder state out of core and `CompositorState`.
- Minimal signaling server and browser page: HTTP/WebSocket flow, SDP/ICE exchange, loopback default plus explicit LAN opt-in, no auth/TURN.
- DataChannel message schema for absolute pointer coordinates normalized to the stream viewport, buttons, wheel, keyboard, and viewport/session lifecycle; browser-side input capture and cursor presentation expectations.
- Security/robustness limits appropriate to local prototype and acceptance criteria (720p30 LAN).

Update `AGENTS.md` and record ADRs as needed. HITL: use `grilling` and `domain-modeling`.

## Answer

Resolved with the human through a grilling round; all decisions accepted and recorded in `AGENTS.md` (Architecture Contract 5), `GLOSSARY.md`, and `docs/adr/0003-webrtc-vp8-signaling-bridge.md`.

- **Stack/media:** `str0m` 0.26.0 + `vp8-encoder` 0.1.3 + `yuv` 0.8.23 behind internal `VideoEncoder` adapter; `shiguredo_libvpx` 2026.1.0 VP8 realtime fallback if encode p95 > ~15–20 ms or quality at 1.5–2.5 Mbit/s is poor; `webrtc` 0.21.4 only if `str0m` browser interop blocks. VP8 1280×720@30 fps starting 2.0 Mbit/s; initial keyframe plus keyframes on browser PLI/FIR; fresh full rendered frame requested when a keyframe is needed while idle. Exact pinned deps under `streaming`.
- **Threading/module boundary:** all signaling/WebRTC/encoder/network state in `src/streaming/`. Signaling `axum`/`rustls`/`rcgen` uses tokio runtime confined to `src/streaming/`. One dedicated `std::thread` per session owns `str0m` `Rtc`, UDP socket, and VP8 encoder initially with `catch_unwind` isolation, honoring single-mutation/drain-to-timeout; split encoder thread only if profiling demands. Calloop↔streaming bounded sync channels; calloop never blocks; no renderer/target/Wayland/seat types cross; no tokio/encoder state in `core/` or `CompositorState`; default build excludes streaming deps/tokio.
- **Bridge/session lifecycle:** typed session channels. calloop→streaming: owned `Frame` only when one-slot credit free, session shutdown. streaming→calloop: `FrameSlotFree` when encoder consumes/drops frame, `RenderRequest` keyframe demand to mark stream dirty for fresh full frame, decoded/validated typed `RemoteInput`, `SessionEnded { reason }`. Signaling `/offer` requests new stream seat+output from calloop, starts worker, returns SDP answer. Disconnect/ICE failure/worker panic ends only that session; calloop tears down seat/output/target/tracker. Each `/offer` is fresh session with no resume/reconnect; multiple concurrent sessions each own seat/worker; acceptance verifies one local + one remote seat.
- **Signaling/addresses/TLS/browsers:** embedded single-page app at `GET /`; non-trickle JSON SDP over `POST /offer` (`{type:"offer",sdp}` → `{type:"answer",sdp}`, browser waits ICE gathering complete); no WebSocket/trickle. Default loopback `127.0.0.1:<port>` plain HTTP (`localhost` secure context); explicit LAN flag binds chosen/auto-detected LAN interface and serves self-signed HTTPS via `rcgen`/`rustls`, printing URL. UDP host candidate is explicitly selected non-loopback IPv4 (required for Firefox); no STUN/TURN/mDNS resolution. Chromium primary, Firefox secondary with LAN-IP candidate; no Safari/Edge requirement.
- **DataChannel/input/browser:** one reliable ordered DataChannel `input` with small JSON text client→server: `pointer_move {x,y}` normalized `[0,1]` relative to displayed video content box (coalesced one per animation frame), `pointer_button {button:"left"|"middle"|"right", pressed}`, `wheel {dx,dy}` normalized deltas, `key {code:<DOM KeyboardEvent.code>, pressed}` mapped server-side via whitelist table to Linux evdev keycodes for default XKB layout. Fixed 1280×720 stream viewport; no resize/renegotiation/viewport messages; lifecycle follows connection/DataChannel open/close. Browser page: connection status, `<video autoplay muted playsinline>`, video-content-rect pointer coords, `setPointerCapture` during drags, hide local cursor over video so server-rendered seat cursor shows, keyboard capture while focused; no touch/IME/gesture protocol.
- **Security/robustness:** no auth/TURN/STUN/TLS cert service/public deployment; loopback default and explicit LAN mode documents any LAN device can connect. Bounded HTTP body, clean SDP parse error responses, bounded JSON message size, finite/clamped pointer coords, allowed button/code values, rate-limited logging, drop invalid/unknown messages without panic. `catch_unwind` worker isolation: failed worker ends only its session and never disturbs local winit or other sessions. No automatic reconnect, dynamic bitrate/resolution adaptation, or session persistence; document prototype limits.

All research and both streaming/render-pipeline grilling tickets are now resolved; `Grilling: Seat, input routing, and per-seat cursor model` and the core/baseline tasks remain on the frontier.
