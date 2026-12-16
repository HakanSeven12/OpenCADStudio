---
summary: Swaps the TIN surface edge nearest a pick, as an edit kept in the surface's definition.
related: SURFACEADDPOINT, SURFACEDELETEPOINT
---

## Usage
1. `Pick a point on the surface`: click on or near the edge.

The edge nearest the pick is turned to join the other two corners of the two triangles beside it: the edit is added to the end of the surface's definition and the surface is rebuilt. Undo removes it.

## Notes
- An edge with a triangle on one side only, or whose two triangles do not make a convex shape, is not swapped.
- Refused surfaces are left unchanged, as for SURFACEADDPOINT.
