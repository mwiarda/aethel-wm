# Map: Spatial-Desktop Multi-Seat Streaming Prototype

## Destination

Reach a working multi-seat streaming prototype of spatial-desktop: a local nested winit seat and a remote browser seat view the same `CanvasScene` through independent per-seat cameras, each with independent pointer/keyboard focus and server-rendered cursor. The remote seat is backed by an offscreen/headless stream output whose frames reach a software-encoded WebRTC video track, and browser DataChannel input is injected back into that seat. A bundled minimal signaling server and browser page live behind the `streaming` feature, loopback by default with explicit LAN opt-in, no auth/TURN, verified at roughly 1280×720 / 30 fps on LAN. The default winit build stays free of `/dev/dri` and DRM/GBM resources. Acceptance client: `foot` (or `weston-terminal` / `alacritty` on hosts without `foot`).

## Notes

- **Execution is in scope**: this map carries design grilling tickets and implementation task tickets, not decisions only.
- **Architecture is not frozen**: `AGENTS.md` contracts are current intent and may be revised by design tickets; keep `AGENTS.md` as the single architecture source of truth and update it when contracts change.
- **Remote client / WebRTC**: browser page (`<video>` + DataChannel) with a Rust-native WebRTC stack in `src/streaming/`; avoid a native client and avoid GStreamer unless research proves Rust-native inadequate.
- **Frame path**: offscreen GPU render → CPU readback → software encode for the prototype; zero-copy dmabuf / hardware encode is deferred. Offscreen GPU resources stay behind the `streaming` feature; default winit never touches `/dev/dri`.
- **Input / cursor**: absolute pointer coordinates normalized to the stream viewport plus buttons/wheel/keyboard over DataChannel; wheel zooms at cursor, middle-drag pans, left-drag moves windows; server renders each seat's cursor into that seat's output.
- **Signaling**: bundled minimal local server and browser page, loopback default with explicit LAN flag, no auth, no TURN/STUN.
- **Wayland scope**: xdg-shell toplevels, `wl_shm`, `linux-dmabuf`, `wl_seat` pointer/keyboard, `wl_output`. Skip popups, fractional-scale/viewporter, xdg-decoration, animations unless the test client requires them.
- **Tracker**: local markdown under `.scratch/multi-seat-prototype/`; `gh` is unavailable on this host.
- **Skills**: every `grilling` ticket consults `grilling` and `domain-modeling`; `research` tickets use `research`. No `GLOSSARY.md` or `docs/adr/` exists yet — create them lazily as terms and decisions crystallize.
- **Environment facts**: Smithay 0.7.0 is resolved in `Cargo.lock`; current `src/` is ~1,000 lines and entirely untracked; host is Linux/Wayland and has `weston-terminal` and `alacritty` but not `foot`.
- **Invariants**: never panic in initialization or render paths; default winit run must never open `/dev/dri` or allocate GBM/DRM resources.
- **Integration note**: browser interop validation added a short priming burst and ~1 fps connected keepalive to stream pacing; see `AGENTS.md` Section 4. Functional 1280×720 stream verified with headless Firefox; 30 fps on accelerated/LAN hardware remains a benchmark item.

## Decisions so far

<!-- the index: one line per closed ticket, enough to judge relevance, then zoom the link for the detail the ticket holds -->

- [Research Rust-native WebRTC and software video encoding stack](issues/02-research-rust-webrtc-stack.md): Recommended `str0m` 0.26.0 + `vp8-encoder` 0.1.3 + `yuv` + `axum`/`rustls`/`rcgen`, browser `RTCPeerConnection` + DataChannel; findings on `research/rust-webrtc-stack` (`docs/research/rust-webrtc-stack.md`).
- [Research Smithay 0.7 offscreen rendering and frame readback](issues/01-research-smithay-offscreen-rendering.md): Reuse winit's `GlesRenderer` for persistent per-stream offscreen `GlesTexture` + `OutputDamageTracker` + `ExportMem` CPU readback; strip GBM/DRM from default build, future fallback EGL surfaceless context; findings on `research/smithay-offscreen-rendering` (`docs/research/smithay-offscreen-rendering.md`).
- [Research Smithay 0.7 per-seat cursor, input routing, and protocol lifecycle](issues/03-research-smithay-seat-cursor-protocols.md): `cursor_image` capture + custom `Kind::Cursor` elements (Space doesn't draw cursors), per-seat grabs via `PointerGrab`/`KeyboardGrab`, `SeatState` has no removal API, xdg toplevel/subsurface cleanup/frame-callback pitfalls documented; findings on `research/smithay-seat-cursor-protocols` (`docs/research/smithay-seat-cursor-protocols.md`).
- [Grilling: Canvas model, camera, and coordinate contract](issues/04-grill-canvas-camera-contract.md): One `Window` entry per xdg-toplevel keyed by opaque `WindowId`, placement `{origin, world_scale}` + logical size, ordered back-to-front z-list; pure center+zoom `Camera` with explicit `Viewport`, multiplicative `zoom_at` clamped `0.1..=5.0`, non-panicking `Option`/`Result` edges; std-only geometry and world-space culling; recorded in `AGENTS.md`, `GLOSSARY.md`, `docs/adr/0001-canvas-scene-and-camera-contract.md`.
- [Grilling: Offscreen render pipeline and Output architecture](issues/05-grill-offscreen-render-pipeline.md): One shared winit `GlesRenderer` on calloop renders local and per-stream offscreen `GlesTexture` outputs sequentially; per-output geometry/tracker/wl_output state lives in output/backend layer (local winit output alone advertises `wl_output`); `render_scene` takes handler surface elements + overlays and returns damage/sync; readback to owned CPU top-down `Frame`; demand-driven ~30fps latest-wins frame slot; `streaming` feature gates offscreen/tokio/deps and default Smithay stays DRM/GBM-free; recorded in `AGENTS.md`, `GLOSSARY.md`, `docs/adr/0002-shared-renderer-offscreen-readback.md`.
- [Grilling: Streaming bridge, WebRTC stack, and browser protocol](issues/06-grill-streaming-browser-protocol.md): `str0m` 0.26 + VP8 `vp8-encoder` (libvpx fallback) behind encoder adapter, 720p30/2 Mbps; axum/rustls/rcgen signaling (tokio only in `src/streaming/`), non-trickle `POST /offer`, loopback HTTP default / explicit LAN self-signed HTTPS + non-loopback IPv4 host candidate; per-session worker thread with `catch_unwind`; bounded channels with one frame-slot credit, keyframe render requests, typed `RemoteInput`; fixed 1280×720 JSON input protocol (`pointer_move`/`pointer_button`/`wheel`/`key`); fresh sessions, no reconnect/adaptation; recorded in `AGENTS.md`, `GLOSSARY.md`, `docs/adr/0003-webrtc-vp8-signaling-bridge.md`.
- [Grilling: Seat, input routing, and per-seat cursor model](issues/07-grill-seat-input-cursor-model.md): Opaque `SeatId` + compositor-owned `SeatContext` bound 1:1 to an output and one input source, pointer stored only in seat View Space logical coords; compositor-first gestures (wheel zoom, middle pan, left move/focus/raise via per-seat grabs) while hover/right/extra buttons/keyboard forward; deterministic cascade placement without focus stealing, explicit destroy cleanup; per-seat cursor snapshot rendered as fixed-screen-size `Kind::Cursor` top overlay in both output kinds with embedded default named arrow and host cursor hidden; recorded in `AGENTS.md`, `GLOSSARY.md`, `docs/adr/0004-seat-input-compositor-gestures-cursor.md`.

- [Grilling: Composition state, event loop, and feature/module boundaries](issues/08-grill-state-event-loop-seams.md): `CompositorState` owns pure scene/seats/Wayland globals only; backend/render host owns `WinitOutput`/`StreamHost`; scene/seat revisions drive dirty rendering in one calloop loop; `lib.rs` module surface; streaming tokio runtime confined to `src/streaming/`; recorded in `AGENTS.md` Contract 6 and `docs/adr/0005-state-event-loop-seams.md`.
- [Task: Establish baseline commit and repository hygiene](issues/09-task-baseline-hygiene.md): Baseline commit `05e586d`; `.gitignore`/`test.txt` cleanup; deps pinned and stale GBM/glow/tokio paths removed in rewrite; default cargo tree free of streaming/GBM/DRM crates.
- [Task: Implement core CanvasScene, Camera, culling, and unit tests](issues/10-task-core-scene-camera.md): Std-only core geometry/camera/scene with non-panicking transforms, multiplicative zoom-at-cursor, inclusive world-space culling, revisions, and passing unit-test matrix.
- [Task: Rebuild state ownership, event loop, and Wayland handlers](issues/11-task-state-event-loop-handlers.md): New state/handlers/calloop loop with Wayland display+socket+winit sources, xdg/shm/data-device/seat/output wiring, no global output/tokio state, no non-test unwrap/expect.
- [Task: Implement winit local output and shared render_scene path](issues/12-task-winit-output-render-scene.md): `WinitOutput` owns winit backend/single matched `Output`/geometry/tracker/`wl_output`; shared concrete-Gles `render_scene` with camera transform, z-order and cursor overlays renders local and stream outputs.
- [Task: Implement multi-seat input routing, interaction, and per-seat cursor](issues/13-task-multiseat-input-cursor.md): `SeatContext` map, seat-agnostic input pipeline, wheel zoom/middle pan/left move-focus-raise, embedded arrow + client cursor surfaces, focus/destroy cleanup; synthetic two-seat tests pass.
- [Task: Implement offscreen/headless stream output with CPU frame readback](issues/14-task-headless-offscreen-stream-output.md): Feature-gated persistent `GlesTexture` stream outputs using shared renderer, `OutputDamageTracker`, demand-driven rendering/one-slot credit, priming burst + ~1 fps keepalive, owned top-down CPU `Frame` readback verified upright.
- [Task: Implement WebRTC stream bridge, signaling server, and browser page](issues/15-task-webrtc-bridge-browser.md): `str0m`/VP8 worker threads + axum/rustls/rcgen loopback HTTP / LAN self-signed HTTPS signaling and embedded browser page; headless Firefox completed ICE/DTLS, DataChannel, VP8 keyframes/deltas and input protocol validation; LAN HTTPS smoke tested.
- [Task: Wire remote seat input/session lifecycle into the shared scene](issues/16-task-remote-input-integration.md): Offer creates remote seat/output, worker frames/input bridge wired; Firefox DataChannel selftest injected pointer/button/wheel/key into remote seat and updated stream delta frames while local window remained in shared scene; teardown cleans session.
- [Task: Run end-to-end acceptance, update contract docs, and close out](issues/17-task-acceptance-docs-closeout.md): Clippy clean and 12/14 tests pass default/streaming; local winit + loopback/LAN signaling + Firefox video/input smoke validated; docs/glossary/ADR 0005 updated; remaining limits (including unbenchmarked 30 fps on accelerated hardware and unwired linux-dmabuf/libvpx fallback) recorded in `AGENTS.md` Known Debt.

## Not yet specified

<!-- see "Fog of war": in-scope fog you can't ticket yet; graduates as the frontier advances -->



## Out of scope

<!-- see "Out of scope": work ruled beyond the destination; closed, never graduates -->

- DRM/KMS backend and desktop stitching (post-prototype phases).
- Authentication, TURN/STUN, public-internet deployment, and multi-tenant access control (a self-signed local HTTPS cert for LAN browser secure context is an implementation detail, not a service).
- Audio, clipboard / data-device drag-and-drop, and file transfer.
- Persistence or session restore.
- Window decorations/animations, fractional scaling/viewporter, and popups unless the chosen test client requires them.
- Native remote client or a GStreamer-based pipeline.
- Hardware zero-copy dmabuf encoding optimization.
- Automatic session reconnect/resume and dynamic bitrate/resolution adaptation (fresh sessions per offer; fixed 1280×720 at ~2 Mbps for the prototype).
- Touch/gesture/IME input and browser-side layout translation beyond DOM-key-to-evdev mapping for the server's default XKB layout.
- Named cursor theme fidelity (`wp_cursor_shape_v1`/XCursor themes) and HiDPI cursor asset sets beyond the embedded default arrow.
- Automated CI live-browser/multi-seat harness beyond the manual/headless smoke validation (synthetic two-seat unit tests are in place).
- Packet-loss/degraded-network behavior on LAN beyond the prototype acceptance path.
