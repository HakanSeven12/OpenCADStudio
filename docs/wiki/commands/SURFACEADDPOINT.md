---
summary: Adds a point to a TIN surface as an edit kept in the surface's definition.
related: SURFACEDELETEPOINT, SURFACESWAPEDGE, SURFACERAISE
---

## Usage
1. `Pick a point on the surface`: click where the point goes.
2. `Elevation of the new point`: type the elevation, or press Enter to keep the surface's elevation there.

The edit is added to the end of the surface's definition and the surface is rebuilt. Undo removes it.

## Notes
- A surface whose definition cannot be rebuilt in the program (for example one that keeps elevation analysis ranges, or is built from a file the drawing does not hold) is left unchanged, and the command line says why.
