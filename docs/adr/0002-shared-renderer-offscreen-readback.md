# Shared winit renderer with CPU offscreen readback

An offscreen stream output does not create its own EGL/headless renderer or GBM/dmabuf export path: one winit-owned `GlesRenderer` renders the local output and all stream outputs sequentially on the calloop thread, each stream with a persistent offscreen `GlesTexture` and per-output `OutputDamageTracker`. Stream frames are synchronously read back after a fence wait into owned top-down CPU buffers and handed to the software WebRTC encoder; stream rendering is demand-driven with ~30 fps coalescing and one latest-wins frame slot per stream.

## Considered Options

- Separate surfaceless EGL headless context — deferred because it adds a second context/cache and extension requirements with no benefit while winit is the only runtime; keep as a future winit-free fallback.
- GBM/dmabuf export with hardware encoding — out of prototype scope; requires DRM/GBM features and `/dev/dri` resources.
- CPU `PixmanRenderer` — does not share the GLES context and is slower for real-time video; fallback only.
- Free-running 30 fps offscreen loop — rejected in favor of demand-driven damage rendering to avoid idle GPU readback/encode work.

## Consequences

Offscreen rendering shares the winit context and needs no extra Smithay features; `GlesRenderer` and targets stay thread-bound to calloop, and only owned CPU frames cross threads. Synchronous readback can stall on software GL and must be throttled/coalesced. The default build stays free of DRM/GBM features and deps, though Mesa may still probe device nodes internally.
