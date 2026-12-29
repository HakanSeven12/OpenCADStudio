---
summary: Places projected views (orthographic or isometric) of an existing drawing view.
related: VIEWBASE, VIEWSECTION, VIEWUPDATE
ribbon: Layout tab › Drawing Views panel
---

## Usage
1. Select the parent view (or select it before starting the command).
2. `Specify location of projected view`: click on a side of the parent view. The direction picks the view:
   - right or left, above or below: an orthographic view, kept in line with the parent;
   - at a corner: an isometric view seen from that corner.
3. Click for more views, or press Enter / **eXit** to finish.

## Notes
- A view of an IFC file can be projected to its sides and to the view from above, not to an isometric view or to one from below.
- The projection type (first or third angle) is the one the base view was made with. In first-angle projection the view above the front view is the bottom view and the one to its right the left view; in third-angle projection they are the top and right views.
- Orthographic projections keep the parent's hidden-line setting; isometric ones show visible lines only.
