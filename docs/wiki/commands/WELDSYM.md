---
summary: Places a welding symbol (ISO 2553, system A) with the weld type, side, size, length, all-around and field weld marks and a tail note.
related: SURFSYM, POWERDIM, LEADER
ribbon: Annotate tab › Symbols panel
---
## Usage
1. Pick the arrow point on the joint.
2. Pick where the reference line starts. The line runs away from the arrow, to the right or to the left.
3. Choose the weld: **Fillet**, **Square**, **V**, **Bevel**, **U**, **Plug**, **sPot**, **sEam** or **None**.
4. Choose the side: **Arrow side** (the symbol on the solid reference line), **Other side** (on the dashed identification line) or **Both sides** (a symmetric weld, without the dashed line).
5. Type the weld size, such as `a5` or `z7`, or press Enter for none. It is written left of the symbol.
6. Type the weld length, such as `100` or `3x50 (100)`, or press Enter for none. It is written right of the symbol.
7. Answer **Yes** or **No** for **Weld all around** (a circle at the bend) and **Field weld** (a flag at the bend).
8. Type a tail note, such as a welding process number or a reference, or press Enter for none. A note adds the tail fork at the end of the reference line.

## Notes
- The symbol is drawn with the current dimension style's text height and text style, scaled as its dimensions are.
- It is made of ordinary lines, arcs, circles, filled triangles and texts on the current layer, in one undo step.
- The dashed identification line is drawn below the reference line.
