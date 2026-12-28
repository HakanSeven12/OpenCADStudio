---
summary: Opens the Drafting Settings dialog for snap and grid, polar tracking, object snaps, dynamic input, quick properties and selection cycling.
related: OSNAP, SNAP, GRID, POLAR, ORTHO
---

## Usage
1. Run `DSETTINGS`. The Drafting Settings dialog opens on the **Snap and Grid** tab.
2. Change settings on the tabs: **Snap and Grid**, **Polar Tracking**, **Object Snap**, **3D Object Snap**, **Dynamic Input**, **Quick Properties** and **Selection Cycling**.
3. Click **OK** to save and close, **Apply** to save and keep the dialog open, or **Close** to leave.

## Notes
- If you close the dialog with unsaved changes, it asks whether to discard them.
- The number boxes read what you type as the command line does. A snap or grid spacing takes unit names and arithmetic (`2m+45cm`), in the drawing's unit. **Major line every** takes a whole number and the OSNAP capture radius a number of pixels, both with arithmetic (`=2*3`). While the text in a box does not read, the box has a red edge; rest the pointer on it to see why. See [Typing numbers](Precision-Drawing#typing-numbers).
- The snap spacing, the grid spacing and **Major line every** belong to the drawing: each viewport keeps its own, and a save stores them in the file. A new drawing starts at 10, 10 and 5, or with the values of its template. While the dialog is open and you go to another drawing or viewport, the boxes show the values of that one.
- The status bar works while the dialog is open. A click on the button for the grid, grid snap, ortho, polar tracking, object snap, object snap tracking or dynamic input, or on an angle in the polar tracking list, applies at once and shows in the dialog. Changes that you made in the dialog and did not apply yet stay.
- Running `DSETTINGS` while the dialog is open closes it.
- [`OSNAP`](OSNAP-Command) opens the same dialog on the **Object Snap** tab.
