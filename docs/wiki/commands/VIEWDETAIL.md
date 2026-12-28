---
summary: Circles part of a drawing view and places it enlarged as a detail view.
related: VIEWBASE, VIEWPROJ, VIEWSECTION, VIEWUPDATE
ribbon: Layout tab › Drawing Views panel
---

## Usage
1. Select the parent view (or select it first).
2. Pick the center of the detail on the view (object snaps work on the view's edges).
3. Pick a point on the circle, or type its radius in paper units.
4. `Specify location of detail view or [Scale]`: click where the detail goes. **S** types another scale (`2:1`, `1:2` or a factor); the default is twice the parent's scale.

## Result
- A detail view of the model inside the circle, at its own scale, with the circle drawn round it and labelled **DETAIL B** with its scale.
- On the parent view: the circle round the enlarged part and the detail's letter beside it.
- Sections and details share one series of letters (I, O, Q, S, X and Z are skipped).

## Notes
- The detail looks the way its parent does and keeps its hidden-line setting; edges are cut exactly at the circle.
- Dimensions on a detail measure the model at the detail's scale, as on any drawing view.
- A detail of a section view is not supported yet: take the detail from the view the section was cut from.
- VIEWUPDATE draws the detail and its circle on the parent again after the model changes; the circle follows the parent view when it moves.
