# Research: Wayland multi-seat clients and Smithay 0.7 capabilities

Date: 2026-12-22
Scope: protocol and Smithay 0.7 facts for concurrent multi-seat input on one shared
toplevel; installed-client evidence; headless verification options. This is a read-only
research note and does not change implementation.

Evidence markers used below:

- **[Verified]** read directly from the local protocol XML, pinned crate source, or
  client source fetched at the installed version.
- **[Protocol-derived]** follows from the normative protocol text, but was not exercised
  against a running two-seat compositor here.
- **[Inferred / unverified]** plausible behavior or expectation that still needs a
  runtime multi-seat test; do not rely on it as an acceptance guarantee yet.

## Sources inspected

| Source | Version / location | Use |
|---|---|---|
| Wayland core protocol | `/usr/share/wayland/wayland.xml` (`wayland 1.26.0-1`) | `wl_registry`, `wl_seat`, pointer, keyboard, touch, data device |
| xdg-shell protocol | `/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml` (`wayland-protocols 1.50-1`) | toplevel move/resize/activation, popup grab |
| xdg-activation protocol | `/usr/share/wayland-protocols/staging/xdg-activation/xdg-activation-v1.xml` | token seat/serial |
| Smithay | `smithay 0.7.0` (`Cargo.toml` pins `=0.7.0`; crate source under Cargo registry) | input/seat/xdg/data-device implementation |
| wayland-server / wayland-backend | `wayland-server 0.31.11`, `wayland-backend 0.3.12` | global create/remove and registry delivery |
| foot | installed `foot 1.28.0` (`foot 1.28.0-2`); source fetched at tag `1.28.0` from `codeberg.org/dnkl/foot` (`wayland.c`, `wayland.h`, `input.c`) | Wayland-native multi-seat client |
| GTK 4 / GTK 3 | installed `gtk4 4.24.2-1`, `gtk3 3.24.52-2`; source fetched from `GNOME/gtk` tags `4.24.2` and `3.24.52` | GDK Wayland seat handling and toolkit default-seat use |
| Qt 6 | installed `qt6-base 6.12.1-1`, `qt6-wayland 6.12.1-1`; Wayland QPA client source inspected from `qt/qtbase` tag `v6.12.1` (`src/plugins/platforms/wayland/...`) | multi-seat QWaylandInputDevice behavior |
| Chromium | installed `google-chrome 159.0.8154.112-1`; source fetched from `chromium/chromium` tag `159.0.8154.112` (`ui/ozone/platform/wayland/host/...`) | Ozone Wayland single-seat behavior |
| Electron | installed `electron39 39.8.10-3`, `electron43 43.8.9-1`; source not inspected | marked unknown below |
| Tooling | `wayland-scanner`, `gcc`, `pkg-config` (`wayland-client 1.26.0`), `wayland-client 0.31.12` and `smithay-client-toolkit 0.19.2` in Cargo cache; `sway 1:1.12-4` installed | headless test plan feasibility |

The main worktree was read only. This note was authored in the temporary worktree for
branch `research/wayland-multiseat-smithay`.

---

## 1. Wayland protocol facts

### 1.1 Multiple `wl_seat` globals and runtime seat creation

- **[Verified]** A client's `wl_registry` receives a `global` event for every global
  known at `get_registry` time and further `global` events whenever globals appear
  later; `global_remove` announces removal. The protocol explicitly says globals come
  and go due to device hotplug/reconfiguration and that the registry stays up to date.
  After `global_remove`, a bound object remains valid and requests to it are ignored
  until the client destroys it (`wayland.xml:117-178`).
- **[Verified]** There is no separate "seat added" event: an added seat is simply
  another `wl_seat` global on `wl_registry.global`. A client that only enumerates globals
  during its initial roundtrip and never handles later `global` events will miss a
  runtime-added seat.
- **[Verified]** `wl_seat` is a group of keyboards/pointer/touch devices that
  "maintains a keyboard focus and a pointer focus"; each seat global has a `name`
  (v2+, sent after bind and before capabilities) that is unique among all `wl_seat`
  globals in the compositor instance and shared across clients
  (`wayland.xml:2004-2015, 2105-2127`). Capabilities are announced on bind and on every
  capability change; clients create `wl_pointer`/`wl_keyboard`/`wl_touch` with
  `get_pointer`/`get_keyboard`/`get_touch` (`wayland.xml:2028-2100`). `wl_seat.release`
  exists from v5 (`wayland.xml:2129-2136`).
- **[Verified]** `wayland-server 0.31.11` / `wayland-backend 0.3.12` implement runtime
  announcement: `DisplayHandle::create_global` stores the global and
  `Registry::create_global` calls `send_global_to_all`, which queues a
  `wl_registry.global` event to every known registry; a new registry receives all
  non-disabled globals (`wayland-backend-0.3.12/src/rs/server_impl/registry.rs`,
  `create_global`, `new_registry`, `send_all_globals_to`, `send_global_to_all`).
  `remove_global` first disables (sending `global_remove` to bound registries), and the
  `DisplayHandle` docs recommend `disable_global` for a grace period before
  `remove_global` to avoid a client binding a global at the moment it disappears
  (`wayland-server-0.31.11/src/display.rs:120-161`). Smithay `SeatState::new_wl_seat`
  calls `display.create_global::<_, _, _>(9, ...)` for every seat and has no
  `disable_global`/`remove_seat` wrapper (`smithay-0.7.0/src/input/mod.rs:168-170,
  307-337`; `src/wayland/seat/mod.rs:167-180`).
- **[Verified]** Smithay advertises `wl_seat` **version 9** (not the protocol's current
  version 11), so clients bind version ≤ 9. Consequences: protocol additions since
  v10 (notably `wl_keyboard.key_state.repeated`) are not reachable through Smithay's
  advertised seat; repeat is client-side from `repeat_info` (see §1.2). Smithay
  advertises `xdg_wm_base` v6 (`smithay-0.7.0/src/wayland/shell/xdg/mod.rs:1245-1259`,
  global creation line 1252), `wl_data_device_manager` v3
  (`src/wayland/selection/data_device/mod.rs:202-209`), and `xdg_activation_v1` v1
  (`src/wayland/xdg_activation/mod.rs:176-190`).

### 1.2 Per-seat focus, resources, serials, frames, modifiers and repeat

- **[Verified]** `wl_pointer` is a per-seat pointer object with its own focus: `enter`
  carries the surface and a serial, `leave` removes focus and must precede a new
  `enter`; `set_cursor` is only accepted with the latest `wl_pointer.enter` serial;
  motion/button/axis events are sent to the focused surface
  (`wayland.xml:2138-2300`). `wl_pointer.frame` (v5+) groups events belonging to one
  logical group; every logical group should end with a frame event, including
  enter/leave groups (`wayland.xml:2313-2350`).
- **[Verified]** `wl_keyboard` has per-object logical state: active surface, keys
  logically down, modifiers, group, defaulting to null/empty/0
  (`wayland.xml:2573-2598`). `enter` sets active surface and currently-down keys and
  must be followed by `modifiers`; `leave` resets state and must precede `enter` for
  the next focus (`wayland.xml:2614-2650`). `key` carries serial/time/key/state, may
  be `released`/`pressed` and (since v10) `repeated`; `modifiers` may be sent without
  focus and carries serial+depressed/latched/locked/group; `repeat_info` (v4+) carries
  rate and delay and is sent on keyboard creation (`wayland.xml:2652-2750`).
- **[Verified]** A surface can be focused by more than one seat: the protocol defines
  pointer/keyboard focus per seat and per `wl_pointer`/`wl_keyboard` object; there is
  no clause making surface focus exclusive across seats. The seat itself "maintains a
  keyboard focus and a pointer focus" per seat (`wayland.xml:2004-2011`), and each
  `wl_keyboard`/`wl_pointer` maintains its own focus state and events. Two different
  seats' `wl_keyboard` objects can therefore both have the same `wl_surface` as active
  surface, each with its own enter/leave serial and modifier state; likewise two
  `wl_pointer` objects can both enter it. **[Protocol-derived]** No special permission
  or protocol request is needed; the compositor simply sends focus events on each
  seat's objects.
- **[Verified]** Smithay implements this per-seat model:
  - Each Smithay `Seat` owns one `PointerHandle` and one `KeyboardHandle` (and optional
    `TouchHandle`) in `Inner` (`smithay-0.7.0/src/input/mod.rs:237-246`), and each
    `SeatState` stores all `Seat`s (`:168-170`). `add_pointer`/`add_keyboard` replace and
    broadcast capability changes to every known `wl_seat` resource
    (`:123-144, 429-461, 561-598`).
  - `PointerHandle` holds one focus, pending focus, location, grab and pressed-button
    list (`src/input/pointer/mod.rs:700-708`); each `PointerHandle` owns a
    `WlPointerHandle` with its own `last_enter` serial and list of bound `WlPointer`
    resources (`src/wayland/seat/pointer.rs:59-68`). `WlPointerHandle::enter/leave/
    motion/button/axis/frame` iterate only that seat's bound `wl_pointer` resources
    whose client matches the focused surface (`:222-233`).
  - `KbdInternal` holds per-seat focus, pressed/forwarded keys, modifier state, its
    own `Xkb` context/keymap/state, repeat values and grab flag
    (`src/input/keyboard/mod.rs:206-218, 241-269`). `WlSurface`'s `KeyboardTarget::enter/
    leave/key/modifiers` sends only to that seat keyboard's `known_kbds` for the
    surface's client (`src/wayland/seat/keyboard.rs:143-160, 167-235`). `new_kbd` sends
    keymap and (v4+) `repeat_info`, and if the seat already has focus on that client
    sends `enter`, keys and `modifiers` (`src/wayland/seat/keyboard.rs:54-89`).
  - `KeyboardInnerHandle::set_focus` leaves the old surface and enters the new one
    (via `replace` or leave/enter), sends `enter` + `modifiers`, and calls
    `SeatHandler::focus_changed(seat, Some(&surface))`; clearing focus to `None` sends
    `leave` and does **not** call `focus_changed` (`src/input/keyboard/mod.rs:1321-1368`).
    Changing focus to the same surface only updates the stored serial and emits no
    enter/leave (`:1327-1332`).
  - `KeyboardHandle::input` updates xkb state, invokes the compositor filter, then
    forwards through the active `KeyboardGrab`; modifiers are sent after the key when
    they changed (`src/input/keyboard/mod.rs:948-1043, 1265-1298`). Smithay's
    `KeyState` has only `Pressed`/`Released` (`src/backend/input/mod.rs:91-97`), so it
    cannot emit the v10 `repeated` pseudo-state. Per-seat key repeat is left to the
    client using `repeat_info` (Smithay sends `repeat_info(rate, delay)` with the
    configured rate/delay and can change it via `change_repeat_info`
    `src/wayland/seat/keyboard.rs:69-72`; `src/input/keyboard/mod.rs:1142-1157`).
- **[Verified]** Serials are uint values used by clients for grab/cursor/activation
  validation; Smithay allocates from a process-global `SERIAL_COUNTER` and callers pass
  fresh serials to `set_focus`, `motion`, `button`, `input`, etc. (repo examples:
  `src/input.rs:74, 198, 292`). The protocol does not make serials globally unique or
  map a serial to a seat; a compositor validating a seat-qualified request (e.g.
  `xdg_popup.grab(seat, serial)`, `xdg_toplevel.move(seat, serial)`) must validate the
  serial against the seat/event that produced it. Smithay `last_enter` on pointer/
  keyboard is the latest enter serial for that handle while focus remains
  (`src/wayland/seat/pointer.rs:84-93`; `src/input/keyboard/mod.rs:1159-1165`), not a
  record of button/touch serials.
- **[Verified]** Cursor image changes are per-seat through
  `SeatHandler::cursor_image(&mut self, seat, image)`; `wl_pointer.set_cursor` is
  validated against that seat pointer's latest enter serial or an active grab client
  (`smithay-0.7.0/src/wayland/seat/pointer.rs:368-431, 516-550`). Smithay also sends
  cursor image callbacks per seat; the repo already snapshots cursor per seat
  (`src/handlers/seat.rs:33-52`, `src/state.rs:62-73`).

### 1.3 Popups, grabs, toplevel move/resize and activation

- **[Verified]** `xdg_popup.grab(seat, serial)` asks for an explicit grab. The
  protocol says it must be used in response to user action with the event's serial;
  the parent must be an `xdg_toplevel` or another explicitly-grabbing popup; nested
  grabs unwind; while grabbed, the grabbing client receives pointer/touch events for
  all its surfaces as normal, and **the topmost grabbing popup always has keyboard
  focus**; denial dismisses the popup immediately. `xdg_popup.popup_done` is sent when
  dismissed; an `xdg_popup` grab after it is mapped is `invalid_grab`
  (`xdg-shell.xml:1247-1367, 1370-1430`; error enum at `1276-1278`).
- **[Verified]** `xdg_toplevel.move(seat, serial)` and `resize(seat, serial, edges)`
  must be issued in response to user action (button/key/touch), carry the seat of the
  event, and may be ignored by the server based on surface state or invalid serial.
  If triggered, the surface loses the device focus used for the move/resize; resize
  emits configure with resizing state (`xdg-shell.xml:752-830, 852-875`).
  `show_window_menu(seat, serial, x, y)` is likewise seat/serial-qualified
  (`xdg-shell.xml:731-750`). None of these requests carry a global compositor-side
  grab; the compositor must associate the serial with the named seat and install any
  per-seat pointer/keyboard grab it chooses.
- **[Verified]** `xdg_toplevel` activated state is a surface configure state, not a
  focus indicator: "Do not assume this means that the window actually has keyboard or
  pointer focus" (`xdg-shell.xml:866-871`). With multiple seats there is no per-seat
  activated state in xdg-shell; it is one bit on the surface.
- **[Verified]** `xdg_activation_v1` tokens carry optional `(serial, wl_seat)`,
  `app_id`, and originating surface; the compositor decides whether to honor
  `activate` based on token validity/recency and policy
  (`xdg-activation-v1.xml:28-67, 96-113, 132-151, 178-210`). Smithay's
  `XdgActivationState`/`XdgActivationHandler` exposes the token data (including
  `serial: Option<(Serial, WlSeat)>`) and a `request_activation` callback; it does not
  define focus policy (`smithay-0.7.0/src/wayland/xdg_activation/mod.rs:108-165,
  243-270`; `dispatch.rs:88-180`). The repo does not currently instantiate
  `XdgActivationState`.

### 1.4 Data-device focus and selection per seat

- **[Verified]** There is "one `wl_data_device` per seat" obtained via
  `wl_data_device_manager.get_data_device(seat)` (`wayland.xml:919-933, 1080-1110`).
  Selection events are sent to the client with keyboard focus for that device/seat
  (`wayland.xml:999-1050`); `start_drag` requires an active implicit grab serial on
  the seat's pointer/touch (`wayland.xml:941-985`). Thus selection/clipboard focus is
  per-seat, not a single compositor-global focus.
- **[Verified]** Smithay stores selection/focus state in `seat.user_data()` as
  `SeatData` (`smithay-0.7.0/src/wayland/selection/seat_data.rs`;
  `src/wayland/selection/data_device/mod.rs:244-255`); `get_data_device` resolves the
  `wl_seat` via `Seat::from_resource` and adds that device to the seat's device list
  (`data_device/mod.rs:464-495`). `set_data_device_focus(dh, seat, client)` updates
  only that seat; `set_selection` is accepted only when that seat's keyboard focuses a
  surface of the requesting client (`data_device/device.rs:118-146`);
  `start_drag` is accepted only if that seat's pointer/touch has a matching implicit
  grab and installs a `DnDGrab` on that seat's pointer/touch
  (`data_device/device.rs:64-116`; `data_device/dnd_grab.rs`).

---

## 2. Smithay 0.7 APIs and gaps for multi-seat input

### 2.1 Writing multiple seat resources to one client

- **[Verified]** Each `SeatState::new_wl_seat` creates a new `wl_seat` global; a client
  can bind all of them and create independent `wl_pointer`/`wl_keyboard`/`wl_touch`
  objects per seat. The global bind handler sets name (v2+) and capabilities and stores
  a weak reference in `known_seats` (`src/wayland/seat/mod.rs:341-372`);
  `Seat::from_resource` retrieves the seat from any bound `WlSeat`
  (`src/wayland/seat/mod.rs:183-208`). Each seat's `PointerHandle`/`KeyboardHandle`
  tracks only its own `WlPointer`/`WlKeyboard` resources, so writing N seats to one
  client works at Smithay's resource layer: each seat sends enter/leave/key/etc. only
  on its own resources, and all seats can target the same `WlSurface` simultaneously
  (§1.2).
- **[Verified gap]** `SeatState` has no remove/destroy API: `seats: Vec<Seat<D>>` only
  grows (`src/input/mod.rs:168-170, 307-337`). Teardown must be done by the compositor:
  clear focus, `remove_pointer`/`remove_keyboard`/`remove_touch` (which sends updated
  capabilities to all bound seats), then remove the global from the display. Smithay
  retains the `Seat`/`WlSeat` state and existing bound `wl_seat` resources until
  clients release/destroy or disconnect. `remove_global` does not remove the
  `Seat` from `SeatState::seats`. The repo's `CompositorState::remove_seat` already
  follows this manual sequence (`src/state.rs:194-212`) but calls `remove_global`
  directly, without `disable_global` grace.
- **[Verified hazard]** `PointerHandle`/`KeyboardHandle`/`TouchHandle` look up their
  owning `Seat` by scanning `SeatState::seats` and call `.unwrap()` on failure
  (`src/input/pointer/mod.rs:476-484`; `src/input/keyboard/mod.rs:1167-1175`;
  `src/input/touch/mod.rs:386-394`). If a compositor retains and uses a handle after
  `remove_*` capability, Smithay can panic. After capability teardown, drop all
  handles and do not route events through them.
- **[Verified]** `wl_seat` global version is 9; duplicate seat names are not checked by
  Smithay. Protocol requires unique names among live `wl_seat` globals, and the repo
  uses monotonic `local` / `remote-N` names (`src/state.rs:141-190`).

### 2.2 Per-seat focus callbacks and pointer/keyboard APIs

- **[Verified]** `SeatHandler` callbacks include the `Seat` reference:
  `focus_changed(&mut self, seat, focused)`, `cursor_image(&mut self, seat, image)`,
  `led_state_changed(&mut self, seat, led_state)` (`src/input/mod.rs:145-164`). The
  repo's implementation uses `focus_changed` to update data-device focus
  (`src/handlers/seat.rs:19-31`).
- **[Verified gap]** `focus_changed` is called only when keyboard focus changes to a
  surface (new focus or replacement); **clearing focus to `None` does not invoke
  `focus_changed`** (`src/input/keyboard/mod.rs:1327-1367`). The app/compositor must
  explicitly clear data-device focus and any per-seat focus bookkeeping when clearing
  keyboard focus. The repo comment in `src/handlers/seat.rs:21` already notes explicit
  bookkeeping; the actual `handle_seat_input` empty-canvas click path clears
  `ctx.keyboard_focus` but does not call `set_data_device_focus(..., None)`
  (`src/input.rs:196-209`), and `remove_window_by_surface` clears `SeatContext` focus
  without calling `keyboard.set_focus(None, serial)` (`src/state.rs:345-369`). These
  are repo wiring gaps to resolve when implementing ticket 08, not missing Smithay
  data-device APIs.
- **[Verified]** Pointer API per seat: `PointerHandle::motion(data, focus, &MotionEvent)`,
  `button`, `axis`, `frame`, `set_grab(data, grab, serial, Focus::Keep/Clear)`,
  `unset_grab`, `has_grab(serial)`, `grab_start_data`, `with_grab`,
  `current_focus/current_location`, and `set_cursor` handling
  (`src/input/pointer/mod.rs:147-225, 231-310, 444-576`). The default pointer grab is
  `DefaultGrab`, which on button press installs `ClickGrab` retaining focus until all
  buttons release (`src/input/pointer/grab.rs:212-250, 339-382`). `PointerGrab` methods
  receive `data`, `PointerInnerHandle` (bound to the seat), focus and event; grabs are
  per handle (`src/input/pointer/grab.rs:37-173`).
- **[Verified]** Keyboard API per seat: `KeyboardHandle::set_focus(data, Option<focus>,
  serial)`, `input` with compositor filter (`FilterResult::Forward`/`Intercept`),
  `input_intercept`/`input_forward`, `with_pressed_keysyms`, `modifier_state`,
  `set_modifier_state`, `change_repeat_info`, and grab methods `set_grab/unset_grab/
  has_grab/is_grabbed/grab_start_data/with_grab` (`src/input/keyboard/mod.rs:883-932,
  948-1135, 1211-1300`). `KeyboardGrab` receives `KeyboardInnerHandle` bound to the
  seat and can set/unset focus and grab (`src/input/keyboard/mod.rs:594-625,
  1195-1368`). Each seat's keyboard has independent pressed keys, modifiers, XKB state,
  and grab status (§1.2).
- **[Verified]** `PointerHandle` and `KeyboardHandle` each have exactly one active grab
  state (`GrabStatus::Active(serial, Box<dyn Grab>)`), not a per-seat global grab.
  Routing a grab to only one seat is therefore natural: install the grab on that
  seat's handle and feed only that seat's events through it; other seats' handles are
  unaffected. Grabs are dropped automatically by Smithay when the grab start surface
  is no longer alive (`KeyboardHandle::with_grab` `:299-339`; `PointerInnerHandle::
  with_grab` `src/input/pointer/mod.rs:882-918`).

### 2.3 Popup grabs in Smithay

- **[Verified]** Smithay separates popup tracking (`PopupManager`) from xdg shell
  dispatch. `PopupManager::track_popup(PopupKind)` must be called for each popup;
  `PopupManager::commit(surface)` must be called on `wl_surface.commit`; it provides
  `popups_for_surface`, `dismiss_popup`, `cleanup`, and `grab_popup(root, popup, seat,
  serial) -> Result<PopupGrab<D>, PopupGrabError>` (`src/desktop/wayland/popup/
  manager.rs:19-135, 177-210`). `GrabPopupError` covers not-topmost, parent dismissed,
  invalid grab; `grab_popup` posts `xdg_popup.invalid_grab` if the popup was already
  committed/mapped (`manager.rs:58-97`).
- **[Verified]** Popup grabs are stored per seat in `seat.user_data()` as
  `PopupGrabInner`, plus a `PopupManager` cleanup list; `PopupGrab` captures the seat's
  keyboard handle and root keyboard-focus surface, and supports nested grabs,
  `ungrab`, `current_grab`, `has_ended` (`src/desktop/wayland/popup/grab.rs:209-383`).
  Smithay provides default grab implementations `PopupKeyboardGrab`
  (`KeyboardGrab`) and `PopupPointerGrab` (`PointerGrab`) implementing the xdg-shell
  owner-events pointer restriction, dismissal on outside click, keyboard focus staying
  on the topmost popup, and restoring root focus when the grab ends
  (`src/desktop/wayland/popup/grab.rs:384-710`).
- **[Verified gap / non-automatic step]** `PopupManager::grab_popup` only validates/
  tracks the grab and returns a `PopupGrab`; it does **not** install
  `PopupKeyboardGrab`/`PopupPointerGrab` into the seat's keyboard/pointer handles.
  The compositor must call the seat keyboard's `set_grab(data, PopupKeyboardGrab::
  new(&grab), serial)` and pointer's `set_grab(data, PopupPointerGrab::new(&grab),
  serial, focus)` (or custom grabs) for that seat, plus call `ungrab`/`cleanup` when
  done. The repo currently has no `PopupManager` in state, ignores `new_popup`, and
  has a no-op `grab` handler (`src/handlers/xdg_shell.rs:45-52`; state fields
  `src/state.rs:90-110`), so no popup support exists yet.

### 2.4 xdg move/resize and activation in Smithay

- **[Verified]** `XdgShellHandler` exposes `move_request(surface, seat: wl_seat::
  WlSeat, serial)`, `resize_request(surface, seat, serial, edges)`, `show_window_menu
  (surface, seat, serial, x, y)`, `grab(surface, seat, serial)`, and
  `new_popup/reposition_request` callbacks (`src/wayland/shell/xdg/mod.rs:1091-1203`).
  The dispatch code simply converts the `wl_seat` resource/serial and calls the
  handler (`src/wayland/shell/xdg/handlers/surface/toplevel.rs:104-118`;
  `.../popup.rs:40-49`). Smithay does not validate serial ownership, lookup a seat, or
  install move/resize grabs; the compositor must resolve `WlSeat` via
  `Seat::from_resource(&seat)`, validate the serial against that seat's current
  pointer/touch button/key state, and implement per-seat move/resize lifecycle.
- **[Verified]** The repo currently implements none of these: `XdgShellHandler` has
  no `move_request`/`resize_request`/`show_window_menu` overrides, no-op `new_popup`/
  `reposition_request`/`grab` (`src/handlers/xdg_shell.rs:12-54`), and its own left
  press gesture starts a compositor `WindowMoveGrab` without forwarding client pointer
  button events (`src/input.rs:146-226`; AGENTS Known Debt line 159). Also
  `new_toplevel` always sets `State::Activated` and default size (`src/handlers/
  xdg_shell.rs:17-38`).
- **[Verified]** `XdgActivationState` is available in Smithay 0.7 as a separate protocol
  module (`src/wayland/xdg_activation/mod.rs`); it only stores/validates tokens and
  invokes `request_activation`; it does not manage focus or select a seat's focus.
  The repo does not create this global/state currently.

### 2.5 Data-device focus in Smithay

- **[Verified]** Per-seat selection focus is available as described in §1.4:
  `DataDeviceState` global v3, `set_data_device_focus(dh, seat, client)`,
  `set_data_device_selection(dh, seat, ...)`, `clear_data_device_selection(dh, seat)`,
  `request_data_device_client_selection(seat, ...)` (`data_device/mod.rs:244-380`).
  It is the compositor's responsibility to call `set_data_device_focus` on focus changes
  for each seat, including explicit clearing to `None` on focus loss; the repo's
  `SeatHandler::focus_changed` currently only does this for `Some` callback invocations
  (`src/handlers/seat.rs:19-31`).
- **[Verified]** DnD grabs are per seat and validate `seat.get_pointer().has_grab(
  serial)` / `seat.get_touch().has_grab(serial)`; they then call `pointer.set_grab` or
  `touch.set_grab` on that seat only (`data_device/device.rs:64-116`). `set_selection`
  requires that seat's keyboard focus on the requesting client
  (`data_device/device.rs:118-146`). Thus two seats focusing one client can have
  independent data devices/selections; the repo currently does not implement explicit
  per-seat clipboard policy beyond default data-device focus propagation.

### 2.6 Summary of Smithay 0.7 gaps / cautions

| Area | Smithay 0.7 fact | Compositor responsibility / implication |
|---|---|---|
| Seat global lifecycle | No `remove_seat`; `new_wl_seat` creates global v9; existing bound `WlSeat` resources survive `remove_global`; `.unwrap()` in handle→seat lookup | Manual teardown; disable/remove global with care; drop handles; unique names |
| Seat version | v9 max | No v10 repeated key state; clients repeat locally from `repeat_info` |
| Focus callback | `focus_changed` not called for `None` | Explicitly clear data-device focus and repo context focus on empty-canvas click/window destruction/seat removal |
| Per-seat resources | Fully independent pointer/keyboard/touch handles and `WlPointer`/`WlKeyboard` lists | Feed events per seat; writing N seats to one client works at framework level |
| Grabs | Per-handle `GrabStatus`; default ClickGrab; PopupGrab helpers exist | Install popup/move/resize grabs explicitly on target seat handle; validate serials against that seat |
| Popup tracking | `PopupManager` separate; `grab_popup` validates and returns `PopupGrab` but does not install grabs | Track popups on `new_popup`/commit, install default `PopupKeyboardGrab`/`PopupPointerGrab`, call `ungrab`/`cleanup`; currently absent in repo |
| Xdg move/resize/activation | Callbacks expose seat+serial; activation token data includes seat+serial; no focus policy | Resolve `WlSeat`, validate per-seat serial/grab, decide policy; currently absent/ignored in repo |
| Data device | Per-seat state and validation; global manager is only a factory | Call `set_data_device_focus` per seat and clear explicitly; DnD per-seat grab validation automatic once events forwarded |

---

## 3. Real installed client behavior with multiple `wl_seat` globals

All source claims below are **[Verified]** against the fetched source at the installed
version; runtime behavior with a live two-seat compositor is **[Inferred / unverified]**
unless noted.

### 3.1 foot 1.28.0 — strongest multi-seat target

- **[Verified]** `wayland.c` keeps a list `tll(struct seat) seats` (`wayland.h:516`)
  with one `struct seat` containing per-seat `wl_seat`, `kbd_focus`, `mouse_focus`,
  `ime_focus`, keyboard/pointer/touch state, XKB state, repeat timer, cursor surface/
  theme/scale, data device, primary selection, text input, clipboards, and pointer
  button state (`wayland.h:111-235`).
- **[Verified]** Every `wl_seat` global received is bound and appended: the
  `wl_seat` branch of `handle_global` creates a seat entry, allocates a repeat timerfd,
  creates a per-seat XKB context/compose state, adds per-seat data device/primary/
  text-input/key-bindings, and adds the seat listener (`wayland.c:1360-1416`). It
  handles `wl_seat` capability add/remove per seat (`wayland.c:296-398`) and `seat_name`
  (`:401-405`). It reacts to `global_remove` for seats, synthesizing a diagnostic
  leave if the compositor removed a seat without one, then destroys and removes the
  seat (`wayland.c:1668-1745`). There is no single-seat guard.
- **[Verified]** Focus is per seat and the input listeners use the seat's own pointer/
  keyboard object and focus fields: `keyboard_enter` sets `seat->kbd_focus` and calls
  `term_kbd_focus_in`, `keyboard_leave` validates and clears it (`input.c:702-816`);
  pointer enter/leave update `seat->mouse_focus` (`input.c:2465-2581`); key events go
  through `seat->kbd_focus` (`input.c:1590-1912`); repeat is a per-seat timerfd using
  per-seat `repeat_info` (`input.c:725-763, 2309-2324`). Data devices are created per
  seat (`wayland.c:104-121`).
- **[Inferred]** Two seats can independently focus the same foot terminal (or
  different terminals) and produce separate key/pointer streams; `foot` is the best
  Wayland-native acceptance client for concurrent multi-seat input. Caveat: its
  application-level terminal focus/selection behavior across two simultaneously
  focused terminals still needs the live two-seat test (shared text selection/caret is
  expected app-level conflict, not a protocol failure).

### 3.2 GTK 4.24.2 and GTK 3.24.52 — multi-seat-aware GDK, default-seat toolkit assumptions

- **[Verified — multi-seat plumbing]** Both GTK versions bind every `wl_seat` global
  and create one `GdkWaylandSeat` per seat:
  - GTK4 `gdkdisplay-wayland.c:591-603, 335-357` schedules `seat_added` and binds
    each `wl_seat`; `gdkseat-wayland.c:4315-4345` creates a per-seat `GdkWaylandSeat`
    with its own `GdkKeymap`, data device, primary clipboard, devices, and
    `gdk_display_add_seat`. `gdk_registry_handle_global_remove` calls remove-seat
    (`gdkdisplay-wayland.c:767-783`; `gdkseat-wayland.c:4374-4394`). `SEAT_VERSION` is
    10 (`gdkdisplay-wayland.c:119`).
  - GTK3 `gdkdisplay-wayland.c:237-261, 442-454, 568-582` and
    `gdkdevice-wayland.c:5362-5472` do the equivalent (`_gdk_wayland_device_manager_
    add_seat`/`remove_seat`; per-seat data device/primary/keymap/devices).
  - Each `GdkWaylandSeat` has its own keyboard/pointer focus fields and listeners:
    GTK4 `keyboard_focus` in `gdkseat-wayland.c:1398-1490, 1581-1600`; pointer focus
    at `:679-760`; GTK3 `keyboard_focus` and `pointer_info.focus` in
    `gdkdevice-wayland.c:1660-1752, 2042-2145`. Focus events carry `GdkSeat`/device;
    GDK itself can track two seats entering the same surface.
- **[Verified — default-seat assumption / failure modes]** `gdk_display_get_default_seat`
  returns the first seat in `display->seats` (`gtk4-src/gdk/gdkdisplay.c:205-211, 1961-1969`;
  `gtk3-src/gdk/gdkdisplay.c:138-145, 2505-2513`). Many toolkit-level paths use that
  default seat instead of the seat of the event/device:
  - GTK4 popup autohide/grab uses `gdk_display_get_default_seat`
    (`gdkpopup-wayland.c:300, 1335`); `gdk_wayland_surface_create_xdg_popup` sends
    `xdg_popup.grab` using the grab seat stored from `gdk_seat_grab`
    (`gdkpopup-wayland.c:947-1018`), but GTK popovers request their grab with the
    default seat (`gtk4-src/gtk/gtkpopover.c:731-736`; see also `gtkwindow.c` default-seat
    uses at 1870, 2312, 3912). GTK4 toplevel activation/focus/titlebar gestures also
    use default seat (`gdktoplevel-wayland.c:2204, 2353`; `gdkdisplay-wayland.c:1085-1091`);
    `gdk_wayland_toplevel_begin_move`/`begin_resize` do correctly use the passed
    `GdkDevice`'s seat and that seat's implicit-grab serial
    (`gdktoplevel-wayland.c:2080-2150`).
  - GTK3 similarly creates xdg popup grabs with the default seat in
    `gdkwindow-wayland.c:3094-3104`, uses default seat for activation/selection
    (`gdkwindow-wayland.c:3963-4004`, `gdkselection-wayland.c:521, 546, 1422`);
    begin-move/resize use `gdk_device_get_seat(device)` and the device's seat
    (`gdkwindow-wayland.c:4683-4809`). GTK3 finalize simulates capabilities 0 and leaves
    a `FIXME: destroy data_device` (`gdkdevice-wayland.c:4998-5015`); GTK4 seat finalize
    similarly has `FIXME: destroy data_device` (`gdkseat-wayland.c:4098-4108`).
  - Toolkit application state is mostly single active-window/focus-widget oriented
    (`gtkwindow.c` has a single `focus_widget` per window, not per seat; GTK4 default
    seat uses above). Two seats focusing the same GTK window should deliver events
    through each seat's GDK keyboard/pointer devices, but menu/popover grabs,
    activation tokens, clipboard/selection APIs, and titlebar gestures initiated on
    the non-default seat can target the wrong seat or fail. This is a **known risk /
    needs live verification**, especially for popup grabs; do not claim full GTK4/GTK3
    multi-seat support without testing those paths.

### 3.3 Qt 6.12.1 (`qt6-wayland` / Qt 6 Wayland QPA plugin)

- **[Verified — multi-seat input plumbing]** The Wayland QPA plugin in
  `qt/qtbase` v6.12.1 (`src/plugins/platforms/wayland/qwaylanddisplay.cpp:670-690`)
  creates a `QWaylandInputDevice` for every `wl_seat` global and appends it to
  `mInputDevices`; destruction deletes all devices (`:464`). Each input device creates
  its own `wl_seat`, pointer/keyboard/touch handlers, data device, primary selection,
  text-input objects and tablet seat (`qwaylandinputdevice.cpp:350-402, 404-452`).
  Pointer and keyboard focus are stored per `QWaylandInputDevice::Pointer/Keyboard`
  (`qwaylandinputdevice.cpp:689-780, 1286-1460`), so different seats can focus the
  same or different windows at that layer.
- **[Verified — single active-window/last-input state and hotplug gap]**
  - `QWaylandDisplay` has one `mLastKeyboardFocus` window and one `mLastInputDevice`
    (`qwaylanddisplay.cpp:995-1000, 1037-1055`); keyboard enter/leave changes one
    global active window (`handleKeyboardFocusChanged`), and pointer/keyboard enter
    updates `lastInputDevice`. `QWaylandWindow::startSystemMove`/`startSystemResize`
    uses `display()->lastInputDevice()` rather than the initiating event's device
    (`qwaylandwindow.cpp:1842-1859`); with two seats racing, move/resize could use the
    wrong seat/serial. Popup/window active state is also app-global (expected
    single-active-window toolkit behavior), though per-seat keyboard event routing uses
    each device's focus (`qwaylandinputdevice.cpp:1350-1410`).
  - `registry_global_remove` handles output/text-input/primary/data-control globals
    but has **no `wl_seat` branch** (`qwaylanddisplay.cpp:866-936`); removing a seat
    relies on server capabilities becoming 0 (`seat_capabilities` resets pointer/
    keyboard/touch, `qwaylandinputdevice.cpp:404-452`) and leaves the
    `QWaylandInputDevice` in `mInputDevices` until display teardown. A later newly
    announced seat does create a new device via `registry_global`.
- **[Inferred]** Basic toplevel pointer/keyboard delivery from a second seat is
  plausible; app-global active window, default/last-input device used for
  move/resize/popups, and lack of seat destruction cleanup are real compatibility
  caveats.

### 3.4 Chromium 159.0.8154.112 and Electron

- **[Verified — Chromium is single-seat only]** `WaylandSeat::Instantiate` returns
  immediately if `connection->seat_` is already set:
  `if (connection->seat_ || !wl::CanBind(...)) return;`
  (`ui/ozone/platform/wayland/host/wayland_seat.cc:26-49`). `WaylandConnection` owns a
  single `std::unique_ptr<WaylandSeat> seat_` (`wayland_connection.h:464`), initializes
  only one seat, and `WaylandConnection::OnGlobalRemove` only notifies the output
  manager (plus `wl_fixes.ack_global_remove`) — it has no seat removal path
  (`wayland_connection.cc:588-606`). Thus Chromium binds the first `wl_seat` global,
  ignores all additional seats, ignores `wl_seat` global removal, and cannot receive
  a second seat's independent event stream. Its seat `name` handler is
  `NOTIMPLEMENTED_LOG_ONCE()` (`wayland_seat.cc:102-106`). Runtime addition works
  only in the limited sense that if no seat existed at startup and a seat global later
  appears, it will bind it if `seat_` is still null; a second seat is ignored.
- **[Inferred / not separately verified]** Electron 39/43 uses Chromium/Ozone; it is
  very likely subject to the same single-seat Ozone code, but Electron source was not
  inspected here. Treat Electron as unsupported for independent second-seat input
  until directly tested; if Electron's browser process exposes Ozone Wayland, the
  same `connection->seat_` guard applies.

### 3.5 Other clients / absent tools

- **Firefox**: not installed locally (no `firefox` binary). Its Linux Wayland backend
  uses GTK/GDK for top-level windows/input, so it inherits GDK's multi-seat-plumbing
  plus default-seat toolkit caveats above, but this is **not verified** in source or at
  runtime. Mark unknown/conditional.
- **Alacritty**: not installed locally; current Alacritty uses winit Wayland. Winit's
  Wayland backend behavior with multiple `wl_seat` globals was not inspected. Mark
  unknown.
- **weston-terminal**: not installed locally (`weston` not found); mark unknown.
- **WebKitGTK / GTK demos / Qt demo apps**: libraries are installed (`webkit2gtk-4.1
  2.54.3`, Qt 6.12.1, GTK 3/4), but no two-seat runtime test was run. They inherit the
  underlying toolkit's behavior (`Qt`/`GTK` sections above); mark unverified.
- **Electron**: versions installed (`electron39 39.8.10`, `electron43 43.8.9`), no
  source inspection; see §3.4.

### 3.6 Recommended realistic acceptance matrix

| Tier | Client | What to require | Evidence / status |
|---|---|---|---|
| Primary multi-seat acceptance | **foot 1.28.0** | Two seats bind; both pointers/keyboards can focus same terminal and independently type/click/scroll; per-seat cursor; remove second seat without disturbing first; seat added after startup binds and works | Source verified multi-seat-native; live two-seat run still required |
| Toolkit basic acceptance | **GTK 4** (e.g. a minimal GTK4 app / `gtk4-demo`-type app) and/or **Qt 6** app | Both seats basic pointer/keyboard events to toplevel; independent focus per seat; no protocol errors | GDK/Qt source multi-seat plumbing verified; app-global active window/default-seat caveats; popup/menu/move-resize tests likely fail or need explicit limitation |
| Secondary/conditional | **GTK 3**, WebKitGTK app | Same basic toplevel matrix, expect default-seat popup/selection limitations | Source composite verified (GTK3/4) / runtime unverified |
| Protocol/raw test client | minimal custom client (two seats, one toplevel, log events) | Assert exact protocol: per-seat `wl_keyboard.enter`/`leave`/`key`/`modifiers`, per-seat pointer `enter`/`leave`/`motion`/`button`/`frame`, serials, capability and `global_remove` handling | Recommended to add/run as deterministic acceptance harness |
| Documented unsupported (no merging) | **Chromium 159 / Electron** (if Ozone Wayland) | Verify it ignores second seat; expect only first-seat input. Do not silently merge/proxy seats for these clients; document single-seat limitation | Chromium exact source verified single-seat; Electron inferred unverified |
| Hotplug negative/positive | raw client + foot | Add second seat after client startup; verify registry global + bind + input; remove it; verify registry global_remove/caps 0; Chrome should ignore second and fail this test by design | Protocol/hotplug facts verified; runtime plan |

---

## 4. Practical headless testing approaches for a two-seat client

### 4.1 Existing deterministic unit coverage

- **[Verified]** The repo already has state-level seat tests using `Display::new`
  and synthetic `SeatInputEvent`s:
  `two_seats_have_independent_pointer_camera_and_lifecycle` and
  `out_of_viewport_pointer_is_ignored` in `src/input.rs:346-457`. They prove camera/
  pointer/grab/lifecycle independence without a Wayland client or GPU, but do not
  exercise wire resources (`wl_seat`, `wl_pointer`, `wl_keyboard`, registry hotplug).
  Extend this style with a real client integration test or a headless harness around
  `Display<CompositorState>`.

### 4.2 Headless Smithay `Display` + raw two-seat client (recommended deterministic test)

- **[Verified feasibility]** Tooling is installed locally: `wayland-scanner`, `gcc`,
  `pkg-config` with `wayland-client` 1.26.0 (`pkg-config --cflags --libs wayland-client`
  returns `-lwayland-client -lm`), plus xdg-shell XML at
  `/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml`; Rust crates
  `wayland-client 0.31.12` and `smithay-client-toolkit 0.19.2` are in the local Cargo
  cache. The repo already demonstrates the socket/server pattern in
  `src/backends/winit.rs:118-125` (`ListeningSocketSource` + `DisplayHandle::
  insert_client`), without needing winit/GL if driven by a calloop loop around
  `Display<CompositorState>`.
- **Test client behavior**:
  1. Connect to the compositor socket and call `wl_display.get_registry`; install a
     registry listener that does not stop after the first `wl_seat`. Bind **all**
     `wl_seat` globals (and log global interface/name/version and `global_remove`).
  2. For each bound seat, call `get_pointer` and `get_keyboard` (and optionally
     `get_touch` if advertised); keep object IDs tagged by seat name/index.
  3. Map one `xdg_toplevel`/`xdg_surface` (single toplevel shared by both seats) and
     draw a trivial SHM buffer; wait for initial configure/ack.
  4. Log every `wl_pointer` and `wl_keyboard` event with seat tag, object ID, serial,
     surface, coordinates/button/key/state, modifiers, frame; also log `set_cursor`
     calls and any protocol errors.
- **Driver**: a headless integration test (or test-only binary) creates
  `Display<CompositorState>`, accepts the raw client, maps its toplevel, then calls
  `handle_seat_input` for seat A and seat B in a scripted sequence (or injects
  `SeatInputEvent`s from a test channel) while running the calloop dispatch/flush.
  This avoids a GPU and real input backend and lets assertions run on both sides.
  Assertions:
  - Both seats' `wl_keyboard` objects receive independent `enter` on the same
    surface (two different `WlKeyboard` object IDs), with no duplicate enter on the
    same keyboard object without leave; modifiers follow enter; per-seat keys/modifiers
    reflect only that seat's input.
  - Both seats' `wl_pointer` objects can independently enter/move/button/leave the same
    surface; frame events are grouped per pointer object; per-seat `set_cursor` serial
    is accepted against that seat's enter serial (and wrong-seat serial ignored).
  - Pointer/keyboard serials and timestamps are fresh/monotonic per seat; clearing
    seat A focus does not clear seat B focus; raising/moving window does not change
    unrelated seat focus.
  - Runtime seat creation after client startup produces `wl_registry.global` (flush
    required) and a new bindable seat; removing that seat produces `global_remove`,
    `wl_seat.capabilities(0)`/caps update, and no panic; seat A continues unaffected.
  - Optionally test popups once implemented: seat B requests `xdg_popup.grab(B,
    serial_B)`; topmost popup gets keyboard focus on seat B's keyboard only; clicking
    outside from seat B dismisses; seat A keyboard focus/modifiers remain unchanged.
- **Wire cross-check**: run client with `WAYLAND_DEBUG=1` (libwayland logs each
  request/event) to confirm object-ID-to-seat mapping and detect duplicate/missing
  enter/leave/frame or protocol errors.

### 4.3 Real-client headless smoke

- **[Verified environment caveats]** The `aethel-wm` winit backend requires a host
  Wayland or X11 compositor (`src/main.rs:55-61`; in this environment
  `WAYLAND_DISPLAY=wayland-1`, `DISPLAY=:0` exist, but that is a host-specific
  manual setup, not a CI guarantee). For automated headless live-client runs, drive
  `Display<CompositorState>` directly (no winit/GL) as in §4.2; or use an installed
  nested host such as `sway 1:1.12-4` with a headless wlroots backend (not exercised
  in this research) plus `XDG_RUNTIME_DIR`/`WAYLAND_DISPLAY` isolation.
- Run `WAYLAND_DISPLAY=<compositor-socket> foot --...` (or a minimal GTK/Qt app) with
  `WAYLAND_DEBUG=1`; use synthetic `SeatInputEvent` injection or, for live winit, the
  local seat plus a remote stream seat injected through the streaming input bridge.
  Check foot logs for the expected per-seat events and no `seat`/`leave` warnings
  (foot warns if a compositor removes a seat without leave: `wayland.c:1711-1734`).
- For Chromium/Electron single-seat expectation, launch with
  `WAYLAND_DEBUG=1` and verify only one `wl_seat` bind occurs on a two-seat compositor;
  this is a negative/compatibility check, not a failure of the compositor.

### 4.4 Specific acceptance checks for ticket 08

1. **Concurrent same-toplevel**: seat A and B both focus same window; hold A key while
   B moves pointer/presses button; assert both streams and per-seat modifiers; release
   B seat and assert A remains focused with no disturbed state.
2. **Per-seat focus/raise isolation**: seat A clicks window W (focus/raise only A);
   seat B clicks empty canvas (clears only B); assert A keyboard focus/camera/pointer
   unaffected and vice versa.
3. **Hotplug**: client starts with one seat; add second seat; client binds and receives
   input; remove second seat; first seat unaffected; repeat with client that ignores
   second seat (Chrome) to document limitation.
4. **Cursor / set_cursor**: each seat's client cursor surface / serial accepted
   independently; cursor image commits only dirty the owning seat's output.
5. **Popup / move-resize hooks**: test with foot/GTK/Qt menu or move/resize once wired;
   verify grab routing only on requesting seat and dismissal cleanup on destroyed
   surfaces.

---

## 5. Facts to record for grilling ticket 08

- Wayland's model is genuinely per-seat: multiple `wl_seat` globals bind
  independently, runtime seats arrive via `wl_registry.global`, and each seat's
  pointer/keyboard object has independent focus/logical state (including serials,
  modifiers, repeat info, cursor validation). Nothing in the protocol forbids two
  seats from focusing the same `wl_surface`; per-seat semantics are the compositor's
  responsibility. (`wayland.xml` §1.1-1.2)
- `wl_data_device` is per seat; selection/keyboard focus is per seat and DnD implicit
  grabs are per seat. Smithay has per-seat data-device state; focus clearing must be
  explicit because Smithay does not fire `focus_changed(None)` (`smithay` §1.4/2.5).
- Smithay 0.7 provides the per-seat primitives: independent `Seat`/`PointerHandle`/
  `KeyboardHandle`, per-seat `WlPointer`/`WlKeyboard` resource forwarding, per-handle
  grabs, `PopupManager`/`PopupGrab` plus default `PopupKeyboardGrab`/
  `PopupPointerGrab`, xdg move/resize/activation callbacks with `WlSeat`+`Serial`
  arguments, and per-seat data-device APIs. Composition work remains: explicit teardown
  (no `SeatState::remove_seat`), explicit focus-clear bookkeeping, serial→seat
  validation for xdg requests, installing popup/move/resize grabs on the right seat,
  and popup tracking/rendering currently absent in the repo. Seat global version is 9
  (no v10 repeated key state; client-side repeat via `repeat_info`).
- Client reality is mixed, not monolithic:
  - **foot 1.28.0** is the primary multi-seat-capable acceptance target (per-seat
    lists, focus, data devices, repeat timers, global_remove cleanup verified in
    source).
  - **Qt 6.12.1** tracks all seats and per-seat device focus, but has one
    active-window/last-input-device model, uses last input device for
    move/resize (`startSystemMove`/`Resize`), and does not remove input devices on
    `wl_seat` `global_remove` (source verified).
  - **GTK 4.24.2 / GTK 3.24.52** enumerate and track all seats in GDK, but many
    toolkit-level actions (popup grabs/autohide, activation, titlebar gestures,
    clipboard paths) use `gdk_display_get_default_seat` = first seat; expect basic
    toplevel input plausible, popup/menu/activation on non-default seats problematic
    (source verified; runtime unverified).
  - **Chromium 159.0.8154.112** explicitly binds only one `wl_seat` and ignores
    subsequent seats and seat removal (`WaylandSeat::Instantiate` `connection->seat_`
    guard; `OnGlobalRemove` only outputs) — single-seat-only; Electron 39/43 likely
    same Ozone stack but source not inspected. Do not merge/proxy seats for these;
    document unsupported.
  - Firefox/alacritty/weston-terminal/WebKitGTK not locally verified for multi-seat;
    mark unknown rather than assuming.
- Testing should use a real two-seat wire client (wayland-scanner/C or wayland-client
  crate, binding every `wl_seat`, one toplevel) driven by synthetic
  `handle_seat_input` in a headless Smithay `Display` harness; verify per-seat
  enter/leave/key/modifiers/button/axis/frame/serials, `set_cursor` isolation, runtime
  `global`/`global_remove` hotplug, and same-window concurrency. Supplement with foot
  live smoke under a nested host; use Chromium as negative single-seat compatibility
  case.
- Design constraints for ticket 08 that follow: never key focus/grab/camera/cursor/
  data-device state by "the seat"; always carry `SeatId`/`Seat` into every path;
  ignore/clear stale seat handles on teardown and window destruction; keep per-seat
  serial ownership for xdg popup/move/resize and activation; activated state in
  xdg-shell is a single surface property and cannot represent per-seat activation, so
  define compositor policy explicitly; popup grabs must be installed on the requesting
  seat only and cleaned up when popups/surfaces/seat die.
