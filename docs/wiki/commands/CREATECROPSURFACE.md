---
summary: Creates a TIN surface from the part of another surface inside a crop area, in a new, an open or an existing drawing.
related: CREATESURFACE
---

## Usage
1. Save the drawing, then run the command (Civil > Create Ground Data > Surfaces > Create Cropped Surface). A drawing with unsaved changes is refused.
2. Choose the surface to crop and pick the crop area: two window corners, or **Polygon** for points ending with Enter (**Undo** drops the last one), or **Object** for a closed polyline.
3. Choose where the new surface goes: a new drawing (optionally from a template), another open drawing or an existing drawing file; give its name and description.
4. Press **OK** (offered once the surface, the area and the drawing are given).

## Notes
- The new surface takes the cropped surface's points in and around the area, with the area as a non-destructive outer boundary.
- It is named from the template "Surface" + the next free number of its drawing, with that drawing's default surface style, on C-TOPO when the drawing has it and on layer 0 otherwise.
- A new drawing opens as a new tab holding the surface; an existing drawing file is written when the surface is added; an open drawing keeps the change as one undo step.
