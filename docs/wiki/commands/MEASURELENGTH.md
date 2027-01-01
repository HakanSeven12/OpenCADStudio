---
summary: Adds up the lengths of picked segments and whole objects, in a list you can correct.
related: MEASUREGEOM, MEASUREAREA, DIST, AREA, LIST
---

## Usage
1. Run the command, or choose **Length** in [`MEASUREGEOM`](MEASUREGEOM-Command). A list opens beside the drawing. Objects that were selected before are in it as a whole.
2. Pick the segments of polylines, and lines, arcs, circles, ellipses and splines. Each stays highlighted in the drawing and gets a line in the list with its length. What is under the cursor lights up in the hover color. The total is below.
3. Pick a part again, or click the **×** in its line, to take it out.
4. Press Enter to write the list and the total to the command line. Esc ends without that.

## Options
| Option | What it does |
|---|---|
| **Segments** (`S`) | A pick on a polyline counts the segment under the cursor. |
| **Whole objects** (`W`) | A pick counts the whole object. A polyline of which some segments were counted then counts once, as a whole. |
| **Add selection** (`A`) | Select objects with a window or by any other way. They are added as a whole. |
| **Clear** (`C`) | Empties the list. |

In the list, **Show in** converts the lengths from the **Drawing unit** to another one, for example from mm to m. **Copy Total** puts the total on the clipboard.

## Notes
- The lengths are the true ones of the curves, at 1:1. The annotation scale has no effect on them.
- Gaps between the parts are not counted.
- The drawing does not change, and there is nothing to undo.
- Objects inside blocks are not measured.
