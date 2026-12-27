---
summary: Places a scale bar for a layout viewport, which is drawn again when the scale of the viewport changes.
related: VIEWTITLE, MVIEW, REGEN
ribbon: Annotate tab › View Labels panel
---

## Usage
1. On a layout, select the viewport. This step is skipped when the viewport is selected already or is the only one of the layout.
2. Click where the left end of the bar goes, or press Enter to put it below the viewport.

With a viewport selected, the command is also in the right-click menu.

## Options
| Option | What it does |
|---|---|
| **Imperial** (`I`) | Shows feet, or inches on a large scale. |
| **Metric** (`M`) | Shows metres, millimetres on a large scale, or kilometres on a small one. |

The unit of the drawing ([`INSUNITS`](INSUNITS-System-Variable)) decides which one is in use first.

## Notes
- A new bar is about 60 mm long on paper. It shows a round distance, so its length is a little more or less.
- When the scale of the viewport changes, the bar takes the round distance that keeps it near its length. It stays correct in a zoom inside the viewport too.
- To make the bar longer or shorter, use [`SCALE`](SCALE-Command) or the X scale in Properties. It takes the nearest round distance.
- A perspective or tilted view has no single scale, so the command places no bar for it. A bar that is already there shows `Not to scale`.
- A drawing without a unit is read in millimetres, or in inches in an imperial drawing. The command line says so.
- The bar is an ordinary block, `OCS_SCALE_BAR`, with attributes for its numbers. Other programs show it, but they do not update it. When another program changed the scale of the viewport, run [`REGEN`](REGEN-Command).
- Copies, pasted bars and erased viewports work as they do for [`VIEWTITLE`](VIEWTITLE-Command).
