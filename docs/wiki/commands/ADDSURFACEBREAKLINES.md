---
summary: Adds lines, polylines, 3D polylines and feature lines to a TIN surface as breaklines, also to an empty surface.
related: CREATESURFACE, ADDSURFACEBOUNDARIES, SURFACEADDPOINT
ribbon: Civil tab › Create Ground Data panel › Surfaces
---

## Usage
1. `Select a TIN surface or press Enter for the newest empty one`: click a surface, or press Enter for the one just made with [`CREATESURFACE`](CREATESURFACE-Command). An empty surface draws nothing to click.
2. `Select lines, polylines or feature lines to add as breaklines`: select them and press Enter.
3. Press Enter to add them, or **Type** for another kind of breakline first.

The surface takes the vertices of the lines, and its triangles do not cross them.

## Options
| Type | What it does |
|---|---|
| **Standard** | The line's own elevations are used. |
| **Proximity** | Each vertex takes the elevation of the surface point nearest to it. |
| **Non-destructive** | The line is cut into the surface and leaves its shape as it is. |

## Notes
- A 2D polyline has one elevation for all its vertices, a line and a 3D polyline one for each. Lines drawn at elevation 0 make a flat surface; set their elevations first, for example with [`CHANGEELEVATION`](CHANGEELEVATION-Command).
- Contour lines work too: polylines at their elevations, added as standard breaklines.
- Undo removes the breaklines again.
