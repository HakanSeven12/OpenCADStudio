---
summary: Draws one closed, named line tight around a set of objects, or closed lines in the empty spaces between them. Works on any mix of lines, arcs, polylines, blocks and points.
related: BOUNDARY, HATCH, TCIRCLE
ribbon: Draw tab › Draw panel › Hatch list
---

## Usage
1. Run `SHRINKWRAP` (**Shrink Wrap** in the Hatch list). With nothing selected, select the objects and press Enter.
2. Set the panel. The result is drawn over the drawing as you change it.
3. **Apply** draws the lines and keeps the panel open.

| Field | What it sets |
|---|---|
| **Objects** | What is wrapped. **Pick on screen** selects others. |
| **Draw** | **Around the outside**: one closed line around each group of objects. **In the spaces between**: one closed line in each empty space. |
| **Spaces** | Only for the spaces between: **Pick on screen** and click inside the ones to fill. With none clicked, all are filled. |
| **Smallest area** | Only for the spaces between: smaller ones are left. |
| **Largest gap** | Openings up to this wide, in drawing units, are crossed straight. A small gap follows the objects tightly; a very large one goes around them like a rubber band. |
| **Name** | The name the line carries. Several lines are numbered: `PAD 1`, `PAD 2`. Left empty, `Outline 1` or `Hole 1` and on. |
| **Layer** | The layer of the new lines. |
| **3D line, at the objects' elevations** | A 3D polyline through the objects' own elevations. Off, a flat polyline that keeps true arcs. |
| **Include texts** | Off, texts are left out, also those in blocks and labels. On, a text counts by the box around it, at its own elevation. |

For scripts, the same as one line:
`SHRINKWRAP [MODE OUTSIDE|HOLES] [GAP <width>] [AT <x>,<y> ...] [OBJECT <handle> ...] [SMALLEST <area>] [HEIGHTS YES|NO] [TEXTS YES|NO] [NAME "<name>"] [LAYER "<layer>"]`. Without `OBJECT` it takes the selected objects; with `AT` it fills only the spaces those points lie in. The gap is 1 unless given.

## Notes
- Around survey points, use a gap a little larger than their spacing: the line then follows the edge of the surveyed area, corners and all.
- Objects that lie apart by more than the gap get a line each. A line or point the gap does not reach, and that encloses nothing, stays outside; the panel says how many.
- Where a group narrows to a single point, the outline is split there into separate lines; a larger gap joins them.
- What lies wholly inside another outline gets no line of its own.
- Lines do not have to meet: they may cross, overlap or stop short of each other by up to the gap.
- The objects are not changed. A block or surface counts by its drawn lines.
- The name is kept with the line and shown in Properties. It is stored as the objects' own names are, if they have any; `MCEXPORT` writes a 3D line under it.
- One UNDO removes everything the command drew.
