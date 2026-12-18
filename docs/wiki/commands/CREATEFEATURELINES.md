---
summary: Converts lines, arcs and polylines into feature lines, with a window for site, name, style, layer, elevations and weeding.
related: DRAWFEATURELINE, CREATEFEATURELINE, CREATEFEATURELINEFROMALIGN, EDITFEATURELINE, CREATESITE
---

## Usage
1. `Select lines, arcs, polylines or 3d polylines to convert to feature lines or [Xref]`: select the objects and press Enter.
2. In the **Create Feature Lines** window set:
   - **Site**: an existing site, `<None>`, or a new site from the button beside the list (Site Properties opens for it).
   - **Name**: off by default. When on, the name template (`Feature <[Next Counter(CP)]>` to start with) names the lines; its button opens Name Template with the number style, starting number and increment.
   - **Style**: off by default (no style); when on, the feature line style chosen.
   - **Layer**: a named layer, the current layer, or each object's own layer.
   - **Conversion options**: **Erase existing entities** (on), **Assign elevations** and **Weed points**.
3. Press **OK**. With **Assign elevations** on, the **Assign Elevations** window comes next; with **Weed points** on, **Weed Vertices** comes after it.

## Assign Elevations
- **Elevation**: every point takes this elevation. 3D polylines keep their own elevations.
- **From surface** (when the drawing has a surface; chosen to start with then): every point takes the surface's elevation. **Insert intermediate grade break points** adds a point wherever a straight segment crosses a surface triangle edge. **Relative elevation to surface** adds the value typed to the surface's elevation.
- **From gradings** is not available yet.

## Weed Vertices
Removes points that add little: a point goes when the bend there is under the **Angle**, and the segment left by removing it is no longer than the **Length**. **3D distance** removes points closer than that to the point kept before. The heading shows how many vertices the factors remove. Arcs keep their ends.

## Notes
- Each object makes one feature line; polyline arcs stay arcs, and a closed polyline makes a closed feature line.
- The command line reports how many feature lines were added and to which site.
- The **Xref** option is offered at the prompt, but objects picked inside references are not used by this command yet.
- [`CREATEFEATURELINE`](CREATEFEATURELINE-Command) converts objects at once, without the window.
