---
summary: Sets the length CHAMFER starts with when it cuts by a length and an angle.
type: Real
saved: Not saved
default: 0.0000
related: CHAMFER, CHAMFERD, CHAMMODE
---

## Values
Any number that is zero or larger, in drawing units.

## Notes
- Used by [`CHAMFER`](CHAMFER-Command) when [`CHAMMODE`](CHAMMODE-System-Variable) is 1. The Angle option of CHAMFER sets it too.
- The value is kept only for the current session.
