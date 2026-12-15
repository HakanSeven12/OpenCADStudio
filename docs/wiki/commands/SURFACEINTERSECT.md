---
summary: Draws the 3D lines where two TIN surfaces cross, as one object that follows the surfaces when they change.
related: CREATESURFACE, QUICKPROFILE, CREATESURFACEPROFILE
---

## Usage
1. `Select the first surface`: pick a TIN surface.
2. `Select the second surface`: pick the other one.
3. `Press Enter to create the intersection or [Minimum length]`: Enter draws it on the current layer. `M` sets the shortest string kept (drawing units, 0.001 by default).

The command line reports how many strings were found, how many are closed and their total length, and the area where the two surfaces coincide, if any.

## What is drawn
- A 3D polyline along every line where the two surfaces are at the same height. Every point is on both surfaces. A line ends where either surface ends; a mound poking through a plane gives a closed ring.
- Where the surfaces lie on each other over an area (within a micrometre), the edge of that area is drawn in grey instead.
- All of it is one object. When either surface changes, the lines are worked out again.
- EXPLODE turns it into plain 3D polylines (for export); those no longer follow the surfaces.

## Notes
- The surfaces are cut exactly along all their triangle edges, so the lines have no gaps between triangles.
- One UNDO removes the whole intersection.
