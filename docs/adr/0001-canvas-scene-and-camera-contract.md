# Canvas scene and camera coordinate contract

Windows on the infinite canvas are identified by compositor-owned opaque `WindowId`s and placed with an explicit world origin, uniform world scale, and client-reported logical size; the scene owns only this data, z-order, and world-space culling, never cameras, seats, or outputs. A seat's pure camera stores a world center and multiplicative zoom clamped to `0.1..=5.0`, receives its viewport per call, maps world coordinates to logical view space, and preserves the world point under the cursor during zoom; physical pixels are derived only at the output boundary and client buffers are never resized or reconfigured by zoom.

## Considered Options

- Storing top-left camera offsets and interaction state in the camera (the previous scaffold) — rejected because resizing, zooming, panning, and per-seat testing become tangled and non-pure.
- Additive zoom deltas — rejected because relative multiplicative zoom feels consistent across the whole zoom range.
- Letting camera zoom or a view transform alter window placement — rejected because placement is shared scene data and zoom is per-seat.

## Consequences

Core geometry is std-only and Smithay-free, keeping camera/culling tests pure. `world_scale` is part of placement even though prototype interactions only move windows, leaving room for future canvas placement scaling without changing the coordinate contract.
