# Research Smithay 0.7 offscreen rendering and frame readback

Type: research
Status: resolved
Blocked by: none

## Question

Determine how a `streaming`-feature build can create and drive an offscreen GPU render target/renderer in Smithay 0.7 for a stream seat with its own camera, independent of the winit surface, and read frames back to CPU for software encoding. Specifically:

- Can a single `GlesRenderer`/GL context serve both the winit output and offscreen stream outputs in one calloop thread, or is a separate EGL/GBM/headless context needed?
- What are the concrete Smithay 0.7 APIs, feature flags, and example patterns (e.g. `ExportMem`, `Offscreen`, `Bind`, `copy_framebuffer`, headless/EGL/GBM backends, `OutputDamageTracker`) for offscreen rendering and readback?
- What system resources do those paths open, especially any `/dev/dri` or GBM allocation, and how do we keep the default winit build completely DRM/GBM-free while gating offscreen support behind `streaming`?
- What constraints and failure modes exist on this Linux/Wayland host, and what are the viable options/risks?

Cite Smithay 0.7 source and official docs/examples (primary sources). Produce a findings file on throwaway branch `research/smithay-offscreen-rendering` at `docs/research/smithay-offscreen-rendering.md`, including concrete API findings and a recommendation among options. No implementation is required.

## Answer

Resolved by research branch `research/smithay-offscreen-rendering` at commit `ae23e4a`; findings are in `docs/research/smithay-offscreen-rendering.md` (pushed to `origin/research/smithay-offscreen-rendering`, no PR). The main working tree was not modified by the research subagent.

**Recommendation:** Option A — reuse the winit-owned `GlesRenderer`/EGL context for the winit output and all offscreen stream outputs sequentially on the calloop thread, with a persistent per-stream `GlesTexture`, per-stream `OutputDamageTracker`, and `ExportMem` CPU readback. Set Smithay `default-features = false` with only the needed features (`backend_winit`, `renderer_gl`, `desktop`, `wayland_frontend`), remove `backend_gbm`/`renderer_glow`/direct `gbm` and the unconditional GBM allocator/`/dev/dri` open, and gate streaming modules/encoder deps behind the repo's `streaming` feature.

Key findings for downstream tickets:

- Smithay 0.7's `GlesRenderer` implements `Offscreen<GlesTexture>`, `Offscreen<GlesRenderbuffer>`, `Bind<GlesTexture>`, `Bind<GlesRenderbuffer>`, and `ExportMem`; `WinitGraphicsBackend::renderer()` exposes the renderer and `bind()` drives the winit output. No second context is needed for the single-thread calloop design.
- Smithay 0.7 has **no headless backend module**. An independent headless context is possible via `EGLSurfacelessDisplay` + configless `EGLContext::new` + `GlesRenderer::new` using only `backend_egl`/`renderer_gl` (no GBM/DRM), but keep this as a future fallback for a winit-free runtime.
- Readback flow: create offscreen `GlesTexture`, bind it, render via `renderer.render(...)` or `OutputDamageTracker::render_output(...)`, wait on the returned `SyncPoint`, call `ExportMem::copy_framebuffer(&framebuffer, region, Fourcc::Abgr8888)`, then `ExportMem::map_texture(&mapping)`, copy the borrowed slice into an owned `Vec<u8>` on the main thread, and send that to tokio for software encoding. Watch synchronous readback cost, the 4-bpp `map_texture` assumption, and `flipped() == true`.
- `OutputDamageTracker` is per-output; `age = 0` forces full-output damage/rendering every call, which is safest for offscreen targets without buffer age. Use one persistent target + tracker per stream seat.
- Host: Hyprland Wayland; `EGL_MESA_platform_surfaceless` and surfaceless/configless extensions are present, but `eglinfo` reports `swrast`/llvmpipe and GBM platform `eglInitialize` failure. Note libEGL/Mesa may probe DRM nodes internally even in surfaceless/software mode; the repo must avoid explicit DRM/GBM opens and features in default winit.

No blockers; `grilling` ticket 05 (Offscreen render pipeline and Output architecture) is now unblocked.
