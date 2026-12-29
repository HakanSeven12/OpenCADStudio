---
summary: Locks the toolbars, so they cannot be moved.
type: Bitcode (-15 to 15)
saved: Program settings
default: 0 (nothing locked)
related: TOOLBAR, TOOLBUTTONSIZE
---

## Values
| Value | Meaning |
|---|---|
| 0 | Nothing is locked. |
| 1 | Docked toolbars are locked. |
| 2 | Docked windows are locked (kept for compatibility). |
| 4 | Floating toolbars are locked. |
| 8 | Floating windows are locked (kept for compatibility). |

Add the values to lock more than one kind, for example 5 for all toolbars. A negative value suspends the lock and keeps the setting.

## Notes
- Hold Ctrl to move a locked toolbar anyway.
- While docked toolbars are locked, a dragged toolbar does not dock.
- The toolbars' right-click menu has Lock toolbars, and the status bar shows a lock while LOCKUI is on. Click it to unlock.
