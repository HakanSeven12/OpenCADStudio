---
summary: Sets whether FILLET and CHAMFER trim the objects they join.
type: On/Off (0/1)
saved: Not saved
default: 1
related: FILLET, CHAMFER
---

## Values
| Value | Meaning |
|---|---|
| 0 | No trim: the objects stay as they are |
| 1 | Trim: the objects end at the arc or the cut |

## Notes
- The Trim option of [`FILLET`](FILLET-Command) and [`CHAMFER`](CHAMFER-Command) sets it too.
- The value is kept only for the current session.
