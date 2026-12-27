---
summary: Changes a corridor's regions, how often each applies its assembly, and its width, level and surface targets.
related: CREATECORRIDOR, REBUILDCORRIDOR, VIEWEDITCORRIDORSECTION
---

## Usage
1. For width and level targets, first select the lines to follow in the drawing: lines, polylines, 3D polylines, feature lines or alignments for a width, 3D polylines or feature lines for a level.
2. Run the command (**Corridor Properties** in the Civil tools). It opens on the selected corridor, or on the first one; the list at the top changes it.
3. Pick a region in the list. **Split region** cuts it in two at its middle; **Remove region** takes it away and leaves its stretch without a road.
4. Change its name, stations and assembly, its frequencies and its targets.
5. Press **Apply**. The corridor is written and built again.

| Setting | What it sets |
|---|---|
| **Along tangents**, **curves**, **spirals**, **vertical curves** | The distance between sections on each kind of stretch. |
| **Stations on curves** | At an increment, by curvature (the **Mid-ordinate** is how far the curve may stand off the straight between two sections), or both. |
| **At …** | More sections at the points named. |
| **Targets** | For each part of the assembly that takes one: the surface its slope runs to, the lines its width runs to, or the lines its outer edge takes its level from. **Use selected** takes the lines selected before the panel was opened; of several, the nearest is used unless **To the farthest of the lines** is ticked. |

## Notes
- Each **Apply** is one undo step.
- The regions of a baseline cannot overlap, and must stay on the alignment. A gap between two is allowed.
- A new assembly clears the region's targets: they belonged to the parts of the old one.
- A corridor that is built is written with its new sections. When rebuilding it here would lose some of them (a target or a superelevation that is not followed), it can be looked at but not changed.
- A width target can be an alignment, such as the edge of a widening or the ramp beside a road. The alignment the region itself runs along is not taken.
- A level target moves the outer edge of a lane, shoulder or other strip to the elevation of the line and gives the strip the slope that takes it there, in place of its own or the superelevation's. It does not change the width.
- Where a line does not reach a section, that section keeps the assembly's shape, and the rebuild says so.
- Only targets OpenCAD Studio follows are offered. Any other target of a region is counted and kept as it is.
- The parameter names written for new targets are those of the stock subassemblies (TargetHA for a width, TargetVA for a level, TargetDTM for a surface). Other programs ignore a target its subassembly does not define.
