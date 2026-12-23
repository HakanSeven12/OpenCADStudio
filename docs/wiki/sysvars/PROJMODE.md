---
summary: Sets the plane TRIM and EXTEND work in.
type: Integer
saved: Program settings
default: 1
related: TRIM, EXTEND
---

## Values
| Value | Meaning |
|---|---|
| 0 | Objects are trimmed and extended in the current UCS plane. |
| 1 | Same as 0: objects are read as their shape in the current UCS plane, so objects at different depths meet where they cross in that plane. |
| 2 | Objects are read as their shape in the current view, so they meet where they cross on screen. |

## Notes
- A value other than 0, 1 or 2 is refused.
- [`TRIM`](TRIM-Command) and [`EXTEND`](EXTEND-Command) read it when they start.
