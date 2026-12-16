---
summary: Sets the X and Y spacing of the grid in the current viewport.
type: Point (X,Y)
saved: Drawing
default: 10,10
related: GRIDMODE, GRID, DSETTINGS
---

## Values
Enter two positive numbers separated by a comma (for example `10,5`), or one positive number for both directions.

## Notes
- Each drawing keeps its own spacing, and so does each viewport in it. A new drawing starts at 10, or with the spacing of its template.
- When a drawing stores no grid spacing (0), the grid follows the snap spacing.
- The Drafting Settings dialog ([`DSETTINGS`](DSETTINGS-Command)) sets the same spacing.
