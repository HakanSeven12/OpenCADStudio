---
summary: Changes a corridor's regions, how often each applies its assembly, its width, level and surface targets, and the strips that take their crossfall from two strings.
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
| **Crossfall from two strings** | For each lane or strip of the assembly: two 3D polylines or feature lines whose slope it carries on. **Pick** steps aside to pick one in the drawing (press Enter to come back); **Clear** gives the strip its own slope again. Under the rows the panel shows the slope the strings give at the region's start. |
| **Lines it follows that are gone** | Shown when a line the corridor follows (a width or level target, or a crossfall string) is no longer in the drawing: what it was known by and where it was used. Under it the lines known by the same name, string name or layer, each with its length and first point, and whether it reaches the region; **Zoom** shows one in the drawing. The only one that fits is chosen, but nothing is put in until **Put it in the place of the one gone** is ticked. **Pick** steps aside to pick another line. |

## Notes
- Each **Apply** is one undo step.
- The regions of a baseline cannot overlap, and must stay on the alignment. A gap between two is allowed.
- A new assembly clears the region's targets: they belonged to the parts of the old one.
- A corridor that is built is written with its new sections. When rebuilding it here would lose some of them (a target or a superelevation that is not followed), it can be looked at but not changed.
- A width target can be an alignment, such as the edge of a widening or the ramp beside a road. The alignment the region itself runs along is not taken.
- A level target moves the outer edge of a lane, shoulder or other strip to the elevation of the line and gives the strip the slope that takes it there, in place of its own or the superelevation's. It does not change the width.
- Where a line does not reach a section, that section keeps the assembly's shape, and the rebuild says so.
- Crossfall from two strings: at every section the strip takes the slope from where the first string crosses it to where the second does (the level difference over the offset difference), turned outwards for the strip's side. The two strings can be named in either order. Where a string crosses a section more than once, the crossing nearest the strip's inner edge counts.
- A line that is gone: the corridor keeps the name, string name or layer of each line it follows. When one is erased (an import that replaces a line erases it and draws a new one), the corridor keeps the shape it was last built with and the command line says which line went; it does not fall back to the assembly's shape. Apply puts in all the ticked lines in one undo step and builds the corridor again. A line moved or edited keeps its handle: nothing is gone.
- Which slope wins: a level target on the strip's outer edge, then the two strings, then superelevation, then the assembly's own slope. A pavement course with a slope of its own keeps it.
- Where a string does not reach a section, or the two cross it less than 0.1 apart, or a string has no levels, that section keeps the assembly's shape: the slope of the last good section is not carried on. The rebuild names the region, the part and the string.
- The strings' corners are stations when the region's settings ask for the corners of width targets. Editing a string, undo and redo build the corridor again.
- The rule is kept with the corridor in the drawing and follows its region when the region is split; it goes when the region is removed or gets another assembly. Another program shows the sections as they were saved; if it rebuilds the corridor, the strip goes back to the assembly's own slope.
- Only targets OpenCAD Studio follows are offered. Any other target of a region is counted and kept as it is.
- The parameter names written for new targets are those of the stock subassemblies (TargetHA for a width, TargetVA for a level, TargetDTM for a surface). Other programs ignore a target its subassembly does not define.
