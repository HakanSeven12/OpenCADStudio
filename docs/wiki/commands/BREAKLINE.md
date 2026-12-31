---
summary: Draws a straight line with a break symbol in it, for a wall, slab or pipe that goes on beyond the drawing.
related: PLINE, BREAK, LINETYPE
---

## Usage
1. Specify the first point.
2. Specify the second point.
3. Specify where the break symbol goes, or press Enter for the middle. A click beside the line puts it at the nearest point of the line.

The result is one polyline. It runs a little past both points.

## Options
| Option | What it does |
|---|---|
| **Size** (`S`) | The length of the zigzag along the line. |
| **Extension** (`E`) | How far the line runs past the two points. |

## Notes
- Size and Extension start from the current dimension style: twice its text height, and its extension beyond the dimension line. A value you type is kept until you close the program.
- When the line is shorter than the symbol, the symbol is made as long as the line.
