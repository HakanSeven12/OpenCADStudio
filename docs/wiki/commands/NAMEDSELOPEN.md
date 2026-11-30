---
summary: Opens the Selection Sets palette, which lists the selection sets saved in the drawing and selects, saves, changes, renames, deletes, hides and isolates them.
related: NAMEDSELCLOSE, NAMEDSEL, GROUP, QSELECT
ribbon: Home tab › Groups panel
---

## Usage
1. Run `NAMEDSELOPEN`, or click **Selection Sets** on the ribbon. The palette lists the sets of the drawing.
2. Click a set to select its members. Shift+click adds its members to the selection.
3. Use the buttons to change the picked set.

## The list
Each row shows the name of a set and the number of its members. A number in brackets tells how many members you cannot pick now: they are erased, in another space, hidden, or on a locked layer while `PICKLOCKED` is off. A click selects only the members that you can pick, and the command line tells how many it left out, and why.

## Buttons
| Button | What it does |
|---|---|
| **Save…** | Saves the selected objects as a new set under the name that you type. With nothing selected, it asks you to select objects first. |
| **Add** | Adds the selected objects to the picked set. With nothing selected, it asks you to select objects first. |
| **Remove** | Removes the selected objects from the picked set. With nothing selected, it asks you to select objects first. |
| **Rename** | Gives the picked set a new name. A double-click on a row does the same. |
| **Delete** | Deletes the picked set. Its objects do not change. |
| **Hide** | Hides the members of the picked set, as [`HIDEOBJECTS`](HIDEOBJECTS-Command) does. |
| **Isolate** | Shows only the members of the picked set, as [`ISOLATEOBJECTS`](ISOLATEOBJECTS-Command) does. [`UNISOLATEOBJECTS`](UNISOLATEOBJECTS-Command) shows all objects again. |

## Notes
- Each change is a [`NAMEDSEL`](NAMEDSEL-Command) step, so it is one undo step, as at the command line.
- The palette shows the sets of the drawing tab that is open, and follows an undo, a redo and a change of tab.
- A set name has no spaces.
