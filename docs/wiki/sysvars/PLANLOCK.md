---
summary: Locks the model view to the drafting plane, so that it stays a 2D plan view.
type: On/Off (0/1)
saved: Not saved
default: 0 (Off), or the option "Open drawings with the 2D lock on"
related: PLAN, 3DORBIT, NAVVCUBE, SPACEMOUSE
---

## Values
| Value | Meaning |
|---|---|
| 0 | Off: the model view can turn freely |
| 1 | On: the model view stays a plan view of the drafting plane |

## Notes
- **Model space only.** The lock does nothing on a paper sheet or inside a layout viewport: there you can turn the view of the viewport as without the lock, and the ViewCube shows no lock button.
- Each open drawing has its own lock. A change affects only the current drawing.
- In a split model view, each view has its own lock. A change affects only the active view: the one under the cursor, which shows the ViewCube. A new view starts with the lock of the view that you split.
- Turn it on when you draw only in 2D, to stop an accidental orbit. Turning it on sets a tilted view to the plan view.
- While it is on, an orbit gesture of the mouse pans instead, the trackpad does not orbit, and a 3D mouse only pans and zooms. Picking **3D** for the 3D mouse turns `PLANLOCK` off.
- A command or a ViewCube click that tilts the view asks first: **Allow once** shows the tilted view and allows 3D until the view is back in plan view, **Unlock** turns `PLANLOCK` off. Esc keeps the plan view. [`3DORBIT`](3DORBIT-Command) asks before it starts.
- Rolling the view stays possible: it keeps the view on the drafting plane.
- The lock button in the lower-right corner of the ViewCube, in model space, sets it too.
- To start with the lock on, turn on "Open drawings with the 2D lock on" in [`OPTIONS`](OPTIONS-Command). It applies to drawings that you open after that.
