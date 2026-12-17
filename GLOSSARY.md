# spatial-desktop

Spatial-desktop is an infinite-canvas Wayland compositor where client windows live in shared world space and each seat views that space through its own camera.

## Language

**World**:
The unbounded, floating-point, y-down 2D coordinate space containing every **Canvas Scene** entry. Windows keep their **Window Placement** in **World** space regardless of how any **Seat** views them.
_Avoid_: Canvas coordinates, screen space, logical space

**World Rectangle**:
An axis-aligned rectangle in **World** space occupied by a **Window**, derived from its **Window Placement** and **Logical Size**.
_Avoid_: Bounds, bbox

**Canvas Scene**:
The shared, view-independent collection of mapped top-level client **Windows**, their **Window Placement**s, **Logical Size**s, and **Z-Order**. It stores no camera, seat, output, or protocol state.
_Avoid_: Space, desktop space, world model

**Window**:
A mapped top-level client window represented in the **Canvas Scene**; its internal surfaces such as subsurfaces and popups are part of the window rather than independent entries.
_Avoid_: Surface, client, element

**Window ID**:
An opaque, stable, compositor-assigned identity for a **Window** in the **Canvas Scene**.
_Avoid_: SurfaceId, surface id, pointer id

**Window Placement**:
A **Window**'s origin in **World** space together with its uniform world scale. It is independent of any **Seat**'s camera zoom.
_Avoid_: Transform, position, view transform

**Logical Size**:
The size a **Window** reports in logical pixels, which together with its **Window Placement** yields its **World Rectangle**. It is independent of zoom and output scale.
_Avoid_: World size, buffer size, pixel size

**Z-Order**:
The back-to-front ordering of **Windows** in the **Canvas Scene** that determines overlap. Focus is not part of **Z-Order**.
_Avoid_: Layer, stacking index

**Viewport**:
The logical-pixel viewing rectangle of an **Output** through which a **Seat**'s **Camera** renders the **Canvas Scene**.
_Avoid_: Screen size, resolution, output size

**Output**:
A render destination with geometry and damage target that draws the **Canvas Scene** through a **Seat**'s **Camera**; the local winit surface and each remote stream are **Outputs**.
_Avoid_: View, display, monitor

**Output Geometry**:
An **Output**'s physical framebuffer size, output scale, and transform, from which its logical **Viewport** is derived.
_Avoid_: Resolution, size, screen

**Stream Output**:
An offscreen **Output** for a remote **Seat** whose rendered frames are read back and streamed instead of presented on a local surface.
_Avoid_: Headless view, camera output, virtual monitor

**Stream Session**:
A live connection between one browser client and the compositor that owns a remote **Seat** and its **Stream Output**; it starts fresh from an accepted offer, has no resume, and ends on disconnect or failure.
_Avoid_: Connection, stream, viewer, remote client

**Remote Input**:
Validated browser-originated pointer, button, wheel, and keyboard actions routed to the owning remote **Seat**.
_Avoid_: Input event, DataChannel message, client event

**View Space**:
The logical-pixel, y-down coordinate space of a **Viewport** with its origin at the top-left. A **Camera** maps **World** coordinates into **View Space**; physical pixels are derived only at the output boundary using output scale and transform.
_Avoid_: Screen space, logical space, pixel space

**Camera**:
A **Seat**'s pure view of the **World**, defined by a center **World** position and a multiplicative zoom factor clamped to a supported range. It maps **World** coordinates to **View Space** for a given **Viewport** and preserves the **World** point under the cursor during zoom.
_Avoid_: View, pan offset, viewport

**Frustum Culling**:
Selecting the **Windows** whose **World Rectangle** intersects the **Viewport**'s visible **World Rectangle**, preserving **Z-Order**, without pixel rounding.
_Avoid_: Clipping, visibility test

**Seat**:
An independent input and view context (local or remote) with its own **Camera**, input focus, and cursor; multiple **Seats** share one **Canvas Scene**.
_Avoid_: Client, user, session

**Cursor**:
A per-**Seat** pointer indicator rendered as a top overlay in that **Seat**'s **Output**. Its screen size is independent of **Camera** zoom and comes from the client cursor surface or the default arrow asset.
_Avoid_: Pointer icon, mouse cursor, host cursor

**Compositor Gesture**:
A pointer action consumed by the compositor for navigation instead of being forwarded to a client: wheel zoom at the pointer, middle-drag pan of the seat's **Camera**, and left-drag move/focus/raise of a **Window**.
_Avoid_: Window manager action, shortcut, compositor input

**Keyboard Focus**:
The single **Window** (its root toplevel surface) per **Seat** that receives forwarded keyboard input; focus changes only through explicit seat actions and is cleared on empty-canvas click or window destruction.
_Avoid_: Active window, selection, global focus
