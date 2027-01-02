# Precision Drawing

A CAD drawing is only as good as the points it is built from. This page covers the ways to put a point exactly where it belongs: typed coordinates, object snaps, tracking, ortho, polar tracking, the grid and the user coordinate system.

## Typing coordinates

Whenever a command asks for a point, you can type it instead of clicking.

| Form | Example | Meaning |
|---|---|---|
| Absolute | `100,50` | X = 100, Y = 50 from the origin. |
| Relative | `@20,0` | 20 to the right of the last point. |
| Polar | `@50<30` | 50 units from the last point, at 30°. |
| 3D | `10,20,5` · `@0,0,10` | With a Z value. |
| Cylindrical | `@50<30,10` | Polar in the XY plane, then 10 up. |
| Spherical | `@50<30<45` | 50 units at 30° in the plane and 45° up. |
| Forced absolute | `#100,50` | Absolute even while dynamic input expects relative values. |

Lengths and angles can be typed the way the drawing shows them, for example `5'-6 1/2"` in architectural units or a surveyor's bearing such as `N45d20'6"E`. They can also carry unit names and arithmetic: see [Typing numbers](#typing-numbers).

**Direct distance entry.** After the first point, point the cursor in a direction and type only a distance: `LINE`, click a point, move the cursor to the right, type `40` Enter, and you get a 40-unit line to the right. This works well together with Ortho or polar tracking.

## Typing numbers

At a command prompt, in a typed coordinate, in the dynamic input fields and at a grip's value prompt, a length or an angle can carry a unit name, mix units, and use arithmetic. The result is in the drawing's units.

| You type | In a drawing in metres | Why |
|---|---|---|
| `55` | 55 | A number with no unit is in the drawing's unit. |
| `55mm` | 0.055 | The unit name converts the number. |
| `2m + 45cm` | 2.45 | Units can be mixed. |
| `(3.60 - 0.15)/3` | 1.15 | Arithmetic follows the usual order: brackets, powers (`^`), `*` and `/`, then `+` and `-`. |
| `@2m,30cm` | 2, 0.3 | Each part of a coordinate takes units. |

**Length units:** `mm`, `cm`, `dm`, `m`, `km`, `in`, `ft`, `yd`, `mi`, and the marks `'` (feet) and `"` (inches). Case does not matter, and a space before the unit is allowed (`2 m`).

**Angle units:** `deg` or `d` or `°`, `rad` or `r`, `grad` or `g`, and degrees, minutes and seconds (`45d30'15"`). A surveyor's bearing (`N45d30'E`) must be the whole entry. In an angle, `'` and `"` are minutes and seconds; in a length, they are feet and inches.

**QuickCalc names** work in any typed value: a QuickCalc variable as `$name` (`=$w*2`), the last QuickCalc result as `ans`, and a system variable as `getvar(name)` (`=getvar(textsize)*2`).

**Counts and factors** (the sides of a polygon, the degree of a spline, the scale of a multiline or a hatch) take arithmetic (`=2*4`) but no unit names, and a count must be a whole number. **A rotation** typed for text, an attribute definition or dimension text (`DIMTEDIT`, `DIMEDIT`), or at a text grip's Rotation prompt, is a direction: it is in the drawing's angle unit and counts from the base angle (`ANGBASE`) in the direction `ANGDIR` sets, as `MTEXT` and a typed coordinate do.

**Feet and inches** are typed as the drawing shows them: `5'-9 1/2"`, `5'9`, `9 1/2"`, `1/2"`. A fraction in front of a unit is one number, so `1/2"` is half an inch. A dash right after the feet mark joins feet and inches (`5'-9"`). In a drawing that shows architectural or fractional units, a dash between a whole number and a fraction also joins, so `9-1/2` is 9.5. In other drawings that dash subtracts, so `9-1/2` is 8.5.

Feet and inch marks convert to the drawing's unit: `5'` is 1524 in a drawing in millimetres. A drawing that shows lengths in feet and inches (architectural or engineering format) reads the marks as one unit to the inch, so what it shows can be typed back. A drawing with no unit reads unit names by its measurement system (imperial: one unit is one inch; metric: one unit is one millimetre).

A value whose units do not fit is refused with a message: `2m * 3m` is an area, not a length, and `2m + 30deg` mixes a length and an angle. When a point prompt refuses an entry that tried to be a number, the reason follows the message, for example `Invalid point. (unknown unit 'Q')`.

At the command line and in the dynamic input fields a space ends the entry, so type sums there without spaces (`2m+45cm`), or turn on the preference "A space at a point, distance or angle prompt types a space" (below).

**The COGO point commands** (`CREATEPOINTMANUAL`, the slope, surface, interpolation, intersection, object and alignment point commands, `CREATEPTGEODETICDIR`) read elevations, distances, offsets, stations and spacings as lengths, and grades and slopes as factors. Their angles, azimuths and bearings are in degrees, as their unit line says: a plain number is degrees whatever the drawing's angle unit, and an angle unit name converts (`100g` is 90). A bearing or azimuth typed as spaced degrees, minutes and seconds (`45 30 15.5`) takes no arithmetic. The traverse adjustment's typed direction and the parcel layout's arc degree are degrees in the same way, the parcel layout's radius and a corridor station are lengths, and a typed point at their pick prompts takes units (`2m,30cm`). In the traverse editor, a distance, radius or arc length cell is a length (`25.4m`, `=10/4`); its angle and bearing cells keep the editor's survey formats.

Values typed on one line after a command name read the same way: `TEXTMASK OFFSET 1cm`, `ZOOM SCALE =1/50X`, `TEXTFIT 2m`.

The number boxes of dialogs and the number rows of the Properties panel read the same way. While the text in one does not read, it has a red edge; rest the pointer on it to see why.

### Typed number preferences

Users do not agree on some of these rules. Set them in **Options › User Preferences › Typed numbers**. They apply to you in every drawing.

| Preference | Default | The other choices |
|---|---|---|
| Drawings with no unit read unit names as | The measurement system (`MEASUREMENT`) | Inches; Millimetres; Refuse unit names |
| Feet and inch marks | Convert to the drawing's unit | One unit is one inch (`5'` is 60 in every drawing) |
| A dash joins a whole number and a fraction | Off (`9-1/2` is 8.5) | On (`9-1/2` is 9.5). Architectural and fractional drawings always join. |
| A comma at a single-value prompt is a decimal point | On (`2,5` is 2.5) | Off: the comma is an error |
| Arithmetic needs a leading `=` | Off | On: type `=2m+45cm`. `1/2"` and `9 1/2` stay numbers. |
| Check units in arithmetic | On (`2m * 3m` is refused as a length) | Off: it gives a number |
| Trigonometry reads plain angles in | The drawing's angle unit | Radians. An angle with a unit (`sin(30deg)`) is always correct. |
| A space at a point, distance or angle prompt types a space | Off: a space ends the entry, as Enter does | On: type `2 m`, `9 1/2"` or `2m + 45cm`, then press **Enter**. A space on an empty entry still ends it, and a pasted line still splits at its spaces. |

## Dynamic input

<img src="images/icons/status/dyn.svg" width="20" alt=""> With **Dynamic Input** on (**F12**), the prompt and input fields appear next to the cursor. Type a value and press **Tab** to move to the next field (length, then angle); a typed value locks that field while you move the cursor for the rest. A field takes a unit name after the number (`2m`, `5'6"`, `50g`, `45d30'`); see [Typing numbers](#typing-numbers). A letter that starts no unit name, or that starts one of the prompt's options (`2P`), sends the text to the command line as an option.

## Object snaps

<img src="images/icons/status/osnap.svg" width="20" alt=""> Object snaps pull the cursor to exact points on existing objects. Turn running snaps on or off with **F3**; choose which are active with `OSNAP` (`OS`) or by right-clicking the status bar button. The crosshairs jump to the marked point while it is close. To keep them at the pointer, turn off **Magnet** under **Options › Drafting**; a click still takes the marked point.

| | Snap | Override | Snaps to |
|---|---|---|---|
| <img src="images/icons/osnap/endpoint.svg" width="20" alt=""> | Endpoint | `END` | The end of a line, arc or polyline segment. |
| <img src="images/icons/osnap/midpoint.svg" width="20" alt=""> | Midpoint | `MID` | The middle of a line, arc or segment. |
| <img src="images/icons/osnap/center.svg" width="20" alt=""> | Center | `CEN` | The centre of a circle, arc or ellipse. |
| <img src="images/icons/osnap/geometric_center.svg" width="20" alt=""> | Geometric Center | `GCEN` | The centroid of a closed polyline. |
| <img src="images/icons/osnap/node.svg" width="20" alt=""> | Node | `NOD` | A point object, or a dimension definition point. |
| <img src="images/icons/osnap/quadrant.svg" width="20" alt=""> | Quadrant | `QUA` | The 0°, 90°, 180° and 270° points of a circle or arc. |
| <img src="images/icons/osnap/intersection.svg" width="20" alt=""> | Intersection | `INT` | Where two objects cross. |
| <img src="images/icons/osnap/extension.svg" width="20" alt=""> | Extension | `EXT` | Along the imaginary extension of a line or arc, past its end. To line up with a midpoint, or level with the end of a parallel line, use object snap tracking (**F11**). |
| <img src="images/icons/osnap/insertion.svg" width="20" alt=""> | Insertion | `INS` | The insertion point of a block, text or attribute. |
| <img src="images/icons/osnap/perpendicular.svg" width="20" alt=""> | Perpendicular | `PER` | The foot of a perpendicular to an object. |
| <img src="images/icons/osnap/tangent.svg" width="20" alt=""> | Tangent | `TAN` | The tangent point on a circle or arc. |
| <img src="images/icons/osnap/nearest.svg" width="20" alt=""> | Nearest | `NEA` | The closest point on an object. |
| <img src="images/icons/osnap/apparent.svg" width="20" alt=""> | Apparent Intersection | `APP` | Where two objects would cross in the current view. |
| <img src="images/icons/osnap/parallel.svg" width="20" alt=""> | Parallel | `PAR` | A point on a line parallel to another line. |
| <img src="images/icons/osnap/snap_grid.svg" width="20" alt=""> | Grid | | The nearest grid point. |

**Single-pick overrides.** At any point prompt, type the three letters of a snap (`MID`, `CEN` and so on) to use that snap for the next pick only, whatever the running snaps are. `NON` turns snapping off for one pick. The right-click menu has the same choices under **Snap Overrides**, together with **From** and **Mid Between 2 Points**.

**A line that starts perpendicular or tangent.** Type `PER` or `TAN` at the first point of a `LINE`, or choose it under **Snap Overrides**, and click the object: the first point then moves along the object until you pick the second one, so the line stays perpendicular or tangent to it. With **Perpendicular** and **Tangent** only on as running snaps, the first point stays where you click, and they work from the second point on.

**Point filters and helpers.** `FROM` takes a base point and then an offset from it. `M2P` (or `MTP`) snaps to the midpoint between two points you pick.

### 3D object snaps

**F4** turns on the separate 3D snaps for solids and surfaces: vertex, midpoint on edge, centre of face, knot, perpendicular to face and nearest to face. Choose them on the **3D Object Snap** tab of `DSETTINGS`.

**Point cloud node**, on the same tab, snaps to the points of a point cloud with their X, Y and Z. Where several lie under the cursor, the one nearest to you wins. Only points that the view draws are found: not those of a hidden scan, outside a crop or cut away by a section, and none in 2D Wireframe. From far away the view draws only a part of a large cloud, so zoom in close before you snap to a kerb or an edge. To find the points of some classes only, type their numbers in the box under the mode, such as `2` for the ground. A snap point of an object goes first. It is off until you tick it, since a cloud has points nearly everywhere.

## Object snap tracking

<img src="images/icons/status/otrack.svg" width="20" alt=""> With tracking on (**F11**), rest the cursor on a snap point for a moment to acquire it; a small cross marks it. Move away and dotted alignment paths appear horizontally, vertically or at polar angles from it. Click on a path, or where two paths cross, or type a distance along the path. Where two paths cross and hold the cursor, a thin X marks the point.

## Ortho and polar tracking

<img src="images/icons/status/status_ortho.svg" width="20" alt=""> **Ortho** (**F8**) keeps the cursor horizontal or vertical relative to the last point.

<img src="images/icons/status/polar.svg" width="20" alt=""> **Polar tracking** (**F10**) shows alignment paths at set angle steps (every 15°, 30°, 45° and so on) and snaps the cursor to them. Set the step with `POLARANG` or on the **Polar Tracking** tab of `DSETTINGS`. There you also choose what the angles are measured from: the X axis of the UCS (**Absolute**), or the segment you just drew (**Relative to last segment**, `POLARMODE` 1). Ortho and polar tracking turn each other off. A custom step typed in the status bar menu is in degrees, whatever the angle unit of the drawing; an angle unit name converts (`25g`).

## Grid and snap

**F7** (`GRID`) shows a grid; **F9** (`SNAP`) turns on snap mode, which makes the cursor jump in fixed steps. Set the spacing on the **Snap and Grid** tab of `DSETTINGS`, or with `GRIDUNIT`. The drawing stores the spacing, for each viewport. For isometric drawings, set an isometric snap style and press **F5** to switch between the left, top and right isoplanes.

## The user coordinate system (UCS)

<img src="images/icons/ucs_icon.svg" width="20" alt=""> The world coordinate system (WCS) is fixed. A user coordinate system (UCS) is one you place yourself: move its origin, turn it, or lay it on a face, and typed coordinates, ortho, the grid and plan views follow it.

`UCS` options: a new **Origin**; **3Point** (origin, X direction, Y direction); align to an **OBject** or a solid **Face**; align to the **View**; rotate about **X**, **Y** or **Z**; back to **World**; **Save** and restore by name; **Delete** a saved one.

You can also drag the UCS icon's grips: the origin grip moves it, the axis grips turn it.

<img src="images/icons/status/ducs.svg" width="20" alt=""> **Dynamic UCS** (**F6**) lines up a temporary UCS with the face of a solid under the cursor while you draw, so you can sketch straight onto a face.

`UCSFOLLOW` makes the view turn to the plan of each new UCS.
