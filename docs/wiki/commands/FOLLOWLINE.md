---
summary: Draws a line that follows another line at a fixed distance, also a line inside an external reference.
related: OFFSET, XREF, NCOPY, DIMREASSOCIATE
---

## Usage
1. Specify distance to the line to follow or [Detach/Rebind]. Type a distance (0 lies on the line), or press Enter to keep the last one.
2. Select the line to follow. It can be a line of the drawing, or one inside a block or an external reference: click the line itself.
3. Specify point on the side of the new line.
4. Select the next line, or press Enter to finish.

## Options
| Option | What it does |
|---|---|
| **Detach** (`D`) | Ends the relation of the lines you select. They stay where they are. |
| **Rebind** (`R`) | Gives a following line another line to follow, at the same distance and on the side where it lies. |

## Notes
- The line runs along the whole source line. It follows when the source is edited, when the external reference is reloaded, moved, turned or scaled, and when the drawing opens after the reference has changed.
- The distance is in the units of the drawing.
- Each placement of a reference is its own source: a line that follows one does not react when another is moved.
- A following line that you change yourself no longer follows, and the command line says so. Moved, turned or scaled together with its source, it goes on following.
- When the source is not found (erased, or its reference unloaded), the line stays where it is. **Properties** › *Follows* shows the source, the distance and the status. No other line takes the place of a lost one.
- Select a following line to see its source highlighted.
- A line of a reference inside a reference can't be followed: attach that drawing itself. Arrays of a block (`MINSERT`) can't be followed either.
- Other programs see an ordinary line.
