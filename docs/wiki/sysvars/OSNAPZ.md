---
summary: Controls whether object snaps use the Z value of the snapped object or the current elevation.
type: Integer (0–2)
saved: Program settings
default: 0 (Off)
related: OSMODE, ELEVATION
---

## Values
| Value | Meaning |
|---|---|
| 0 | A snapped point keeps the Z value of the object it snaps to. |
| 1 | A snapped point is placed on the current UCS plane at the current elevation ([`ELEVATION`](ELEVATION-System-Variable)). |
| 2 | As 1 while the view looks straight down on the current UCS, as 0 in any other view. |

## Notes
- A value other than 0, 1 or 2 is refused.
