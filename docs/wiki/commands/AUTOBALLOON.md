---
summary: Numbers the parts a layout viewport shows, with a balloon and a leader for each, by the item numbers of PARTSLIST.
related: PARTSLIST, PARTSLISTEDIT, MLEADER, MLEADERALIGN, STEPIN
ribbon: Annotate tab › Parts panel
---

## Usage
1. On a layout, select the viewport. This step is skipped when the viewport is selected already or is the only one of the layout.

Each balloon goes to the nearest free place beside its part, clear of the model, the tables and the other balloons, and its leader points at a place where the part is seen. Of a part placed several times, the one easiest to reach is pointed at. The leaders do not cross each other, and keep off other parts and off what is drawn on the sheet, wherever there is room for that. Run it again on the same viewport to replace its balloons, for example after changing the view. With a viewport selected, the command is also in the right-click menu.

## Notes
- A subassembly that PARTSLIST lists as one item gets one balloon, which points at one of its solids.
- Each block gets one balloon, however many times it is placed. Blocks that PARTSLIST counts as the same item each get theirs, with the same number.
- A part that others hide, or that is too small to be seen at the viewport's scale, gets no balloon; the command line tells how many. PARTSLIST still lists them.
- The number is as high as the current dimension style's text.
- The balloons are ordinary multileaders with a circle block. The grip in the circle moves the circle alone and leaves the arrow on the part; the grip at the arrow moves the arrow alone.
- Running the command again places all the balloons anew. PARTSLISTEDIT changes their numbers and leaves them where they are.
