---
summary: Sets the angle CHAMFER starts with when it cuts by a length and an angle.
type: Real
saved: Not saved
default: 0
related: CHAMFER, CHAMFERC, CHAMMODE
---

## Values
An angle from 0 up to 180, in degrees. A LISP routine reads and sets it in radians.

## Notes
- Used by [`CHAMFER`](CHAMFER-Command) when [`CHAMMODE`](CHAMMODE-System-Variable) is 1. The Angle option of CHAMFER sets it too.
- The value is kept only for the current session.
