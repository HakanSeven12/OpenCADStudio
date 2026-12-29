---
summary: Sets which parts of objects a Ctrl+click picks.
type: Integer (bit sum, 0–15)
saved: Program settings
default: 11 (edges, faces and vertices)
related: SELECTIONCYCLING, QSELECT, PICKBOX, PRESSPULL
---

## Values
Add the values you want.

| Value | Meaning |
|---|---|
| 0 | None. Ctrl+click picks whole objects. |
| 1 | Segments of polylines, and edges of solids, surfaces, regions and meshes. |
| 2 | Faces of solids, surfaces, regions and meshes. |
| 4 | Closed areas between objects, on the working plane or drawn on a flat face. |
| 8 | Vertices of polylines, solids, surfaces and meshes. |

## Notes
- The same choices are in the menu of **Selection Filtering** in the status bar, and in the **Selection** panel of the Home tab in 3D Modeling and 3D Basics. The buttons work while a command runs.
- While Ctrl is held, the part under the cursor glows; only the kinds that are on do. A vertex or an edge is taken when the cursor is close to it, otherwise the face or the segment.
- See [Parts of objects](Selecting-Objects#parts-of-objects) for what the picked parts can be used for.
