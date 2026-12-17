# Grilling: Canvas model, camera, and coordinate contract

Type: grilling
Status: resolved
Blocked by: none

## Question

Decide the clean-rewrite core model, revising the `AGENTS.md` contracts where useful:

- `CanvasScene` representation: `SurfaceId`, per-surface placement (world position, world-space size/scale, metadata), z-order, insertion/removal/relayout, and how Wayland surfaces/windows map to scene entries.
- Own coordinate types (`WorldPos`, world-space rectangles) and `f64` world math; convert to pixels only at output boundaries.
- Per-seat `Camera` API: center/zoom representation, `world_to_screen`, `screen_to_world`, `zoom_at` keeping the world point under the cursor fixed, zoom clamping, NaN/inf guards, and viewport handling.
- Frustum culling as a pure function over scene + camera + viewport, including edge cases.
- Module/API boundaries that keep `core/` free of Smithay renderer/output types and locks, and the concrete unit-test matrix that proves the contract.

Update `AGENTS.md` when contracts change and record domain terms/ADRs as they crystallize. This ticket is HITL: work the design tree with the human using the `grilling` and `domain-modeling` skills.

## Answer

Resolved with the human through a grilling round; all seven foundational decisions accepted and recorded in `AGENTS.md` (Architecture Contracts 1 and 2), `GLOSSARY.md`, and `docs/adr/0001-canvas-scene-and-camera-contract.md`.

- **Scene unit and identity:** `CanvasScene` holds one entry per mapped xdg-toplevel `Window`, keyed by opaque compositor-assigned `WindowId(u64)`. Subsurfaces, popups, and cursor surfaces stay internal; the handler layer owns `WlSurface -> WindowId`, keeping `core/` Wayland-unaware. Duplicate/unknown IDs are rejected.
- **Coordinate spaces and core boundary:** explicit World (`f64`, y-down, unbounded), View/Screen (logical pixels, top-left origin, y-down), and Physical pixels (output boundary only). `core/` defines its own std-only geometry types (`WorldPos`, `WorldSize`, `WorldRect`, `Viewport`, `ScreenPos`) and has zero Smithay imports.
- **Camera state and transforms:** pure `Camera { center: WorldPos, zoom: f64 }`, no viewport or interaction state; `Viewport` passed per call. `screen = (world - center) * zoom + viewport.center`, inverse for `screen_to_world`; viewport resize keeps center fixed. Panning/gesture state lives in the seat/controller.
- **Zoom semantics:** multiplicative `zoom_at(screen_pos, factor)` with `new_zoom = (zoom * factor).clamp(0.1, 5.0)` and named min/max constants; recomputes center to keep the world point under the cursor fixed.
- **Defensive behavior:** no panics. Constructor/setter validation rejects non-finite values and non-positive zoom; non-finite cursor/factor is a zoom no-op; transforms return `Option`/`None` on non-finite inputs; invalid viewport sizes yield no visible region.
- **Placement and z-order:** entry stores `{ origin: WorldPos, world_scale: f64, logical_size: WorldSize }` with validated positive finite world scale (default `1.0`) and derived `world_rect = origin + logical_size * world_scale`; caller supplies initial origin, client commits update logical size, prototype moves only change origin, and camera zoom never mutates placement or buffers. Z-order is an ordered back-to-front list with raise-to-top; focus/cameras are per-seat, not in the scene; metadata stays minimal.
- **Culling and tests:** `Camera::visible_world_rect(viewport) -> Option<WorldRect>` and `CanvasScene::visible_entries(camera, viewport)` return entries in back-to-front z-order intersecting the visible world rect, inclusive of touching edges, no rounding/margin. Unit-test matrix covers transform round-trip, `zoom_at` invariance, clamp/non-finite guards, viewport resize, pan math, invalid viewport, and culling edge cases (empty, inside, partial, edge touch, outside, z-order, large/negative coordinates).

This unblocks `Task: Implement core CanvasScene, Camera, culling, and unit tests` and `Grilling: Seat, input routing, and per-seat cursor model`.
