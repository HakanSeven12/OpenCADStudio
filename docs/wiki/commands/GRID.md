---
summary: Turns the reference grid on or off in the drawing area.
related: SNAP, DSETTINGS, ORTHO, POLAR
---

## Usage
Run the command. It needs no input. Each run switches the grid between shown and hidden.

## Notes
- `GRID ON` and `GRID OFF` on one line set it whatever it was. `GRID 10` or `GRID 10,20` sets the grid spacing and shows the grid.
- The **Grid** button at the top left of the viewport does the same. The status bar has one too, hidden until you turn it on from the menu at its right end.
- You can use it during another command (`'GRID`) without ending that command.
- [`GRIDMODE`](GRIDMODE-System-Variable) holds whether the grid is shown, and [`GRIDUNIT`](GRIDUNIT-System-Variable) sets the grid spacing.
