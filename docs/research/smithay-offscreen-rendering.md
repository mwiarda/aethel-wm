# Smithay 0.7 offscreen rendering and frame readback

Research ticket: `.scratch/multi-seat-prototype/issues/01-research-smithay-offscreen-rendering.md`
Date: 2026-12-17
Scope: Smithay 0.7.0 (crate source matching `Cargo.lock`'s `smithay 0.7.0`, checksum `740cea6927892bc182d5bf70c8f79806c8bc9f68f2fb96e55a30be171b63af98`).

Source convention used below: `S` is the local installed crate source root
`/home/mwiarda/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/smithay-0.7.0`.
`S/path:line` means that exact file and line in Smithay 0.7.0. Equivalent
docs.rs pages are linked where available.

## Executive summary

- **One `GlesRenderer` / EGL context is sufficient** for both the winit output and
  any number of offscreen stream outputs on the calloop thread. Smithay 0.7's
  `GlesRenderer` already implements `Offscreen<GlesTexture>`,
  `Offscreen<GlesRenderbuffer>`, `Bind<GlesTexture>`, `Bind<GlesRenderbuffer>`,
  and `ExportMem`; the winit backend exposes its renderer via
  `WinitGraphicsBackend::renderer()` and `WinitGraphicsBackend::bind()`
  (`S/src/backend/renderer/gles/mod.rs:1425-1667`,
  `S/src/backend/winit/mod.rs:241-295`). No extra EGL/GBM/headless context is
  required for the single-thread calloop design.
- **There is no `headless` backend in Smithay 0.7.0.** The backend modules are
  `allocator`, `input`, `renderer`, `drm`, `egl`, `libinput`, `session`, `udev`,
  `vulkan`, `winit`, `x11` (`S/src/backend/mod.rs:82-104`). An independent
  headless renderer can be built from `EGLSurfacelessDisplay` + `EGLContext::new`
  + `GlesRenderer::new`, which only needs `backend_egl` + `renderer_gl`, not
  GBM/DRM (`S/src/backend/egl/native.rs:260-275`, `S/src/backend/egl/context.rs:119-126`).
- **CPU readback path:** create an offscreen `GlesTexture` (or
  `GlesRenderbuffer`), bind it, render with `renderer.render(...)` or
  `OutputDamageTracker::render_output(...)`, wait on the returned `SyncPoint`,
  then call `ExportMem::copy_framebuffer(&framebuffer, region, Fourcc::Abgr8888)`
  followed by `ExportMem::map_texture(&mapping)`. Copy the borrowed slice into
  an owned `Vec<u8>` on the main thread and send that to tokio for software
  encoding. This is the exact pattern in Smithay's `examples/buffer_test.rs:315-375`.
- **The current `GbmAllocator`/dmabuf path is unnecessary for software encoding
  and should be removed from the default/winit path.** GBM support is gated
  behind Smithay's `backend_gbm` feature (`S/Cargo.toml.orig:92`, `S/src/backend/allocator/mod.rs:22-23`).
  The repo currently enables `default-features = true` plus `backend_gbm`, a
  direct `gbm` dependency, and opens `/dev/dri/renderD128` unconditionally in
  `CompositorState::new`, which conflicts with the default winit
  DRM/GBM-free requirement.
- **Recommendation:** Option A — reuse winit's `GlesRenderer` with a persistent
  per-stream `GlesTexture` + per-stream `OutputDamageTracker` and `ExportMem`
  readback; make Smithay `default-features = false` with only
  `["backend_winit", "renderer_gl", "desktop", "wayland_frontend"]`; gate
  streaming app modules/tokio encoder behind a repo-level `streaming` feature.
  Keep Option B (independent surfaceless EGL context) for a future winit-free
  headless runtime, and Option D (GBM/dmabuf export to a hardware encoder) as a
  separate feature-gated path if and when a native dmabuf encoder is added.

## 1. Renderer and context model: single vs separate

### 1.1 What winit owns and exposes

- `winit::init::<R>()` requires `R: From<GlesRenderer> + Bind<EGLSurface>` and
  wraps `GlesRenderer` (`S/src/backend/winit/mod.rs:63-67`, `:182`).
- The winit backend creates one `EGLDisplay` from the winit `Window`, an
  `EGLContext` with a 10-bit or 8-bit config, and one `EGLSurface` for the
  window's Wayland or Xlib handle (`S/src/backend/winit/mod.rs:126-179`).
- `WinitGraphicsBackend<R>` stores `renderer: R`, `_display: EGLDisplay`,
  `egl_surface: EGLSurface`, and the window (`S/src/backend/winit/mod.rs:241-250`).
  It exposes:
  - `renderer(&mut self) -> &mut R` (`S/src/backend/winit/mod.rs:273-276`)
  - `bind(&mut self) -> Result<(&mut R, R::Framebuffer<'_>), ...>` (`:281-295`)
  - `egl_surface(&self) -> &EGLSurface` (`:297-303`)
  - `submit(&mut self, damage)` (`:326-...`)
- `GlesRenderer::egl_context(&self) -> &EGLContext` is public
  (`S/src/backend/renderer/gles/mod.rs:1796`), and `EGLContext::display(&self) -> &EGLDisplay`
  is public (`S/src/backend/egl/context.rs:459`). Therefore the winit EGL
  display/context is reachable from the renderer if a shared context is ever
  needed, even though `WinitGraphicsBackend::_display` itself is private.

### 1.2 Offscreen capabilities are on `GlesRenderer` itself

- `GlesRenderer` has no default framebuffer; the docs say to use `Bind::bind`
  before rendering (`S/src/backend/renderer/gles/mod.rs:491-503`).
- Trait implementations relevant to offscreen rendering:
  - `ExportMem for GlesRenderer`: `S/src/backend/renderer/gles/mod.rs:1268-1423`
  - `Bind<EGLSurface>`: `:1425-1429`
  - `Bind<GlesTexture>`: `:1511-1515`
  - `Bind<GlesRenderbuffer>`: `:1517-1557`
  - `Offscreen<GlesTexture>`: `:1559-1597`
  - `Offscreen<GlesRenderbuffer>`: `:1599-1667`
  - `Offscreen` is defined in `S/src/backend/renderer/mod.rs:440-450`;
    `Bind` at `:215-230`; `ExportMem` at `:720-780`.
- Offscreen targets are made current without a window surface: for
  `GlesTargetInternal::{Texture, Renderbuffer, Image}`, `make_current` calls
  `egl.make_current()` (no surface) and binds the target's FBO; only
  `GlesTargetInternal::Surface` uses `egl.make_current_with_surface(surface)`
  (`S/src/backend/renderer/gles/mod.rs:216-236`).
- `EGLContext::make_current()` binds `EGL_NO_SURFACE` for draw and read
  (`S/src/backend/egl/context.rs:363-377`). `GlesRenderer` already requires
  surfaceless current support at construction: `with_capabilities` calls
  `context.make_current()?` before querying GL capabilities
  (`S/src/backend/renderer/gles/mod.rs:491-500`; `GlesRenderer::new` is
  `:468-472`).
- **Conclusion for winit + stream:** call `backend.renderer()` and use
  `Offscreen::<GlesTexture>::create_buffer`, `Bind`, and `ExportMem` directly on
  the winit `GlesRenderer`. Do this sequentially with winit `backend.bind()` /
  `backend.submit()` on the same calloop thread. No new EGL/GBM context is
  needed.
- **Thread constraint:** `GlesRenderer` contains `_not_send: PhantomData<*mut ()>`
  (`S/src/backend/renderer/gles/mod.rs:280-318`), and `GlesRenderer::new` marks
  itself `unsafe` because making a context current on another thread is UB
  (`S/src/backend/renderer/gles/mod.rs:468-476`). Keep the renderer, all
  offscreen targets used with it, and all `make_current`/render/readback calls on
  the single calloop thread. Do not move `GlesRenderer`, `GlesTexture`, or
  `GlesMapping` into tokio worker threads.

### 1.3 Separate EGL/GBM/headless context (if needed later)

- Smithay 0.7 has no headless backend module (`S/src/backend/mod.rs:82-104`).
- An independent headless GLES renderer can be created with:
  1. `unsafe { EGLDisplay::new(EGLSurfacelessDisplay)? }` — `EGLSurfacelessDisplay`
     selects `PLATFORM_SURFACELESS_MESA` with `DEFAULT_DISPLAY` and requires
     `EGL_MESA_platform_surfaceless` (`S/src/backend/egl/native.rs:260-275`).
  2. `EGLContext::new(&display)?` — configless context; `new_internal` requires
     one of `EGL_KHR_no_config_context`, `EGL_MESA_configless_context`, or
     `EGL_KHR_surfaceless_context` (`S/src/backend/egl/context.rs:119-126`,
     `:198-235`).
  3. `unsafe { GlesRenderer::new(context)? }` (`S/src/backend/renderer/gles/mod.rs:468-472`).
- `EGLDisplay::new(EGLSurfacelessDisplay)` only requires `backend_egl`; the
  `GbmDevice` `EGLNativeDisplay` impl is separately `#[cfg(feature = "backend_gbm")]`
  (`S/src/backend/egl/native.rs:147-161`), and the `EGLDevice` impl is always
  compiled under `backend_egl` (`:236-256`). `EGLDevice::enumerate` requires
  `EGL_EXT_device_base`, `EGL_EXT_device_enumeration`, `EGL_EXT_device_query`
  (`S/src/backend/egl/device.rs:27-54`); `try_get_render_node` is gated behind
  `backend_drm` (`:213-214`).
- Shared contexts are possible via `EGLContext::new_shared(display, share)` /
  `new_shared_with_config(...)` on the *same* `EGLDisplay`
  (`S/src/backend/egl/context.rs:156-196`). `GlesRenderer::with_capabilities`
  documents that texture handles are valid across renderers using shared
  `EGLContext`s, and warns that on GLES < 3.0 shared contexts insert
  `glFinish` calls for memory textures (`S/src/backend/renderer/gles/mod.rs:474-503`).
  Wayland surface caches are keyed by `ContextId`/`ErasedContextId`, so multiple
  renderer contexts are supported by Smithay's surface element cache
  (`S/src/backend/renderer/utils/wayland.rs:47-48`, `:321`;
  `S/src/backend/renderer/element/surface.rs:238-242`;
  `S/src/backend/renderer/mod.rs:63-74`).
- A separate context on the same calloop thread has no benefit for the immediate
  ticket, and a separate context used on a second thread would need explicit
  `make_current`/`unbind` ownership handoff and cannot be current on two threads
  at once (`S/src/backend/egl/context.rs:363-415`). Prefer one context unless
  there is a concrete requirement for a winit-free headless runtime.

## 2. Concrete Smithay 0.7 APIs for offscreen render + readback

### 2.1 Offscreen target creation

`Offscreen` trait (`S/src/backend/renderer/mod.rs:440-450`):

```rust
pub trait Offscreen<Target>: Renderer + Bind<Target> {
    fn create_buffer(&mut self, format: Fourcc, size: Size<i32, BufferCoord>) -> Result<Target, Self::Error>;
}
```

`GlesRenderer` has two implementations, so disambiguate with UFCS (as
`examples/buffer_test.rs:320` does with `Offscreen::<T>::create_buffer`):

- `Offscreen<GlesTexture>` (`S/src/backend/renderer/gles/mod.rs:1559-1597`):
  creates a GL texture and wraps it in `GlesTexture`. `GlesTexture` is a
  `Clone` handle usable as a render target and as a texture source, valid with
  the creating `GlesRenderer` or one sharing its `EGLContext`
  (`S/src/backend/renderer/gles/texture.rs:7-14`). Format support comes from
  `fourcc_to_gl_formats`: `Abgr8888` -> `RGBA8/RGBA/UNSIGNED_BYTE`, `Argb8888` ->
  `BGRA_EXT`, `Abgr2101010` -> `RGB10_A2`, `Abgr16161616f` -> `RGBA16F`; other
  formats return `None` (`S/src/backend/renderer/gles/format.rs:10-25`). The
  implementation rejects non-RGBA8/BGRA_EXT formats unless `Capability::_10Bit`
  is present (`S/src/backend/renderer/gles/mod.rs:1559-1597`).
- `Offscreen<GlesRenderbuffer>` (`S/src/backend/renderer/gles/mod.rs:1599-1667`):
  creates a GL renderbuffer; requires `Capability::Renderbuffer`
  (GLES >= 3.0 or `GL_OES_rgb8_rgba8`, see capability detection at
  `S/src/backend/renderer/gles/mod.rs:403-457`). The type docs say it is
  "Usually more performant than using a texture as a framebuffer. Can be read
  out, but not used like a texture otherwise" (`:91-98`).
- Recommended default: `GlesTexture` with `Fourcc::Abgr8888`; it matches the
  Smithay offscreen example (`examples/buffer_test.rs:320`) and supports both
  framebuffer and texture readback. Use `GlesRenderbuffer` only if the stream
  target is never sampled as a texture and profiling shows a need.

### 2.2 Binding and rendering

- `Bind::bind(&mut target)` returns a `GlesTarget<'_>`
  (`S/src/backend/renderer/gles/mod.rs:1511-1557`); then either:
  - `let mut frame = renderer.render(&mut framebuffer, size, transform)?;`
    (`Renderer::render`, `S/src/backend/renderer/mod.rs:388-423`), draw/clear,
    then `frame.finish()?.wait()` — the pattern used in
    `examples/buffer_test.rs:327-375`; or
  - `OutputDamageTracker::render_output(&mut renderer, &mut framebuffer, age, &elements, clear_color)`
    (`S/src/backend/renderer/damage/mod.rs:316-358`), or
    `desktop::space::render_output(output, renderer, &mut framebuffer, alpha, age, spaces, custom_elements, &mut tracker, clear_color)`
    (`S/src/desktop/space/mod.rs:667-715`), which internally builds elements
    and calls `damage_tracker.render_output`.
- `OutputDamageTracker` is specified per output (`S/src/backend/renderer/damage/mod.rs:185-198`);
  construct with `OutputDamageTracker::new(size, scale, transform)` for a static
  stream viewport (`:243-263`) or `from_output(&Output)` to auto-follow an
  `Output`'s mode changes (`:266-284`). Do not share one tracker between the
  winit output and a stream output: the tracker stores per-element last geometry,
  commit counters, and old damage for one output geometry
  (`S/src/backend/renderer/damage/mod.rs:150-190`, `:520-735`). Create one
  tracker per output/stream seat. An `Output::new(...)` value is plain state
  (`S/src/output.rs:242-258`); only `create_global` advertises a `wl_output` to
  Wayland clients, so a stream seat's output does not need to become a Wayland
  global unless remote clients should bind it.
- **`age` semantics (`OutputDamageTracker`):** if `age == 0` or no old damage
  history is available, the tracker falls into the else branch and replaces
  damage with the whole `output_geo` (`S/src/backend/renderer/damage/mod.rs:692-712`);
  `render_output` then always renders. If `age > 0` and history exists, old
  damage is included and if no damage is computed, `render_output` skips
  rendering and returns `RenderOutputResult` with `sync: SyncPoint::signaled()`
  and `damage: None` (`:354-357`, `:213-232`). For an offscreen target, there is
  no swapchain buffer-age query, so passing `age = 0` is the simplest correct
  choice (full redraw every frame). If streaming later needs skip-when-idle, a
  persistent target and explicit age/dirty handling must be designed; do not
  assume `age > 0` on a freshly allocated texture preserves old pixels.
- `RenderOutputResult` borrows the tracker's damage for its lifetime and carries
  the renderer's `SyncPoint` (`S/src/backend/renderer/damage/mod.rs:211-232`);
  `SyncPoint` is `#[must_use]` and `wait()` blocks on its fence
  (`S/src/backend/renderer/sync/mod.rs:41-96`). `frame.finish()` returns the
  `SyncPoint` and `GlesFrame::finish_internal` resets scissor/blend, updates
  texture write sync, cleans up, and creates an EGL fence when
  `Capability::ExportFence` is supported, otherwise `glFinish` (`S/src/backend/renderer/gles/mod.rs:2302-2347`).
  Wait on `result.sync.wait()` (or `frame.finish()?.wait()` as in the example)
  before reading back or reusing the target; dropping a `GlesFrame` without
  finishing can leave state/resources inconsistent (docs at
  `S/src/backend/renderer/gles/mod.rs:321-327`).

### 2.3 Readback (`ExportMem`) and mapping

`ExportMem` trait (`S/src/backend/renderer/mod.rs:720-780`):

```rust
fn copy_framebuffer(&mut self, target: &Self::Framebuffer<'_>, region: Rectangle<i32, BufferCoord>, format: Fourcc)
    -> Result<Self::TextureMapping, Self::Error>;
fn copy_texture(&mut self, texture: &Self::TextureId, region: Rectangle<i32, BufferCoord>, format: Fourcc)
    -> Result<Self::TextureMapping, Self::Error>;
fn can_read_texture(&mut self, texture: &Self::TextureId) -> Result<bool, Self::Error>;
fn map_texture<'a>(&mut self, texture_mapping: &'a Self::TextureMapping) -> Result<&'a [u8], Self::Error>;
```

- `GlesRenderer::copy_framebuffer` (`S/src/backend/renderer/gles/mod.rs:1273-1334`)
  makes the target current, creates a pixel-pack buffer (`PIXEL_PACK_BUFFER`,
  `STREAM_READ`), binds `BACK` for a surface target or `COLOR_ATTACHMENT0` for
  an offscreen target, and calls `glReadPixels` at `region.loc`/`region.size`.
  It returns a `GlesMapping` (PBO) on `NO_ERROR`; unsupported read format errors
  map to `UnsupportedPixelFormat` and other GL errors to `UnknownPixelFormat`
  (`:1273-1334`).
- `copy_texture` (`:1335-1389`) does the same by binding the texture; the trait
  docs explicitly note it "may change or invalidate the current bind"
  (`S/src/backend/renderer/mod.rs:750-765`). For a `GlesRenderbuffer` there is no
  texture id, so use `copy_framebuffer` on the bound target.
- `map_texture` (`S/src/backend/renderer/gles/mod.rs:1390-1423`) makes the EGL
  context current, binds the PBO, maps it with `MapBufferRange(..., MAP_READ_BIT)`,
  and returns a borrowed `&[u8]`. `GlesMapping` reports `flipped() == true`
  (`S/src/backend/renderer/gles/texture.rs:215-218`), so readback rows follow
  GL's lower-left origin; account for the flip when handing frames to an encoder
  or choose/output-transform accordingly.
- **Readback format/size caveat:** `map_texture` computes `len = size.w * size.h * 4`
  unconditionally (`S/src/backend/renderer/gles/mod.rs:1398-1407`), while
  `gl_bpp` allows 24-bit RGB and 64-bit half-float (`S/src/backend/renderer/gles/format.rs:64-72`).
  Use a 4-bytes-per-pixel format (e.g. `Fourcc::Abgr8888`, the example's
  default at `examples/buffer_test.rs:320` and `:349-355`) and inspect
  `mapping.format()`/`flipped()` on the returned mapping
  (`S/src/backend/renderer/mod.rs:254-266`). `copy_framebuffer` may fail if the
  framebuffer is not readable, region is out of bounds, mapping allocation
  fails, or format conversion is unsupported (`S/src/backend/renderer/mod.rs:720-766`).
- **Ownership / thread handoff:** `map_texture` returns a slice borrowing both
  the renderer and mapping. Copy it into an owned `Vec<u8>` (or reuse a CPU
  buffer) on the calloop thread, drop the mapping/result, then send the owned
  bytes through a synchronous/async channel to the tokio encoder. `GlesMapping`
  queues PBO cleanup into the renderer's destruction queue on drop
  (`S/src/backend/renderer/gles/texture.rs:186-235`), so keep the renderer alive
  and rendering/cleanup on the same thread. Smithay 0.7 has no async
  PBO/fence readback API: `copy_framebuffer`/`map_texture` are synchronous
  `&mut self` calls, and `glReadPixels` into a PBO plus `MapBufferRange` will
  stall if the GPU has not finished.
- **Why not dmabuf?** The example's `render_from` uses a GBM/dumb/vulkan-allocated
  dmabuf only to exercise import/export across devices
  (`examples/buffer_test.rs:1-22`, `:315-375`); its Cargo `required-features`
  include GBM/DRM because of that example's allocator CLI, not because
  `Offscreen`/`ExportMem` need GBM. For software encoding, CPU bytes from
  `ExportMem` are directly consumable; a dmabuf would still need mapping or a
  dmabuf-importing encoder. Keep GBM-dmabuf export as a separate future path
  (Option D).

### 2.4 Minimal recommended call flow (illustrative)

```rust
// on the calloop thread, with `backend: WinitGraphicsBackend<GlesRenderer>`
// and one persistent target + OutputDamageTracker per stream seat:
let renderer = backend.renderer();
let mut target: GlesTexture = Offscreen::<GlesTexture>::create_buffer(
    renderer, Fourcc::Abgr8888, (width, height).into(),
)?;
let mut framebuffer = renderer.bind(&mut target)?;

let result = stream_tracker.render_output(
    renderer,
    &mut framebuffer,
    0, // age 0 => full redraw; see damage tracker age semantics
    &elements, // render elements built with this seat's camera/output
    clear_color,
)?;
let damage = result.damage.is_some();
result.sync.wait()?; // SyncPoint is #[must_use]

if damage {
    let mapping = renderer.copy_framebuffer(
        &framebuffer,
        Rectangle::from_size((width, height).into()),
        Fourcc::Abgr8888,
    )?;
    let bytes: Vec<u8> = {
        let slice = renderer.map_texture(&mapping)?;
        // copy slice into owned Vec on this thread (respect mapping.flipped())
        slice.to_vec()
    };
    // send `bytes` via channel to tokio encoder; never send renderer/mapping
}
```

All calls above are backed by the APIs cited in §2.1–2.3; exact element
construction is the repo's camera/scene rendering responsibility (next note).

### 2.5 Camera / per-seat consequence

Smithay's `OutputDamageTracker` and `space::render_output` render a list of
`RenderElement`s for one output; they do not know about a ZUI `Camera`.
`space::render_output` builds elements from `Space`/`Output` and passes them to
`damage_tracker.render_output` (`S/src/desktop/space/mod.rs:667-715`), while
`WaylandSurfaceRenderElement::from_surface`/`render_elements_from_surface_tree`
use the renderer's `ContextId` texture cache
(`S/src/backend/renderer/element/surface.rs:203-243`). A stream seat's camera
must therefore be applied in the app's element/geometry generation or shared
`render_scene` entry point, and each seat/output needs its own tracker and
render target; the same `GlesRenderer` can render both sequentially because
`Renderer::render`/`Bind` set the target and viewport per frame
(`S/src/backend/renderer/gles/mod.rs:2007-2100`; `GlesTargetInternal::make_current`
at `:216-236`).

## 3. Resources opened and feature gating

### 3.1 Smithay feature graph (what pulls DRM/GBM)

From `S/Cargo.toml.orig:88-109`:

- `default` enables `backend_drm`, `backend_gbm`, `backend_libinput`,
  `backend_udev`, `backend_session_libseat`, `backend_x11`, `backend_winit`,
  `desktop`, `renderer_gl`, `renderer_pixman`, `renderer_multi`, `xwayland`,
  `wayland_frontend`, `backend_vulkan` (`:88`).
- `backend_winit = ["winit", "backend_egl", "wayland-client", "wayland-cursor", "wayland-egl", "renderer_gl"]`
  (`:89`); `backend_egl = ["gl_generator", "libloading"]` (`:95`);
  `renderer_gl = ["gl_generator", "backend_egl"]` (`:102`);
  `desktop = []` (`:101`).
- `backend_gbm = ["gbm", "cc", "pkg-config", "backend_drm"]` (`:92`);
  `backend_drm = ["drm", "drm-ffi"]` (`:91`); `backend_x11` also pulls
  `backend_gbm`/`backend_drm` (`:90`); `renderer_multi` pulls `backend_drm`
  (`:104`); `renderer_pixman = ["pixman"]` (`:105`).
- Module gating matches: `allocator::gbm` is `#[cfg(feature = "backend_gbm")]`,
  `allocator::dumb` is `#[cfg(feature = "backend_drm")]`
  (`S/src/backend/allocator/mod.rs:18-23`); `backend::drm` is
  `#[cfg(feature = "backend_drm")]`, `backend::egl` is
  `#[cfg(feature = "backend_egl")]`, `backend::winit` is
  `#[cfg(feature = "backend_winit")]` (`S/src/backend/mod.rs:82-104`).

### 3.2 Current repo configuration (observed working tree)

- `Cargo.toml:8` declares
  `smithay = { version = "*", default-features = true, features = ["backend_winit", "renderer_gl", "desktop", "wayland_frontend", "renderer_glow", "backend_gbm"] }`.
  Because `default-features = true`, all Smithay default features (DRM, GBM,
  X11, libinput, udev, libseat, pixman, multi-GPU, Vulkan, xwayland) are
  compiled even though only winit is used. It also pins no exact version
  (`"*"` despite lock resolving 0.7.0) and has direct `gbm = "0.18.0"` and
  `glow = "0.16.0"` dependencies (`Cargo.toml:14-22`), though the code uses
  `GlesRenderer`, not `GlowRenderer`.
- `src/state.rs:70-82` opens `/dev/dri/renderD128` with `OpenOptions` and
  `.expect(...)`, builds `GbmDevice::new(drm_node)` and `GbmAllocator` in
  `CompositorState::new`, and stores `allocator: GbmAllocator<File>`
  (`src/state.rs:45`). This is unconditional on the winit path.
- `src/backends/winit.rs:229-289` (`render_to_webrtc`) allocates a GBM buffer
  via `state.allocator.create_buffer`, exports it to `Dmabuf`, imports it into
  a texture, binds/renders, and sends `Dmabuf` to a tokio channel
  (`src/backends/winit.rs:38-44`, `:287`). There is no CPU readback in the
  current code. This path requires `backend_gbm` and `/dev/dri` access and does
  not match the software-encoding requirement.

### 3.3 What the EGL/winit and offscreen paths open

- Smithay's EGL bindings load `libEGL.so.1` via `libloading::Library::new`
  (`S/src/backend/egl/ffi.rs:74-148`) and call `eglGetPlatformDisplayEXT` with
  the selected platform (`S/src/backend/egl/display.rs:129-183`). The EGL,
  winit, and `renderer/gles` modules contain no direct `/dev/dri`,
  `OpenOptions`, or `File::open` calls; `EGLDisplay::new` keeps the native
  display (for winit, the `Window`) inside `EGLDisplayHandle`
  (`S/src/backend/egl/display.rs:201-300`; native platform providers at
  `S/src/backend/egl/native.rs:130-275`).
- EGL/GBM-only interactions are feature-gated: `GbmDevice`'s EGL platform impl
  is under `backend_gbm` (`S/src/backend/egl/native.rs:9-11`, `:147-161`);
  `EGLDevice::try_get_render_node` is under `backend_drm`
  (`S/src/backend/egl/device.rs:213-229`); setting the DRM node on an exported
  dmabuf is under `backend_drm` (`S/src/backend/egl/display.rs:711-720`).
- Beware: **libEGL/Mesa itself may open DRM device/render nodes internally** to
  enumerate/probe drivers, even when the compositor never calls GBM/DRM APIs.
  This is driver behavior outside Smithay's control. On this host, `eglinfo`
  prints `pci id for fd ...` messages while probing devices even though it
  selects `swrast` (see §4.1). Thus "DRM/GBM-free" can be guaranteed at the
  Smithay-feature / repo-code level (no `backend_drm`/`backend_gbm`, no `gbm`
  crate, no `GbmAllocator`, no direct `/dev/dri` open), but not as a guarantee
  that libEGL will make zero DRM syscalls.
- `GbmAllocator` itself requires an externally supplied `GbmDevice`/fd
  (`S/src/backend/allocator/gbm.rs:145-190`); `GbmAllocator::create_buffer`
  allocates GBM BOs and `AsDmabuf::export` converts to `Dmabuf`
  (`:236-310`). It is not needed for the recommended `ExportMem` readback
  path.

### 3.4 Recommended feature gating

- Make Smithay DRM/GBM-free by default:
  ```toml
  smithay = { version = "0.7", default-features = false, features = [
      "backend_winit", "renderer_gl", "desktop", "wayland_frontend"
  ] }
  ```
  (`backend_winit` already pulls `backend_egl` and `renderer_gl` per
  `S/Cargo.toml.orig:89`). Drop `backend_gbm`; drop `renderer_glow` and direct
  `glow` unless `GlowRenderer` is actually used; drop direct `gbm` unless a
  feature-gated dmabuf path remains.
- Offscreen rendering + `ExportMem` for `GlesRenderer` need **no additional
  Smithay feature** beyond `renderer_gl`/`backend_egl`; they are compiled with
  the winit renderer already (`S/src/backend/renderer/gles/mod.rs:1268-1667`).
  Therefore define a repo-level Cargo feature, e.g. `streaming = []` (plus
  optional encoder/network deps), and gate `src/streaming/` and tokio bridge
  code on it; default winit build stays free of streaming encoder state and
  GBM/DRM features.
- If the optional independent headless context is implemented, it still needs
  only `backend_egl` + `renderer_gl` (`EGLSurfacelessDisplay`, `EGLContext::new`,
  `GlesRenderer::new`). If a CPU-only fallback is desired, add
  `renderer_pixman` only as an optional feature (see §5 Option C).
- If a future hardware-encoder dmabuf path is added, gate `backend_gbm` (or an
  explicit optional `gbm` dep) and `/dev/dri` device opening behind
  `streaming` and keep it out of default feature resolution; do not construct
  `GbmAllocator` in `CompositorState::new`.

## 4. Host constraints and failure modes

### 4.1 Observed host environment (2026-12-17)

Commands/outputs from this host (primary local observations):

- `uname -a`: Linux 6.18.65-1-lts, x86_64 GNU/Linux, `EndeavourOS`.
- Session variables: `XDG_SESSION_TYPE=wayland`, `XDG_SESSION_DESKTOP=hyprland`,
  `WAYLAND_DISPLAY=wayland-1`, `DISPLAY=:0`, `EGL_PLATFORM=wayland`,
  `XDG_RUNTIME_DIR=/run/user/1000`.
- `/dev/dri`: `card0` (`root:video`) and `renderD128` (`root:render`, mode
  `crw-rw-rw-`) exist; `/dev/dri/by-path/pci-0000:2d:00.0-render -> renderD128`.
  `nvidia`, `nvidia_drm`, `nvidia_modeset`, `nvidia_uvm` kernel modules loaded.
- `eglinfo -p wayland` and `eglinfo -p surfaceless` both report:
  - Mesa Project EGL 1.5, `EGL driver name: swrast`, `llvmpipe (LLVM 23.1.5, 256 bits)`, Mesa 26.3.2.
  - Repeated `MESA-EGL: warning: pci id for fd ...: 10de:2484, driver (null)`
    and `failed to create dri2 screen` warnings.
  - `GBM platform: eglInitialize failed`.
  - Wayland and surfaceless display extensions include
    `EGL_KHR_surfaceless_context`, `EGL_KHR_no_config_context`,
    `EGL_MESA_configless_context`, `EGL_KHR_fence_sync`,
    `EGL_KHR_image_base`, `EGL_EXT_image_dma_buf_import`,
    `EGL_EXT_image_dma_buf_import_modifiers`, `EGL_MESA_image_dma_buf_export`,
    `EGL_KHR_swap_buffers_with_damage`, and `EGL_EXT_buffer_age`.
  - Client extensions include `EGL_MESA_platform_surfaceless`,
    `EGL_KHR_platform_wayland`, `EGL_KHR_platform_gbm`,
    `EGL_EXT_platform_device`, `EGL_EXT_platform_base`,
    `EGL_EXT_device_base`, `EGL_EXT_device_enumeration`,
    `EGL_EXT_device_query`.
- Implications: on this host, `EGL_MESA_platform_surfaceless` and the
  configless/surfaceless context extensions required by Smithay's
  `EGLSurfacelessDisplay` + `EGLContext::new` are present
  (`S/src/backend/egl/native.rs:260-275`, `S/src/backend/egl/context.rs:198-235`).
  However `eglinfo` selects llvmpipe software GL in this shell environment, and
  GBM platform initialization fails via that tool. Actual acceleration under
  the winit compositor should be measured/logged (EGL vendor/renderer) rather
  than assumed from the presence of the NVIDIA kernel modules; software GL
  makes per-frame readback + software encoding noticeably more CPU-expensive.
  `EGL_PLATFORM=wayland` is set in the environment; if surfaceless construction
  returns an unexpected display, test with the platform env unset/overridden.

### 4.2 Smithay-side failure modes / constraints

- **Context creation:** configless `EGLContext::new` fails with
  `EglExtensionNotSupported` unless one of `EGL_KHR_no_config_context`,
  `EGL_MESA_configless_context`, `EGL_KHR_surfaceless_context` is advertised
  (`S/src/backend/egl/context.rs:198-235`). Winit's `new_with_config` path can
  fall back between 10-bit and 8-bit configs (`S/src/backend/winit/mod.rs:126-133`).
- **Surfaceless current:** any `GlesRenderer` creation/offscreen target
  `make_current()` uses `eglMakeCurrent(display, NO_SURFACE, NO_SURFACE, ctx)`
  (`S/src/backend/renderer/gles/mod.rs:216-236`, `:498`;
  `S/src/backend/egl/context.rs:363-377`). Drivers that cannot make a context
  current without a surface will fail; this is already required for GLES
  initialization in this design.
- **Capability/format limits:** `GlesRenderbuffer` creation requires
  `Capability::Renderbuffer` (`S/src/backend/renderer/gles/mod.rs:1599-1610`);
  texture creation restricts formats unless `_10Bit` (`:1559-1597`); GLES < 3
  lacks `Capability::Blit`, `_10Bit`, `Fencing`, and `ExportFence`
  (`:403-457`). Readback `map_texture` assumes 4 bytes/pixel and uses
  `MapBufferRange` (`:1390-1423`).
- **Readback cost/stalls:** `copy_framebuffer` + `map_texture` are synchronous
  and go through PBO -> `glReadPixels` -> `MapBufferRange` (`S/src/backend/renderer/gles/mod.rs:1273-1423`).
  At 1280x720x4 = 3.69 MB/frame, copying into a fresh `Vec` and sending to
  tokio every frame adds memory bandwidth and must be throttled/only done when
  frames are needed (e.g., target stream FPS or damage/encoder demand). Cannot
  render/readback on tokio worker threads because `GlesRenderer` is `!Send`
  (`S/src/backend/renderer/gles/mod.rs:314`) and GL contexts are thread-bound.
- **Damage tracker:** with `age = 0`, every `render_output` call re-renders the
  full output (`S/src/backend/renderer/damage/mod.rs:692-712`), which is safest
  for offscreen targets without buffer-age; with `age > 0`, `render_output` may
  skip entirely when no damage exists and returns `damage: None`
  (`:354-357`), so a newly allocated/preserved target's contents must be managed
  accordingly. Error during rendering wipes tracker state so the next call
  redraws everything (`:450-454`), which is good failure recovery. Sharing a
  tracker across winit and stream outputs will produce wrong damage; use one
  tracker per output/stream seat. Resize/recreate target + tracker together
  (or use `from_output` with a matching `Output`; `space::render_output`
  asserts tracker `Auto` output matches the passed output at
  `S/src/desktop/space/mod.rs:692-694`).
- **Borrow/lifecycle with winit:** `WinitGraphicsBackend::bind()` returns
  `&mut R` and a framebuffer borrowing the `EGLSurface`; finish/drop the frame
  and framebuffer before offscreen rendering via `backend.renderer()`. Do not
  call `backend.submit()` without a prior `bind()`: `submit` uses `expect` on
  `bind_size` when damage is supplied (`S/src/backend/winit/mod.rs:326-355`).
  The code should propagate errors instead of unwrap/expect in the render loop
  and initialization, per repo guardrails. `WinitGraphicsBackend` context loss
  / close behavior: event loop docs warn linked backend errors with lost
  context after window close (`S/src/backend/winit/mod.rs:380-405`); handle
  errors by logging/skipping frame, not panicking.
- **Orientation:** `GlesMapping::flipped() == true`
  (`S/src/backend/renderer/gles/texture.rs:216-218`); output transform passed to
  `render_output`/`GlesRenderer::render` is applied by Smithay's projection
  (`S/src/backend/renderer/gles/mod.rs:2007-2095`; Transform matrices at
  `S/src/backend/renderer/mod.rs:178-194`). Pick `Transform::Normal` for the
  stream output and account for the readback Y flip when encoding, or verify
  orientation with a test pattern.
- **Per-seat cameras don't change buffer resolution:** this matches AGENTS
  contract #2; offscreen stream target size is chosen by the stream/output
  geometry, while camera pan/zoom is a render transform/scene projection over
  the same client textures. `GlesRenderer`/`OutputDamageTracker` do not resize
  client buffers (`S/src/backend/renderer/mod.rs:388-450`; camera math is
  app-side).

## 5. Options and recommendation

| Option | How | DRM/GBM needs | Pros | Risks / when to use |
| --- | --- | --- | --- | --- |
| **A. Reuse winit `GlesRenderer` + offscreen target + `ExportMem` (recommended now)** | `backend.renderer()`; `Offscreen::<GlesTexture>::create_buffer`; `Bind`; `render_output(..., age=0, ...)`; `copy_framebuffer` + `map_texture`; copy to `Vec<u8>`; channel to tokio encoder (`S/src/backend/winit/mod.rs:273-295`, `S/src/backend/renderer/gles/mod.rs:1268-1667`, `examples/buffer_test.rs:315-375`). | None beyond winit's existing EGL; no GBM/DRM features. | Minimal code, one context, no extra resources, matches single calloop thread, works with per-seat cameras/trackers. | Synchronous readback on calloop thread (~3.7 MB/frame at 720p) and software GL on host; throttle/copy once; `map_texture` 4-bpp/Y-flip caveats; winit backend must remain alive. |
| **B. Separate headless surfaceless EGL context** | `EGLDisplay::new(EGLSurfacelessDisplay)` + `EGLContext::new(&display)` + `GlesRenderer::new` (`S/src/backend/egl/native.rs:260-275`, `context.rs:119-126,198-235`, `gles/mod.rs:468-472`). Optionally share context with winit via `EGLContext::new_shared` on same `EGLDisplay` (`context.rs:156-196`). | Still EGL only (needs `EGL_MESA_platform_surfaceless` + configless/surfaceless ext); no GBM/DRM features. | Independent of winit window; suitable for future headless backend or a dedicated winit-free runtime. | Extra context/state/caches (per `ContextId`), same thread constraint (`!Send`), platform-specific extension requirement, no advantage while winit runs. |
| **C. CPU `PixmanRenderer`** | Enable optional `renderer_pixman`; `PixmanRenderer::new()` (`S/src/backend/renderer/pixman/mod.rs:705-718`), `Offscreen<Image>`, `ExportMem` (`:1003-1125`, `:1246-1290`). | No GPU/GBM/DRM features. | Pure CPU, no EGL/readback stall; deterministic. | Winit still uses GLES; dmabuf import only supports linear modifier and single plane (`S/src/backend/renderer/pixman/mod.rs:738-780`), slower for real-time video; not a drop-in solution for sharing GL textures across contexts. Fallback only. |
| **D. GBM/dmabuf export to hardware encoder** | Future: allocate `GbmBuffer` via `GbmAllocator`, export `Dmabuf`, pass to encoder that imports dmabuf (`S/src/backend/allocator/gbm.rs:236-310`). | Requires `backend_gbm`/`backend_drm` (or gated `gbm` crate), `/dev/dri` access, GBM device; must be feature-gated and never in default build. | Could avoid CPU readback/copy for hardware H.264/VP8 encoder. | Not needed for software encoder; opens `/dev/dri` and allocates GBM BOs; needs feature/DRM lifecycle/format negotiation; do not resurrect current unconditional allocator. |

**Concrete recommendation for the streaming work:** implement Option A. Keep
one calloop thread with the winit `WinitGraphicsBackend<GlesRenderer>`. Each
stream seat gets its own persistent offscreen `GlesTexture` (or
`GlesRenderbuffer` if never sampled), its own `Output`/`OutputDamageTracker`,
and its own camera; call `renderer.render`/`render_output` sequentially for
winit and each stream output, wait on the `SyncPoint`, then read back with
`ExportMem::copy_framebuffer` + `map_texture`, copy bytes into an owned buffer,
and hand off via a channel to the tokio streaming/encoder module. Use `age = 0`
for a predictable full-frame offscreen render unless a separate persistent
target/dirty scheme is designed. Make Smithay `default-features = false` with
only `["backend_winit", "renderer_gl", "desktop", "wayland_frontend"]`, remove
`backend_gbm`/`renderer_glow`/direct `gbm` and the `/dev/dri` open +
`GbmAllocator` from `CompositorState::new`, and gate the streaming module and
encoder deps behind a repo-level `streaming` feature. Revisit Option B if a
winit-free headless backend is added, Option D only when a native dmabuf
encoder replaces software encoding, and Option C only as a no-GL fallback.

## 6. Source index (primary)

Local Smithay 0.7.0 source root:
`/home/mwiarda/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/smithay-0.7.0`
(matches `Cargo.lock` `smithay 0.7.0`, checksum
`740cea6927892bc182d5bf70c8f79806c8bc9f68f2fb96e55a30be171b63af98`).

Key files cited:

- Feature graph: `S/Cargo.toml.orig:88-109`; module gating:
  `S/src/backend/mod.rs:82-104`, `S/src/backend/allocator/mod.rs:18-23`.
- Winit backend: `S/src/backend/winit/mod.rs:63-67`, `:126-200`, `:241-326`,
  `:380-405`.
- GLES renderer/offscreen/readback: `S/src/backend/renderer/gles/mod.rs:91-98`,
  `:216-236`, `:262-318`, `:403-503`, `:651-760`, `:1268-1667`, `:2007-2100`,
  `:2302-2347`; `S/src/backend/renderer/gles/texture.rs:7-14`, `:186-235`;
  `S/src/backend/renderer/gles/format.rs:10-25`, `:54-72`.
- Renderer traits/context IDs: `S/src/backend/renderer/mod.rs:63-74`, `:178-194`,
  `:215-266`, `:269-360`, `:371-450`, `:720-780`.
- Damage tracking: `S/src/backend/renderer/damage/mod.rs:1-90`, `:185-232`,
  `:242-358`, `:445-456`, `:520-735`; `S/src/backend/renderer/sync/mod.rs:41-96`.
- EGL: `S/src/backend/egl/native.rs:1-18`, `:130-275`;
  `S/src/backend/egl/context.rs:119-235`, `:363-496`;
  `S/src/backend/egl/display.rs:129-183`, `:201-300`, `:690-730`;
  `S/src/backend/egl/device.rs:8-54`, `:90-229`;
  `S/src/backend/egl/ffi.rs:74-148`.
- Desktop/space output rendering: `S/src/desktop/space/mod.rs:667-715`;
  `S/src/output.rs:242-258`.
- Pixman fallback: `S/src/backend/renderer/pixman/mod.rs:705-718`, `:738-780`,
  `:1003-1125`, `:1246-1290`.
- GBM allocator/dmabuf: `S/src/backend/allocator/gbm.rs:1-23`, `:145-190`,
  `:236-310`; `S/src/backend/allocator/dmabuf.rs:18-64`, `:332-340`.
- Examples: `S/examples/buffer_test.rs:1-22`, `:230-375`;
  `S/examples/minimal.rs:160-245`.

Official docs / Khronos specs (verified reachable 2026-12-17):

- Smithay 0.7 docs:
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/trait.Offscreen.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/trait.ExportMem.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/trait.Bind.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/gles/struct.GlesRenderer.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/damage/struct.OutputDamageTracker.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/egl/native/struct.EGLSurfacelessDisplay.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/winit/struct.WinitGraphicsBackend.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/egl/struct.EGLContext.html>
  - <https://docs.rs/smithay/0.7.0/smithay/backend/renderer/pixman/struct.PixmanRenderer.html>
- Khronos EGL extension specs:
  - <https://registry.khronos.org/EGL/extensions/MESA/EGL_MESA_platform_surfaceless.txt>
  - <https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_surfaceless_context.txt>
  - <https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_no_config_context.txt>
  - <https://registry.khronos.org/EGL/extensions/EXT/EGL_EXT_platform_base.txt>
  - <https://registry.khronos.org/EGL/extensions/EXT/EGL_EXT_platform_device.txt>
  - <https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_fence_sync.txt>
