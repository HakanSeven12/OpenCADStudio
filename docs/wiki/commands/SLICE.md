---
summary: Cuts 3D solids, surfaces or meshes with a plane or a surface, and keeps one side or both.
related: SECTIONPLANE, SECTION, INTERFERE, SUBTRACT
---

## Usage
1. Select solids, surfaces or meshes to slice, then press Enter. If you selected them before you start the command, this step is skipped.
2. Specify the first point on the slicing plane, or type an option. Press Enter to use **3points**.
3. Specify the second point. The two points draw the cut as a line, and the plane stands on it, perpendicular to the XY plane of the current UCS. If you chose an option, follow its prompts instead.
4. Specify a point on the side you want to keep, or press Enter (or type `B`) to keep both sides.

## Options
| Option | What it does |
|---|---|
| **planar Object** (`O`) | Uses the plane of a planar curve you select: an arc, circle, ellipse, spline or polyline. |
| **Surface** (`S`) | Cuts with a surface you select. Then select a sliced piece to keep, or keep both. |
| **Zaxis** (`Z`) | Specify a point on the plane, then a point on its normal axis. |
| **View** (`V`) | Uses a plane parallel to the current view through a point you specify. |
| **XY** / **YZ** / **ZX** (`XY`, `YZ`, `ZX`) | Uses a plane parallel to that plane of the current UCS through a point you specify. |
| **3points** (`3`) | Specify three points on the plane. |
| **Both** (`B`) | Keeps both pieces after the cut. |

## Command-line form
`SLICE X|Y|Z <value> [TOP|BOTTOM]` cuts the selected objects at once with a world plane, for example `SLICE Z 10`. The plane is perpendicular to the given axis at that value (Z if you give no axis). The lower side is kept unless you add `TOP`. This form suits scripts.

## Notes
- Selected objects that the plane misses stay as they are if they lie on the side you keep, and are erased if they lie on the other side. With both sides kept, they all stay. The command line reports how many.
- If the plane crosses none of the selected objects, nothing is changed and a message says so.
- A cutting surface must cross every selected object, or nothing is changed.
- A closed mesh whose volume cannot be cut is clipped face by face instead and stays a mesh, open along the cut.
- Objects on locked layers are not sliced.
- The cut is one undo step.
