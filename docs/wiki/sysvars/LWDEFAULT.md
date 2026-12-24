---
summary: Sets the width of the Default lineweight.
type: Integer
saved: Program settings
default: 25 (0.25 mm)
related: LWDISPLAY, CELWEIGHT, LAYER, PLOT
---

## Values
The width in hundredths of a millimetre, one of the standard lineweights: 0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211.

## Notes
- Type `LWDEFAULT` or use [`SETVAR`](SETVAR-Command). A value that is not a standard lineweight is refused.
- It is the width of objects and layers whose lineweight is Default, in every open drawing, in plots and in PDF, SVG and DWF output.
- 0 plots the thinnest line the output has.
- A plot style with a lineweight of its own still decides the plotted width.
