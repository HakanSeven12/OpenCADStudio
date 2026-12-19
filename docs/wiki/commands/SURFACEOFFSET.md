---
summary: Offsets a TIN surface up or down, all of it or inside closed boundaries, for example a finished surface down to each pavement layer. Each boundary at each offset becomes a new surface; the original stays as it is.
related: SURFACERAISE, CREATECROPSURFACE, CREATECOMPOSITESURFACE, SURFACEBOUNDEDVOLUME
---

## Usage
`SURFACEOFFSET` (**Offset Surface** in the Surfaces list) opens a panel. What is selected already, a surface or closed boundaries, is filled in.

| Field | What it sets |
|---|---|
| **Surface** | The surface to offset, from the list or with **Pick on screen**. |
| **Boundaries** | Closed polylines or circles: **Pick on screen**, select them and press Enter. With none, the whole surface is offset. |
| **Leave out** | Closed areas that get nothing (optional). |
| **Vertical offset** | In drawing units; a negative offset lowers. Several offsets separated by commas, such as `-0.04, -0.1, -0.23`, make a surface each. |
| **Name** | The name of the new surface. Left empty, the surface's name and the offset, such as `FSL -0.53`. |
| **Layer** | The layer of the new surfaces. |
| **Several boundaries** | **Separate surfaces**, numbered `(1)`, `(2)` and so on, or **One surface with several parts**. |

**Apply** makes the surfaces and keeps the panel open for the next boundaries. With several offsets each name ends with its offset.

For scripts, the same as one line (objects by their handles):
`SURFACEOFFSET SURFACE "<surface>" OFFSET <distance> [OFFSET <distance> ...] [BOUNDARY <handle> ...] [EXCEPT <handle> ...] [NAME "<name>"] [LAYER "<layer>"] [PARTS SEPARATE|ONE]`

## Notes
- The new surface has the original's own triangles, moved vertically. Only the triangles the boundary crosses are cut, exactly along it, so the depth is the offset at every point.
- Arcs are followed by short chords (0.3 mm off the arc at a radius of 100 m).
- Where the surface does not reach all of a boundary, the part it does reach is made, and the command line says how much is missing.
- A boundary that is not closed, crosses itself or has no surface inside is left out and named; the others are made.
- The new surfaces do not follow later changes of the original.
- To join the pieces into one surface use `CREATECOMPOSITESURFACE` with **Paste in order**.
- One UNDO removes everything the command made.
