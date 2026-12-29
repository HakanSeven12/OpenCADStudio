---
summary: Trims every object that crosses a cutting boundary, on one side of it, in a single step.
related: TRIM, EXTEND, CLIP
---

## Usage
1. Type `EXTRIM`.
2. At `Select cutting boundary:`, pick a line, arc, circle, polyline, ellipse or spline.
3. At `Click the side to trim away:`, click on the side you want to remove. A preview shows what is removed.
4. Everything that crosses the boundary is cut, and the parts on the clicked side are removed.

## Notes
- Objects that the boundary does not cut stay as they are, also when they lie completely on the clicked side. To erase those too, type `E` (**Erase uncut objects**) before you click the side.
- A picked line is treated as an endless line, so it cuts across the whole drawing. Other boundaries are used as drawn.
- The pieces keep the layer, color and other properties of the object. Lines, arcs, ellipses, splines and lightweight polylines keep their type; a circle becomes an arc. Rays and construction lines keep the ends that run on. Only old-style 2D and 3D polylines become lightweight polylines.
- Press Enter or Esc to cancel before you click a side.
- If nothing crosses the boundary, the command says so and you can click another side.
