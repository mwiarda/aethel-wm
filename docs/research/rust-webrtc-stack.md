# Rust-native WebRTC + software video encoding stack

**Ticket:** `.scratch/multi-seat-prototype/issues/02-research-rust-webrtc-stack.md`
**Research date:** 2026-12-17. Versions, download counts, and activity below were checked against crates.io API metadata, docs.rs, upstream README/source, and browser/spec docs on that date.

## Scope

Send ~1280×720 @ ~30 fps software-encoded video from the compositor to a browser `<video>` element over loopback/LAN, plus bidirectional input over a WebRTC DataChannel, with:

- no native remote client,
- no GStreamer,
- Rust-native WebRTC (offer/answer, ICE host candidates, DTLS/SRTP, SCTP DataChannels),
- a minimal Rust signaling HTTP/WebSocket server and browser JS,
- a clean boundary from the synchronous calloop core into `src/streaming/`.

Per `AGENTS.md`, the model/camera stay pure, the core is synchronous calloop, async is confined to `src/streaming/` behind a compile-time `streaming` feature, and outputs use a shared render entry point. This note evaluates the libraries and proposes an integration shape; it does not implement anything.

## Recommendation at a glance

| Area | Recommendation |
|---|---|
| WebRTC | **`str0m` 0.26.0** (MIT OR Apache-2.0) as primary. Synchronous Sans-I/O engine, no internal runtime, complete SDP/ICE/DTLS-SRTP/SCTP DataChannel/VP8 packetization, and a working browser SFU example. Fits the calloop core best. |
| Alternative WebRTC | **`webrtc` 0.21.4** (webrtc-rs, MIT/Apache-2.0) if built-in NIC enumeration/mDNS/trickle/TURN and a browser-like async `PeerConnection` API outweigh accepting an async driver and a larger dependency tree. |
| Codec | **VP8** (`RFC 7742` mandatory-to-implement for WebRTC browsers; `RFC 7741` RTP payload). Avoid H.264 as the first prototype codec (platform/browser variance, patent considerations). |
| Encoder | Start with **`vp8-encoder` 0.1.3** for a pure-safe-Rust, zero-FFI prototype (47 fps at 720p on one Ryzen 7 3800X core; 124 fps on M4, single-threaded, no SIMD). Keep **`shiguredo_libvpx` 2026.1.0** (VP8 realtime, full libvpx) as the drop-in escape hatch if bitrate quality or CPU headroom is insufficient. |
| Format conversion | Render to offscreen RGBA/BGRA, convert to I420 with **`yuv` 0.8.23** (or a small SIMD converter), feed raw VP8 frames to the encoder. |
| Signaling | Minimal HTTPS server serving one HTML/JS page and `POST /offer` JSON (SDP offer → SDP answer), using `axum` 0.8.9 (+ optional WebSocket for trickle ICE) or the sync `rouille` + rustls pattern from str0m's example. Generate a self-signed cert with `rcgen` 0.14.12. Loopback `localhost` is a secure context; use HTTPS for LAN. |
| Browser | One `RTCPeerConnection`, a `recvonly` video transceiver, one `createDataChannel("input")`, offer/answer exchange, `ontrack` → `video.srcObject = new MediaStream([track])`, DataChannel `onmessage` → input events. No `getUserMedia` needed. |

**Suggested prototype stack: `str0m` 0.26.0 + `vp8-encoder` 0.1.3 + `yuv` 0.8.23 + `axum`/`rustls`/`rcgen` (all feature-gated under `streaming`).**

---

## 1. WebRTC stacks

### Comparison

| Stack | Latest / license | Maintenance & adoption (2026-12-17) | ICE / DTLS-SRTP / SCTP DataChannel | API shape / runtime | Browser interop evidence | Verdict |
|---|---|---|---|---|---|---|
| [`str0m`](https://crates.io/crates/str0m) | 0.26.0 (2026-11-22); MIT OR Apache-2.0; MSRV 1.89, edition 2024 ([crates.io API](https://crates.io/api/v1/crates/str0m)) | 4.11M downloads total / 1.92M recent; 686 GitHub stars; active commits Dec 2026 ([GitHub API](https://api.github.com/repos/algesten/str0m)) | Yes: SDP, ICE, DTLS/SRTP, SCTP DataChannels, RTP packetizers (VP8/VP9/H.264/…), NACK/RTX/TWCC/BWE. No TURN, no NIC enumeration/mDNS ([README FAQ](https://github.com/algesten/str0m#features)) | Sans-I/O `Rtc` state machine; no threads/async/locks; sync `&mut self` API; app supplies UDP socket + host candidate. Frame-level `Writer::write` and `Event::MediaData` ([README](https://github.com/algesten/str0m#design)) | `examples/chat.rs` and `http-post.rs` are browser-facing; `chat` serves an HTML/JS page over HTTPS and exchanges SDP JSON, tested with browser use. Firefox note: will not accept `127.0.0.1` as the remote WebRTC address, select a non-loopback host address ([chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs)) | **#1 for this prototype.** Closest fit to calloop + `src/streaming/`; handles media packetization so we only provide encoded frames. |
| [`webrtc`](https://crates.io/crates/webrtc) / [`rtc`](https://crates.io/crates/rtc) (webrtc-rs) | 0.21.4 (2026-12-14); MIT/Apache-2.0; 0.17.4 also released same day for bug-fix line ([crates.io API](https://crates.io/api/v1/crates/webrtc), [releases](https://github.com/webrtc-rs/webrtc/releases)) | 11.33M downloads / 4.65M recent; 5.2k GitHub stars; active; 0.21 is the 1.0-RC line ([README](https://github.com/webrtc-rs/webrtc)) | Yes: full stack; ICE host/srflx/TURN, mDNS query/gather, trickle, ICE TCP, DTLS-SRTP, SCTP DataChannels, RTX by default ([blog](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html)) | Async `PeerConnection` + background `PeerConnectionDriver` over Sans-I/O `rtc`; default `runtime-tokio`, optional `runtime-smol` or custom `Runtime`. `TrackLocalStaticSample` + `sample_writer(...).write_sample(&Sample)` for encoded frames ([example v0.21.4](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/play-from-disk-vpx/play-from-disk-vpx.rs)) | Maintainers state: Chrome and Safari exercised manually, Firefox has a frozen-SDP protocol test (Firefox 152 simulcast), **Edge untested; no live-browser CI matrix** ([0.20 blog](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html)) | **#2.** Best choice if built-in ICE/mDNS/trickle and a familiar async PC API matter more than sync fit and dependency weight. Pin exact 0.x version: minor bumps may break. |
| [`rustrtc`](https://crates.io/crates/rustrtc) | 0.6.17 (2026-12-10); MIT ([crates.io API](https://crates.io/api/v1/crates/rustrtc)) | 28k downloads / 14k recent; 122 stars; repo created Nov 2025, active ([GitHub API](https://api.github.com/repos/restsend/rustrtc)) | Yes: ICE (STUN/TURN/UDP/TCP/mDNS/UPnP), DTLS-SRTP, SCTP DataChannels, RTP packetizers (VP8/VP9/H.264/…), GCC/TWCC, examples include SFU/DataChannel/echo ([README](https://github.com/restsend/rustrtc)) | Tokio-based `PeerConnection` API; `RtcConfiguration::webrtc()`; DataChannel event stream | README claims Chrome/WebRTC/Pion interoperability and publishes self-benchmarks; no independent browser matrix or third-party validation found | **#3 / watch.** Promising performance claims and feature set, but young, single-project benchmarks; acceptable only as a benchmarked spike, not the conservative default. |
| [`rtci`](https://crates.io/crates/rtci) | 1.1.0 (2026-12-16); MIT OR Apache-2.0 ([crates.io API](https://crates.io/api/v1/crates/rtci)) | 6.4k downloads; 3 GitHub stars; repo created 2026-04, one maintainer ([GitHub API](https://api.github.com/repos/Brainwires/rtci)) | Claims very broad stack: ICE, DTLS 1.2/1.3, SRTP, SCTP DataChannels, RTP/RTCP, mDNS/TURN, SFU etc. Fork of `webrtc-rs/rtc` at upstream commit `0fbcaa74`; independent fork ([README](https://github.com/Brainwires/rtci)) | Sans-I/O core + reference driver; 26 crates | README claims CI interop with Chromium/Firefox/WebKit; project self-audits; external security audit tracked post-1.0 | **Not recommended for this prototype yet.** Very new fork/ecosystem, tiny adoption/bus factor despite broad claims. Re-evaluate after independent use. |
| [`just-webrtc`](https://crates.io/crates/just-webrtc) | 0.2.0 (2024-09-30); MIT OR Apache-2.0 ([crates.io API](https://crates.io/crates/just-webrtc)) | 6k downloads; last release 2024 | Wrapper; not evaluated further | — | — | Stale relative to 2026 stacks; skip. |

### str0m details relevant to this repo

Source: [`str0m` README](https://github.com/algesten/str0m), [v0.26.0 docs.rs](https://docs.rs/str0m/0.26.0/str0m/), [crates.io metadata](https://crates.io/api/v1/crates/str0m), and [v0.26.0 crate manifest](https://crates.io/api/v1/crates/str0m/0.26.0/download) inspected locally.

- **Sans-I/O, sync, no runtime.** `Rtc` is not an `RTCPeerConnection` clone: the application feeds `Input::Receive`/`Input::Timeout` and drains `Output::Transmit`/`Event`/`Timeout`. No internal threads, async tasks, or locks ([README](https://github.com/algesten/str0m#design)).
- **Single-mutation invariant (important integration rule):** after every `&mut Rtc` mutation (`handle_input`, `Writer::write`, `Channel::write`, `SdpApi::apply`, `add_local_candidate`, …), drain `poll_output()` until `Output::Timeout` before the next mutation; mutations from inside the drain loop (e.g. on `Output::Event`) are allowed ([README run-loop section](https://github.com/algesten/str0m#the-single-mutation-invariant)).
- **Offer/answer:** `SdpOffer`/`SdpAnswer` serialize with serde JSON; browser `RTCPeerConnection.createOffer()` objects `JSON.stringify` into the same `{type, sdp}`-shaped JSON used by the example ([chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs), [chat.html](https://github.com/algesten/str0m/blob/main/examples/chat.html)).
- **ICE:** app chooses/binds UDP socket(s) and adds candidates with `Candidate::host(addr, "udp")` + `rtc.add_local_candidate(...)`; app reads/writes datagrams and demultiplexes incoming packets across `Rtc` instances with `rtc.accepts(&input)` ([chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs)). There is **no NIC enumeration, mDNS resolution, or TURN** in str0m ([README FAQ](https://github.com/algesten/str0m#features)); acceptable for loopback/LAN, but host address selection and browser mDNS candidates are ours to handle.
- **FEATURES:** SDP, ICE, DataChannels, send/recv reports, TWCC, BWE, simulcast, NACK, packetize, fixed depacketize buffer are supported; adaptive jitter buffer, capture, encode/decode, TURN, NIC enum are not ([README FAQ](https://github.com/algesten/str0m#features)).
- **Frame-level media API:** negotiate a video m-line (`MediaKind::Video`, `Direction::SendOnly`), get a `Mid` from `Event::MediaAdded`/negotiation, obtain `rtc.writer(mid)`, choose negotiated `Pt` from `writer.payload_params()` (or `match_params`), then `writer.write(pt, wallclock, rtp_time, frame_bytes)`. The app supplies **one complete encoded frame** (e.g. one raw VP8 frame); str0m packetizes it codec-specifically (RFC 7741 for VP8) and handles RTP/RTX/NACK/SRTP. `Writer::write` drops media written before `IceConnectionState::Connected`. `Writer::request_keyframe`/`is_request_keyframe_possible` handle PLI/FIR ([README sending-media](https://github.com/algesten/str0m#sending-media-data), [Writer docs](https://docs.rs/str0m/latest/str0m/media/struct.Writer.html)).
- **DataChannels:** `sdp_api().add_channel(label)` adds a reliable ordered DCEP channel; first channel adds the SCTP application m-line. `Channel::write(binary, buf) -> Result<bool, RtcError>` returns `false` when the send buffer limit is exceeded; default buffered amount is 128 KiB and max message size 256 KiB, configurable on `RtcConfig` ([str0m `Channel` docs](https://docs.rs/str0m/latest/str0m/channel/struct.Channel.html), [`RtcConfig` docs](https://docs.rs/str0m/latest/str0m/struct.RtcConfig.html)).
- **Crypto/features:** default features are `aws-lc-rs` and `examples` (`rouille/rustls`); alternatives include `rust-crypto` (dimpl + RustCrypto), `openssl`, platform providers. For a smaller default build, set `default-features = false` and opt into a crypto provider explicitly (e.g. `features = ["rust-crypto"]`) ([v0.26.0 manifest](https://crates.io/api/v1/crates/str0m/0.26.0/download), [README crypto backends](https://github.com/algesten/str0m#crypto-backends)).
- **VP8 is on by default:** v0.26.0 `CodecConfig::default` enables VP8 at PT 96 with RTX PT 97 (`src/format/codec_config.rs`, inspected from the v0.26.0 crate tarball).
- **Panic policy:** str0m is fail-fast on internal invariant bugs (not on user input) and explicitly recommends `catch_unwind` to discard a faulty `Rtc` without lock poisoning ([README panics](https://github.com/algesten/str0m#panics-errors-and-unwraps)). Because this repo's guardrail says never panic in render/init paths, run str0m on a dedicated thread and catch/trap panics there; never drive it directly inside the calloop render callback.
- **Browser interop caveat:** `chat.rs` comments that Firefox will not accept `127.0.0.1` for WebRTC traffic and therefore selects a non-loopback host address; its example serves HTTPS with a self-signed cert for `str0m.test` ([chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs), [README TLS](https://github.com/algesten/str0m#tls)). For local browser tests on the same machine, still advertise a real LAN interface IP or otherwise verify against the target browser.

### webrtc-rs (`webrtc` / `rtc`) details

Sources: [webrtc-rs README](https://github.com/webrtc-rs/webrtc), [v0.21.4 release](https://github.com/webrtc-rs/webrtc/releases/tag/v0.21.4), [v0.21.4 play-from-disk-vpx example](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/play-from-disk-vpx/play-from-disk-vpx.rs), [v0.21.4 data-channels example](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/data-channels/data-channels.rs), [0.20 announcement](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html), [crates.io metadata](https://crates.io/api/v1/crates/webrtc).

- Active, large community; `0.21.x` is the 1.0 release-candidate line and 0.17.x is bug-fix-only. Pre-1.0 policy still allows breaking minor bumps; the repo's own docs say pin exact versions ([README semver](https://github.com/webrtc-rs/webrtc#semantic-versioning)).
- `webrtc` is a thin async layer over Sans-I/O `rtc`; a background `PeerConnectionDriver` owns sockets/timers and uses tokio by default (or smol/custom `Runtime`) ([crate docs](https://docs.rs/webrtc/latest/webrtc/)).
- Codec registration is explicit via `MediaEngine` (example registers VP8 PT 96 or VP9 PT 98 and calls `register_default_interceptors`). Video frames are encoded chunks written through `TrackLocalStaticSample::sample_writer(ssrc, payload_type).write_sample(&Sample { data, duration, .. })` ([example](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/play-from-disk-vpx/play-from-disk-vpx.rs)).
- DataChannel sends use `send_text`/`send` with optional back-pressure (`writable`, `try_send`, `with_data_channel_send_buffer_limit`) and events are polled from the channel object ([example](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/data-channels/data-channels.rs), [0.20 blog](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html)).
- Built-in ICE gathering (host candidates via `with_udp_addrs`, mDNS query/gather, trickle, TURN, ICE TCP) is a concrete advantage over str0m for browser peers ([0.20 RC notes](https://webrtc.rs/blog/2026/06/30/webrtc-v0.20.0-rc.1-toward-stable-async-webrtc.html), [crate docs](https://docs.rs/webrtc/latest/webrtc/)).
- Honest stated gap: live browser interop matrix is incomplete; Chrome/Safari manual, Firefox frozen-SDP protocol test, Edge untested ([0.20 blog scorecard](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html)).

### Emerging alternatives

- **`rustrtc` 0.6.17**: MIT, 122 stars, created 2025-11, active. Claims full WebRTC stack, browser/Chrome/Pion interop, GCC/TWCC, mDNS, examples (SFU, echo, datachannel chat). Its README benchmarks are first-party (self-reported), not independent. API is tokio-based and has its own `PeerConnection`. Worth a later spike if str0m/webrtc-rs hit a wall, but not the default for a throwaway prototype ([README](https://github.com/restsend/rustrtc), [crates.io](https://crates.io/crates/rustrtc)).
- **`rtci` 1.1.0**: MIT/Apache fork of `webrtc-rs/rtc` at `0fbcaa74`, 3 stars, one maintainer, created 2026-04, external audit pending. Claims extensive browser CI and features; too young/low-adoption to recommend now ([README](https://github.com/Brainwires/rtci), [crates.io](https://crates.io/crates/rtci)).
- **`just-webrtc` 0.2.0**: last released 2024-09-30; stale ([crates.io](https://crates.io/crates/just-webrtc)).

---

## 2. Video codec and software encoders

### Codec choice: VP8 first

- RFC 7742 requires WebRTC browsers to implement **VP8** and H.264 Constrained Baseline; it also defines the VP8 RTP payload format (RFC 7741) and notes VP8 is the royalty-free path ([RFC 7742](https://www.rfc-editor.org/rfc/rfc7742)).
- **Choose VP8** for the prototype: universal browser decode, mandatory-to-implement, str0m packetizes RFC 7741 and enables VP8 by default, and both pure-Rust and libvpx encoders exist.
- H.264 is also mandatory in RFC 7742 but browser/platform decoder support and patent/licensing posture are more awkward; defer it unless a target browser lacks VP8 (not expected for mainstream Chromium/Firefox). VP9/AV1 are optional and not in the mandatory baseline.

### Encoder options

| Encoder | Latest / license | Input / output / API | Performance evidence | Notes / risks |
|---|---|---|---|---|
| [`vp8-encoder`](https://crates.io/crates/vp8-encoder) | 0.1.3 (2026-11-23); `(MIT OR Apache-2.0) AND BSD-3-Clause`; MSRV 1.80 | Pure safe Rust (`#![forbid(unsafe_code)]`), I420 in via `Picture::from_i420`, raw VP8 frame out (`frame.data`, starting at frame tag), one frame in / at most one out, rate control `set_rates`, keyframes via `request_keyframe`/`force_keyframe`, temporal layers L1T2/L1T3 ([README](https://github.com/AlakazamLabs/vp8/blob/main/crates/vp8-encoder/README.md)) | **47 fps** single-threaded, no SIMD, 720p camera clip @ 2 Mbit/s on one Ryzen 7 3800X core; **124 fps** on Apple M4; 360p 178 fps on Ryzen. Bitrate within 12% of target across 300 kbit/s–2.5 Mbit/s; output decoded by libvpx and Chrome WebCodecs ([README](https://github.com/AlakazamLabs/vp8/blob/main/crates/vp8-encoder/README.md)) | Best pure-Rust prototype fit: no C/FFI/build scripts. Very new (0.1.3, repo created 2026-11-23, 0 GitHub stars at check — [GitHub API](https://api.github.com/repos/AlakazamLabs/vp8)); no SIMD; README gives patent caveat (no patent grant beyond Apache-2.0 for their contributions). Run on dedicated encoder thread. |
| [`shiguredo_libvpx`](https://crates.io/crates/shiguredo_libvpx) | Stable 2026.1.0 (2026-03-31); latest canary 2026.2.0-canary.3 (2026-10-14); Apache-2.0 bindings + libvpx BSD-style ([README](https://github.com/shiguredo/libvpx-rs), [crates.io versions](https://crates.io/api/v1/crates/shiguredo_libvpx/versions)) | VP8/VP9 encoder+decoder; input formats I420, YV12, NV12, I422, I444, I440, 16-bit variants; `EncoderConfig` with `EncodingDeadline::Realtime`, VBR/CBR/CQ, `cpu_used`, `threads`, keyframe interval, `force_keyframe` via `EncodeOptions`; `next_frame()` yields packets with `is_keyframe()` ([README](https://github.com/shiguredo/libvpx-rs)) | Full upstream libvpx real-time encoder; supports row multithreading/tiles for VP9. No first-party 720p30 benchmark in README; libvpx VP8 real-time is the long-standing browser-equivalent C encoder. | Prebuilt binaries by default from GitHub Releases for Ubuntu 22.04/24.04 x86_64/arm64, macOS 15/26 arm64, Windows 11/Server 2025; source build via `source-build` needs git/C compiler/nasm ([README](https://github.com/shiguredo/libvpx-rs)). Canary requires Rust 1.93; pin stable 2026.1.0. Company-backed (Shiguredo) but small repo. Best fallback if pure-Rust quality/CPU is insufficient, with proven libvpx behavior. |
| [`vpx-rs`](https://crates.io/crates/vpx-rs) | 0.2.1 (2025-09-20); BSD-2-Clause wrapper; pulls `env-libvpx-sys` 5.1.3 MPL-2.0 ([crates.io API](https://crates.io/api/v1/crates/vpx-rs)) | Rust wrapper over libvpx; VP8/VP9, YUV input, `EncoderConfig` fields for rate control/threads/lag/etc. ([docs.rs](https://docs.rs/vpx-rs/latest/vpx_rs/)) | Delegates to system libvpx. | Underlying [`env-libvpx-sys`](https://github.com/astraw/env-libvpx-sys) repo is **archived** ("no longer use it and cannot maintain it") and uses `pkg-config`/system libvpx by default. Less self-contained than shiguredo_libvpx; avoid for a new prototype. |
| [`openh264`](https://crates.io/crates/openh264) | 0.9.10 (2026-11-10); BSD-2-Clause wrapper and bundled Cisco OpenH264 BSD-2 source ([crates.io API](https://crates.io/api/v1/crates/openh264), [README](https://github.com/ralfbiedert/openh264-rs)) | C++ OpenH264 via Rust bindings; YUV encode API; default `source` feature builds bundled source; `libloading` uses Cisco prebuilt library. | Single-threaded encode 1920×1080: ~23.7 ms/frame default, ~8.18 ms/frame with nasm on Ryzen 9 7950X3D; 512×512 ~3.95 ms / 1.83 ms ([README performance](https://github.com/ralfbiedert/openh264-rs)) | H.264 path; wrapper README explicitly warns it gives no additional memory-safety guarantees over the C library. Browser H.264 decode path and patent/licensing considerations are less uniform than VP8; not first choice. |
| [`rusty_h264`](https://crates.io/crates/rusty_h264) | 0.17.4 (2026-11-23); BSD-2-Clause; pure Rust with SIMD ([crates.io API](https://crates.io/api/v1/crates/rusty_h264)) | Pure-Rust H.264 encoder/decoder; `YuvFrame`/I420; `EncoderConfig`/`Preset` ([README](https://crates.io/crates/rusty_h264)) | README reports INTER encode 71 Mpx/s (CIF) vs openh264 115; younger encoder ([README](https://crates.io/crates/rusty_h264)) | Same H.264 caveats; optional future experiment only. |
| [`rusty_vp9`](https://crates.io/crates/rusty_vp9) | 0.4.0 (2026-12-17); Apache-2.0; pure Rust ([crates.io API](https://crates.io/api/v1/crates/rusty_vp9)) | Pure-Rust VP9 decoder+encoder; I420 input; CBR/two-pass/speed presets ([crates.io](https://crates.io/crates/rusty_vp9)) | README states encoder is ~+36% bitrate at matched operating point vs libvpx today and decoder slower than libvpx single-thread; v0.2 is 1.5–2× faster than v0.1 ([crates.io](https://crates.io/crates/rusty_vp9)) | VP9 is optional (not RFC 7742 mandatory), adds complexity/CPU and bitrate cost; not first for 720p30 prototype. |

### Expected performance at 1280×720@30

720p30 = 27.6 Mpx/s. Both chosen encoders clear that line on desktop-class CPUs:

- `vp8-encoder`: 47 fps at 720p on one Ryzen 7 3800X core (~21 ms/frame) and 124 fps on M4 (~8 ms/frame), single-threaded and without SIMD. That leaves little margin on older cores if render/readback/convert share a thread, so isolate it on its own thread and use a bounded frame queue ([README](https://github.com/AlakazamLabs/vp8/blob/main/crates/vp8-encoder/README.md)).
- libvpx VP8 real-time (`shiguredo_libvpx`/upstream libvpx) is the reference C implementation used by browsers; real-time mode trades quality for speed and supports multi-threading (`deadline = Realtime`, `cpu_used`, `threads`) ([README config](https://github.com/shiguredo/libvpx-rs)). Use it if CPU per 720p frame must be lower or quality at 1–2 Mbit/s is not sufficient.

### Frame ingestion and flow from the compositor

Proposed data path (matches `AGENTS.md` outputs/streaming contracts):

1. **Render offscreen:** in the stream output (per-seat camera), call the shared `render_scene(...)` entry point into an offscreen RGBA/BGRA color target at the stream's logical size (e.g. 1280×720). Keep the target per stream output, never in `CompositorState` (`AGENTS.md` §4).
2. **Readback:** copy the framebuffer to host memory on the streaming thread or via the renderer's readback/`ExportMem` path. Avoid stalling the main calloop loop; post a bounded frame message (or shared buffer) via channel.
3. **Convert RGB(A) → I420:** use [`yuv`](https://crates.io/crates/yuv) 0.8.23 (`rgba_to_yuv420` / `bgra_to_yuv420` / `*_to_sharp_yuv420`; docs list all RGB/BGRA→YUV420 conversions — [docs.rs](https://docs.rs/yuv/0.8.23/yuv/)) or a small converter. Both VP8 encoders want I420 (shiguredo_libvpx also accepts NV12).
4. **Software encode VP8:** `vp8-encoder` `EncoderConfig::new(1280, 720, 30, bitrate_bps)` with `Picture::from_i420(...)` and `enc.encode(&picture, force_keyframe)`. Output `frame.data` is a raw RFC 6386 VP8 frame ready for RFC 7741 packetization. For libvpx, configure `CodecConfig::Vp8`, `EncodingDeadline::Realtime`, CBR/VBR, `force_keyframe` on PLI/FIR.
5. **Hand off to str0m:** on the RTC thread call `rtc.writer(mid)`, select the negotiated VP8 `Pt` (`writer.payload_params()`), compute `rtp_time = MediaTime::new(frame_index * 3000, 90_000.into())` for 30 fps (video RTP clock 90 kHz), and call `writer.write(pt, Instant::now(), rtp_time, frame_bytes)`. str0m packets/encrypts/transmits via the app's UDP socket (`Output::Transmit`). Write only after ICE `Connected` ([Writer docs](https://docs.rs/str0m/latest/str0m/media/struct.Writer.html), [README media time](https://github.com/algesten/str0m#media-time-wallclock-and-local-time)).
6. **Keyframes:** on `Event::KeyframeRequest` (browser PLI/FIR), set `force_keyframe = true` for the next encoded frame (or call `request_keyframe`). Send an initial keyframe; also periodically force a keyframe as a safety net.
7. **Back-pressure:** bounded channel from render/calloop to streaming; if the encoder or network is behind, drop oldest frames rather than block the compositor. `vp8-encoder` itself may return `Ok(None)` when rate control skips a frame ([README](https://github.com/AlakazamLabs/vp8/blob/main/crates/vp8-encoder/README.md)).
8. **Frame cadence:** for the prototype, encode at 30 Hz while connected (or on damage with a 30 fps ceiling and periodic keyframes). A browser `<video>` holds the last decoded frame, so low-damage stretches need fewer frames, but periodic frames make diagnostics simpler.

**Encoder abstraction:** define a small internal `VideoEncoder` trait (`encode_i420(&mut self, i420, force_keyframe) -> Option<EncodedFrame>` + `set_bitrate`) so swapping `vp8-encoder` ↔ `shiguredo_libvpx` ↔ `vpx-rs` is an adapter change, not a protocol change.

---

## 3. Signaling server and browser JS

### Minimal Rust signaling approach

The WebRTC spec leaves signaling to the application ("generally by a script in the page via the server, e.g. using WebSocket or XMLHttpRequest") ([W3C WebRTC spec](https://w3c.github.io/webrtc-pc/)). For a LAN/loopback prototype, SDP exchange over HTTPS POST is enough; trickle ICE WebSocket is optional robustness.

**Simplest working pattern (proven by str0m's example):**

- One HTTPS server on e.g. `0.0.0.0:3000` (or a localhost port) serving `GET /` → static HTML/JS and `POST /offer` with JSON `SdpOffer` → returns JSON `SdpAnswer`.
- Generate a self-signed certificate at startup with `rcgen` 0.14.12 (MIT OR Apache-2.0) and serve with `rustls` 0.23.49 (Apache-2.0 OR ISC OR MIT), or use `axum` 0.8.9 (MIT) + `axum::extract::ws` / `tokio-tungstenite` 0.30.0 (MIT) if adding WebSocket trickle ICE/control ([crates.io metadata](https://crates.io/api/v1/crates/rcgen), [rustls](https://crates.io/api/v1/crates/rustls), [axum](https://crates.io/api/v1/crates/axum), [tokio-tungstenite](https://crates.io/api/v1/crates/tokio-tungstenite)).
- str0m's own [`examples/chat.rs`](https://github.com/algesten/str0m/blob/main/examples/chat.rs) uses a sync `rouille` HTTPS server with a bundled self-signed cert (`str0m.test`) and an `mpsc` channel from the HTTP thread to a dedicated RTC thread. It adds a host UDP candidate, calls `rtc.sdp_api().accept_offer(offer)`, returns the serialized answer, and ships the `Rtc` to the run loop. That is directly reusable architecture.
- Since `AGENTS.md` requires tokio to stay in `src/streaming/`, the HTTPS/WS server and the `Rtc` loop both live in `src/streaming/`; the calloop core only sees channels. Using sync rouille/rustls or str0m on its own thread avoids pulling tokio into the WebRTC engine; if using `axum`, build a tokio runtime only inside the streaming feature.

**TLS / secure context:**

- Browsers treat `http://localhost` / `127.0.0.1` / `https://` / `wss://` as potentially trustworthy secure contexts; HTTPS and loopback are secure contexts ([MDN secure contexts](https://developer.mozilla.org/en-US/docs/Web/Security/Secure_Contexts)). `getUserMedia` is secure-context-only, but we do **not** need it for receive-only video + DataChannel ([MDN getUserMedia](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia)).
- Still plan for HTTPS on LAN: str0m's browser example serves HTTPS with a self-signed cert and notes most browsers show a certificate warning that must be accepted ([str0m README TLS](https://github.com/algesten/str0m#tls)); browser secure-context/local-network policies also evolve. Loopback testing can use `https://localhost:<port>` (trustworthy) with the self-signed cert, or plain `http://localhost` as a fallback if no TLS-only API is used. For LAN, use HTTPS with self-signed cert or a local reverse proxy.

**Trickle ICE vs simple POST:**

- The minimal non-trickle flow waits for `pc.iceGatheringState === "complete"` after `setLocalDescription` before POSTing the offer; the answer from `accept_offer` already contains the server's host candidate. This is easy to reason about on LAN.
- str0m's `chat.html` does not wire `icecandidate` at all; it calls `createOffer`, `setLocalDescription`, and immediately POSTs the offer, and still works in the example by advertising the server host candidate and using ICE peer-reflexive connectivity checks on arrival. For a prototype, either wait for gathering complete or add a WebSocket/`POST /candidate` for trickle ICE; waiting for gathering is the smallest reliable choice ([chat.html](https://github.com/algesten/str0m/blob/main/examples/chat.html), [chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs)).
- Host candidate address: advertise the machine's LAN IP (not `127.0.0.1`) if testing with Firefox; str0m's example comment says Firefox won't accept `127.0.0.1` for WebRTC traffic ([chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs)). Bind the UDP socket to `0.0.0.0:0` (or a fixed LAN port) and add `Candidate::host(local_addr, "udp")`.
- No STUN/TURN needed for loopback/LAN. str0m does not implement TURN or NIC enumeration; the app selects a local IP ([str0m README](https://github.com/algesten/str0m#nic-enumeration-and-turn-and-stun)).

**Browser mDNS candidates:**

Browsers commonly obfuscate host candidates behind `.local` mDNS names for privacy (RFC 8828 / draft-ietf-mmusic-mdns-ice-candidates; see Firefox's mDNS work and webrtc-rs's mDNS examples) ([Firefox bug 1544770](https://bugzilla.mozilla.org/show_bug.cgi?id=1544770), [webrtc-rs mDNS example](https://github.com/webrtc-rs/webrtc/blob/master/examples/mdns-query-and-gather/README.md)). str0m has no mDNS resolver: either use a separate mDNS resolver crate for remote candidates, rely on the server's host candidate + peer-reflexive checks (what the simple example effectively does), or disable/relax mDNS obfuscation in the test browser. `webrtc` 0.21.4 includes built-in mDNS query/gather if this becomes painful ([webrtc.rs 0.20 RC blog](https://webrtc.rs/blog/2026/06/30/webrtc-v0.20.0-rc.1-toward-stable-async-webrtc.html)).

### Browser JavaScript needs

Minimal page logic (receive-only video + one DataChannel for input):

1. Create `const pc = new RTCPeerConnection({ iceServers: [] });` (no STUN/TURN on LAN).
2. Add a receive-only video transceiver: `pc.addTransceiver("video", { direction: "recvonly" });` (or rely on the server offer; with browser-offer flow, this creates the video m-line the server will send on).
3. Create the input channel: `const dc = pc.createDataChannel("input");` and handle `open`, `close`, `message`, and `bufferedAmount`/back-pressure; send pointer/keyboard events as JSON or binary. Keep messages small: absent `a=max-message-size`, SDP defaults to 64 KiB; most browsers support ≥256 KiB but head-of-line blocking makes large messages undesirable ([MDN using data channels](https://developer.mozilla.org/en-US/docs/Web/API/WebRTC_API/Using_data_channels)).
4. `const offer = await pc.createOffer(); await pc.setLocalDescription(offer);` then wait for `pc.iceGatheringState === "complete"` (or trickle candidates over WS/HTTP), POST `JSON.stringify(offer)` as `application/json` to `/offer`, and `await pc.setRemoteDescription(answerJson)`. The JSON shape `{type, sdp}` matches str0m's `SdpOffer`/`SdpAnswer` serde serialization ([chat.html](https://github.com/algesten/str0m/blob/main/examples/chat.html)).
5. `pc.ontrack = (e) => { const video = document.getElementById("video"); video.srcObject = new MediaStream([e.track]); video.muted = true; video.autoplay = true; video.playsInline = true; video.play().catch(console.error); };` (`<video>` with `autoplay muted playsinline` is easiest; no audio track is negotiated).
6. Input: capture `pointermove`/`pointerdown`/`pointerup`/`wheel`/`keydown`/`keyup` on the video/page; convert coordinates using `getBoundingClientRect()` to normalized viewport/world coordinates (the Rust side then maps through the remote seat's camera `screen_to_world`) and send only while `dc.readyState === "open"`, coalescing pointer moves (e.g. one per animation frame) to avoid flooding SCTP.
7. Show connection state (`pc.iceConnectionState`/`connectionState`, `dc.readyState`) and close/reconnect handles; no `getUserMedia`, no capture permissions.

MDN documents the required methods/events (`createOffer`, `createAnswer`, `setLocalDescription`, `setRemoteDescription`, `addTransceiver`, `createDataChannel`, `ontrack`, `icecandidate`, `icegatheringstatechange`) and browser compatibility ([MDN RTCPeerConnection](https://developer.mozilla.org/en-US/docs/Web/API/RTCPeerConnection)).

---

## 4. Integration sketch for `aethel-wm`

Target shape (streaming feature only; no implementation in this ticket):

```
calloop core (sync)                         src/streaming/ (feature = "streaming")
┌──────────────────────────────┐            ┌──────────────────────────────────────┐
│ CompositorState / CanvasScene│            │ Signaling server (HTTPS + POST/WS)   │
│ SeatContext (remote seat)    │            │  - serves page + SDP exchange        │
│ Output per stream            │            │  - mpsc/std channel to RTC thread    │
│ render_scene -> offscreen    │            └──────────────┬───────────────────────┘
│ readback RGBA/BGRA           │                           │ SdpOffer / SdpAnswer
│ frame channel (bounded,     │── frames (try_send, drop oldest) ──┐
│   drop-oldest)               │                           │      │
│ input events from remote seat│◄── input events ──────────┼──────┤
│   (inject into SeatContext)  │                           │      ▼
└──────────────────────────────┘            ┌──────────────────────────────────────┐
                                            │ Encoder thread (vp8-encoder / libvpx)│
                                            │  I420 -> VP8 frame + force_keyframe  │
                                            └──────────────┬───────────────────────┘
                                                           │ encoded frames
                                                           ▼
                                            ┌──────────────────────────────────────┐
                                            │ RTC thread: str0m Rtc per peer       │
                                            │  UDP socket (host candidate)         │
                                            │  SDP accept_offer/answer             │
                                            │  ICE/DTLS/SRTP/SCTP                  │
                                            │  Writer::write(pt, wallclock,        │
                                            │     rtp_time, vp8_frame)             │
                                            │  Event::ChannelData -> input events  │
                                            │  Event::KeyframeRequest -> encoder   │
                                            │  poll_output drain to Timeout        │
                                            │  catch_unwind at thread boundary     │
                                            └──────────────────────────────────────┘
```

Key integration rules / decisions:

1. **Feature gating & dependency hygiene:** add `streaming` feature and put `str0m`, `vp8-encoder` (or `shiguredo_libvpx`), `yuv`, `axum`/`rustls`/`rcgen` behind it. Per `AGENTS.md`, no GBM/DRM in default winit path; no streaming state in `CompositorState`; pin versions/minor versions.
2. **Two threads or one?** str0m itself is sync; putting the `Rtc` state machine on a dedicated thread with a UDP socket read timeout (as in `chat.rs`) keeps render/calloop free and isolates str0m fail-fast panics. The encoder can share that thread if 720p encode is fast enough, or use its own thread with a bounded queue; start simple (RTC thread + encoder on same thread or separate) and measure. All calloop↔streaming communication is via bounded channels (`try_send`, never blocking in the render path).
3. **SDP/ICE lifecycle:** signaling thread parses browser offer → sends `SdpOffer` + a pre-built host candidate / local address to RTC thread. RTC thread builds `Rtc`, `add_local_candidate(Candidate::host(addr, "udp"))`, `sdp_api().accept_offer(offer)`, returns `SdpAnswer` to signaling thread. On `Event::IceConnectionStateChange(Connected)`, start writing frames; on `Disconnected`/`Failed`, stop and clean up.
4. **Video m-line:** browser offer should have `recvonly` (or `sendrecv`) video; str0m negotiates VP8 (PT 96/97 default). On `Event::MediaAdded`/after negotiation obtain `mid`; `Writer::payload_params()` yields the negotiated PT. Feed one complete raw VP8 frame per `Writer::write`.
5. **Timestamps/pacing:** video RTP clock is 90 kHz; for 30 fps use `MediaTime` step 3000 (`90000/30`). Use `Instant::now()` as wallclock per frame. If `vp8-encoder` skips a frame, skip the timestamp advance or generate the next media time from wallclock to keep pacing smooth.
6. **Keyframe policy:** force an initial keyframe and a keyframe on every `Event::KeyframeRequest` (PLI/FIR). This is part of the browser decode path; do not ignore it.
7. **DataChannel input path:** browser `dc.send(...)` → str0m `Event::ChannelData` on RTC thread → validate/parse → send to calloop via channel → calloop injects pointer/keyboard events into the remote seat's `SeatContext` using that seat's `Camera::screen_to_world` for hit-testing/grab state. Rust→browser `Channel::write(false, ...)` for anything needed (e.g. cursor image/ack); respect `Result<bool>` back-pressure (`false` = buffer full, drop/coalesce rather than block).
8. **Rendering efficiency:** render the remote seat's camera view into its own offscreen target only when needed (damage or 30 Hz timer). Do not resize client buffers for zoom (`AGENTS.md` §2); the stream output is just another view rendering the same `CanvasScene` with the remote seat's camera.
9. **Shutdown/errors:** no `.unwrap()`/`.expect()` in init/render paths; log and drop connection on errors; `catch_unwind` around the RTC thread's step; clean up thread/socket on feature-off or disconnect. Self-signed cert generation/read failure must be handled gracefully and reported to logs/UI.

If choosing **`webrtc` 0.21.4** instead: same sketch, but replace the RTC thread's manual socket/`Rtc` loop with `PeerConnectionBuilder` + `PeerConnectionEventHandler`, create a `TrackLocalStaticSample` video track with VP8 registered in `MediaEngine`, call `sample_writer(ssrc, pt).write_sample(...)` from the encoder channel, and use `DataChannel::poll`/`send` on a tokio runtime confined to `src/streaming/` (or `runtime-smol`/custom). It manages host candidate gathering, mDNS, trickle, and TURN internally; keep the same calloop channel boundary and panic isolation.

---

## 5. Risks and open questions

| Risk | Impact | Mitigation |
|---|---|---|
| `vp8-encoder` is very new (0.1.3, Nov 2026) / small community | Unknown edge-case quality or maintenance risk | Wrap behind encoder trait; keep `shiguredo_libvpx` 2026.1.0 VP8 path as fallback; test with a moving desktop scene at 720p30 and inspect bitrate/PSNR/artifacts. |
| str0m fail-fast panics on internal bugs | Could kill process if driven on main thread | Dedicated RTC thread + `catch_unwind` per step/loop (str0m README recommends this); never call from calloop callback without isolation. |
| str0m lacks NIC enum, mDNS resolution, TURN | Browser `.local` candidates / multi-interface host selection / NAT scenarios | LAN/loopback: pick explicit LAN IP host candidate; add mDNS resolver or rely on peer-reflexive checks; fallback to `webrtc` 0.21.4 if mDNS/trickle becomes a blocker. |
| Firefox rejects `127.0.0.1` as WebRTC host candidate | Loopback tests fail in Firefox | Advertise a real LAN IPv4 address; test both Chromium and Firefox early ([chat.rs comment](https://github.com/algesten/str0m/blob/main/examples/chat.rs)). |
| Browser/HTTPS certificate warning on LAN | Manual click-through; some policies may restrict | Use `localhost` for loopback; self-signed cert via `rcgen` + accept warning for LAN prototype; optional local TLS proxy. |
| H.264 browser/platform variance & patent/licensing | Interop gaps | Use royalty-free VP8 (RFC 7742 mandatory); defer H.264/OpenH264. |
| Encoder/render CPU contention | Dropped frames, UI stutter | Dedicated encoder thread, bounded drop-oldest channel, I420 converter off main loop, real-time libvpx fallback if needed. |
| str0m frame/API churn (0.25 → 0.26 breaking changes) | Build breaks on upgrade | Pin exact version (per AGENTS dependency rule), review CHANGELOG (`SdpApi::merge` removal, `color-space` extension breaking, etc.) before upgrading ([CHANGELOG](https://github.com/algesten/str0m/blob/main/CHANGELOG.md)). |
| webrtc-rs pre-1.0 minor breakage / async runtime coupling | Rework + tokio runtime inside streaming | Pin 0.21.4 exact; keep async inside `src/streaming/`; use channel bridge to calloop. |
| `vpx-rs` → `env-libvpx-sys` archived; system libvpx dependency | Build fragility | Avoid; prefer `shiguredo_libvpx` (prebuilt/source-build) if libvpx needed. |
| SCTP input floods | Head-of-line blocking, latency | Coalesce pointer moves (per rAF), send small events, check `bufferedAmount`, prioritize latest pointer state. |

## 6. Ranked recommendation

1. **WebRTC `str0m` 0.26.0** + **Video `vp8-encoder` 0.1.3** + **`yuv` 0.8.23** + **`axum`/`rustls`/`rcgen` HTTPS signaling** (feature-gated `streaming`).
   - Best architectural fit (sync Sans-I/O, no runtime/locks, exact frame-level API for VP8), active and well-adopted, tiny control surface, and a direct browser example to copy.
   - First spike should validate one browser (Chromium and Firefox) receiving a synthetic 720p30 VP8 stream + DataChannel round-trip over LAN, with the encoder adapter switchable to `shiguredo_libvpx`.
2. **WebRTC `webrtc` 0.21.4** + same VP8 encoder + HTTPS/WS signaling.
   - Choose if built-in ICE candidate gathering/mDNS/trickle/TURN and a higher-level browser-like API save more time than the async driver/tokio footprint costs; watch pre-1.0 API churn and incomplete live-browser CI.
3. **WebRTC `rustrtc` 0.6.17** + same VP8 encoder.
   - Only as a benchmarked spike if str0m/webrtc-rs fail a requirement; young project, self-reported benchmarks.
4. **Avoid for now:** `rtci` 1.1.0 (too new/tiny adoption), `just-webrtc` (stale), `vpx-rs` (archived sys dep), H.264/OpenH264-first path (browser/patent complexity).

**Encoder switch rule:** start pure-Rust `vp8-encoder`; if measured 720p30 encode p95 exceeds ~15–20 ms on the target CPU, or visual quality at 1.5–2.5 Mbit/s is poor, swap to `shiguredo_libvpx` 2026.1.0 with `CodecConfig::Vp8`, `Realtime`, CBR ~1.5–2.5 Mbit/s, `cpu_used` tuned, `force_keyframe` on PLI/FIR. The frame handoff format (raw VP8 frame bytes) and signaling/browser code are unchanged.

---

## Primary sources consulted

- str0m: [crates.io](https://crates.io/crates/str0m) / [API](https://crates.io/api/v1/crates/str0m), [README](https://github.com/algesten/str0m), [CHANGELOG](https://github.com/algesten/str0m/blob/main/CHANGELOG.md), [examples/chat.rs](https://github.com/algesten/str0m/blob/main/examples/chat.rs), [examples/chat.html](https://github.com/algesten/str0m/blob/main/examples/chat.html), [docs.rs 0.26.0](https://docs.rs/str0m/0.26.0/str0m/), [Writer](https://docs.rs/str0m/latest/str0m/media/struct.Writer.html), [Channel](https://docs.rs/str0m/latest/str0m/channel/struct.Channel.html), [RtcConfig](https://docs.rs/str0m/latest/str0m/struct.RtcConfig.html), v0.26.0 crate tarball.
- webrtc-rs: [crates.io](https://crates.io/crates/webrtc) / [API](https://crates.io/api/v1/crates/webrtc), [rtc crate](https://crates.io/crates/rtc), [README](https://github.com/webrtc-rs/webrtc), [v0.21.4 release](https://github.com/webrtc-rs/webrtc/releases/tag/v0.21.4), [v0.21.4 play-from-disk-vpx](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/play-from-disk-vpx/play-from-disk-vpx.rs), [v0.21.4 data-channels](https://github.com/webrtc-rs/webrtc/blob/v0.21.4/examples/data-channels/data-channels.rs), [0.20 announcement](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html), [0.20 RC announcement](https://webrtc.rs/blog/2026/06/30/webrtc-v0.20.0-rc.1-toward-stable-async-webrtc.html), [0.21.0 announcement](https://webrtc.rs/blog/2026/09/19/announcing-webrtc-v0.21.0.html), [docs.rs](https://docs.rs/webrtc/latest/webrtc/).
- Alternatives: [rustrtc crates.io](https://crates.io/crates/rustrtc), [rustrtc README](https://github.com/restsend/rustrtc), [rtci crates.io](https://crates.io/crates/rtci), [rtci README](https://github.com/Brainwires/rtci), [just-webrtc crates.io](https://crates.io/crates/just-webrtc).
- Encoders: [vp8-encoder README](https://github.com/AlakazamLabs/vp8/blob/main/crates/vp8-encoder/README.md), [vp8-encoder crates.io](https://crates.io/crates/vp8-encoder), [shiguredo/libvpx-rs README](https://github.com/shiguredo/libvpx-rs), [shiguredo_libvpx crates.io](https://crates.io/crates/shiguredo_libvpx), [vpx-rs docs.rs](https://docs.rs/vpx-rs/latest/vpx_rs/), [env-libvpx-sys README](https://github.com/astraw/env-libvpx-sys), [openh264 README](https://github.com/ralfbiedert/openh264-rs), [rusty_h264 crates.io](https://crates.io/crates/rusty_h264), [rusty_vp9 crates.io](https://crates.io/crates/rusty_vp9), [yuv docs.rs 0.8.23](https://docs.rs/yuv/0.8.23/yuv/).
- Signaling/deps: [axum crates.io](https://crates.io/crates/axum), [tokio-tungstenite crates.io](https://crates.io/crates/tokio-tungstenite), [rcgen crates.io](https://crates.io/crates/rcgen), [rustls crates.io](https://crates.io/crates/rustls).
- Specs/browser: [RFC 7742](https://www.rfc-editor.org/rfc/rfc7742), [RFC 7741](https://www.rfc-editor.org/rfc/rfc7741), [RFC 6386](https://www.rfc-editor.org/rfc/rfc6386), [W3C WebRTC PC spec](https://w3c.github.io/webrtc-pc/), [MDN RTCPeerConnection](https://developer.mozilla.org/en-US/docs/Web/API/RTCPeerConnection), [MDN secure contexts](https://developer.mozilla.org/en-US/docs/Web/Security/Secure_Contexts), [MDN using data channels](https://developer.mozilla.org/en-US/docs/Web/API/WebRTC_API/Using_data_channels), [MDN getUserMedia](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia), [Firefox mDNS bug 1544770](https://bugzilla.mozilla.org/show_bug.cgi?id=1544770).
- Repo contracts: `AGENTS.md` (architecture, streaming feature gate, calloop/tokio isolation, no panics in render/init, no GBM in default path).
