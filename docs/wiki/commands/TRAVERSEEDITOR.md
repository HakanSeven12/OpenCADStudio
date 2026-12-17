---
summary: Opens the Traverse Editor to enter a traverse row by row, draw it with COGO points and lines, and save it as a file.
related: TRAVERSEADJUSTMENT, CREATEPOINTS, CREATESURVEYFIGURE
---

## Usage
1. Run the command. The **Traverse Editor** palette opens along the bottom of the drawing.
2. Type one row per side. Choose the row's **Side** kind:

| Side | Cells it takes |
|---|---|
| **Point** | **Occupied Point**: where the traverse starts, as `X,Y` or the number or name of a COGO point. The pick button picks a point. Several Point rows start new runs. |
| **Line** | **Angle** and **Distance**. |
| **Chord Arc** | **Angle** of the chord, then the chord **Distance** with **Radius**, **Δ Angle** or **Length**, or no distance and **Radius** with **Δ Angle** or **Length**. A positive radius curves to the right. |
| **Radial Arc** | **Radial** direction, **Radius**, and **Δ Angle** or **Length**. |
| **Side Shot** | **Angle** and **Distance**; a shot from the station, not part of the traverse. |

3. **Name** and **Description** go to the row's COGO point. **North** and **East** show the solved coordinates.
4. As rows solve, the drawing follows: a COGO point for each row, the traverse polyline, side shot lines and temporary labels of each side's bearing and length.

## Directions
An angle is turned clockwise from the back sight. A bearing such as `N45E` or `N 45°30' E` gives the direction itself. Angles are typed as decimal dms (`89.5950` is 89°59'50"), as decimal degrees, or as `d°m's"`, depending on **Settings**.

## Palette
- **New**, **Open** (`.trv2` or `.trvx` files), **Load from entity** (a polyline becomes a Point row and one Line or Radial Arc row per segment), **Save**, **Save As** (`.trv2`).
- **Erase traverse graphics** clears the temporary labels; the COGO points and lines stay.
- **Traverse Adjustment** opens [`TRAVERSEADJUSTMENT`](TRAVERSEADJUSTMENT-Command) on this traverse in place of the editor. It needs at least three solved rows; an unsaved traverse is offered a save to a `.trv2` file first.
- The **Points**, **Lines** and **Arcs** switches choose what is drawn; **Row**, **All** and **Off** choose how the view follows the rows.
- Right-click a row number to insert, delete or move rows, renumber the row's point, or copy rows to the clipboard.
- **Settings**: label size, how typed numbers read as directions, what happens when a point number already exists (make a new point or overwrite it), and when the temporary graphics are erased.

## Notes
- A row that does not solve stops the rows after it; the reason shows on the row.
- Each object drawn is its own undo step. A row whose point an undo took away shows "Erased".
- Closing the editor with unsaved changes asks whether to save, discard or keep them.
- Each drawing has its own editor.
