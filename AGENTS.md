# AGENTS.md

Single source of truth for the architecture, constraints, and roadmap of this repo.
(`Gemini.md` is only a pointer to this file.)

## Project Overview
We are building a custom Wayland compositor in Rust named **spatial-desktop** (crate: `aethel-wm`).
Unlike a traditional window manager (tiling or floating), this is a **Zooming User Interface (ZUI)**.
- **The Model:** An infinite 2D spatial canvas (similar to Miro) where Wayland clients (windows) are placed using floating-point world coordinates.
- **The View:** A **seat's camera** panning and zooming over that canvas. Each seat has its own camera.
- **The Long-Term Goal:** A headless, multi-backend architecture that allows local DRM rendering while simultaneously streaming the canvas via WebRTC to remote users with independent, multiplexed cursors (Multi-Seat).
- **The kicker:** We can stitch together multiple desktops into one single point of access.

## Tech Stack
- **Language:** Rust (strict adherence to memory safety and the borrow checker)
- **Framework:** `smithay` (the Rust ecosystem equivalent to wlroots)
- **Event Loop:** `calloop` (synchronous, drives Wayland display dispatch, backend events, and redraws)
- **Async runtime:** `tokio`, **confined to the streaming module only**
- **Logging/Debugging:** `tracing` and `tracing-subscriber`
- **Dependencies:** pin exact/minor versions (no `"*"`); avoid unused direct deps

## Architecture Contracts (normative)

### 1. Model (`src/core/`) — pure, Wayland-free canvas data
- `CanvasScene`: pure data, no locks or panics. One entry per mapped xdg-toplevel `Window` (subsurfaces, popups, and cursor surfaces are internal to the owning window/seat, not entries). Keys use an opaque compositor-assigned `WindowId(u64)`; the handler layer owns the `WlSurface -> WindowId` mapping, so `core/` never sees Wayland types.
- Each entry has `WindowPlacement { origin: WorldPos, world_scale: f64 }` (default `1.0`, validated finite/positive), `logical_size: WorldSize` updated from client commits, and minimal metadata. Its `world_rect` is derived from `origin` and `logical_size * world_scale`; the caller supplies the initial origin. `world_scale` is in the contract, but prototype interactions only change `origin`; camera zoom never mutates placement or client buffers.
- Z-order is an ordered list back-to-front; raise moves an ID to the top/end. Focus and cameras are per-seat and never live in `CanvasScene`. Invalid IDs or sizes are rejected without panicking.
- Own std-only geometry and coordinate types in `core/` — no Smithay imports at all (not even `smithay::utils`): **World** (`f64`, y-down, unbounded, canonical), **View/Screen** (logical pixels, top-left origin, y-down, used by camera math), and **Physical pixels** (converted only at the output boundary using output scale and transform). Types include `WorldPos`, `WorldSize`, `WorldRect`, `Viewport`, `ScreenPos`.
- Frustum culling is pure world-space math: `Camera::visible_world_rect(viewport) -> Option<WorldRect>` and `CanvasScene::visible_entries(camera, viewport)` return entries in back-to-front z-order whose `world_rect` intersects the visible world rect, including touching edges, with no pixel rounding or extra margin.
- **Forbidden in `core/`:** all Smithay types (including `desktop::Space`), renderers, outputs, allocators, `DamageTracker`, display handles, and any output/seat/view state.

### 2. Camera — one per seat, pure math
- `Camera { center: WorldPos, zoom: f64 }`: pure value, no viewport, panning, last-mouse, or gesture state (those belong to the seat/controller). Methods take a `Viewport` (logical size) explicitly: `screen = (world - center) * zoom + viewport.center`, with `screen_to_world` as the inverse. Resizing a viewport keeps `center` fixed, preserving the center world point.
- `zoom_at(screen_pos, factor)` takes a relative multiplicative factor: `new_zoom = (zoom * factor).clamp(0.1, 5.0)` with named min/max constants. It preserves the world point under `screen_pos` by recomputing `center` after the zoom change. Non-finite cursor/factor inputs are no-ops.
- No camera or scene method may panic. Constructors/setters reject non-finite center/size and non-finite/non-positive zoom; transform methods return `Option`/`None` for non-finite inputs rather than producing NaN/inf. Invalid viewport sizes yield no visible region.
- A camera belongs to a **seat**, not to the compositor: local seat, each remote stream seat, etc. all view the same `CanvasScene` independently.
- Zoom is applied as a **render transform** (camera matrix applied to render elements). **Never** resize/reconfigure a client buffer to implement zoom; buffers stay at native resolution.

### 3. Seats, input & cursor — seat agnostic
- Each seat has an opaque monotonic `SeatId(u64)` and unique human-readable name (`local` for the local seat, `remote-<id>` for stream seats; names never reused). A compositor-owned seat map in `CompositorState` owns `SeatContext`: Smithay `Seat` handle, `Camera`, optional `OutputId` binding (1:1 to local winit output or the session's stream output), optional pointer position in **View Space logical coordinates**, keyboard/pointer focus and grab bookkeeping, cursor snapshot, and input-source binding. No global camera, grabbed window, or per-output target state in `CompositorState`; output/target state stays in the output/backend layer.
- Smithay seats stay in `SeatState` for as long as their handles can receive events; resolve per-seat context from Smithay callbacks via a seat lookup/user-data marker. There is no `SeatState` removal API: teardown cancels grabs, clears focus, removes pointer/keyboard capabilities to notify clients, removes the `wl_seat` global with `display.remove_global`, drops the `SeatContext`/output resources, and documents the retained internal `SeatState` entry.
- **Input sources and pipeline:** input sources are explicitly bound to a seat: winit input routes to the local seat, each stream session's typed `RemoteInput` routes to its own remote seat. Both feed one seat-agnostic pipeline (`handle_seat_input(seat_id, SeatInputEvent)`); the prototype binds exactly one source per seat and defers merging multiple sources into one seat. Assume an arbitrary number of seats from day one; never assume `seat0` or a single seat. Verification injects synthetic `SeatInputEvent`s for two seats over one scene plus the local/remote integration test.
- **Pointer position and hit-testing:** each seat stores only an optional pointer position in its own View Space logical coordinates (never a stale world position); input sources convert to seat View Space first (winit physical via output geometry, remote normalized via stream viewport). World point is derived on demand through the owning seat's camera and viewport; gestures are ignored when pointer position is absent or outside the viewport. A seat starts with no pointer position and draws no cursor until its first pointer event. World-space hit-testing walks `CanvasScene` front-to-back for the topmost window whose `world_rect` contains the world point, resolving surface-local focus through the window's surface tree using inverse placement scale; keyboard focus targets the root toplevel surface, pointer hover targets the surface under the pointer.
- **Compositor gestures and forwarding:** every seat behaves identically. Absolute pointer motion updates the seat pointer. Vertical wheel/axis zooms at the pointer with a multiplicative factor (scroll up in, scroll down out); horizontal axis is ignored; wheel is consumed by the compositor. Middle press starts a per-seat `PanGrab` moving the camera by screen delta divided by zoom. Left press on a window raises it to top, focuses its root toplevel surface with the press serial, and starts a per-seat `WindowMoveGrab` preserving the world offset under the pointer while updating the window's world origin; left press on empty canvas clears keyboard focus and cancels a grab. Left/middle/wheel are consumed by gestures; pointer hover/motion and right/extra buttons forward to the surface under the pointer; keyboard forwards to the focused client using the default XKB layout with no compositor shortcuts yet. Every forwarded event gets a fresh serial and monotonic millisecond time; focus bookkeeping is explicit (do not rely on `focus_changed(None)`). Client-initiated xdg move/resize is not supported in the prototype.
- **Window interaction lifecycle:** new toplevels are placed at a deterministic seat-independent cascade origin anchored at world origin (step 40 world units, wrapping every 8 windows), `world_scale = 1.0`, and inserted at the top of z-order; mapping never changes any seat's camera or keyboard focus (each seat focuses explicitly by click). Client commits update `logical_size` while preserving world origin; toplevel destruction removes the scene entry and clears any seat focus/pointer/grab reference to that `WindowId` (with explicit cleanup hooks). Each seat defaults to camera `center = (0,0)`, `zoom = 1.0`.
- **Per-seat cursor:** `SeatHandler::cursor_image` snapshots `(CursorImageStatus, hotspot)` per seat. Cursor surface commits mark only the owning seat's output dirty; dead cursor surfaces reset to the default named cursor. Render the cursor as a top overlay through shared `render_scene` in both local winit and stream outputs, hiding the host winit cursor for uniformity. Cursor size is fixed in screen space (`output_scale` only, never camera zoom), with hotspot scaled by the same factor; draw only when the seat has a pointer position and status is not `Hidden`. In the prototype, all `Named` icons render an embedded default-arrow RGBA asset (no xcursor theme or `wp_cursor_shape_v1`), and client `Surface` cursors render via `render_elements_from_surface_tree` with `Kind::Cursor` and stable element identity. Local and stream outputs each use their own seat's cursor snapshot and pointer position.
- **Seat lifecycle:** create the local seat at startup bound 1:1 to `WinitOutput`; create a remote seat plus its `StreamOutput` atomically on the calloop thread when a stream session is accepted; on session end or worker failure tear down the seat/output as above on the calloop thread. Names are monotonic and never reused.

### 4. View / Output (`src/backends/`, `src/render/`) — per-output state lives here
- `OutputGeometry` (Smithay-aware, outside `core/`) holds physical framebuffer size, output scale, and transform, and derives the logical `Viewport` used for camera math. Outputs are render destinations for the shared `CanvasScene`: the local winit output and remote stream outputs.
- No per-output state in `CompositorState` (no global `damage_tracker`, `wayland_output`, `needs_render`, `is_configured`). Per-output runtime state lives in output types owned by the backend/render-host layer outside `CompositorState`.
- The local `WinitOutput` owns `WinitGraphicsBackend<GlesRenderer>`, one matched Wayland `Output` (no dual `wayland_output`/`camera_output` mapping), its `OutputGeometry`, its `OutputDamageTracker`, and the single local `wl_output` global. On resize it updates the Wayland `Output` mode/state and keeps geometry/tracker matched (`OutputDamageTracker::from_output` or equivalent). `OutputManagerState`/xdg-output is skipped unless a test client needs it.
- A stream output (compiled only under `streaming`) owns only its offscreen target, geometry, and tracker; it advertises no `wl_output` global to Wayland clients in the prototype. It uses a persistent `GlesTexture` (`Fourcc::Abgr8888`, `Transform::Normal`, scale `1.0`, default 1280×720 session geometry) with a static `OutputDamageTracker`; on geometry change, recreate target and tracker together.
- **Renderer/context model:** one winit-owned `GlesRenderer`/EGL context renders the local output and each offscreen stream output sequentially on the calloop thread. No second EGL/surfaceless context, headless backend, or GBM/dmabuf export for the prototype; an independent surfaceless EGL context is documented only as a future winit-free fallback. `GlesRenderer`, offscreen `GlesTexture` targets, framebuffers, and `GlesMapping`s are `!Send` and never leave the calloop thread; only owned CPU frames cross to the streaming tokio thread.
- **Shared render entry point:** `src/render/` exposes a concrete-`GlesRenderer` `render_scene` taking a bound framebuffer/target, `&CanvasScene`, `&Camera`, `&OutputGeometry`, `&mut OutputDamageTracker`, a handler-provided surface-element source mapping visible `WindowId`s to client render elements, overlay elements (the owning seat's per-seat cursor overlay), clear color, and age/damage mode. It culls via core, converts world rects through camera view space into physical pixels, applies `placement.world_scale * camera.zoom * output_scale` as render transform while client buffers stay native-resolution, preserves z-order, draws overlays on top, calls `tracker.render_output(...)`, and returns `RenderOutcome` with damage status and `SyncPoint` for the caller to wait on, then submit or read back. Frame callbacks stay in the handler/compositor layer.
- **Offscreen readback:** after waiting the `SyncPoint`, `ExportMem::copy_framebuffer(full region, Fourcc::Abgr8888)` + `map_texture` copies into an owned top-down CPU frame `Frame { width, height, format, stride, bytes: Vec<u8> }` with documented channel order and Y-flip normalized from `mapping.flipped()`; the mapping/borrow is dropped before sending. Readback format/row order is checked with a deterministic test pattern.
- **Pacing/backpressure:** stream rendering is demand-driven. An initial full frame plus a short priming burst is sent on session attach; a stream is marked dirty on scene/camera/cursor/geometry changes. Render/readback occurs only when dirty, an encoder frame slot is available, and the per-stream minimum frame interval (~30 fps target) has elapsed; otherwise coalesce/drop intermediate states and stay dirty. At most one queued/in-flight frame per stream (latest-wins); calloop never blocks on the encoder; offscreen frames use `age = 0` full redraws when due. While a stream session is connected, emit a low-rate (~1 fps) keepalive frame when otherwise idle so browser video receivers stay live (validated with Firefox during integration).
- **Failure isolation/cleanup:** no render/output/readback/cleanup path panics. Offscreen creation/readback/encoding failures are per-stream (log, skip/drop frame, or tear down that stream session) without disrupting the local winit output. Stream teardown cleans up seat/output/target/tracker on the calloop thread. Winit errors log/skip the frame and handle context loss/close. The DRM/GBM-free guarantee applies to repo code and Smithay features (no explicit `/dev/dri` open, `GbmAllocator`, or DRM/GBM features in default); libEGL/Mesa may still probe device nodes internally.

### 5. Streaming (`src/streaming/`, feature-gated: `streaming`)
- Each remote client gets a seat with its own camera and a stream output that renders `CanvasScene` through that seat's camera to its offscreen target, reads back an owned CPU frame, and hands it to a software WebRTC encoder; remote input is injected into that seat.
- The offscreen stream target, encoder/network deps, tokio runtime, and all streaming modules are compile-time gated behind the repo `streaming` feature. Default winit builds Smithay with `default-features = false` and only `["backend_winit", "renderer_gl", "desktop", "wayland_frontend"]`; no `backend_gbm`, `renderer_glow`, direct `gbm`/`glow`, tokio, offscreen textures, or DRM/GBM resources in the default path.
- All `tokio`/async, WebRTC/encoder state, and network state lives in `src/streaming/`; expose a small synchronous bridge to calloop (channels). No tokio runtime handle in `core/` or `CompositorState`.
- Backends remain abstract: a stream target is just another output rendered through the shared `render_scene` entry point, never a special case in the render loop. Per-output state stays in the output/backend/render-host layer, not `CompositorState`.
- **Stack/media:** `str0m` 0.26.0, VP8 via `vp8-encoder` 0.1.3 + `yuv` 0.8.23 behind an internal `VideoEncoder` adapter (swap to `shiguredo_libvpx` 2026.1.0 VP8 realtime if 720p30 encode p95 exceeds ~15–20 ms or quality at 1.5–2.5 Mbit/s is poor; fallback WebRTC stack `webrtc` 0.21.4 only if `str0m` browser interop blocks the prototype). Target 1280×720 at 30 fps, start 2.0 Mbit/s, send initial keyframe plus keyframes on browser PLI/FIR, and request a fresh rendered frame when a keyframe is needed while idle. Pin exact dependency versions under the `streaming` feature.
- **Threading/module boundary:** signaling server (`axum`/`rustls`/`rcgen`) runs on a tokio runtime confined to `src/streaming/`; one dedicated `std::thread` per session owns the `str0m` `Rtc` state machine, UDP socket, and VP8 encoder initially (`catch_unwind` around each step/loop; honor single-mutation/drain-to-timeout; split encoder to its own thread only if profiling demands). Calloop ↔ streaming uses bounded synchronous channels; calloop never blocks; no renderer/target/Wayland/seat types cross the boundary; no tokio or encoder state in `core/` or `CompositorState`.
- **Bridge/session lifecycle:** typed session-scoped channels: calloop → streaming sends owned `Frame` values when the one-slot credit is free plus session shutdown; streaming → calloop sends `FrameSlotFree` when the encoder consumes/drops a frame, `RenderRequest` keyframe demand to mark a stream dirty for a fresh full frame, decoded/validated typed `RemoteInput` events, and `SessionEnded { reason }`. Signaling `/offer` asks calloop to create a new stream seat + output, starts a worker, and returns the SDP answer; disconnect/ICE failure/worker panic ends only that session, and calloop tears down its seat/output/target/tracker. Each `/offer` is a fresh session — no resume/reconnect (page reload starts a new one); multiple concurrent sessions each own a seat/worker; acceptance verifies one local + one remote seat.
- **Signaling/browser:** embedded single-page browser app at `GET /`; non-trickle JSON SDP exchange over `POST /offer` (browser waits for ICE gathering complete; `{type:"offer",sdp}` → `{type:"answer",sdp}`); no WebSocket/trickle in the prototype. Default bind is loopback (`127.0.0.1:<port>`) over plain HTTP (`localhost` is a secure context); an explicit LAN flag binds a chosen/auto-detected LAN interface and serves self-signed HTTPS (`rcgen`/`rustls`), printing the URL. The UDP host candidate is an explicitly selected non-loopback IPv4 interface address (required for Firefox), with no STUN/TURN/mDNS resolution. Target browsers: Chromium primary, Firefox secondary with the LAN-IP host candidate; no Safari/Edge requirement.
- **DataChannel/input:** one reliable ordered DataChannel labelled `input` carrying small JSON text messages client → server: `pointer_move {x,y}` with normalized `[0,1]` coordinates relative to the displayed video content box (coalesced client-side to one per animation frame), `pointer_button {button:"left"|"middle"|"right", pressed}`, `wheel {dx,dy}` normalized wheel deltas, and `key {code:<DOM KeyboardEvent.code>, pressed}` mapped server-side via a whitelist table to Linux evdev keycodes for the default XKB layout. Keep the stream viewport fixed at 1280×720 for this prototype (no browser-driven resize/renegotiation and no viewport messages); session lifecycle follows connection/DataChannel open/close, not protocol messages. Browser page shows connection status, uses `<video autoplay muted playsinline>`, computes pointer coordinates from the video content rect, uses `setPointerCapture` during drags, hides the local cursor over the video so the server-rendered seat cursor is visible, and captures keyboard while focused; no touch/IME/gesture protocol in this prototype.
- **Security/robustness:** no auth, TURN/STUN, TLS certificate service, or public deployment; loopback is default and explicit LAN mode documents that any device on the LAN can connect. Enforce bounded HTTP request size, clean HTTP errors on SDP parse failures, bounded JSON message size, finite/clamped pointer coordinates, allowed button/code values, rate-limited logging, and drop invalid/unknown messages without panicking. `catch_unwind` isolates per-session worker failures; a failed worker ends only its session and never disturbs local winit or other sessions. No automatic reconnect, dynamic bitrate/resolution adaptation, or session persistence; document these as prototype limits.

### 6. State, event loop & module seams
- `CompositorState` owns: `CanvasScene`, `HashMap<WindowId, smithay::desktop::Window>` plus the root `WlSurface -> WindowId` mapping, the compositor-owned `SeatId -> SeatContext` map, Smithay `SeatState<Self>`, Wayland globals/handles (compositor, xdg-shell, `wl_shm`, data-device, display handle), `local_seat_id`, monotonic id/cascade counters, `running`, and `start_time`. It owns no outputs, renderers, offscreen targets, frame channels, encoders, or tokio handles.
- The backend/render-host layer outside state owns `WinitOutput` and feature-gated `StreamHost`/`StreamOutput`s (`src/backends/winit.rs`, `src/backends/stream_output.rs`); both use the shared `render_scene` entry point in `src/render/`. Winit resize/redraw/close signals are deferred through `Rc<RefCell<WinitControl>>`; render dirtiness is derived from `CanvasScene::revision()` and per-seat `SeatContext::revision`.
- Single calloop loop: wayland display generic source, listening socket source, and winit event source are registered; the loop dispatches with a 16 ms timeout, then processes deferred winit control, streaming offer/session bridge events (when enabled), renders dirty local then stream outputs, and flushes Wayland clients. `main.rs` has no `#[tokio::main]` or extra runtime.
- Module layout: `src/lib.rs` exposes modules for the binary and tests; `src/core/` is pure geometry/camera/scene; `src/render/` owns Smithay-aware `OutputGeometry`, `render_scene`, `readback`, and cursor overlays; `src/input.rs` owns the seat-agnostic input pipeline and typed `RemoteInput`; `src/handlers/` owns Wayland protocol callbacks; `src/backends/` owns winit and stream outputs; `src/streaming/` owns the only tokio runtime (`StreamingService`), signaling server, session workers, encoder, and browser page. Stale scaffolding (`Arc<Mutex<Space<Window>>>`, global damage trackers/output flags/`StreamController`, dual outputs, duplicate runtime) is removed.
- Non-test code in init/render/protocol/streaming paths must not use `.unwrap()`/`.expect()`/panic macros; fallible operations propagate/log errors. `cargo clippy --all-targets -- -D warnings` and `cargo clippy --all-targets --features streaming -- -D warnings` stay clean.

## Guardrails / Invariants
- **Never panic in the render loop or initialization:** no `.unwrap()`/`.expect()` on fallible I/O, locks, or protocol state. Handle `Result`/`Option`. Report mutex poisoning without panicking.
- **Do not touch the DRM backend** until its phase. No opening `/dev/dri/*`, no `GbmAllocator` construction in the default `--backend winit` path. DRM/GBM code is gated or not compiled until Phase 5.
- **Strict MVC decoupling:** Model knows nothing about outputs, cameras owning views, renderers, or protocols; `Camera` itself is pure math, not a view owner.
- **No hardcoded output dimensions** (e.g. 1280x720) in shared state; derive from the output/view.
- **Event loop:** the core is a single synchronous calloop loop. Wayland display dispatch must be registered and driven. Async does not own the main loop.
- Keep `AGENTS.md` updated when a contract changes; do not create a second plan document.

## Current Status (multi-seat streaming prototype implemented)
- Phases 0–4 prototype is implemented: pure core scene/camera, shared winit `GlesRenderer` + `render_scene`, per-seat context/input/cursor, feature-gated offscreen stream outputs, and the `str0m`/VP8 WebRTC bridge with bundled signaling page (loopback HTTP default, explicit LAN self-signed HTTPS).
- Verified: `cargo clippy --offline --all-targets -- -D warnings` (default and `--features streaming`) clean; unit tests pass in both configurations; local winit maps and renders `weston-terminal`; loopback and LAN HTTPS signaling endpoints respond; headless Firefox completes ICE/DTLS, opens the `input` DataChannel, receives VP8 keyframes/delta frames plus keepalives, and injects pointer/button/wheel/keyboard input; readback of a windowed scene is upright.
- Remaining prototype limits are listed under Known Debt; Phase 5 (DRM/stitching) remains future.

## Roadmap

### Phase 0 — Hygiene & guardrails (do first)
- Remove the unconditional `/dev/dri/renderD128` open + `GbmAllocator` from `CompositorState::new()`; gate DRM/GBM until Phase 5.
- Move existing WebRTC/dmabuf scaffolding behind `src/streaming/` + `streaming` feature (or remove until Phase 4); nothing streaming-related in `CompositorState`.
- Fix `main.rs`: remove duplicate/nested `tokio::runtime::Runtime` and `#[tokio::main]`.
- Pin dependency versions; remove unused direct deps.
- Make `display` dispatch part of the calloop loop; print/advertise the child Wayland socket name.
- **Exit:** `cargo clippy -- -D warnings` clean; default winit run never touches `/dev/dri`; no `.expect()`/.unwrap()` in init/render paths.

### Phase 1 — Model + Camera math
- Implement `CanvasScene`, `WorldPos`, and per-seat `Camera` in `core/`; remove `Arc<Mutex<Space<Window>>>` and `desktop::Space` from the model.
- Frustum culling in world space (pure function over scene + camera + viewport).
- Unit tests: world<->screen round-trip, zoom-at-cursor keeps the world point fixed, clamp/NaN guards, culling edge cases.
- **Exit:** `core/` has no Smithay rendering/output imports; camera tests pass.

### Phase 2 — Nested winit output + xdg-shell lifecycle
- Move output state (`DamageTracker`, size, scale, `wl_output`) into the winit backend/`Output`.
- Map xdg-shell surfaces to canvas coordinates via `CanvasScene` (configure/ack lifecycle, shm + dmabuf buffers).
- Register display dispatch and redraw idling on calloop; render via `render_scene`.
- **Exit:** a Wayland client (e.g. `foot`/`weston-terminal`) appears inside the nested window, can be panned/zoomed at native buffer resolution, and renders only on damage.

### Phase 3 — Multi-seat input & protocol coverage
- `SeatContext` map with per-seat camera, focus, pointer grab; route winit input to the local seat.
- Protocols: xdg-shell complete, `wl_shm`, linux-dmabuf, fractional-scale/viewporter, xdg-decoration as needed.
- Pointer hit-testing/grabbing uses the owning seat's camera.
- **Exit:** two seats can have independent cameras and focus over one scene (verified with a second simulated headless seat).

### Phase 4 — Headless + streaming output
- Headless output backend implementing the same `Output` abstraction.
- `streaming` feature: per-seat stream output renders `CanvasScene` through that seat's camera to an offscreen target and exports frames to a WebRTC encoder; input events from the remote peer are injected into that seat.
- Isolate tokio/network in `src/streaming/` with a channel bridge from calloop.
- **Exit:** a remote client sees the canvas with an independent camera and cursor; default build unaffected.

### Phase 5 — DRM backend + desktop stitching
- Implement `drm` backend against the same `Output`/`render_scene` contracts (multi-output capable).
- Desktop stitching on the canvas.

## Project Structure
- `src/lib.rs` — library module surface used by `main.rs` and tests.
- `src/main.rs` — CLI/backend selection, tracing init, calloop setup.
- `src/state.rs` — `CompositorState`: pure scene, seat map, Wayland handles; no output/renderer/streaming state.
- `src/core/` — pure std-only model: geometry, `Camera`, `CanvasScene`, world-space culling.
- `src/input.rs` — seat-agnostic `SeatInputEvent` pipeline and typed `RemoteInput`.
- `src/render/` — `OutputGeometry`, shared `render_scene`, CPU `Frame` readback, per-seat cursor overlays.
- `src/handlers/` — Wayland protocol callbacks (compositor, xdg-shell, shm, data-device, seat).
- `src/backends/` — `winit` output/event loop; `stream_output` (feature-gated) for offscreen stream outputs and the calloop↔streaming bridge.
- `src/streaming/` — feature-gated signaling service (`axum`/tokio), per-session worker (`str0m` + VP8), protocol parser, browser page.

## Development Commands
- **Run nested compositor:** `cargo run -- --backend winit` (safe over SSH/Waypipe; default build has no streaming deps)
- **Run with protocol logging:** `WAYLAND_DEBUG=1 cargo run -- --backend winit`
- **Run a client:** use the socket name printed at startup: `WAYLAND_DISPLAY=<printed-name> foot`
  (do not hardcode `wayland-1`; ensure `XDG_RUNTIME_DIR` is set; `weston-terminal`/`alacritty` also work)
- **Streaming build:** `cargo run --features streaming -- --backend winit` (prints `STREAM_URL` and `STREAM_HOST_IP`; opens `http://127.0.0.1:3000/` by default)
- **Streaming LAN mode:** `cargo run --features streaming -- --backend winit --lan --host-ip <lan-ipv4> [--stream-port 3000]` (serves self-signed HTTPS on the selected LAN interface)
- **Lint / test:** `cargo clippy --all-targets -- -D warnings`, `cargo test`; add `--features streaming` for the streaming build.

## Coding Guidelines
- Memory-safe, borrow-checker-friendly code; avoid interior mutability and locks in the model where plain ownership works.
- Handle all errors gracefully; log with `tracing` and keep running where the protocol allows.
- Coordinate math: world coordinates are `f64`; convert to logical/physical pixels only at the view boundary using that view's camera, output scale, and transform. Multiply world-derived logical sizes by output scale (not by camera zoom) to get physical pixels; apply camera zoom as a render transform.
- Keep protocol/lifecycle state per client/surface in Smithay user-data, not in globals.

## Known Debt / Open Questions
- Prototype interaction limits: left/middle/wheel are compositor gestures (client pointer clicks and client-initiated xdg move/resize are not forwarded), touch/gesture/IME input is unsupported, and keyboard layout is the server default XKB layout.
- Named cursor icons use an embedded default arrow; `wp_cursor_shape_v1`/XCursor themes and HiDPI cursor assets are not implemented. Stream output scale is fixed at `1.0`.
- Stream viewport is fixed at 1280×720 with no browser-driven resize/renegotiation, automatic reconnect/resume, dynamic bitrate/resolution adaptation, or session persistence.
- Signaling has no auth/TURN/STUN/mTLS; LAN mode trusts any client on the LAN; `str0m` has no NIC enumeration/mDNS resolver.
- The `VideoEncoder` adapter is in place but only the pure-Rust `vp8-encoder` path is wired; `shiguredo_libvpx` fallback is not implemented. Software GL (`llvmpipe`) + synchronous readback + debug build tested around ~5 fps; 30 fps target still needs a release/real-GPU benchmark.
- Each seat binds one input source; multiple source/device arbitration per seat is deferred. Smithay `SeatState` retains internal entries after seat teardown (global/capabilities are removed).
- Local output advertises the only `wl_output` global; `OutputManagerState`/xdg-output and the client `linux-dmabuf` protocol are not wired (clients use `wl_shm`).
- Live-browser/headless smoke validation is manual (not yet an automated CI harness); repo tests cover core scene/camera, protocol parsing/encoding, and synthetic two-seat input/lifecycle.
