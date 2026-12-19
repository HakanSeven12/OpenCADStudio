---
summary: Colors a surface by elevation, in ranges or fading from color to color. The colors are the surface's elevation analysis and are kept in the drawing.
related: SURFACEELEVATIONBANDS, SURFACESLOPEBANDS, SURFACERAISE, CREATETINSURFACE
---

## Usage
`SURFACEELEVATIONS` (**Elevation Colors** in the Surfaces list) opens a panel. A selected surface is filled in.

| Field | What it sets |
|---|---|
| **Surface** | The surface to color. |
| **Number of ranges** / **Height of a range** | The elevations divided into this many ranges, or into ranges of this height that start on its multiples (0.25 gives 10.00, 10.25, 10.50 ...). |
| **From / to elevation** | Where the colors start and end. Left empty, the surface's lowest and highest elevation, shown in grey. |
| **Colors** | **Rainbow, red high** (violet low, red high), **Terrain**, **Blue** or **Grey**. |
| **Reverse** | The other way round: with the rainbow, red low. |
| **Fade the colors into each other** | Divides the ranges into thin ones, up to 63 in all, so the colors blend. |
| **Transparency, %** | 0 to 90: how far what lies under the surface shows through. It is the surface's own transparency. Left empty, it stays as it is. |
| **Colors at true height in 3D** | For other programs that open the drawing. Off, they fill the colors in a 2D plan and draw them at elevation 0 in a 3D view. On, a 3D view shows them on the surface in place of its triangles, and a 2D plan shows only their edges. |

The bar under the fields shows the colors from low to high. **Apply** colors the surface and keeps the panel open; **Remove colors** takes the colors away.

For scripts, the same as one line:
`SURFACEELEVATIONS SURFACE "<surface>" [RANGES <count> | EVERY <height>] [FROM <elevation>] [TO <elevation>] [COLORS RAINBOW|TERRAIN|BLUE|GREY] [REVERSE YES|NO] [FADE YES|NO] [TRANSPARENCY <0-90>] [TRUEHEIGHT YES|NO]`, or `SURFACEELEVATIONS SURFACE "<surface>" OFF`. Typed this way the colors do not fade unless FADE YES is given.

## Notes
- The colors are drawn in plan, under the surface's triangles and contours. What is outside the first and last range has no color.
- The surface's style is set to show its elevations. Other surfaces with the same style show theirs too if they have any.
- The ranges stay when the surface is edited and their areas are measured again; their elevations do not move with the surface. Run the command again to fit them to the new limits.
- `SURFACEELEVATIONBANDS` makes separate objects of the bands instead.
- One UNDO takes the change back.
