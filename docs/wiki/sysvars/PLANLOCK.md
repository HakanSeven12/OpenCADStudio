---
summary: Locks the model view to the drafting plane, so that it stays a 2D plan view.
type: On/Off (0/1)
saved: Program settings
default: 0 (Off)
related: PLAN, 3DORBIT, NAVVCUBE, SPACEMOUSE
---

## Values
| Value | Meaning |
|---|---|
| 0 | Off: the model view can turn freely |
| 1 | On: the model view stays a plan view of the drafting plane |

## Notes
- Turn it on when you draw only in 2D, to stop an accidental orbit. Turning it on sets a tilted view to the plan view.
- While it is on, an orbit gesture of the mouse pans instead, the trackpad does not orbit, and a 3D mouse only pans and zooms.
- A command or a ViewCube click that tilts the view asks first: **Allow once** shows the tilted view and allows 3D until the view is back in plan view, **Unlock** turns `PLANLOCK` off. Esc keeps the plan view. [`3DORBIT`](3DORBIT-Command) asks before it starts.
- Rolling the view stays possible: it keeps the view on the drafting plane.
- The views of layout viewports are not locked.
- The lock button in the lower-right corner of the ViewCube and the "Lock the model view to the drafting plane" switch in [`OPTIONS`](OPTIONS-Command) set it too.
