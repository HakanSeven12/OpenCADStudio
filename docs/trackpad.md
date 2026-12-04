# Trackpad

The macOS desktop app reads trackpad gestures directly: two fingers pan, a pinch
zooms. The web build and the Linux desktop build keep zooming on every scroll
delta and have no pinch; the reasons are in Implementation below.

A mouse is unaffected. The wheel zooms, the middle button pans, and Shift
together with the middle button orbits, exactly as before.

## Navigation

| Gesture | Behavior |
| --- | --- |
| Two-finger scroll | Pan the active view, both axes, the drawing following the fingers. |
| Pinch | Zoom about the cursor, at the scale of the fingers' own spread. |
| Wheel (mouse) | Zoom about the cursor. `ZOOMFACTOR` scales a notch; `ZOOMWHEEL` reverses it. |
| Middle-button drag | Pan. Shift together with the middle button orbits the model view. |
| `PAN` / `P` | Pan with the left button until Escape. |

`ZOOMFACTOR` scales what one notch does. The system variable takes 3 to 100 —
the range it has everywhere — and `SETVAR ZOOMFACTOR` accepts nothing outside
it. Options → User Preferences reaches 500 for anyone who wants a faster wheel:
the slider covers the variable's own range, the field beside it takes any value
up to that ceiling, and both show what a notch does as a percentage. A value
above 100 therefore lives only in this application's own configuration, and a
bare `SETVAR ZOOMFACTOR` still reports it.

A notch multiplies the camera distance by `0.9 ^ (ZOOMFACTOR / 60)`, so the
default 60 brings the view a tenth closer, a notch in and a notch out cancel
exactly, and no setting can drive the distance to zero or through it. A floating
viewport in MSPACE zooms its own view the same way, from a base of 0.85 — the
15% a notch has always moved a viewport.

Panning covers the same ground whichever way it starts: the active model tile,
a paper sheet, or the model view inside a floating viewport in MSPACE. A pan
dragged out of a two-finger gesture and one dragged with the middle button move
through the same code, so they agree on speed, on the tile they pan by, and on
keeping an open selection box attached to the drawing underneath.

A pinch is not affected by `ZOOMWHEEL`. The direction of a pinch is the
direction of the fingers, not a convention about a device.

On macOS a mouse with a touch surface, such as a Magic Mouse, reports gesture
phases like a trackpad does, so it pans when touchpad panning is enabled. A
smooth-scrolling wheel mouse (such as a Logitech MX Master with Logi Options+)
reports pixel deltas with no gesture or momentum phase, so it keeps zooming.

## Implementation

- `crates/ocs_ui/src/input/trackpad.rs`: the pinch and scroll-phase monitors.
  iced's winit layer converts only the window events that have an iced
  equivalent, so winit's `PinchGesture` is dropped before the app sees it, and
  scroll phases are stripped from `WheelScrolled`. Both are read straight from
  AppKit with local `NSEvent` monitors instead, installed on the main thread
  where iced builds subscriptions. The `Magnify` monitor publishes the
  magnification into a sink fed to the app through an iced subscription shaped
  like the SpaceMouse bridge (`crates/ocs_ui/src/input/spacemouse/`). The
  `ScrollWheel` monitor runs synchronously before `NSView::scrollWheel:` and
  records in an atomic whether `phase` or `momentumPhase` is active
  (`ScrollSource::Gesture` vs `ScrollSource::Wheel`). The monitor tokens are
  never released, which does not uninstall them — `removeMonitor` does.
- `src/app/update/viewport/mod.rs`: `scroll_intent` decides what a scroll delta
  means. On macOS, notched wheels (`ScrollDelta::Lines`) and smooth-scrolling
  mice (`ScrollSource::Wheel`, no gesture or momentum phase) zoom even when
  touchpad panning is enabled, while touch/trackpad gestures pan (or orbit with
  Shift) unless Ctrl is held.
  `pan_active_view` and `zoom_view_at_cursor` are the bodies shared by the mouse
  and the gestures. A pinch of `m` leaves the view exactly `1 + m` times closer:
  `pinch_zoom_steps` asks the camera for the step that applies that ratio
  (`Camera::zoom_steps_for_ratio`) instead of inverting the zoom law here, which
  is what let the two drift apart when the law stopped being a subtraction.
- `src/app/mod.rs` carries one `Message::TrackpadPinch(f32)` per gesture event.

Pixel deltas pan only where they can only mean a trackpad. The web build
receives every wheel notch as a pixel delta from the browser, so there — and on
Linux, where a smooth-scrolling mouse reports them the same way — they keep
zooming. A pinch exists nowhere else either: winit reports `PinchGesture` on
macOS and iOS only, its `PanGesture` is iOS-only, and its Wayland backend does
not bind the pointer-gesture protocol at all.

## Validation

```sh
cargo test --locked --lib scroll_intent
```

The tests cover the decision between a notch and a pixel, and the 1:1 mapping of
a pinch onto the camera — the mapping by zooming a real `Camera` and measuring
the distance it ends at, so it is checked against the camera's own zoom law and
not against a second copy of it. The gestures themselves are checked by hand: macOS
offers no way to synthesize a magnify event, so a pinch cannot be driven by a
test. Two-finger pan and pinch are exercised in model space, in a tiled view, on
a paper sheet, and inside a floating viewport in MSPACE.
