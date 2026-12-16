---
summary: Sets the angle of the jog in jogged radius dimensions.
type: Real
saved: Drawing (in the dimension style)
default: The current dimension style's value
related: DIMSTYLE, DIMOVERRIDE
---

## Values
An angle in degrees, from 5 to 90, whatever the drawing's angle unit. Arithmetic works (`=90/2`), and an angle unit name converts (`50g` is 45).

## Notes
- Type `DIMJOGANG` with a value, or set it through [`SETVAR`](SETVAR-Command), to override the current dimension style for the dimensions drawn next. The override is dropped when another dimension style becomes current.
- Type `DIMJOGANG` with no value to see the value in effect and enter a new one.
- [`DIMSTYLE`](DIMSTYLE-Command) changes the style itself; [`DIMOVERRIDE`](DIMOVERRIDE-Command) changes dimensions already drawn.
