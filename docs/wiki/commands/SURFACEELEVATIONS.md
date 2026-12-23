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
| **Colors** | **Rainbow, red high** (violet low, red high), **Terrain**, **Blue**, **Grey**, **Mountain** (green low, through yellow, to orange high), **Depth** (dark blue at the deepest, through lighter blues, to white at the top), **Mountain and depth** (see below) or **Blue to yellow** (dark blue low, yellow high, evenly lighter all the way, so it reads the same for eyes that mix up red and green, and in grey print). |
| **Water level** | Shown for **Mountain and depth** only: the elevation where the depth colors end and the mountain colors start. |
| **Reverse** | The other way round: with the rainbow, red low. Greyed out for **Mountain and depth**. |
| **Fade the colors into each other** | Divides the ranges into thin ones, up to 63 in all, so the colors blend. |
| **Transparency, %** | 0 to 90: how far what lies under the surface shows through. It is the surface's own transparency. Left empty, it stays as it is. |
| **Colors at true height in 3D** | For other programs that open the drawing. Off, they fill the colors in a 2D plan and draw them at elevation 0 in a 3D view. On, a 3D view shows them on the surface in place of its triangles, and a 2D plan shows only their edges. |

The bar under the fields shows the colors from low to high. **Apply** colors the surface and keeps the panel open; **Remove colors** takes the colors away.

### Mountain and depth
For ground around a water level or a pit: **Depth** colors below the water level and **Mountain** colors above it.
- The change lies exactly on the level. No range runs across it, whether the ranges are a number, a height or faded, and the two sides together stay within 63 ranges.
- Each side spreads over its own colors: the deepest point is the darkest blue and the range just under the level white; the range just over it is green and the highest point orange.
- A number of ranges is shared out between the sides by their height, at least one each. Ranges of a height lie on its multiples, and the ranges next to the level stop at it.
- A level at or below the lowest elevation gives mountain colors only; at or above the highest, depth colors only. FROM and TO count as the lowest and highest.
- There is no level unless one is given: the panel says so and Apply waits.

For scripts, the same as one line:
`SURFACEELEVATIONS SURFACE "<surface>" [RANGES <count> | EVERY <height>] [FROM <elevation>] [TO <elevation>] [COLORS RAINBOW|TERRAIN|BLUE|GREY|MOUNTAIN|DEPTH|BLUEYELLOW] [REVERSE YES|NO] [FADE YES|NO] [TRANSPARENCY <0-90>] [TRUEHEIGHT YES|NO]`, or with `COLORS MOUNTAINDEPTH ZERO <water level>` (no REVERSE), or `SURFACEELEVATIONS SURFACE "<surface>" OFF`. Typed this way the colors do not fade unless FADE YES is given. ZERO goes only with MOUNTAINDEPTH, which needs it.

## Notes
- The colors are drawn in plan, under the surface's triangles and contours. What is outside the first and last range has no color.
- The surface's style is set to show its elevations. Other surfaces with the same style show theirs too if they have any.
- The ranges stay when the surface is edited and their areas are measured again; their elevations do not move with the surface. Run the command again to fit them to the new limits.
- `SURFACEELEVATIONBANDS` makes separate objects of the bands instead.
- One UNDO takes the change back.
- The drawing keeps each range's elevations and color, not the name of the scheme or the water level. The panel starts from **Rainbow** again; run it with the same choices to fit new limits.
