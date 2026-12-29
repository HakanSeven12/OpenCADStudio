---
summary: Draws every drawing view on the layouts again from the current 3D model.
related: VIEWBASE, VIEWPROJ, VIEWSECTION, VIEWDETAIL, VIEWUPDATEAUTO
ribbon: Layout tab › Drawing Views panel
---

## Usage
Type `VIEWUPDATE`. Every base, projected and section view, and every cutting line, is drawn again from the 3D solids as they are now. The view of an IFC file is drawn again from the file. The command line reports how many views it drew.

## Notes
- A view keeps its place on the sheet: the model point at its insertion point stays where it was, so dimensions placed on the sheet stay meaningful.
- A cutting line follows its parent view when the parent was moved.
- The views are worked out in the background and drawn once all are ready. Esc, or starting another command, cancels the update and leaves the views as they were.
- Dimensions on the view of an IFC file follow the lines they measure. When the file is not found, the view stays as it is.
- One undo step.
