---
summary: Sets how a press on empty space or on an object starts a selection window.
type: Integer (bit sum, 0–7)
saved: Program settings
default: 5
related: PICKADD, PICKDRAG, PICKFIRST
---

## Values
Add the values of the behaviours you want.

| Value | Meaning |
|---|---|
| 1 | A click on empty space starts a selection window (implied windowing). |
| 2 | Pressing on an object and dragging starts a window too. |
| 4 | Pressing and dragging draws a lasso instead of a rectangle. |

## Notes
- The three switches are in [`OPTIONS`](OPTIONS-Command), Selection.
