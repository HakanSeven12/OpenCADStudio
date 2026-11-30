---
summary: Sets the colour behind dimension text when DIMTFILL is 2, as a colour index.
type: Integer
saved: Drawing (in the dimension style)
default: The current dimension style's value
related: DIMSTYLE, DIMOVERRIDE
---

## Notes
- Type `DIMTFILLCLR` with a value, or set it through [`SETVAR`](SETVAR-Command), to override the current dimension style for the dimensions drawn next. The override is dropped when another dimension style becomes current.
- Type `DIMTFILLCLR` with no value to see the value in effect and enter a new one.
- [`DIMSTYLE`](DIMSTYLE-Command) changes the style itself; [`DIMOVERRIDE`](DIMOVERRIDE-Command) changes dimensions already drawn.
