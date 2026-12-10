---
summary: Sets the default height of new text drawn with a text style that has no fixed height.
type: Real
saved: Drawing
default: 2.5
related: TEXT, MTEXT, TEXTSTYLE, SCALETEXT
---

## Values
Any number, in drawing units. With 0 or less, the last height used with the current text style is taken instead (or 2.5).

## Notes
- [`TEXT`](TEXT-Command) remembers the height you enter here.
- The text height box on the ribbon sets the same value, and [`SCALETEXT`](SCALETEXT-Command) offers it as its default height.
- The ribbon box reads a length in the drawing unit: a unit name converts (`2.5mm`), and arithmetic works (`=5/2`). When its text does not read, the box shows a red edge; put the pointer on it to see the reason.
- When the drawing units change, this height is converted with them.
