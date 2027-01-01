---
summary: Lists the areas and perimeters of the closed regions you click in, and adds them up.
related: MEASUREGEOM, AREA, MEASURELENGTH, BOUNDARY
---

## Usage
1. Run the command, or choose **Area by point** in [`MEASUREGEOM`](MEASUREGEOM-Command). A list opens beside the drawing.
2. Click inside a closed region, for example a room. It is filled, the edges that make up its perimeter are highlighted, a red dot with its name (S1, S2, …) marks its centre of gravity, and it gets a line in the list with its area and perimeter. The totals are below.
3. Click in a filled region again, or click the **×** in its line, to take it out. The others keep their names.
4. Press Enter to write the list and the totals to the command line. Esc, or closing the list, ends without that.

## Options
| Option | What it does |
|---|---|
| **Clear** (`C`) | Empties the list. You can go on clicking. |

In the list, **Show in** converts the values from the **Drawing unit** to another one, for example from mm to m and m². **Copy Total** puts the totals on the clipboard.

## Notes
- The region can be enclosed by separate lines, arcs and other curves that cross. What runs past a corner is not counted. A gap of any size leaves the region open.
- A closed shape inside the region, such as an opening, is left out of the area, and its edge is added to the perimeter. Click in it to list it as a region of its own.
- A hatch whose outline is no longer in the drawing is a region too, in a block as well: its stored boundary is measured. Where it lies inside a larger outline, such as the frame of the sheet, a click in it takes the hatch, and a click beside it takes the frame without the hatch.
- Shapes side by side inside a region, such as rooms with a wall in common, are left out together: only their outer edge is added to the perimeter.
- An edge two regions share counts in the perimeter of each.
- Curves are measured exactly. The annotation scale has no effect.
- Object snap and Ortho do not move the clicks.
- The drawing does not change, and there is nothing to undo.
