---
summary: Clips objects to a rectangle or a closed object in plan, keeping the part inside, the part outside or both.
related: SECTIONCULL, TRIM, BREAK
---

## Usage
1. Optionally select the objects to clip first. With nothing selected, every object in the current space is clipped.
2. Choose which part stays: **Inside**, **Outside** or **Both** (both parts as separate objects).
3. Choose the boundary: **Rectangle** (two corners) or **Object** (the handle of a closed polyline, circle, ellipse or spline).

A script or the command line can give it all on one line: `CLIPBOUNDARY Inside Rectangle 0,0 100,50` or `CLIPBOUNDARY Outside Object 2F`.

## Notes
- The clip is vertical: the boundary is taken in plan (world X and Y) with no limit in Z. Geometry on the boundary counts as inside.
- Lines, 3D polylines, polylines (arc segments too), arcs, circles and meshes (MESH, polygon and polyface meshes) are cut where they cross the boundary, with Z interpolated along each cut segment. A line that leaves and comes back gives several pieces. A circle that is cut becomes arcs; a polyface mesh stays a polyface mesh.
- Splines are cut where they cross the boundary and the pieces stay splines.
- 3D solids, bodies, surfaces and regions are cut with the modelling kernel. In a convex boundary (a rectangle, or any closed shape without inward corners) **Outside** keeps the part beyond the boundary as one piece per boundary edge it crosses. In a boundary with inward corners, 3D solids and bodies are cut by the boundary's outline raised through them, and **Outside** keeps the part beyond it as one piece; a surface or region that crosses such a boundary stays whole and is reported.
- Points, block references and text stay or go by their insertion point.
- Every other object stays or goes whole. One that crosses the boundary stays and is reported, as are objects on locked layers.
- Every piece keeps the layer, colour, linetype, transparency, material and extended data of the object it came from. The whole clip is one undo step.
- Invisible objects are left alone.

## Automation
The `clip` control operation takes `boundary` (`{"rectangle":[x1,y1,x2,y2]}`, `{"polygon":[[x,y],…]}` or `{"handle":"2F"}`), `keep` (`inside`, `outside` or `both`), `handles` (or the selection, or the whole space), `keep_type`, `include_invisible` and `strict` (change nothing when any object fails). It answers with the handles that were cut (with their pieces), erased, left unchanged and failed, with a reason for each failure.
