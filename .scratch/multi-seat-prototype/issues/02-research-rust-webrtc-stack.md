# Research Rust-native WebRTC and software video encoding stack

Type: research
Status: resolved
Blocked by: none

## Question

Which Rust-native stack can send ~1280×720 at ~30 fps software-encoded video from the compositor to a browser page (`<video>`) over loopback/LAN while carrying bidirectional input over a WebRTC DataChannel, with no native remote client and no GStreamer? Evaluate credible options (e.g. `str0m`, `webrtc-rs`/`webrtc`, and any better current alternative) against primary sources:

- Maintenance/activity, license, API completeness for offer/answer, ICE host candidates, DTLS/SRTP, SCTP DataChannel, and browser interop (Chromium/Firefox).
- Video frame ingestion (I420/RGBA/etc.), software codec/encoder crate options (VP8/VP9/H.264), expected performance at 720p30, and how frames flow from a Rust render loop.
- Minimal Rust signaling server / HTTP+WebSocket serving the browser page and exchanging SDP/ICE, plus what the browser JavaScript needs.
- Integration sketch, dependency risks, and a clear recommendation (or ranked options) for our prototype.

Cite official docs, source, and crate metadata. Produce a findings file on throwaway branch `research/rust-webrtc-stack` at `docs/research/rust-webrtc-stack.md`. No implementation is required.

## Answer

Resolved by research branch `research/rust-webrtc-stack` at commit `09d120e4d4765cb6d12b28235083167edd1c9e01`; findings are in `docs/research/rust-webrtc-stack.md` (pushed to `origin/research/rust-webrtc-stack`, no PR). The main working tree was not modified by the research subagent.

**Recommendation:** `str0m` 0.26.0 (MIT/Apache-2.0) as the primary WebRTC stack, with VP8 via `vp8-encoder` 0.1.3 (fallback `shiguredo_libvpx` 2026.1.0), RGBA/BGRA→I420 via `yuv` 0.8.23, and a minimal signaling server using `axum` 0.8.9 + `rustls` + `rcgen` 0.14.12, all gated under `streaming`.

Key findings for downstream tickets:

- `str0m` is synchronous Sans-I/O (no runtime/threads), supports SDP/ICE/DTLS-SRTP/SCTP DataChannels/VP8 packetization, and pairs cleanly with a bounded channel bridge from calloop. The app supplies UDP socket(s) and host candidates (no NIC enumeration/mDNS/TURN).
- Integration caveats: honor str0m's single-mutation/drain-to-timeout invariant; isolate fail-fast panics on a dedicated thread with `catch_unwind` (never drive it directly in the render callback); Firefox rejects `127.0.0.1` as a remote candidate, so select a real LAN/host address when testing; TCP/DTLS/etc. handled by str0m.
- Video API is frame-level: supply one complete raw VP8 frame to `Writer::write` with negotiated payload type; str0m packetizes (RFC 7741) and handles RTX/NACK/PLI; `Writer::request_keyframe` supports keyframe requests. `Writer::write` drops media before ICE connected.
- DataChannels: `sdp_api().add_channel(label)` adds a reliable ordered DCEP channel; `Channel::write` returns `false` on send-buffer overflow (default 128 KiB buffered / 256 KiB max).
- Codec/encoder: VP8 is mandatory for WebRTC browsers; `vp8-encoder` is pure safe Rust and reportedly ~47 fps at 720p on one Ryzen 7 3800X core; use RGBA/BGRA→I420 conversion. H.264 avoided for prototype.
- Signaling/browser: minimal HTTPS server serving one HTML/JS page and `POST /offer` SDP JSON exchange (str0m `chat.rs` pattern), optional WebSocket trickle. Browser needs one `RTCPeerConnection`, `recvonly` video transceiver, one `createDataChannel("input")`, `ontrack` → `<video>.srcObject`, no `getUserMedia`. Loopback `localhost` is a secure context; LAN needs HTTPS/self-signed cert (or equivalent secure context).
- Alternative `webrtc` 0.21.4 (webrtc-rs) offers built-in ICE/mDNS/trickle/TURN and async API but adds an async driver and larger dependency tree.

No blockers; `grilling` ticket 06 (Streaming bridge, WebRTC stack, and browser protocol) is now unblocked.
