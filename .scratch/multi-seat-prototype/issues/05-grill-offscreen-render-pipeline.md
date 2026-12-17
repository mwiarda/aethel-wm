# Grilling: Offscreen render pipeline and Output architecture

Type: grilling
Status: resolved
Blocked by: 01

## Question

Using the Smithay offscreen-rendering research findings, decide the shared render/output architecture:

- Output/view abstraction and ownership: per-output geometry (logical size, scale, transform), `DamageTracker`, Wayland `wl_output`, renderer target/swapchain, and keeping per-output state out of `CompositorState`.
- Shared render entry point (`render_scene` or revised contract), renderer ownership/lifetimes, how the winit local output and offscreen/stream outputs render the same `CanvasScene` through different seat cameras, and how camera zoom stays a render transform with native-resolution buffers.
- Offscreen target lifecycle, frame readback to CPU, damage handling/frame pacing at the seam to streaming, and resource cleanup on stream removal.
- Compile-time feature gating so default winit remains DRM/GBM-free and free of panic paths; error handling and failure isolation.

Update `AGENTS.md` when contracts change. HITL: use `grilling` and `domain-modeling`.

## Answer

Resolved with the human through a grilling round; all seven decisions accepted and recorded in `AGENTS.md` (Architecture Contracts 4 and 5), `GLOSSARY.md`, and `docs/adr/0002-shared-renderer-offscreen-readback.md`.

- **Renderer/context:** single winit-owned `GlesRenderer`/EGL context renders the local winit output and each offscreen stream output sequentially on the calloop thread. No second EGL/surfaceless context, headless backend, or GBM/dmabuf export for the prototype; independent surfaceless EGL is documented only as a future winit-free fallback. Renderer, offscreen targets, framebuffers, and `GlesMapping`s are `!Send` and stay on calloop; only owned CPU frame bytes cross to tokio.
- **Output boundary/ownership:** Smithay-aware `OutputGeometry` outside `core/` holds physical framebuffer size, output scale, and transform, deriving the logical core `Viewport`. Per-output state lives in output types owned by the backend/render-host layer, never `CompositorState`. Local `WinitOutput` owns `WinitGraphicsBackend<GlesRenderer>`, one matched Wayland `Output` (removing the dual `wayland_output`/`camera_output` mapping), geometry, `OutputDamageTracker`, and the single local `wl_output` global; on resize it updates `Output` mode/state and keeps geometry/tracker matched. Stream outputs own only offscreen target/geometry/tracker and advertise no `wl_output` global; `OutputManagerState`/xdg-output is skipped unless a test client needs it.
- **Shared `render_scene`:** concrete-`GlesRenderer` entry point in `src/render/` taking bound framebuffer/target, `&CanvasScene`, `&Camera`, `&OutputGeometry`, `&mut OutputDamageTracker`, handler-provided surface-element source mapping visible `WindowId`s to client render elements, overlay elements (cursors later), clear color, and age/damage mode. It culls via core, converts world rects through camera view space to physical pixels, applies `placement.world_scale * camera.zoom * output_scale` as render transform (client buffers remain native-resolution), preserves z-order, draws overlays on top, calls `tracker.render_output(...)`, and returns `RenderOutcome` with damage status and `SyncPoint` for the caller to wait on then submit or read back. Frame callbacks stay in handler/compositor layer.
- **Offscreen lifecycle/feature gating:** offscreen stream target and streaming bridge are gated behind repo `streaming` feature; default winit builds Smithay with `default-features = false` and only `["backend_winit", "renderer_gl", "desktop", "wayland_frontend"]`, dropping `backend_gbm`, `renderer_glow`, direct `gbm`/`glow`, and tokio from the default path. Each stream output owns one persistent `GlesTexture` (`Fourcc::Abgr8888`, `Transform::Normal`, scale `1.0`, default 1280×720 session geometry) + static `OutputDamageTracker`; geometry changes recreate target and tracker together.
- **Readback/frame contract:** after waiting `SyncPoint`, `ExportMem::copy_framebuffer(full region, Fourcc::Abgr8888)` + `map_texture` copies into an owned top-down CPU `Frame { width, height, format, stride, bytes: Vec<u8> }` with documented channel order and Y-flip normalized from `mapping.flipped()`; mapping/borrow drops before send. Deterministic test pattern verifies format/row order.
- **Pacing/backpressure:** demand-driven stream rendering; initial full frame on session attach; stream dirty on scene/camera/cursor/geometry changes; render/readback only when dirty, an encoder frame slot is available, and per-stream minimum frame interval (~30 fps target) has elapsed; otherwise coalesce/drop intermediate states and remain dirty. At most one queued/in-flight frame per stream (latest-wins); calloop never blocks on encoder; offscreen frames use `age = 0` full redraws when due; no idle render/readback.
- **Failure isolation/cleanup:** no render/output/readback/cleanup panics. Offscreen creation/readback/encoding errors are per-stream (log, skip/drop, or tear down that stream) without disrupting local winit. Stream teardown cleans up seat/output/target/tracker on calloop; winit errors log/skip and handle context loss/close. DRM/GBM-free guarantee is at repo/Smithay feature level; libEGL/Mesa may probe nodes internally.

This unblocks downstream work once `Task: Implement core CanvasScene, Camera, culling, and unit tests` and other dependencies land; `Grilling: Composition state, event loop, and feature/module boundaries` remains blocked by streaming and seat design tickets.
