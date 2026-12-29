---
summary: Circles part of the model, of a viewport or of a drawing view and places it enlarged as a detail.
related: MVIEW, VPSCALE, VIEWTITLE, VIEWBASE, VIEWPROJ, VIEWSECTION, VIEWUPDATE
ribbon: Layout tab › Drawing Views panel
---

## Usage
1. Pick the center of the detail: on a layout inside a viewport, or in model space. Object snaps work on the objects that the viewport shows.
2. Pick a point on the circle, or type its radius: in paper units on a layout, in drawing units in model space.
3. `Specify location of detail view or [Scale]`: type the scale, such as `1:5`, and click where the detail goes. **S** lists the scales.

On a layout that has drawing views (see [`VIEWBASE`](VIEWBASE-Command)), select the parent first: a drawing view, or the border of a viewport.

From model space the layout opens before step 3, and with several layouts the command asks for one. Esc or Enter at step 3 goes back to model space.

## Result
- A round viewport that shows the model inside the circle. Later changes of the model show in the detail too.
- Under it a title, **DETAIL A**, with the scale.
- The circle and the letter over the viewport it was taken from. A detail from model space is marked over the viewport of the layout that shows the whole circle. Without one, the circle is drawn in model space.
- Sections and details share one series of letters (I, O, Q, S, X and Z are skipped).
- One undo step.

## What follows the scale
- A new scale of the viewport below, for example with `VPSCALE`, moves and resizes the circle on it. Moving or panning that viewport does too.
- A new scale of the detail changes its title, and the circle, because the round viewport then shows more or less.
- The detail is locked, so that a zoom cannot change its scale. Unlock it in Properties before you give it another one.

## Notes
- Without a typed scale, a detail gets the first scale of the list that is twice its parent's or more. A detail from model space gets the largest one whose circle fits a third of the sheet.
- The detail looks the way its viewport does: direction, turn, frozen layers and visual style. A viewport in perspective cannot have a detail.
- Annotative objects show in the detail when they have its scale, as in any viewport.
- The title is that of [`VIEWTITLE`](VIEWTITLE-Command). The mark is an ordinary block, `OCS_DETAIL_MARK`, with the attribute `DETAIL`. Other programs show both, but do not update them; [`REGEN`](REGEN-Command) does.
- When you erase the detail, erase its title and its mark too. A copy of the mark alone is a plain block.

## Details of a drawing view
- The detail is a drawing view of its own. **S** types its scale (`2:1`, `1:2` or a factor); the default is twice the parent's scale.
- It looks the way its parent does and keeps its hidden-line setting; edges are cut exactly at the circle.
- Dimensions on it measure the model at the detail's scale, as on any drawing view.
- A detail of a section view is not supported yet: take the detail from the view the section was cut from.
- VIEWUPDATE draws the detail and its circle on the parent again after the model changes; the circle follows the parent view when it moves.
