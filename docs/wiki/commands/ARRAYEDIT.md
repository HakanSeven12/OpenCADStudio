---
summary: Edits an associative array: its counts and spacing, its source objects, or single items.
related: ARRAYRECT, ARRAYPOLAR, ARRAYPATH, BEDIT, EXPLODE
ribbon: Home tab › Modify panel (slide-out)
---

## Usage
1. Select array, or select one array before you start the command.
2. Enter an option, or press Enter to exit.

## Options
| Option | What it does |
|---|---|
| **Source** (`S`) | Opens the objects that every item repeats in the Block Editor. When you save and close it, all items update. |
| **REPlace** (`REP`) | Shows other objects in place of some items, such as another column at the corners of a grid. Select the objects and press Enter, specify their base point, then click the items and press Enter. The objects you selected stay in the drawing. |
| **Move item** (`M`) | Select item, then specify a base point and a second point. Only that item moves. |
| **Erase item** (`E`) | Select item. Only that item is removed from the array. |
| **Columns** (`C`), **ROws** (`RO`), **Levels** (`L`) | Changes the count, then the distance between them. Enter keeps the value shown. A polar or path array has **Items** (`I`) instead of Columns. |
| **Reset** (`R`) | Puts back every moved, erased or replaced item. |
| **eXit** (`X`) | Ends the command. |

## Notes
- You can also change counts and spacing in the Properties palette or with the array's grips.
- Moved, erased and replaced items keep their changes when you later change counts or spacing, until you use Reset.
- If the selected object is not an associative array, an error is shown.
- Item edits can be undone.
