---
summary: Fills enclosed areas or selected closed objects with a hatch pattern, a solid fill or a gradient.
related: GRADIENT, HATCHEDIT, BOUNDARY, HATCHTOBACK, HPNAME, HPSCALE, HPANG
ribbon: Draw tab › Draw panel
---

## Usage
1. Pick internal point or [Select objects/Draw/Undo/seTtings]: click inside each area you want to fill. The boundary is found from the objects around the point.
2. Pick more areas, or type an option.
3. Press Enter to accept and create the hatch.

The Hatch settings panel opens at the top left of the drawing area while the command runs. Use it to choose the pattern, angle, scale, colors and the other settings below.

## Options
| Option | What it does |
|---|---|
| **Select objects** (`S`) | Pick closed objects to fill instead of clicking inside areas. |
| **picK internal point** (`K`) | Go back to clicking inside areas. |
| **Draw** (`D`) | Draw the boundary yourself, point by point (see below). |
| **remove Boundaries** (`B`) | Once an area is picked: click near a boundary to take it away. An island goes alone, so the area under it is filled; the outer boundary takes its whole area with it. Enter goes back to picking. |
| **Undo** (`U`) | Removes the last area you added. |
| **seTtings** (`T`) | Shows the Hatch settings panel. |
| **Accept** (Enter) | Creates the hatch from the areas picked so far. |

### Drawing the boundary
After **Draw**, the prompt is "Specify start point or [picK internal point/Select objects/Rectangle/Circle/Mode/seTtings]".

| Option | What it does |
|---|---|
| **Rectangle** (`R`) | Draws a rectangular boundary, with the usual rectangle prompts. |
| **Circle** (`C`) | Draws a circular boundary, with the usual circle prompts. |
| **Mode** (`M`) | Choose **Area** (fill a closed outline) or **Path** (fill a band along a drawn path). |
| **ALignment** (`AL`) | Path mode only: places the band at the **Center**, **Inside** or **Outside** of the path. |
| **Width** (`W`) | Path mode only: sets the band width. |
| **Arc** (`A`) | Switches to arc segments. In arc mode, **Line** (`L`) switches back to straight segments. |
| **Length** (`L`) | Straight segments only: adds a segment of a typed length. |
| **Close** (`C`) | Closes the outline once it has at least three points. |
| **Undo** (`U`) | Removes the last point. |
| **Exit** (Enter) | Finishes the drawn boundary. |

## Hatch settings panel
- **Type**: pattern, solid, gradient or user defined, with **Pattern**, **Angle**, **Scale**, **Spacing** and **Double** where they apply.
- **Colors**: **Color** and **Background**, or **Color 1** and **Color 2** for a gradient, each beside a square of the color. Until you choose another, **Color** shows the current color of the drawing, such as ByLayer. **Transparency** is a slider and a number.
- **Layer**. With **Use current**, the hatch goes on the layer of [`HATCHLAYER`](HATCHLAYER-System-Variable) or [`HPLAYER`](HPLAYER-System-Variable), or on the current layer when neither names one.
- **Origin X** and **Origin Y** for the pattern origin.
- **Boundaries**: pick internal points, select objects or draw a boundary; **Remove boundaries** (as the option above); **Keep boundaries**.
- **Islands**: Normal, Outer or Ignore.
- **Associative**, **Annotative**, **Create separate hatches**, **Gap tolerance** and **Draw order**.

### Typed values
- **Spacing**, **Origin X**, **Origin Y** and **Gap tolerance** are in the drawing unit. A unit name converts (`2cm`), and arithmetic works (`=5/2`).
- **Scale** takes arithmetic (`=3/2`), but not a unit name. **Transparency** is a whole number from 0 to 90.
- **Angle** is in degrees, whatever the angle unit of the drawing. A unit name converts (`50g`).
- When the text in a box does not read, the box shows a red edge, and the hatch keeps its last good value. Put the pointer on the box to see the reason.

## Notes
- If objects are selected when you start, the command starts in Select objects mode. If one of them is a hatch, the new hatch takes its settings.
- The command remembers the boundary method and draw mode you used last.
- Only objects visible on screen are used to find boundaries.
- [`HPDLGMODE`](HPDLGMODE-System-Variable) controls whether the settings panel opens by itself. [`HPASSOC`](HPASSOC-System-Variable) sets whether new hatches are associative, [`HPGAPTOL`](HPGAPTOL-System-Variable) sets the largest gap a boundary may bridge, and [`HPNAME`](HPNAME-System-Variable) holds the default pattern, with [`HPSCALE`](HPSCALE-System-Variable) and [`HPANG`](HPANG-System-Variable) its default scale and angle.
- The pattern file is metric. In a drawing whose MEASUREMENT is 0 (imperial), a pattern is used at its size in inches, 1/25.4 of its metric size: ANSI31 lines are 1/8" apart at scale 1. The ISO patterns (ISO02W100 to ISO15W100) keep their millimetre size. A pattern from your own `.pat` file keeps its size in every drawing. A new drawing is metric (MEASUREMENT 1).
- The default path width in angle brackets, and the width in the settings line, use the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)).
