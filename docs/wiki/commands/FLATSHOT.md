---
summary: Projects visible edges and silhouettes of 3D solids, surfaces and regions onto the XY plane at Z=0.
related: FLATTEN, SECTIONPLANE, CONVTOSURFACE
ribbon: Model tab › Section panel
---

## Usage
1. Orient the view to show the outline you want.
2. Select the 3D solids, surfaces or regions to project. With none of these selected, the command uses all visible solids, surfaces and regions in the current space.
3. Type `FLATSHOT`. The command adds the projected curves at Z=0 and reports how many it created.

For example, revolve an open semicircle about its diameter. Select the resulting spherical surface and run `FLATSHOT` to draw its visible outline.

## Notes
- In the menu bar it is **Model › Section › Flatshot**.
- The projection uses the current viewing direction. Check curved outlines for short extra segments where visibility is uncertain.
- The original objects stay in place. Undo removes the projection in one step.
- If no model can be projected, you see `FLATSHOT: no solid, surface or region to project.`
