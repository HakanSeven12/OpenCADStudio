---
summary: Sets what the angles of polar tracking are measured from.
type: Integer
saved: Program settings
default: 0
related: POLARANG, POLAR, DSETTINGS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Absolute: from the X axis of the UCS. |
| 1 | Relative: from the direction of the segment just drawn. After an arc, that is the direction the arc ends in. |

## Notes
- **Polar angle measurement** on the **Polar Tracking** page of the Drafting Settings dialog sets the same.
- The relative angles work in [`LINE`](LINE-Command), [`PLINE`](PLINE-Command), [`3DPOLY`](3DPOLY-Command) and [`MLINE`](MLINE-Command). The first segment is measured from the UCS.
- The paths of object snap tracking stay absolute.
