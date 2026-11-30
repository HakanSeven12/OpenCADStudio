---
summary: Sets how far the dimension line runs past the extension lines when ticks replace arrowheads.
type: Real
saved: Drawing (in the dimension style)
default: The current dimension style's value
related: DIMSTYLE, DIMOVERRIDE
---

## Notes
- Type `DIMDLE` with a value, or set it through [`SETVAR`](SETVAR-Command), to override the current dimension style for the dimensions drawn next. The override is dropped when another dimension style becomes current.
- Type `DIMDLE` with no value to see the value in effect and enter a new one.
- [`DIMSTYLE`](DIMSTYLE-Command) changes the style itself; [`DIMOVERRIDE`](DIMOVERRIDE-Command) changes dimensions already drawn.
