---
summary: Sets the scale a new hatch pattern starts with.
type: Real
saved: Not saved
default: 1.0
related: HATCH, HPNAME
---

## Values
A positive number. Zero or a negative number is refused.

## Notes
- Typed alone, it asks for the new value. `SETVAR HPSCALE value` sets it directly.
- When you change it in [`HATCH`](HATCH-Command), the variable takes that value.
- It lasts for the current session only.
