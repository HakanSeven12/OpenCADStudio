---
summary: Shows a temporary section through every surface, and the point clouds and IFC objects when asked, along two picked points or a picked line, or across an alignment stepped along it, in a pallet, without changing the drawing.
related: CREATESURFACEPROFILE, CREATESURFACE, PROCESSLINEWORK, POINTCLOUDATTACH, XATTACH, SECTION, CREATESAMPLELINES
---

## Usage
1. `Select a line, polyline, feature line, survey figure or alignment or [Points/Across]`: pick the object to cut along, or click on empty space (or type `P`) to give two points, or type `A` for a cross section across an alignment.
2. With two points, `Specify second point`.
3. Across, `Select an alignment`: the section is square to it at the step nearest where it was picked (see **Across an alignment** below).

The Quick Profile pallet opens (it can float or dock) with the section, chainage 0 at the start of the line. The line is drawn over the plan in yellow until the pallet is closed.

Every section opens in a new tab, like a web browser: running QUICKPROFILE again or **New Section** adds `pview2`, `pview3` ... The tabs show along the top of the pallet once there are two. Click a name to bring it to the front, × to close it; closing the last one closes the pallet. Each tab keeps its own section, zoom, exaggeration, ticked surfaces, A / B and measurements. The yellow line on the plan is the one of the tab in front. Tabs belong to the drawing they were taken in.

## The pallet
Along the top: **New Section**, **Keep in drawing** (see below), the paper (**A4** / **A3**) and **PDF** / **JPG**. Under them two bars, **Settings** and **Surfaces**, both closed at first; click a bar to open or close it. Closed, they leave their height to the chart.

| Part | What it does |
|---|---|
| **New Section** | Runs QUICKPROFILE again. |
| **Settings** | Closed at first. The bar gives the vertical exaggeration in force (×5). While the point clouds or the IFC objects are ticked, the lines under the bar say what was found, open or closed. |
| Grades shown as **%** / **1 in x** | How grades are written. |
| Vertical exaggeration | How much the heights are stretched (1 to 100). Ctrl + wheel over the chart changes it too. |
| Shortest graded piece | Pieces shorter than this (metres) are joined to the next for the grade. |
| **Point clouds** | Off at first. Ticked, the points of the attached point clouds near the line are shown, and the **Slice thickness** box appears beside it (see below). |
| **IFC objects** | Off at first. Ticked, the objects of the attached IFC files that the line cuts are drawn as outlines, with the drawing's 3D solids and the bodies of walls, doors and windows (see below). |
| **Surfaces** | Closed at first. The numbers are the surfaces the line crosses and all of them. Every TIN and grid surface of the drawing; the tick shows or hides one. A surface the line misses is marked *(not crossed)* and comes after the others. A long list scrolls. |
| **A** / **B** | Pick the two surfaces whose height difference (A − B) is read under the cursor. A also gets the grades. |

Lines the section crosses are marked with a tick and their name or code: feature lines and survey figures by name, surface breaklines by their definition's name, lines and polylines by their layer. A 3D line shows its height where it is crossed.

Moving the cursor over the chart reads the chainage, each shown surface's height and A − B there, and puts a cross on the plan at that chainage.

## Point clouds
Tick **Point clouds** to show the points of every attached point cloud within a slice along the line, at their chainage and level, in the colours the drawing shows the cloud in (its own colours, intensity, elevation, classification or object colour).

- A cloud attached as not georeferenced ([`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command)) is named in a warning: its levels and positions are not those of the survey.
- **Slice thickness** is the whole width of the slice, in drawing units, half of it each side of the line, measured level and square to the line. It starts at 0.2 m.
- At a bend, a point belongs to the nearest part of the line and is shown once; round the outside of the bend the slice is round and those points take the bend's chainage. At the two ends of the line the slice stops square: points past either end are not shown.
- The cloud is placed, cropped and coloured as the drawing shows it; scans turned off stay out. The points are read from the cloud's file, all of them, not the thinned set the screen shows.
- Reading and cutting run in the background and the pallet stays usable. A new thickness, a new line or a closed tab stops a cut under way. The line under the Settings bar says what was found: the number of points, *No point cloud crosses this line*, *The drawing has no point cloud*, or a cloud whose file could not be read.
- A LAS file with more points than are kept in memory ([`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command#las-and-laz-files)) is read again near the line, so the slice has all of them. A cloud coloured by classes, distances or normals that were found in the drawing has one point in every so many, as only those have them; the line under the Settings bar then says so for that cloud.
- The chart draws at most 200,000 points. A slice holding more is drawn with points evenly spread through it, and the line under the Settings bar says how many of how many are drawn.
- Each tab keeps its own tick and thickness; a new tab starts with the last ones used.
- Measuring snaps to the points too, and the page printed shows them.

## IFC objects
Tick **IFC objects** to draw where the upright plane along the line cuts the objects of every attached IFC file, at their chainage and level. The drawing's 3D solids, and the bodies of walls, doors, windows, stairs and multi-view blocks, are cut too.

- Each object is drawn as its true outline, labelled with its name, else its type. A hole is an outline of its own: a pipe cut across shows its wall as two rings, and an opening in a pit's wall leaves a gap. A label goes above its object, else below or in the middle, and is left out where it would cover another.
- The IFC file is read from its file again, in the background, once while it is unchanged; it is let go when no tab has the box ticked or the pallet closes. The line under the Settings bar says *Reading the IFC file ...* meanwhile, then how many objects were cut, or that none crosses the line. A file that is missing or cannot be read is named, and the rest is still cut. A new line, unticking or a closed tab stops a cut under way.
- The reference is cut where the drawing places it: moved, turned, scaled or raised. A reference tilted out of the upright is named and left out.
- A part of the line that passes no object's box is not cut. At a bend, the pieces of each part meet on the bend, so an object across it is one outline.
- Where the pieces of an object's cut do not close (a model that is not watertight), they are drawn as they are, and the line under the Settings bar says so; no edge is ever added.
- 3D solids are cut exactly, their curves followed in steps of 6°. IFC objects are cut through the triangles the IFC reader makes of them.
- Each tab keeps its own tick; a new tab starts with the last one used.
- Measuring snaps to an outline's corners first, then onto its edges, and the page printed shows the outlines and their labels.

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

- A click snaps to the nearest surface vertex, point of a cloud or corner of an IFC object, then onto an object's edge, or onto a surface. The second click, straight above or below the first, takes the point on another surface there. A ring shows where a click will snap. Hold Shift for no snap.
- Right-click or Esc drops a first point.
- **Copy** puts the list on the clipboard; **Clear** empties it.
- **Keep on chart** (ticked at first) keeps every measurement drawn on the chart as an arrow with its values.

## Across an alignment
**Across** (`A`) takes a cross section square to an alignment, and steps it along the alignment.

- Under the top row, in sight with **Settings** open or closed: ◀ and ▶ for the step before and after, the chainage between them (type one and press Enter to go there) and the alignment's name.
- With the pallet clicked last and no command running, the arrow keys step too: → and ↑ ahead, ← and ↓ back. While a box is being typed in, the arrows stay the box's.
- The steps fall on round chainages of the **Interval**, as the alignment numbers them (station equations included), and on its start and end. Nothing happens past either end.
- **Settings** has the **Interval** (10 m at first) and the **Left width** and **Right width** (10 m each). They are kept for the next cross section. A new width cuts the same chainage again.
- The section is square to the alignment's own direction there, on straights, arcs and spirals alike. At a kink it is square to the line ahead, and the printed page says so.
- The chart's axis is the offset: negative to the left, positive to the right, 0 on the alignment, seen looking up the chainages. The readout and the measurements give the offset.
- Each step keeps the exaggeration, the ticked surfaces, the point clouds, the IFC objects and the thickness, and the chart's scale: only the middle follows the new section's levels, so the picture does not jump. What was measured belongs to the old section and goes.
- The clouds and IFC objects are cut again for each step; a cut still under way stops, and a file already read is not read again.
- The yellow line on the plan moves with each step. The page printed names the alignment and the chainage.
- **Keep in drawing** is off for a cross section: it makes profiles along an alignment.
- If the alignment is changed, the next step follows it; if it is erased, a step says so and the section stays.

## Printing
**A4** / **A3** pick the paper (landscape); **PDF** writes a page of vectors, **JPG** a picture of it at 150 dpi. The page has the tab's name, the date and the exaggeration, the surfaces' colours and names, the point clouds with the slice thickness when they are ticked, the IFC objects with what was cut when they are ticked, the part of the chart shown on screen (in black on white, the points in their colours), and the measurements.

## Keeping a section
A section taken along an alignment can become part of the drawing. **Keep in drawing** asks for the lower left corner of a profile view, then makes a surface profile of every ticked TIN surface the alignment crosses and a profile view that shows them, at the chart's vertical exaggeration. One undo takes all of it back.

- A surface with a hole gets a profile for each part. A profile that is already there is not made twice.
- The view also shows the alignment's other profiles, as every profile view does. Its options can be set before Enter, as with [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command).
- For two points, any other line or a cross section across an alignment the button is off: only a section along an alignment can hold a profile.

## Notes
- The surfaces are cut exactly: a point at every triangle edge crossed, and a break where a surface has a hole or ends. A surface is made ready to cut once while it is unchanged, so stepping does not prepare it again.
- Nothing is added to the drawing and there is nothing to undo.
