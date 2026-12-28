---
summary: Places a base view of the model's 3D solids on a layout, then its projected views.
related: VIEWPROJ, VIEWSECTION, VIEWDETAIL, VIEWUPDATE, VIEWUPDATEAUTO, FLATSHOT
ribbon: Layout tab › Drawing Views panel
---

## Usage
1. Open a layout (from model space the command opens the first layout itself).
2. In a model of several solids, `Select the solids to show`: the command goes to model space for it and comes back to the layout. Press Enter with nothing selected for all of them. Solids selected in model space before the command are taken without asking.
3. `Specify location of base view`: click where the view goes. A rectangle shows its size.
4. The command goes straight on to projected views: click above, below, to the side or at a corner of the base view for each view you want (see VIEWPROJ). Press Enter or choose **eXit** to finish.

## Options
| Option | What it does |
|---|---|
| **Orientation** (`O`) | Front (default), Top, Bottom, Left, Right, BAck, or the SW, SE, NE and NW isometric views. |
| **Scale** (`S`) | Type `1:10`, `2:1`, `1/20` or a factor. By default the largest standard scale that lets the view take about a third of the sheet. |
| **Hidden lines** (`H`) | **V**isible and hidden lines (default for orthographic views) or visible **O**nly (default for isometric views). |
| **Projection** (`P`) | Switches between first-angle (ISO, default) and third-angle projection. The drawing remembers the choice. |
| **Entire model** (`E`) | Switches between the solids chosen when the command started (default) and the entire model, which takes in solids added to it later. |

## Notes
- The view keeps to its solids: a solid added to the model later does not enter it, nor the projected, section and detail views made from it, unless the base view was placed with **Entire model**. Views placed by earlier versions show the entire model.
- Each view is worked out in the background: the window can be panned and zoomed meanwhile, and the view is placed when it is ready. Esc, or starting another command, cancels it.
- The solids are drawn with the exact hidden-line projection of the solid kernel: lines, arcs and circles stay exact.
- A view is a block reference on the layout. Its edges are on layer **MD_Visible**, hidden edges on **MD_Hidden** (linetype HIDDEN2), section hatches on **MD_Hatch** and labels on **MD_Annotation**. The layers are created when missing.
- Move a view with MOVE; projected and section views placed later line up with it.
- The view keeps its definition (direction, scale, the model point at its insertion point), so VIEWUPDATE can draw it again after the model changes.
- One undo step per view.

## Dimensioning the views
A dimension whose points snap to (DIMLINEAR, DIMALIGNED and the commands that measure between snapped points) the geometry of a drawing view shows the model's size, not the length on the sheet: on a 1:5 view a 136.69 mm edge reads 136.69, not 27.34. The view's scale goes into the dimension's linear scale factor (DIMLFAC) the same way as for a dimension measured through a viewport, so a factor set in the dimension style still applies on top.

- Free points and other sheet geometry can be combined with points on a view.
- Points on views of different scales, or on an isometric view (where lengths and angles are not true), are refused with a message. Section views and views along the model's axes measure true.
- Angular dimensions are not scaled.
