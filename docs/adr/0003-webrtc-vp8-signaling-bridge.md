# WebRTC stack, VP8 encoding, and signaling bridge

The streaming feature uses `str0m` 0.26.0 as its WebRTC engine, VP8 software encoding through `vp8-encoder` 0.1.3 + `yuv` 0.8.23 behind an internal `VideoEncoder` adapter, and a minimal `axum`/`rustls`/`rcgen` signaling page exchanging non-trickle SDP JSON over `POST /offer`. The signaling server's tokio runtime is confined to `src/streaming/`, while each stream session runs a dedicated `std::thread` owning the `str0m` `Rtc` state machine, UDP socket, and encoder with `catch_unwind` isolation; calloop communicates only through bounded synchronous channels with one latest-wins frame slot per session.

## Considered Options

- `webrtc` 0.21.4 (webrtc-rs) — offers built-in ICE/mDNS/trickle/TURN and an async API, but adds an async driver and dependency weight; kept as fallback only if `str0m` browser interop blocks the prototype.
- GStreamer pipeline — rejected for this prototype; the destination requires a Rust-native stack and no default-build bloat.
- WebSocket/trickle ICE signaling — deferred; waiting for ICE gathering complete and POSTing one offer is smaller and sufficient on loopback/LAN.
- H.264/OpenH264 first — rejected due to browser/platform variance and licensing posture; VP8 is mandatory and royalty-free.
- `shiguredo_libvpx` first — kept as the drop-in encoder fallback if pure-Rust `vp8-encoder` misses 720p30 CPU or quality targets.
- Free-running/adaptive resolution streaming — deferred; fixed 1280×720 at ~2 Mbit/s with demand-driven frames matches the prototype destination.

## Consequences

Signaling and session lifecycle remain simple and testable, and the render loop never blocks on networking or encoding. The prototype has no STUN/TURN/mDNS resolution, so the UDP host candidate must be an explicitly selected non-loopback IPv4 address (Firefox rejects `127.0.0.1`), and LAN mode requires accepting a self-signed certificate. Each browser offer creates a fresh stream session with no reconnect, dynamic bitrate/resolution adaptation, or persistence.
