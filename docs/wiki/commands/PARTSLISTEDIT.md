---
summary: Edits the parts list of a layout viewport - the order, item numbers and names of its parts, and which ones its table and balloons show.
related: PARTSLIST, AUTOBALLOON
ribbon: Annotate tab › Parts panel
---

## Usage
1. On a layout, select the viewport, its parts table or one of its balloons. This step is skipped when one is selected already or the layout has only one viewport.
2. Change the list in the window and choose **OK**. The table and the balloons change together, in one undo step.

A double-click on the parts table or on a balloon opens the same window.

## Options
- **Detail level**: how deep the assembly is taken apart, as **Level** of PARTSLIST. The list is numbered anew; names and what is left out are kept.
- **Take Assembly Apart**: lists the parts of the selected subassembly in its place, whatever the level.
- **List Assembly as One**: lists the subassembly the selected part came from as one item, for example one that is bought complete.
- **Show**: clear it to leave the part out of the table and of the balloons.
- **Item**: the number in the table and in the balloon. It may hold letters, such as 10A. A part with no number is listed without a balloon.
- **Part**: the name shown. Empty, it is the block's name. The block itself is not renamed.
- **Move Up**, **Move Down**: move the selected row.
- **Sort by Item**, **Sort by Name**: put all the rows in that order.
- **Renumber**: numbers the rows shown 1, 2, 3 and so on from the top.
- **Show All**: shows every part.
- **Reset**: takes back everything set here, the level too.

## Notes
- What is set is kept in the drawing with the viewport, and PARTSLIST and AUTOBALLOON use it when they run again. Parts added to the model since then come last, with the next numbers.
- Balloons that were moved stay where they are.
- The quantities are counted from the model and cannot be typed.
