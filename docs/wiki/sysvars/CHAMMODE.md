---
summary: Sets how CHAMFER measures the cut.
type: Integer
saved: Not saved
default: 0
related: CHAMFER, CHAMFERA, CHAMFERB, CHAMFERC, CHAMFERD
---

## Values
| Value | Meaning |
|---|---|
| 0 | Two distances: CHAMFERA and CHAMFERB |
| 1 | A length and an angle: CHAMFERC and CHAMFERD |

## Notes
- Used by [`CHAMFER`](CHAMFER-Command).
- The value is kept only for the current session.
