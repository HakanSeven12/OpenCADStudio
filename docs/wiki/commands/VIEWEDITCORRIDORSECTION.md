---
summary: Shows a corridor's cross section station by station with the ground, and adds or removes sections.
related: EDITCORRIDORPROPERTIES, REBUILDCORRIDOR, SECTIONVOLUMES
---

## Usage
1. Run the command (**Corridor Section** in the Civil tools). It opens on the selected corridor, or on the first one.
2. Move along the road with the slider or **First**, **Previous**, **Next** and **Last**, or type a **Station** and press **Go** for the section nearest to it.
3. Pick a surface under **Ground** to draw it across the section. It starts as the surface the corridor's slopes run to, when there is one.
4. To add a section, type its station and press **Add section**. **Remove section** takes away the shown one, if it was added by hand.

## Notes
- Links coded Top are green, those coded Datum have the accent colour, and the ground is brown. Widths and heights are in one scale.
- The list gives each point's offset from the baseline (negative to the left), its elevation and its codes.
- Adding or removing a section is one undo step, and the corridor is built again.
- A corridor whose rebuild here would lose some of its sections can be looked at but not changed. When it cannot be rebuilt whole, the sections shown are those the drawing holds.
- Where a strip takes its crossfall from two strings (see EDITCORRIDORPROPERTIES), a cross marks where each string crosses the section, a dashed line joins them, and the slope it gives the strip is written over it and under the list.
- The widths and slopes of a single section cannot be changed: change the assembly, or give the region a target.
