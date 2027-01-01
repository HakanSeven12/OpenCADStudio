---
summary: Creates a multiline text object in a text box, with paragraphs, columns and rich formatting.
related: TEXT, TEXTEDIT, STYLE, TXT2MTXT
ribbon: Annotate tab › Text panel; Home tab › Annotation panel
---

## Usage
1. The command line shows the current text style, text height and whether the style is annotative.
2. Specify the first corner of the text box.
3. Specify the opposite corner, or type an option.
4. The text editor opens in the box. Type your text there.

## Options
At the opposite-corner prompt:

| Option | What it does |
|---|---|
| **Height** (`HEIGHT`) | Sets the text height. |
| **Justify** (`JUSTIFY`) | Where the text attaches to the box: TL, TC, TR, ML, MC, MR, BL, BC or BR. |
| **Line spacing** (`LINESPACING`) | Choose **At least** (`A`) or **Exactly** (`E`), then a spacing factor (0.25x to 4x, typed like `1.5x`) or a distance. |
| **Rotation** (`ROTATION`) | Sets the rotation angle of the text. |
| **Style** (`STYLE`) | Sets the text style. `?` lists the styles. |
| **Width** (`WIDTH`) | Type the box width instead of picking the opposite corner. The editor opens at once, and the box grows with the text. |
| **Columns** (`COLUMNS`) | **Dynamic** (`D`): column width, gutter and height, with columns added as text flows. **Static** (`S`): total width, number of columns, gutter and height. **No columns** (`N`) turns columns off. |

## Notes
- `-MTEXT` asks for the same box and options, then reads the text on the command line, one line after the other. An empty line ends the text. Scripts use this form; in LISP, `(command "MTEXT" ...)` uses it too, unless `(initdia 1)` was called before.
- The default height comes from the current text style. With an annotative style, the height is scaled by the current annotation scale.
- After an option you return to the corner prompt, so you can set several options before you pick the box.

- Justification can also be chosen in the text editor. The box stays where you drew it and the text goes to its place in it: over a cell of a title block, **Middle Center** puts the text in the middle of the cell.

### Typed values in the text editor
- The **height**, the **box width**, the column **height**, **width** and **gutter**, and the distances of the **Paragraph** window (tab stops, indents, spacing, and an exact or at-least line spacing) are lengths in the drawing unit. A unit name converts (`25cm` in a metre drawing), and arithmetic works (`=3/2`).
- The **width factor**, **tracking**, **line spacing factor**, **border offset factor** and the **stack size** are numbers: arithmetic works, a unit name does not. A multiple line spacing may end in `x` (`1.5x`).
- The **oblique angle** and the **rotation** are in degrees, whatever angle unit the drawing shows. A unit name converts (`50g` is 45°).
- The column **count** and the **highlight colour** channels are whole numbers.
- The indents and the spacing in the **Paragraph** menu are in text heights: they are numbers, not lengths.
- When the text in a box does not read, the box shows a red edge. Put the pointer on the box to see the reason.
- The defaults in angle brackets use the drawing's units: the heights and widths use the length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)), the rotation uses the angle format ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)), and the line spacing factor is a decimal number with [`LUPREC`](LUPREC-System-Variable) places.
- The height in the settings line uses the same length format.
