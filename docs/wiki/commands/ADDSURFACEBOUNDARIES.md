---
summary: Adds a closed polyline to a TIN surface as an outer, show, hide or data clip boundary.
related: ADDSURFACEBREAKLINES, CREATESURFACE, CREATECROPSURFACE
ribbon: Civil tab › Create Ground Data panel › Surfaces
---

## Usage
1. `Select a TIN surface or press Enter for the newest empty one`: click the surface.
2. `Select a closed polyline to add as a boundary`: select it and press Enter.
3. Press Enter to add it, or **Type** for another kind of boundary first.

## Options
| Type | What it does |
|---|---|
| **Outer** | Hides the triangles outside the boundary. |
| **Show** | Shows the triangles inside it, also where another boundary hides them. |
| **Hide** | Hides the triangles inside it, for example under a building. |
| **Data clip** | Leaves out the points and breaklines outside it that are added after it. |

**Non-destructive** cuts the triangles an outer, show or hide boundary crosses along its line. Without it a crossed triangle is left out whole.

## Notes
- A surface needs points or breaklines first, see [`ADDSURFACEBREAKLINES`](ADDSURFACEBREAKLINES-Command).
- Undo removes the boundary again.
