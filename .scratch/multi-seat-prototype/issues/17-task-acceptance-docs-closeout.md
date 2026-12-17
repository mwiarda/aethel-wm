# Task: Run end-to-end acceptance, update contract docs, and close out

Type: task
Status: resolved
Blocked by: 16

## Question

Validate the prototype against the map destination and leave the repo consistent:

- Run the acceptance demo: local winit seat + remote browser seat on the same `CanvasScene`, independent cameras/cursors/focus, remote can pan, zoom-at-cursor, drag windows, and type into the focused client (`foot`, or `weston-terminal`/`alacritty` where `foot` is unavailable); scene changes appear live on both; target ~1280×720/~30 fps on LAN; default winit build never accesses `/dev/dri`.
- Run `cargo clippy -- -D warnings` and `cargo test` for default and `--features streaming` builds; record commands, results, and any known limitations.
- Update `AGENTS.md` (architecture contracts, roadmap/current status, commands), write/refresh `GLOSSARY.md` and any ADRs required by the design tickets, and document how to run the local + streaming/browser demo.
- Record acceptance evidence and close out the map destination; if anything blocks acceptance, record and ticket the remaining decision/work rather than silently waiving it.

## Answer

Acceptance closeout completed for the functional prototype:
- Default and `--features streaming` builds: `cargo clippy --offline --all-targets -- -D warnings` clean; `cargo test --offline` (12 tests) and `--features streaming` (14 tests) pass.
- Runtime smoke: local winit maps/renders `weston-terminal`; default build prints no streaming server and has no tokio/streaming/GBM/DRM direct crates; streaming prints `STREAM_URL`/`STREAM_HOST_IP`; loopback HTTP and LAN HTTPS signaling serve GET `/` and reject invalid offers with 400.
- Live WebRTC: headless Firefox completed ICE/DTLS, opened DataChannel `input`, received VP8 keyframes/deltas/keepalives, and injected pointer/button/wheel/key input into the remote seat; readback frame verified upright including live client window.
- Updated `AGENTS.md` (Contracts 6, status, structure, commands, known debt), `GLOSSARY.md`, `docs/adr/0001..0005`, and all tracker tickets/map.
- Honest remaining limits recorded in AGENTS Known Debt: no client clicks/xdg move-resize/touch/IME, embedded named cursor arrow, fixed 1280×720/no reconnect/adaptation, no auth/TURN, no libvpx fallback wired, `linux-dmabuf`/xdg-output not wired, and the ~30 fps LAN target was not benchmarked on accelerated hardware (software GL/debug smoke ~5 fps).
