---
summary: Cuts a full section through a drawing view along a line and places the hatched section view.
related: VIEWBASE, VIEWPROJ, VIEWDETAIL, VIEWUPDATE, SECTIONPLANE
ribbon: Layout tab › Drawing Views panel
---

## Usage
1. Select the parent view (or select it first).
2. Pick the start and the end point of the cutting line on the view (object snaps work on the view's edges).
3. `Specify location of section view`: move to the side the section should go and click. The view stays in projection with its parent.

## Result
- A section view of the solids beyond the cutting plane, its cut faces hatched ANSI31 (about 3 mm between lines on paper) and labelled **SECTION A-A** with its scale.
- On the parent view: the cutting line with thick ends, arrows that point the way the section looks, and the letter at each end.
- Letters are handed out A, B, C, … (I, O, Q, S, X and Z are skipped).

## Notes
- The section shows the solids of its parent view; solids added to the model later stay out of it unless the base view was placed with **Entire model** (see VIEWBASE). A solid that stands wholly on the removed side of the cutting plane is not drawn.
- The section has the scale and the projection type of its parent. Hidden lines are not shown in a section.
- The cutting line may run at any angle; the section then looks square to it.
- VIEWUPDATE draws the section, its hatch and its cutting line again after the model changes.
