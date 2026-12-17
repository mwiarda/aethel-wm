# Task: Run end-to-end acceptance, update contract docs, and close out

Type: task
Status: open
Blocked by: 16

## Question

Validate the prototype against the map destination and leave the repo consistent:

- Run the acceptance demo: local winit seat + remote browser seat on the same `CanvasScene`, independent cameras/cursors/focus, remote can pan, zoom-at-cursor, drag windows, and type into the focused client (`foot`, or `weston-terminal`/`alacritty` where `foot` is unavailable); scene changes appear live on both; target ~1280×720/~30 fps on LAN; default winit build never accesses `/dev/dri`.
- Run `cargo clippy -- -D warnings` and `cargo test` for default and `--features streaming` builds; record commands, results, and any known limitations.
- Update `AGENTS.md` (architecture contracts, roadmap/current status, commands), write/refresh `GLOSSARY.md` and any ADRs required by the design tickets, and document how to run the local + streaming/browser demo.
- Record acceptance evidence and close out the map destination; if anything blocks acceptance, record and ticket the remaining decision/work rather than silently waiving it.
