# Research: Smithay 0.7 per-seat cursor, input routing, and protocol lifecycle

Ticket: `.scratch/multi-seat-prototype/issues/03-research-smithay-seat-cursor-protocols.md`
Scope: no implementation; primary-source API notes and design implications for `aethel-wm`.

## Sources and citation convention

- **Smithay 0.7.0 crate source** (resolved by `Cargo.lock`, verified locally at
  `/home/mwiarda/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/smithay-0.7.0`).
  Cited below as `smithay-0.7.0:src/<path>:<lines>`.
- **Official Smithay examples at tag `v0.7.0`** in the upstream repository
  (`https://github.com/Smithay/smithay/tree/v0.7.0`). Cited as
  `smithay@v0.7.0:<path>` (e.g. `anvil/src/winit.rs`, `anvil/src/state.rs`,
  `anvil/src/drawing.rs`, `anvil/src/input_handler.rs`, `smallvil/src/*`).
- **Current scaffolding in this repo** (read-only), cited as `src/<path>:<lines>`.

---

## 1. SeatHandler, SeatState, Seat, and per-seat user data

### 1.1 Core types and required trait

- `SeatHandler` is implemented by the compositor state and provides:
  `type KeyboardFocus: KeyboardTarget<Self>`, `type PointerFocus: PointerTarget<Self>`,
  `type TouchFocus: TouchTarget<Self>`, `fn seat_state(&mut self) -> &mut SeatState<Self>`,
  plus optional callbacks `focus_changed`, `cursor_image`, `led_state_changed`
  (`smithay-0.7.0:src/input/mod.rs:145-164`).
- `SeatState<D>` is a delegate type wrapping `Vec<Seat<D>>`; `Seat<D>` is a cloneable
  handle to shared `SeatRc` state (`Inner` holds optional pointer/keyboard/touch handles,
  wl_seat global, and known wl_seat resources) (`smithay-0.7.0:src/input/mod.rs:168-188,237-246,271-277`).
- `Seat` implements `Clone`, `PartialEq`/`Eq`/`Hash` by inner `Arc` pointer, and has
  `name()`, `user_data() -> &UserDataMap`, `downgrade() -> WeakSeat`
  (`smithay-0.7.0:src/input/mod.rs:209-235,289-296,341-344,674-677`).

### 1.2 Creating and destroying seats

- `SeatState::new()` creates an empty state; `SeatState::new_seat(name)` creates an
  internal `Seat` with no Wayland global and pushes it into `SeatState.seats`
  (`smithay-0.7.0:src/input/mod.rs:305-337`).
- `SeatState::new_wl_seat(display, name)` creates the `Seat`, then registers a `wl_seat`
  global version **9** with `SeatGlobalData` and stores its `GlobalId` in the seat
  (`smithay-0.7.0:src/wayland/seat/mod.rs:158-181`). Bounds: `D: GlobalDispatch<WlSeat, SeatGlobalData<D>> + SeatHandler`,
  and `KeyboardFocus: WaylandFocus`, `PointerFocus: WaylandFocus`
  (`smithay-0.7.0:src/wayland/seat/mod.rs:167-172`).
- On client bind, Smithay sends `wl_seat.name` when version >= 2, sends current
  capabilities, and records the `WlSeat` for capability change broadcasts
  (`smithay-0.7.0:src/wayland/seat/mod.rs:351-372`, capability computation at `:122-144`).
- Capability APIs: `add_pointer() -> PointerHandle`, `get_pointer()`,
  `remove_pointer()`, `add_keyboard(xkb_config, repeat_delay, repeat_rate) -> Result<KeyboardHandle, Error>`,
  `get_keyboard()`, `remove_keyboard()`, `add_touch()`, `get_touch()`, `remove_touch()`;
  adding over an existing capability replaces it and notifies clients, removing notifies
  clients (`smithay-0.7.0:src/input/mod.rs:429-461,561-598,627-672`).
- **There is no `SeatState::remove_seat` API**: `seats` is `pub(crate)` and only
  append-only (`smithay-0.7.0:src/input/mod.rs:168-170,312-337`). `Seat::global()`
  returns `Option<GlobalId>`; removing the advertised global requires
  `display.remove_global::<D>(id)` (`smithay-0.7.0:src/wayland/seat/mod.rs:210-213`;
  `wayland-server-0.31.11/src/display.rs:160-161`). A `GlobalId` has no `Drop` that
  removes the global (`wayland-backend-0.3.12/src/server_api.rs:219-230`). Removing the
  global does not destroy already-bound `wl_seat` objects; `remove_pointer/remove_keyboard/remove_touch`
  are how remaining clients are told capabilities are gone.
- `Seat::from_resource(&WlSeat)` lets protocol callbacks (e.g. xdg popup/move grabs)
  recover the seat; `Seat::owns`, `client_seats`, and `SeatUserData` are available for
  seat-resource bookkeeping (`smithay-0.7.0:src/wayland/seat/mod.rs:183-225`).

### 1.3 Focus target types and callbacks

- Smithay implements `PointerTarget<D>`, `KeyboardTarget<D>`, and `TouchTarget<D>`
  directly for `WlSurface` (with `D: SeatHandler + 'static`)
  (`smithay-0.7.0:src/wayland/seat/pointer.rs:236-342`,
  `smithay-0.7.0:src/wayland/seat/keyboard.rs:167-234`,
  `smithay-0.7.0:src/wayland/seat/touch.rs:58+`), and `IsAlive` for `WlSurface`
  (`smithay-0.7.0:src/wayland/compositor/handlers.rs:364-369`).
- `Window` implements `WaylandFocus` but **not** `PointerTarget`/`KeyboardTarget`;
  official anvil wraps focus targets in its own enum implementing those traits
  (`smithay-0.7.0:src/desktop/wayland/window.rs` `impl WaylandFocus for Window`;
  `smithay@v0.7.0:anvil/src/focus.rs`). Minimal path: use `WlSurface` for all three
  focus types, as the current scaffolding does (`src/handlers/seat.rs:6-13`).
- `focus_changed` is invoked from `KeyboardInnerHandle::set_focus` when focus is set
  to `Some` (both initial and replacement), **but not when focus is cleared with `None`**:
  the `None` branch calls `old_focus.leave(...)` and returns without
  `data.focus_changed(self.seat, None)` (`smithay-0.7.0:src/input/keyboard/mod.rs:1321-1363`,
  specifically `:1355-1358`). Do not rely solely on `focus_changed(None)` to clear
  per-seat focus or data-device focus state.
- Official anvil uses `focus_changed` to call `set_data_device_focus` and
  `set_primary_focus` for the seat (`smithay@v0.7.0:anvil/src/state.rs`, `SeatHandler::focus_changed`).
  Data-device focus is per-seat and is meant to follow keyboard focus
  (`smithay-0.7.0:src/wayland/selection/data_device/mod.rs:1-10`); current scaffolding
  implements `DataDeviceHandler` but leaves `focus_changed` empty (`src/handlers/seat.rs:15-17`,
  `src/handlers/data_device.rs:1-19`), so selection/DnD focus is never set.
- `SeatHandler::cursor_image` is the only callback for cursor changes and receives
  `(seat: &Seat<Self>, image: CursorImageStatus)` (`smithay-0.7.0:src/input/mod.rs:159-160`).
- `led_state_changed` delivers keyboard LED state (`smithay-0.7.0:src/input/mod.rs:162-163`).

### 1.4 SeatContext / per-seat state pattern

Smithay keeps only protocol/input internals on `Seat`/`SeatState`. Per-seat compositor
policy (camera, view/output, focus bookkeeping, cursor status, active grabs, device
ownership) belongs either in:

1. a compositor-owned map keyed by stable seat id/name (current `MultiSeatState` is the
   natural owner: `src/core/multi_seat.rs:7-11`), or
2. `Seat::user_data()` (`UserDataMap` supports `insert_if_missing`, `get`,
   `get_or_insert`; `smithay-0.7.0:src/utils/user_data.rs:137-205`).
   Use `WeakSeat`/seat name if storing back-references to avoid keeping a dead seat's
   `Arc` alive (`smithay-0.7.0:src/input/mod.rs:190-214`).

Important invariant: `PointerHandle` and `KeyboardHandle` recover their owning `Seat`
by scanning `data.seat_state().seats` and calling `.unwrap()` if not found
(`smithay-0.7.0:src/input/pointer/mod.rs:476-484`,
`smithay-0.7.0:src/input/keyboard/mod.rs:1167-1175`). Seats must be created through the
same `SeatState` returned by `SeatHandler::seat_state()`, and must stay in that
`SeatState` for as long as their handles can receive events. Per-seat context should
store cloned `Seat`/handles (`PointerHandle`, `KeyboardHandle`, `TouchHandle`) plus its
own `Camera`, cursor state, input device mapping, and view/output.

---

## 2. Per-seat cursor image: capture, storage, hotspots, scale, rendering

### 2.1 Cursor capture/status types

- `CursorImageStatus` has three variants: `Hidden`, `Named(CursorIcon)`, and
  `Surface(WlSurface)`; `CursorIcon` is re-exported from the `cursor_icon` crate.
  `default_named()` returns `Named(CursorIcon::Default)`
  (`smithay-0.7.0:src/input/pointer/cursor_image.rs:1-48`).
- On `wl_pointer.set_cursor`:
  - Smithay validates the serial with `allow_setting_cursor`: allowed if an active
    pointer grab's start focus belongs to the same client, otherwise the serial must
    equal the last `pointer_enter` serial and current pointer focus must belong to the
    same client (`smithay-0.7.0:src/wayland/seat/pointer.rs:516-550`).
  - `Some(surface)` assigns the `"cursor_image"` role (reusing the same surface is
    tolerated; another role produces `wl_pointer::Error::Role`), stores/updates
    `CursorImageAttributes { hotspot }` in the surface's `data_map`, and calls
    `state.cursor_image(&seat, CursorImageStatus::Surface(surface))`.
  - `None` yields `CursorImageStatus::Hidden`.
  (`smithay-0.7.0:src/wayland/seat/pointer.rs:368-431`; role constant `:41`.)
- Smithay also calls `cursor_image` with `CursorImageStatus::default_named()` when the
  pointer leaves its focus (`PointerInternal::motion` with `focus = None`) and when the
  pointer target is replaced (`PointerTarget::replace` default impl)
  (`smithay-0.7.0:src/input/pointer/mod.rs:133-143,814-817`). Therefore cursor status is
  naturally reset per seat when moving off a client surface; you do not need to emit
  `leave` manually for cursor reset.
- If `wp_cursor_shape_v1` is advertised (`CursorShapeManagerState::new` +
  `delegate_cursor_shape!`), `ShapeRequest::SetShape` also calls
  `state.cursor_image(&seat, CursorImageStatus::Named(cursor_icon))` after the same
  serial validation; shape-to-icon mapping is in
  `smithay-0.7.0:src/wayland/cursor_shape.rs:274-281,318-356,124-140`.
  Current scaffolding does not advertise this manager, so clients such as GTK4 will use
  `wl_pointer.set_cursor` surfaces instead unless/until it is added.

### 2.2 Storage and hotspot

- `CursorImageSurfaceData = Mutex<CursorImageAttributes>`, where
  `CursorImageAttributes { hotspot: Point<i32, Logical> }`, is attached to the cursor
  `WlSurface` (`smithay-0.7.0:src/input/pointer/cursor_image.rs:7-29`).
- Smithay converts the client-supplied `hotspot_x/y` from `ClientCoords` to `Logical`
  using the pointer's `client_scale` before storing it
  (`smithay-0.7.0:src/wayland/seat/pointer.rs:393-415`). Read it with
  `compositor::with_states(&surface, |states| states.data_map.get::<CursorImageSurfaceData>()...)`
  (pattern in `smithay@v0.7.0:anvil/src/winit.rs` and `anvil/src/state.rs`).
- Because hotspot data lives on the shared surface, if the same cursor surface is set
  on two seats with different hotspots, the surface data is overwritten. A per-seat
  cursor record should snapshot `(status, hotspot)` in `cursor_image` if exact
  per-seat hotspot isolation is required.
- Rendering math in official anvil:
  `cursor_pos` is `pointer.current_location()` in Logical space;
  `location = (cursor_pos - hotspot.to_f64()).to_physical(scale).to_i32_round()`;
  cursor surface elements are rendered at that Physical location with `scale`
  (`smithay@v0.7.0:anvil/src/winit.rs`, cursor block; `anvil/src/drawing.rs`,
  `PointerElement::render_elements`). If you scale the cursor surface by camera zoom,
  scale both the rendered surface and the hotspot by the same factor.

### 2.3 Rendering a cursor per output/seat

- Smithay's `Space`/`render_output` does **not** draw or take a cursor automatically;
  `render_output` takes `custom_elements: &[C]`
  (`smithay-0.7.0:src/desktop/space/mod.rs:667-704`). Official anvil defines a
  `PointerElement` implementing `AsRenderElements` and passes its elements as custom
  render elements (`smithay@v0.7.0:anvil/src/drawing.rs`, `anvil/src/render.rs`,
  `anvil/src/winit.rs`).
- Rendering modes (from `anvil/src/drawing.rs`, `PointerElement::render_elements`):
  - `Hidden` -> no elements.
  - `Named(_)` -> named cursor image rendered via
    `MemoryRenderBufferRenderElement::from_buffer(renderer, location, buffer, ..., Kind::Cursor)`;
    anvil loads XCursor theme files with the `xcursor` crate plus an embedded RGBA
    fallback (`smithay@v0.7.0:anvil/src/cursor.rs`). Smithay 0.7 has **no built-in named
    cursor theme/image loader**; it only supplies the `CursorIcon` enum.
  - `Surface(surface)` -> `render_elements_from_surface_tree(renderer, surface, location, scale, alpha, Kind::Cursor)`
    (`smithay-0.7.0:src/backend/renderer/element/surface.rs:90-155`).
- **Element order pitfall**: `render_output` places `custom_elements` **first** in the
  output render-element list, followed by space elements
  (`smithay-0.7.0:src/desktop/space/mod.rs:696-704`), while `OutputDamageTracker::render_output`
  iterates the list in **reverse** order (`render_elements.iter().rev()`) to draw
  back-to-front (`smithay-0.7.0:src/backend/renderer/damage/mod.rs:366-379`). Result:
  custom elements are drawn **last / on top**. That is why passing the cursor as a
  custom element works. Do not append cursor elements after `space_render_elements`
  unless you account for this reverse draw order.
- Mark cursor elements with `Kind::Cursor`; the enum documents it as the cursor hint to
  backends (e.g. DRM cursor planes) and warns against marking frequently changing
  elements as cursor (`smithay-0.7.0:src/backend/renderer/element/mod.rs:327-337`;
  DRM check at `smithay-0.7.0:src/backend/drm/compositor/mod.rs:3031`).
- Cursor image elements need a stable `Id`/damage model; `OutputDamageTracker` tracks
  elements by `Id` and commit counters and generates damage when elements move/enter/leave
  (`smithay-0.7.0:src/backend/renderer/damage/mod.rs:1-20,503-660`). `PointerElement`
  reuses the `MemoryRenderBuffer`'s id (`smithay-0.7.0:src/backend/renderer/element/memory.rs`
  `MemoryRenderBufferRenderElement::from_buffer`); surface elements get ids from surface
  commits. `render_output` returns `RenderOutputResult::skipped` when there is no damage
  (`smithay-0.7.0:src/backend/renderer/damage/mod.rs:354-357`); callers should check
  `result.damage.is_some()` before submitting/frame callbacks.
- **Commit requirement for cursor surfaces**: `render_elements_from_surface_tree` reads
  `RendererSurfaceStateUserData`, which is populated by
  `on_commit_buffer_handler::<Self>(surface)` (`smithay-0.7.0:src/backend/renderer/utils/wayland.rs:361-369`;
  `surface.rs:90-155`). `CompositorHandler::commit` must call
  `on_commit_buffer_handler` for every committing surface, including cursor surfaces
  (current scaffolding does this unconditionally at `src/handlers/compositor.rs:22-24`).
  A cursor surface commit also needs to trigger damage/redraw on every view/seat showing
  it; offscreen stream outputs have no winit `Redraw` event, so `needs_render` must be
  set explicitly from commit handling.
- **Cursor surface destruction**: Smithay does not automatically clear a stored
  `CursorImageStatus::Surface(surface)` when that `WlSurface` dies. Official anvil
  checks `surface.alive()` before each render and resets to `default_named()` if dead
  (`smithay@v0.7.0:anvil/src/winit.rs`, "reset the cursor if the surface is no longer alive";
  `IsAlive for WlSurface` at `smithay-0.7.0:src/wayland/compositor/handlers.rs:364-369`).
  Alternatively clear the per-seat cursor record in `CompositorHandler::destroyed`
  (`smithay-0.7.0:src/wayland/compositor/mod.rs:600-603`).
- **Winit host cursor**: nested winit has a host cursor; anvil toggles it with
  `backend.window().set_cursor_visible(cursor_visible)` based on cursor status
  (`smithay@v0.7.0:anvil/src/winit.rs`; winit `window()` accessor at
  `smithay-0.7.0:src/backend/winit/mod.rs:269`). Offscreen/stream targets have no host
  cursor, so the compositor must draw all visible cursor states itself there. Local and
  stream outputs must each use *their seat's* cursor status and pointer position, not a
  global cursor.
- **Offscreen/stream targets**: Smithay exposes `Bind<Target>`/`Offscreen<Target>`
  (`smithay-0.7.0:src/backend/renderer/mod.rs:215-225,440-448`); rendering goes through
  the same `OutputDamageTracker::render_output` and `render_output` path. For a static
  stream target use `OutputDamageTracker::new(size, scale, transform)` with dimensions,
  scale, and transform matching the render target; for an `Output`-backed view use
  `OutputDamageTracker::from_output(&output)` so mode/scale/transform changes are tracked
  automatically (`smithay-0.7.0:src/backend/renderer/damage/mod.rs:243-289`). The cursor
  overlay must be added to each target's custom elements, with that seat's camera/pointer
  transform.
- `GlesRenderer` implements `ImportMemWl` (shm) and `ImportDmaWl` (dmabuf) and hence
  `ImportAll` (`smithay-0.7.0:src/backend/renderer/mod.rs:452-470,591-612,683-705`;
  `smithay-0.7.0:src/backend/renderer/gles/mod.rs:762,1218`).

---

## 3. Pointer/keyboard routing, grabs, buttons, axis, serials

### 3.1 Pointer API and events

- Per seat, `Seat::get_pointer() -> Option<PointerHandle<D>>`; the handle is cloneable
  and all clones share state (`smithay-0.7.0:src/input/pointer/mod.rs:24-95`).
- `PointerHandle::motion(data, focus, &MotionEvent { location, serial, time })`:
  - `location` is the pointer position in compositor/global Logical space; `focus` is
    `Option<(PointerFocus, Point<f64, Logical>)>` where the point is the focus target's
    origin in that same space. Smithay subtracts the origin to send surface-local
    coordinates and dispatches enter/motion/leave/replace
    (`smithay-0.7.0:src/input/pointer/mod.rs:220-244,785-818`).
  - The serial from this event becomes the `wl_pointer.enter` serial and is what
    clients will echo in `wl_pointer.set_cursor`; last enter serial is tracked and
    cleared on leave (`smithay-0.7.0:src/wayland/seat/pointer.rs:70-80,84-93`;
    `PointerHandle::last_enter` at `smithay-0.7.0:src/input/pointer/mod.rs:468-474`).
  - `current_location()`, `current_focus()`, `set_location()` expose stored state
    (`smithay-0.7.0:src/input/pointer/mod.rs:443-466,487-495`).
- Buttons: `ButtonEvent { serial, time, button, state }`
  (`smithay-0.7.0:src/input/pointer/mod.rs:958-973`); `pointer.button(data, &event)`
  records pressed buttons and dispatches through the active grab
  (`smithay-0.7.0:src/input/pointer/mod.rs:266-285`).
- Axis: `AxisFrame` is a builder (`new(time)`, `.source`, `.relative_direction`,
  `.value`, `.v120`, `.stop`) (`smithay-0.7.0:src/input/pointer/mod.rs:287-299,988-1004,1094-1179`).
  Call `pointer.axis(data, frame)` then `pointer.frame(data)`. Winit has no explicit
  pointer frame event; official anvil/smallvil call `pointer.frame(self)` after each
  motion/button/axis event (`smithay@v0.7.0:anvil/src/input_handler.rs`,
  `smallvil/src/input.rs`). Winit axis conversion examples use
  `amount(Axis)` or `amount_v120(Axis) * 15.0 / 120.0`, optional `v120`, and `stop`
  for `AxisSource::Finger` (`smithay@v0.7.0:smallvil/src/input.rs`, pointer axis branch;
  `anvil/src/input_handler.rs`, `on_pointer_axis`).
- `pointer.current_location()` is used by winit hotseat/tests; pointer focus is
  per-seat because each `Seat` has its own `PointerHandle`/`PointerInternal`.
- **Winit coordinate pitfall**: `WinitMouseMovedEvent::x()/y()` return raw
  `global_position` physical window coordinates, while
  `x_transformed(width)/y_transformed(height)` use the normalized relative position
  multiplied by target size; `AbsolutePositionEvent::position()` is raw x/y and
  `position_transformed(size)` is the size-normalized point
  (`smithay-0.7.0:src/backend/winit/input.rs:100-116`;
  `smithay-0.7.0:src/backend/input/mod.rs:465-495`). Official examples use
  `evt.position_transformed(output_geo.size) + output_geo.loc` for windowed backends
  (`smithay@v0.7.0:smallvil/src/input.rs`; `anvil/src/input_handler.rs`,
  `on_pointer_move_absolute_windowed`). Current scaffolding uses `event.position()`
  (`src/handlers/seat.rs:84-95`), i.e. physical pixels without output transform/scale
  handling, and mixes physical cursor coords with camera zoom math (`src/handlers/seat.rs:100-122`).

### 3.2 Grabs

- `PointerGrab<D>` intercepts motion/button/axis/frame/gesture events and uses
  `PointerInnerHandle<'_, D>` to forward them; calling `PointerHandle` methods from
  inside a grab deadlocks because the inner mutex is already held
  (`smithay-0.7.0:src/input/pointer/grab.rs:1-36,37-175`).
- `PointerHandle::set_grab(data, grab, serial, focus)` stores the grab with a serial;
  `has_grab(serial)` and `grab_start_data()` retrieve it; `unset_grab(data, serial, time)`
  clears it and restores pending focus (`smithay-0.7.0:src/input/pointer/mod.rs:162-218`;
  `grab.rs:178-200`). `Focus::Clear` sends motion with `None` when the grab starts;
  `Focus::Keep` preserves focus (`smithay-0.7.0:src/input/pointer/mod.rs:923-930,748-760`).
- `DefaultGrab` forwards events and on any button press wraps the pointer in
  `ClickGrab` (keeping the click's start focus/button/location until all buttons are
  released) (`smithay-0.7.0:src/input/pointer/grab.rs:210-255,344-390`). `with_grab`
  auto-discards a grab whose `GrabStartData.focus` is no longer alive
  (`smithay-0.7.0:src/input/pointer/mod.rs:880-920`, especially `:887-899`), so grabs
  do not leak past destroyed surfaces.
- Official xdg move/resize checks `pointer.has_grab(serial)` and
  `grab_start_data().focus` belongs to the requesting client before calling
  `pointer.set_grab(...)` (`smithay@v0.7.0:smallvil/src/handlers/xdg_shell.rs`,
  `check_grab`; `anvil/src/input_handler.rs` / shell grabs). The serial stored in the
  grab must be the input event serial delivered to the client (e.g. button press
  serial), so client `xdg_toplevel.move/resize` serials match.
- Current scaffolding uses a single global `state.grabbed_window`
  (`src/state.rs:43-46`) and manual motion handling (`src/handlers/seat.rs:124-136`);
  under multi-seat this is wrong: grabs must live per `SeatContext` (or inside Smithay's
  per-seat `PointerHandle`/`KeyboardHandle`). Custom drag/pan/resize should be
  `PointerGrab` implementations installed per seat with the triggering serial.

### 3.3 Keyboard

- `KeyboardHandle::input<T, F>(data, keycode, state, serial, time, filter)` updates
  XKB state and forwards to focus unless the filter returns
  `FilterResult::Intercept(value)`; `FilterResult::Forward` forwards
  (`smithay-0.7.0:src/input/keyboard/mod.rs:948-975`; enum at `:550-556`).
  **Doc comment pitfall**: the doc comment at `:939-942` says the opposite ("If this
  closure returns Forward, the input will not be sent"); the implementation at
  `:961-970` is authoritative: `Intercept` swallows, `Forward` forwards. Official
  anvil/smallvil use `Intercept` for compositor shortcuts and `Forward` otherwise
  (`smithay@v0.7.0:anvil/src/input_handler.rs`, `keyboard_key_to_action`;
  `smallvil/src/input.rs`).
- Modifier events are sent automatically after key events when XKB state changes;
  `input`/`input_intercept` handles LED changes and calls `led_state_changed`
  (`smithay-0.7.0:src/input/keyboard/mod.rs:846-880,978-1011`).
- `set_focus(data, Option<KeyboardFocus>, serial)` sends leave/enter, pressed keys and
  modifiers to newly focused client keyboards (`smithay-0.7.0:src/input/keyboard/mod.rs:1052-1061,1321-1363`;
  `wayland/seat/keyboard.rs:70-92`). `current_focus()`, `last_enter()`,
  `pressed_keys()`, `is_grabbed()` are available (`keyboard/mod.rs:1184-1190,1155-1165`).
- `KeyboardGrab<D>`/`set_grab`/`unset_grab` mirror pointer grabs for popup/keybinding
  grabs, with `KeyboardInnerHandle`; `GrabStartData` holds focused target
  (`smithay-0.7.0:src/input/keyboard/mod.rs:558-637,883-934,1197-1385`).
- Keycode convention: backend keycodes are evdev + 8 in the winit backend
  (`smithay-0.7.0:src/backend/winit/input.rs:67-72`); Smithay subtracts 8 when
  serializing pressed keys / sending `wl_keyboard.key` (`keyboard.rs` helper
  `serialize_pressed_keys` and `wayland/seat/keyboard.rs:163-165,209-221`). Feed
  `event.key_code()` directly to `keyboard.input`.
- Official anvil keyboard focus policy: focus the **root toplevel surface** (Window),
  not a subsurface/popup surface, when clicking, with a comment citing client popup/
  subsurface dismissal issues (`smithay@v0.7.0:anvil/src/input_handler.rs`,
  `update_keyboard_focus`). Current scaffolding focuses `surface.wl_surface()` in
  `new_toplevel` (`src/handlers/xdg_shell.rs:33-43`) and on click, not with a seat
  context. Focus changes should be driven by the triggering input event serial (anvil
  passes the button press serial to `update_keyboard_focus` then `keyboard.set_focus`).
- Touch: `TouchHandle` analogous with `down/up/motion/frame/cancel`; current scaffolding
  never calls `add_touch` (`src/core/multi_seat.rs:22-44`) and ignores touch events
  (`src/handlers/seat.rs:264-265`). Add only if needed.

### 3.4 Serials

- Generate event serials with `smithay::utils::SERIAL_COUNTER.next_serial()`
  (`smithay-0.7.0:src/input/pointer/mod.rs:10`; examples in `smallvil/src/input.rs` and
  `anvil/src/input_handler.rs`).
- Pointer motion serial is echoed through `wl_pointer.enter` and validated by
  `set_cursor` (`pointer.rs:70-80,516-550`); keyboard focus serial is sent in
  `wl_keyboard.enter` and relevant for popup grabs and focus-sensitive clients.
  Using a fresh serial unrelated to the input event for focus/set_cursor may cause
  clients' serial checks (or Smithay's `set_cursor` validation) to reject requests.

---

## 4. Minimal xdg-shell toplevel lifecycle and cleanup

### 4.1 Registration and callbacks

- Create `XdgShellState::new::<Self>(&display_handle)` and implement
  `XdgShellHandler` + `delegate_xdg_shell!(State)`
  (`smithay-0.7.0:src/wayland/shell/xdg/mod.rs:1091-1206,2150-2185`;
  current `src/state.rs:61`, `src/handlers/xdg_shell.rs:10-28,85`).
- Required `XdgShellHandler` methods: `xdg_shell_state`, `new_toplevel`, `new_popup`,
  `reposition_request`, `grab`; optional callbacks include `ack_configure`,
  `toplevel_destroyed`, `popup_destroyed`, `move_request`, `resize_request`, etc.
  (`smithay-0.7.0:src/wayland/shell/xdg/mod.rs:1091-1206`).
- `new_toplevel` doc explicitly notes you likely need to send a configure
  (`smithay-0.7.0:src/wayland/shell/xdg/mod.rs:1103-1108`).

### 4.2 Creating/configure/ack flow

- On `xdg_surface.get_toplevel`, Smithay assigns the `xdg_toplevel` role, sets initial
  capabilities, installs the toplevel post-commit hook, tracks the `ToplevelSurface`,
  and invokes `new_toplevel` (`smithay-0.7.0:src/wayland/shell/xdg/handlers/surface.rs:91-150`).
- `ToplevelSurface::with_pending_state` mutates pending state (size, states, bounds,
  etc.); `send_configure()` always sends a configure and records its serial;
  `send_pending_configure()` sends only if pending changes exist
  (`smithay-0.7.0:src/wayland/shell/xdg/mod.rs:1469-1570,1698-1720`).
  `is_initial_configure_sent()` checks the initial flag (`:1571-1580`).
- Two valid initial-configure patterns:
  - **Immediate configure** in `new_toplevel` (`with_pending_state` + `send_configure`),
    as current scaffolding does (`src/handlers/xdg_shell.rs:18-26`), then create
    `Window::new_wayland_window(surface)` (`smithay-0.7.0:src/desktop/wayland/window.rs:114-128`)
    and map it.
  - **Configure on first commit** as official smallvil does: create window/map in
    `new_toplevel`, then in `CompositorHandler::commit` check
    `is_initial_configure_sent()` and call `send_configure()` if not sent
    (`smithay@v0.7.0:smallvil/src/handlers/xdg_shell.rs`, `handle_commit`;
    `smallvil/src/handlers/compositor.rs`).
- `ack_configure` is fully protocol-handled by Smithay before your callback: the
  `xdg_surface.ack_configure` dispatcher finds the matching pending serial, sets
  `last_acked`, `configured = true`, updates `configure_serial`, rejects unknown serials
  with `InvalidSurfaceState`, and then invokes `XdgShellHandler::ack_configure`
  (`smithay-0.7.0:src/wayland/shell/xdg/handlers/surface.rs:261-328`;
  `xdg/mod.rs:210-245`). Your `ack_configure` is notification only; current scaffolding
  does an empty `with_states` there (`src/handlers/xdg_shell.rs:71-82`), which is
  harmless but unnecessary.
- The toplevel post-commit hook runs as part of compositor commit processing: it
  compares buffer presence (`has_buffer`), resets initial-configure state when a mapped
  surface unmaps (null buffer), and copies `last_acked` into `current` on commit
  (`smithay-0.7.0:src/wayland/shell/xdg/mod.rs:1608-1645`, installed at
  `handlers/surface.rs:123-129`). Smithay's compositor commit order is pre-commit hooks
  → apply pending state → post-commit hooks → `CompositorHandler::commit` → destruction
  hooks (`smithay-0.7.0:src/wayland/compositor/mod.rs:75-99`). `ensure_configured()`
  posts `xdg_surface::Error::NotConstructed` if the client has not acked a configure
  (`xdg/mod.rs:1648-1679`); call it from commit handling if you want protocol
  enforcement.
- `Window::new_wayland_window(toplevel)` creates a `Window` with `WindowSurface::Wayland`
  and a `UserDataMap`; `Window::on_commit()` recalculates its bbox from the surface
  tree (`smithay-0.7.0:src/desktop/wayland/window.rs:114-128,324-334`). `Window` is
  `Clone` (Arc-backed), `IsAlive` tracks the toplevel, and `Space` stores it.
- Map into `Space` with `map_element(window, location, activate)`; `Space` does
  z-order/input lookup via `element_under` and `Window::surface_under`
  (`smithay-0.7.0:src/desktop/space/mod.rs:102-149,185-205`;
  `desktop/wayland/window.rs:336-362`).

### 4.3 Commit handling

- Always call `backend::renderer::utils::on_commit_buffer_handler::<Self>(surface)`
  first in `CompositorHandler::commit`; it consumes/updates buffer state into
  `RendererSurfaceState` and installs texture cleanup destruction hooks
  (`smithay-0.7.0:src/backend/renderer/utils/wayland.rs:361-410`). Without it,
  `render_elements_from_surface_tree` sees no surface view/buffer and renders nothing
  (`surface.rs:90-155`).
- For window bbox updates, handle commits of synchronized subsurfaces' **root** surface:
  official smallvil walks parents until root and calls `window.on_commit()` on the
  matching window (`smithay@v0.7.0:smallvil/src/handlers/compositor.rs`); current
  scaffolding only checks exact toplevel surface equality
  (`src/handlers/compositor.rs:26-35`), missing subsurface commits.
- If supporting popups, use `PopupManager` (`track_popup`, `popups.commit(surface)` in
  commit, `popups.cleanup()` per frame) as smallvil/anvil do; current scaffolding has
  no-op `new_popup`/`grab` (`src/handlers/xdg_shell.rs:65-69`).
- Commit of a cursor surface must be handled too (buffer handler + redraw/damage); see
  section 2.3.
- After rendering, send frame callbacks `Window::send_frame(...)` (or
  `send_frames_surface_tree`) and call `space.refresh()` / `popups.cleanup()`; official
  smallvil does this in its redraw handler (`smithay@v0.7.0:smallvil/src/winit.rs`;
  `anvil/src/state.rs` `post_repaint`). Frame callbacks are necessary for clients that
  throttle on `wl_surface.frame`; current scaffolding never calls `send_frame`
  (`src/backends/winit.rs:183-220`).

### 4.4 Destruction cleanup

- `XdgShellHandler::toplevel_destroyed` is invoked from the `XdgToplevel` resource
  `destroyed` callback after Smithay removes the surface from `known_toplevels` and
  resets role attributes (`smithay-0.7.0:src/wayland/shell/xdg/handlers/surface/toplevel.rs:155-182`;
  trait method `xdg/mod.rs:1199-1200`).
- On toplevel/window destruction, remove it from compositor-owned `Space` via
  `Space::unmap_elem(&window)` (`smithay-0.7.0:src/desktop/space/mod.rs:151-158`);
  current scaffold comment says cleanup happens but does nothing
  (`src/handlers/xdg_shell.rs:59-61`), leaking windows in `Space`. `Space::refresh`
  also prunes `!alive()` elements and updates output enter/leave
  (`space/mod.rs:330-374`), but still call `unmap_elem`/`toplevel_destroyed` for
  immediate cleanup and to clear focus/cursor/grabs.
- `CompositorHandler::destroyed(surface)` is called on `wl_surface` destruction after
  destruction hooks, before private surface data cleanup
  (`smithay-0.7.0:src/wayland/compositor/handlers.rs:344-362`; trait at
  `compositor/mod.rs:600-603`). Use it to clear per-seat pointer/keyboard focus if it
  points at the dead surface, clear cursor status referencing it, and drop bookkeeping.
  Note Smithay's `PointerInternal::with_grab` checks grab-start focus aliveness and
  discards dead grabs (`pointer/mod.rs:887-899`), but pointer/keyboard stored focus is
  not automatically cleared for the default path.
- Current `src/handlers/compositor.rs` does not implement `destroyed` or `new_surface`
  (`src/handlers/compositor.rs:11-60`), and `src/handlers/xdg_shell.rs` has no
  `toplevel_destroyed`; both are required for clean client disconnect/churn.

---

## 5. Protocol wiring pitfalls in the current scaffolding

### 5.1 `wl_seat` / seats / input

- `CompositorState` has `seat_state: SeatState<Self>` and `MultiSeatState` with
  `HashMap<String, Seat<CompositorState>>` (`src/state.rs:30-40`;
  `src/core/multi_seat.rs:7-11`). `post_init` calls `add_seat` for only `"seat0"`
  (`src/state.rs:107-111`), which uses `new_wl_seat`, `add_pointer`, `add_keyboard`
  (`src/core/multi_seat.rs:22-44`). This is the right Smithay global wiring
  (`wayland/seat/mod.rs:167-180`) but there is no per-seat `SeatContext`
  (camera/cursor/focus/grab/view) and no seat removal lifecycle; `active_seats` only
  stores `Seat` handles.
- `SeatHandler` focus types are `WlSurface` and the required callbacks are empty stubs
  (`src/handlers/seat.rs:6-26`): no cursor capture (`cursor_image` drops updates), no
  focus tracking/data-device focus, no LED handling. This makes per-seat cursors
  impossible until implemented.
- Input routing hardcodes `"seat0"` (`src/backends/winit.rs:130-139`) and
  `process_winit_input` accepts `&Seat<Self>` but is only ever called with seat0.
  Global `state.camera` and global `state.grabbed_window` (`src/state.rs:31,43-46`)
  mean a second seat cannot have independent camera/focus/grab, violating the AGENTS
  multi-seat contract.
- Pointer axis is consumed for camera zoom and never forwarded to the focused client
  via `AxisFrame`/`pointer.axis`/`pointer.frame` (`src/handlers/seat.rs:62-82`), so
  client scrolling does not work. Pointer motion/button paths also never call
  `pointer.frame(state)` (`src/handlers/seat.rs:172-181,250-261`), and button handling
  consumes middle-click and returns before forwarding (`src/handlers/seat.rs:188-192`).
  Pointer constraints/relative pointer/gestures are not advertised (would require
  protocol states if needed; not required for minimal prototype).
- Winit input uses `event.position()` raw physical coords (`src/handlers/seat.rs:88-121`)
  rather than `position_transformed(output_geometry.size)` plus output location/transform
  (`smallvil/src/input.rs`; `anvil/src/input_handler.rs`), and ignores `WinitEvent::Focus`
  (`src/backends/winit.rs:130-153`), so focus loss can leave keys/pressed state stuck
  (anvil has `release_all_keys` pattern in `input_handler.rs`). Touch events are ignored.
- `KeyboardHandle::input` filter hardcodes `FilterResult::Forward::<()>`
  (`src/handlers/seat.rs:50-59`): correct for forwarding all keys, but there is no
  compositor keybinding path (`Intercept`) yet; key focus on new toplevel uses
  `keyboard.set_focus` with a fresh counter serial (`src/handlers/xdg_shell.rs:33-43`)
  instead of an input/focus policy and can panic via `.expect("No keyboard on seat0")`.
- `DataDeviceState` is created and `DataDeviceHandler`/`SelectionHandler` implemented
  (`src/state.rs:63`, `src/handlers/data_device.rs`), but without `focus_changed`
  calling `set_data_device_focus(dh, seat, client)` clipboard/DnD focus is unset
  (`smithay-0.7.0:src/wayland/selection/data_device/mod.rs:1-10,244+`).

### 5.2 `wl_shm`

- `ShmState::new::<Self>(&display_handle, vec![])` registers `wl_shm` v2 and always
  advertises ARGB8888/XRGB8888 (`src/state.rs:62`;
  `smithay-0.7.0:src/wayland/shm/mod.rs:128-168`). `ShmHandler::shm_state`,
  `BufferHandler::buffer_destroyed`, and `delegate_shm!` are implemented
  (`src/handlers/shm.rs:1-17`; `delegate_shm` macro at `shm/mod.rs:504-520`). This is
  sufficient for minimal shm clients.
- Optional: advertise all renderer formats via
  `shm_state.update_formats(renderer.shm_formats())` as anvil does
  (`smithay@v0.7.0:anvil/src/winit.rs`; `shm/mod.rs:175-181`). `ShmState::new`
  mandatory formats are enough for many clients, including cursor surfaces.
- Buffer import only happens during rendering through `ImportMemWl`; ensure
  `on_commit_buffer_handler` runs in commit (current `src/handlers/compositor.rs:24`
  does).

### 5.3 `linux-dmabuf`

- Current scaffolding creates no `DmabufState`, implements no `DmabufHandler`, and does
  not call `delegate_dmabuf!`; only `state.allocator`/`StreamController` use GBM/Dmabuf
  internally for the WebRTC export path (`src/state.rs:13-27,51,70-82`;
  `src/backends/winit.rs:222-289`). Clients therefore only see `wl_shm`, not
  `zwp_linux_dmabuf_v1`.
- To add client dmabuf: `DmabufState::new()`, `create_global::<Self>(&dh, renderer.dmabuf_formats())`
  (v3) or `create_global_with_default_feedback::<Self>(&dh, &feedback)` (v5, built with
  `DmabufFeedbackBuilder::new(device_id, renderer.dmabuf_formats()).build()` from an
  `EGLDevice` render node), implement `DmabufHandler` (`dmabuf_state()`,
  `dmabuf_imported`: try `renderer.import_dmabuf(&dmabuf, None)`, then
  `notifier.successful::<Self>()`/`failed()`), and `delegate_dmabuf!`
  (`smithay-0.7.0:src/wayland/dmabuf/mod.rs:580-750,992-1020,1037-1080`;
  official wiring in `smithay@v0.7.0:anvil/src/winit.rs`). `BufferHandler` is already
  implemented in `src/handlers/shm.rs` and is required by `DmabufHandler`
  (`dmabuf/mod.rs:992`). Rendering via `render_elements_from_surface_tree` requires
  `GlesRenderer` implements `ImportDmaWl` (`renderer/mod.rs:591-612`).
- Do not allocate GBM/DRM resources on the default winit path per AGENTS; the current
  unconditional `OpenOptions::new().open("/dev/dri/renderD128").expect(...)` in
  `CompositorState::new` (`src/state.rs:70-82`) violates Phase 0 and will fail on
  machines without a render node. Also `Cargo.toml` uses wildcard dependency versions
  and `winit.rs` spawns tokio work while `main.rs` has `#[tokio::main]` plus a second
  manual `Runtime` (`src/main.rs:11-14`, `src/backends/winit.rs:37-44`), violating the
  Phase 0 constraints in AGENTS.md.

### 5.4 `wl_output`

- `Output::new(name, PhysicalProperties)`, `create_global::<Self>(&display_handle)`
  (returns a `GlobalId`; dropping it does not remove the global — keep it or use
  `display.remove_global`), `add_mode`, `change_current_state(mode, transform, scale,
  location)`, `set_preferred` (`smithay-0.7.0:src/output.rs:242-390`;
  `wayland/output/mod.rs:192-210`). Use `OutputManagerState::new_with_xdg_output::<Self>(&dh)`
  and store it if xdg-output is desired (`wayland/output/mod.rs:112-145`); official
  anvil/smallvil do this. Current state has no `OutputManagerState` field; only
  `delegate_output!` + `OutputHandler` (`src/state.rs:10,114,131`), so xdg-output
  manager is not advertised.
- Current winit backend issues:
  - creates `wayland_output` and `camera_output` both mapped at `(0,0)` in the same
    space (`src/backends/winit.rs:57-99`), but `camera_output` is never stored/advertised
    and `render_space` just takes `space.outputs().next()` (`src/backends/winit.rs:192-193`);
  - `wayland_output` uses `Transform::Normal` (`src/backends/winit.rs:68-73`) while
    `state.damage_tracker` is replaced with a static `OutputDamageTracker::new(size,
    1.0, Transform::Flipped180)` (`:95-99`); official winit examples set the output to
    `Transform::Flipped180` and use `OutputDamageTracker::from_output(&output)`
    (`smallvil/src/winit.rs`; `anvil/src/winit.rs`), and `from_output` auto-tracks mode/
    scale/transform (`damage/mod.rs:271-289`);
  - `damage_tracker` is hardcoded at `(1280,720)` in `CompositorState::new`
    (`src/state.rs:68`) and overwritten with static size/transform in `winit.rs`, so
    resize and scale changes are not tracked; `camera_output` has `Transform::Flipped180`
    while `render_to_webrtc` renders `wayland_output` (Normal) with the stream tracker
    initialized `Flipped180` (`src/backends/winit.rs:81-99,272-282`), a flip mismatch;
  - `PhysicalProperties.size` is hardcoded `(1280, 720)` mm regardless of actual pixel
    size (`src/backends/winit.rs:58-66,81-89`), `set_preferred` is never called, and
    `space.refresh()` (which sends wl_surface enter/leave output events via
    `output_update`; `smithay-0.7.0:src/desktop/space/wayland/mod.rs:24-71`;
    `space/mod.rs:330-374`) is never called from the event loop. So clients do not get
    proper `wl_output` geometry/scale/preferred-mode or surface enter/leave updates.
- Standard render pattern for each view: bind/select its output, use a tracker matched
  to that output (`from_output` or static `new` matching offscreen target), call
  `render_output(output, renderer, framebuffer, alpha, age, [space], custom_elements,
  &mut damage_tracker, clear_color)`, then handle `RenderOutputResult` damage and send
  frame callbacks (`space/mod.rs:667-704`; `smallvil/src/winit.rs`;
  `anvil/src/state.rs` `post_repaint`). Current `winit.rs` calls `backend.submit(None)`,
  ignores damage result, does not send frame callbacks, and never calls
  `space.refresh()`/`popups.cleanup()` (`src/backends/winit.rs:168-219`).

### 5.5 `wl_seat` delegate/ClientState and misc protocol pitfalls

- `delegate_seat!` requires `D: CompositorHandler` in the `Dispatch<WlSeat, SeatUserData<D>>`
  impl and focus types `WaylandFocus` (`smithay-0.7.0:src/wayland/seat/mod.rs:250-259,341-350`).
  Current `ClientState` derives `Default` and `CompositorHandler::client_compositor_state`
  unwraps `client.get_data::<ClientState>()`
  (`src/state.rs:116-129`; `src/handlers/compositor.rs:16-18`); the code inserts
  `ClientState` for every accepted socket client (`src/backends/winit.rs:109-114`),
  so it works, but AGENTS forbids `.unwrap()` in protocol/init/render paths; return a
  fallback or ensure `ClientData` is infallibly present.
- `CanvasSpace` wraps `Space` in `Arc<Mutex<...>>` and `expect("Space mutex was
  poisoned")` (`src/core/space.rs:4-30`), and `src/core/` imports Smithay
  `desktop::Space`/`Window`, violating the Phase 1 model contract in AGENTS.md. For
  the multi-seat design, `CanvasScene`/`Camera` should stay pure and output/space/render
  state should live in backends/views; `OutputDamageTracker`, `Output`, and cursor
  images are per view/output, not in the model.
- `main.rs` creates a second Tokio runtime inside `#[tokio::main]`
  (`src/main.rs:11-14`), and `CompositorState`/`winit.rs` use `.expect()`/`.unwrap()`
  on mutex/renderer/allocator/protocol paths (`src/state.rs:71-82`;
  `src/backends/winit.rs:77,102,193,233,251-256`; `src/core/space.rs:17-27`). Address before
  building multi-seat features per AGENTS Phase 0.

---

## 6. Design implications for `aethel-wm`

1. **SeatContext is the per-seat unit, not `CompositorState`.**
   Proposed per-seat state:
   `Seat { handle: smithay::input::Seat<Self>, id/name, camera: Camera, cursor: CursorState
   { status: CursorImageStatus, snapshot_hotspot: Option<Point<i32, Logical>> },
   view/output: Option<ViewId>, pointer_position_screen/world, pointer focus policy,
   grab state (delegate to Smithay pointer/keyboard grabs), input device binding }`.
   Store in a map keyed by stable seat id/name; `Seat::user_data()` may hold a
   `seat_id`/weak back-reference to avoid cycles (`smithay-0.7.0:src/input/mod.rs:342-344`;
   `WeakSeat` at `:190-214`). Keep the `Seat` in `SeatState` (via `new_wl_seat` or
   `new_seat`); never remove it from `SeatState` while handles are active
   (get_seat unwrap at `pointer/mod.rs:476-484`, `keyboard/mod.rs:1167-1173`).
2. **Cursor pipeline per seat.**
   Implement `SeatHandler::cursor_image` to update only that seat's `CursorState`
   (keyed by `seat.name()` or a seat->id lookup); snapshot hotspot from
   `CursorImageSurfaceData` immediately (`cursor_image.rs:7-29`; pointer.rs:393-415).
   On pointer leave/replace Smithay sends `default_named()`
   (`pointer/mod.rs:141,816`), so resetting happens per seat. Implement `CompositorHandler::destroyed`
   and/or check `surface.alive()` each frame to clear dead cursor surfaces
   (`anvil/src/winit.rs`). Handle cursor surface commits in `commit` by marking the
   owning seat's view/output damaged and triggering render (`on_commit_buffer_handler`
   requirement in `utils/wayland.rs:369`). For named icons, either (a) advertise
   `wp_cursor_shape_v1` and map `CursorIcon` to theme assets, or (b) load XCursor theme
   with `xcursor` + embedded fallback as `anvil/src/cursor.rs` does; do not expect
   Smithay to load images for `CursorIcon`.
3. **Render cursor as a per-view custom overlay.**
   For each output/view (winit local, offscreen stream, later DRM), pick the seat whose
   camera defines that view; compute pointer screen/world position through that seat's
   camera; read cursor status/hotspot for that seat; build cursor elements with
   `Kind::Cursor` (`anvil/src/drawing.rs`): `render_elements_from_surface_tree` for
   `Surface`, a `MemoryRenderBuffer`/texture element for `Named`, nothing for `Hidden`.
   Pass them as `custom_elements` to `render_output` (custom elements are drawn on top
   because damage tracker reverses order: `space/mod.rs:696-704`, `damage/mod.rs:379`).
   For offscreen/stream outputs, reuse the exact same element construction; there is no
   host cursor, so render Named/Hidden too. Use a stable element id and `Kind::Cursor`
   for damage tracking. Decide and document whether camera zoom scales cursor size (if
   it does, scale both cursor surface and hotspot by zoom*output_scale; if fixed-size
   cursor, keep cursor at output scale independent of camera zoom).
4. **Input routing and grabs.**
   Route each input source to exactly one seat context; map seat-local screen
   coordinates through that seat's camera to world coordinates (or keep pointer
   location in seat-local logical space and convert only at hit-testing/cursor
   rendering; whatever space you choose, pass pointer location and focus origin in the
   same space to `PointerHandle::motion`). Forward axis events to clients via
   `AxisFrame` + `pointer.axis` + `pointer.frame`; consider a compositor keybinding
   filter via `FilterResult::Intercept`, and decide whether gesture/pan/zoom should be
   handled by a custom `PointerGrab` (per seat) so clients still receive button/axis
   events or intentionally don't. Use event serials for `set_focus` and grabs so client
   `xdg_toplevel.move/resize` and `wl_pointer.set_cursor` checks pass. Clear focus on
   surface destroy; remember `focus_changed(None)` is not called on keyboard clear
   (`keyboard/mod.rs:1321-1363`), so update data-device focus per seat explicitly or
   use own cleanup hooks.
5. **Seat lifecycle.**
   To add a seat: `seat_state.new_wl_seat(&dh, name)` (or `new_seat(name)` for internal
   only), add capabilities, construct `SeatContext`, insert into map. To remove: stop
   routing input to it, `unset_grab`/clear focus, `remove_pointer/remove_keyboard/remove_touch`
   to notify remaining clients (`input/mod.rs:454-461,591-598,665-672`), remove its
   global with `display.remove_global::<Self>(global_id)` if advertised
   (`wayland/seat/mod.rs:210-213`), drop map entry and handles. Note `SeatState` retains
   the `Seat` in its internal `Vec` and there is no prune API, so design for a bounded
   number of seats or accept retained user data; avoid relying on `Seat` drop to remove
   globals. Also note all `wl_seat` globals are advertised to all Wayland clients
   (`new_wl_seat` creates a global), so per-client seat selection must use seat names
   or a separate client/display filtering design.
6. **Per-output rendering architecture.**
   Keep `Output`, `OutputDamageTracker`, and render target in each output/view
   (`src/backends/*`), not in `CompositorState`; use `OutputDamageTracker::from_output`
   for `Output`-backed views and `OutputDamageTracker::new(size, scale, transform)` for
   offscreen targets (`damage/mod.rs:243-289`). Use `Space::render_output` or equivalent
   `render_scene` entry with the seat camera transform and custom cursor elements; send
   frame callbacks and call `space.refresh()` each frame; update output mode/scale/
   transform on resize and `set_preferred`; advertise `OutputManagerState` if xdg-output
   is needed. Fix the current flip/size/output-selection issues before adding seats.
7. **Minimal protocol set for prototype.**
   `wl_compositor`/xdg-shell (`CompositorState`/`XdgShellState` + delegates), `wl_shm`
   (+ `ShmHandler`/`BufferHandler`), `wl_seat` (per seat with pointer/keyboard + touch
   optional), `wl_output` (per view if clients should see it), `data_device` with
   `set_data_device_focus` wired from focus changes, optional `wp_cursor_shape_v1`,
   optional `linux_dmabuf` after fixing Phase 0 GBM gating and adding `DmabufState`/
   `DmabufHandler`/`delegate_dmabuf!`. Ensure every `CompositorHandler::commit` calls
   `on_commit_buffer_handler`, every xdg toplevel destroy unmaps its window and clears
   focus/cursor, and cursor surfaces are treated as committable surfaces with damage.

## 7. Notable pitfalls / blockers

- No hard blockers from Smithay 0.7 APIs for the prototype; main gaps are compositor-side
  work: no built-in named cursor loader, no `SeatState` seat removal/pruning API, no
  cursor argument in `Space::render_output` (must use custom render elements), no
  pointer frame events from winit (call `pointer.frame` yourself after grouped events),
  and `focus_changed(None)` not fired on keyboard focus clear.
- Current scaffolding blockers to multi-seat (must be fixed or isolated):
  global `CompositorState.camera` and `grabbed_window`; hardcoded seat0 input routing;
  empty `SeatHandler::cursor_image`/`focus_changed`; no per-seat cursor/render output;
  missing xdg `toplevel_destroyed` cleanup and compositor `destroyed` cleanup; missing
  per-output damage trackers (current static hardcoded/flipped trackers and dual-output
  mapping); unconditional `/dev/dri/renderD128` GBM open; duplicate Tokio runtime;
  wildcard dependency versions; `.unwrap()`/`.expect()` in init/render/protocol paths.
