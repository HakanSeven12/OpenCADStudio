---
summary: Sets the angle a new hatch pattern starts with.
type: Real
saved: Not saved
default: 0
related: HATCH, HPNAME
---

## Values
An angle in degrees, kept between 0 and 360.

## Notes
- Typed alone, it asks for the new value. `SETVAR HPANG value` sets it directly.
- When you change it in [`HATCH`](HATCH-Command), the variable takes that value.
- It lasts for the current session only.
