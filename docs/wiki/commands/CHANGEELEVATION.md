---
summary: Changes the level of blocks, COGO points, points, text, lines, polylines and feature lines: to a surface (with a vertex where a line crosses the triangles), to a typed level, or up and down by a value. Can copy instead, or only report the differences.
related: SURFACEDRAPE, SURFACERAISE, FLATTEN, CONFORMSURFACE
---

## Usage
Select any mix of objects and run `CHANGEELEVATION` (**Change Elevation** in the Surfaces list). Without a selection the command asks for the objects first.

| Way | What happens |
|---|---|
| **From surface** | Each point gets the surface's level plus **Height above surface**. Lines follow the surface. |
| **To a level** | Everything goes to the typed **Level**. No surface is needed. |
| **Raise or lower** | The typed value is added to every level (negative lowers). Shapes and slopes stay. |

| Setting | What it sets |
|---|---|
| **Surface** | The surface to read, when the drawing has more than one. |
| **Add vertices where lines cross triangles** | On: a line gets a point at every triangle edge it crosses. Off: only its own vertices move. |
| **Arc chord tolerance** | How far the chords of an arc may be from it, when the arc has to become straight pieces. |
| **Make a new copy** | Off: the objects themselves change. On: they stay, and changed copies go on **Layer of the copies** (an existing layer or a new name). |
| **Report only** | Nothing changes; a report of the differences is saved. |
| **Save a report** | Also saves the report when the objects are changed (the levels before the change). |
| **List crossing points in the report** | Off. Only with **From surface** and a report. On: the report also has a row for every place a line crosses a triangle edge. It can add hundreds of rows. |

For scripts, the same as one line:
`CHANGEELEVATION SURFACE "<surface>" [HEIGHT <h>] [VERTICES ON|OFF] [TOLERANCE <t>] [CROSSINGS ON|OFF]` or `LEVEL <z>` or `RAISE <d>`, then `[OBJECT <handle> ...] [COPY "<layer>"] [REPORT ONLY] [FILE "<report.txt>"]`. Without `OBJECT` it works on the selection.

## What each object does
- **Points, blocks, COGO points, text**: stay where they are in plan and get the new level. Block attributes move with the block.
- **3D polylines and feature lines**: every vertex takes the level, with new ones at the crossings (elevation points on a feature line).
- **Lines, 2D polylines, arcs and circles** can hold only one or two levels. When the surface needs more, they become 3D polylines, keeping their handle, layer, colour, linetype and extended data. Arcs become chords. While one level serves, they stay as they are; with **To a level** and **Raise or lower** they always stay as they are.
- **Off the surface**: left as it was, never set to zero. A line partly over the surface keeps its own levels outside it. A hole counts as off.
- **Skipped**, and named on the command line: objects on locked layers, surfaces (use `SURFACERAISE`), arcs and circles in a tilted plane (**To a level**), and objects the way chosen does not work on.

## Notes
- Levels are always true (world) levels, whatever the plane or current UCS.
- If selected objects are part of the chosen surface (its breaklines or points), a warning says so: the surface changes when it is rebuilt.
- The report is text with a CSV beside it: per vertex E, N, level, surface level and the difference (object minus surface: plus is above), then lowest, highest and mean. With **List crossing points in the report**, the crossings are listed in order along the line, marked `crossing` in the Vertex column, and count in the lowest, highest and mean. Without it, when a crossing differs more than every vertex, one line `greatest` gives that difference and its E, N. By default it is `<drawing> elevation report.txt` beside the drawing.
- A copy of a COGO point gets a new point number. A copy of a feature line goes on a site of its own.
- From 500 objects the window works in the background and shows how far it has got. **Cancel** (or closing the window) leaves the drawing as it was; the drawing is written once, at the end. A command typed with its options runs in one go.
- One UNDO reverses everything.
