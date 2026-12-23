---
summary: Shows a temporary section through every surface along two picked points or a picked line, in a pallet, without changing the drawing.
related: CREATESURFACEPROFILE, CREATESURFACE, PROCESSLINEWORK
---

## Usage
1. `Select a line, polyline, feature line, survey figure or alignment or [Points]`: pick the object to cut along, or click on empty space (or type `P`) to give two points.
2. With two points, `Specify second point`.

The Quick Profile pallet opens (it can float or dock) with the section, chainage 0 at the start of the line. The line is drawn over the plan in yellow until the pallet is closed.

Every section opens in a new tab, like a web browser: running QUICKPROFILE again or **New Section** adds `pview2`, `pview3` ... The tabs show along the top of the pallet once there are two. Click a name to bring it to the front, × to close it; closing the last one closes the pallet. Each tab keeps its own section, zoom, exaggeration, ticked surfaces, A / B and measurements. The yellow line on the plan is the one of the tab in front. Tabs belong to the drawing they were taken in.

## The pallet
| Part | What it does |
|---|---|
| **Surfaces** | Closed at first; click the bar to open the list. The numbers are the surfaces the line crosses and all of them. Every TIN and grid surface of the drawing; the tick shows or hides one. A surface the line misses is marked *(not crossed)* and comes after the others. A long list scrolls. |
| **A** / **B** | Pick the two surfaces whose height difference (A − B) is read under the cursor. A also gets the grades. |
| **%** / **1 in x** | How grades are written. |
| Vertical exaggeration | How much the heights are stretched (1 to 100). Ctrl + wheel over the chart changes it too. |
| Shortest graded piece | Pieces shorter than this (metres) are joined to the next for the grade. |
| **New Section** | Runs QUICKPROFILE again. |

Lines the section crosses are marked with a tick and their name or code: feature lines and survey figures by name, surface breaklines by their definition's name, lines and polylines by their layer. A 3D line shows its height where it is crossed.

Moving the cursor over the chart reads the chainage, each shown surface's height and A − B there, and puts a cross on the plan at that chainage.

## Moving around the chart
| Mouse | What it does |
|---|---|
| Wheel | Zooms in and out at the cursor. |
| Ctrl + wheel | Steps the vertical exaggeration up or down through round values; the point under the cursor stays where it is and the box shows the new value. |
| Wheel button held down | Moves the section with the mouse. |
| Wheel button double-clicked | Shows the whole section again, at the same exaggeration. |

Text and lines keep their size at any zoom, and the grid takes a round spacing that suits what is in view. A new section starts with everything in view.

## Measuring
Click two points on the chart. The list under the chart gets a line with both chainages and levels, the surfaces they are on, and the horizontal (H), vertical (V) and slope (S) distances, the slope in % and as 1 in x. The values are true: the exaggeration does not change them.

- A click snaps to the nearest surface vertex, or onto a surface. The second click, straight above or below the first, takes the point on another surface there. A ring shows where a click will snap. Hold Shift for no snap.
- Right-click or Esc drops a first point.
- **Copy** puts the list on the clipboard; **Clear** empties it.
- **Keep on chart** (ticked at first) keeps every measurement drawn on the chart as an arrow with its values.

## Printing
**A4** / **A3** pick the paper (landscape); **PDF** writes a page of vectors, **JPG** a picture of it at 150 dpi. The page has the tab's name, the date and the exaggeration, the surfaces' colours and names, the part of the chart shown on screen (in black on white), and the measurements.

## Notes
- The surfaces are cut exactly: a point at every triangle edge crossed, and a break where a surface has a hole or ends.
- Nothing is added to the drawing and there is nothing to undo.
