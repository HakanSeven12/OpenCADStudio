---
summary: Creates layout viewports on a paper space sheet: rectangular, polygonal, from an object, fitted to the sheet, from a named view, or from an area picked in model space.
related: VPCLIP, MVSETUP, VPORTS, MSPACE, PSPACE, VPSCALE
ribbon: Layout tab › Layout Viewports panel
---

## Usage
1. Switch to a layout tab. From model space, see [From model space](#from-model-space).
2. Specify corner of viewport, or type an option.
3. Specify opposite corner. The rectangular viewport is created.

## From model space
1. Run `MVIEW` in model space and pick two corners around the area to show.
2. With several layouts, type or choose the layout name. Enter takes the first one.
3. The layout opens with the viewport's outline at the cursor, at the largest scale of the list that fits the printable area. To use another scale, choose it from the list or type it (`1:75`). The outline changes with it.
4. Specify the placement point, the center of the viewport. The viewport is created at that scale, and its display is locked.

Esc or Enter at step 4 goes back to model space without a viewport. In a turned plan view (`DVIEW` Twist, or a rotated UCS) the viewport is turned the same way. From a 3D view, the viewport shows the area from above.

## Options
| Option | What it does |
|---|---|
| **Polygonal** (`P`) | Draws the viewport outline point by point. Specify start point, then next points. Inside it, **Arc** (`A`) and **Line** (`L`) switch between straight and arc segments, **Close** (`C`) finishes the outline (three points or more), **Undo** (`U`) removes the last point. |
| **Object** (`O`) | Select a circle, full ellipse or closed polyline. The viewport takes its shape. |
| **Fit** (`F`) | Creates one viewport that fills the printable area of the sheet. |
| **Insert view** (`I`) | Choose a named view, or **New** (`N`) to define one by picking two model-space corners. Then specify the placement point on the sheet. The view fills half the printable area, or choose or type a scale first. |

## Notes
- The viewport boundary follows the printable area of the layout's page setup.
- Use [`VPCLIP`](VPCLIP-Command) to clip an existing viewport with a polygon or an object.
- A length typed while drawing a polygonal viewport takes unit names and arithmetic (`50mm`); see [Typing numbers](Precision-Drawing#typing-numbers).
