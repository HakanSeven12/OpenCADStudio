---
summary: Opens the Selection Sets palette, which lists the selection sets saved in the drawing and selects, saves, changes, renames, deletes, hides and isolates them.
related: NAMEDSELCLOSE, NAMEDSEL, GROUP, QSELECT
ribbon: Home tab › Groups panel (expanded)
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
| **Unhide** | Shown in place of **Hide** when Hide (or [`HIDEOBJECTS`](HIDEOBJECTS-Command)) hid members of the picked set and has none of them left to hide in this space. Shows those members again; other hidden objects stay hidden. Undo takes it back. |
| **Unisolate** | Shown in place of **Isolate** when the isolation keeps only members of the picked set. Ends the isolation, as [`UNISOLATEOBJECTS`](UNISOLATEOBJECTS-Command) does: every hidden object shows again, also those of other sets and those the drawing saved as invisible. |

## Show hidden and locked
With **Show hidden and locked** on, the members of the picked set show and can be edited, also when they are hidden or locked:
- A member that is hidden shows, with its lines and text faded. It is hidden when its layer is off, frozen or left out by [`LAYWALK`](LAYWALK-Command), when it is invisible, or when [`HIDEOBJECTS`](HIDEOBJECTS-Command) or [`ISOLATEOBJECTS`](ISOLATEOBJECTS-Command) hides it.
- A member on a locked layer can be picked and edited. The objects that are not in the set stay hidden and locked.
- A click on a set selects all its members in the current space, the hidden and locked members too.
- A click on another set shows that set in place of the last one.

The option changes only the screen. It does not change the drawing, a layer or the undo history, and a plot or an export shows the objects as their state says. An edit of a member is a normal edit, with its own undo step. The option ends when you clear the box, close the palette or delete the set, and it is off each time the palette opens. Members in another space do not show.

## Notes
- Quick Select and the Filter dialog can also save a set, or add to one, from their **Target** row.
- Each change is a [`NAMEDSEL`](NAMEDSEL-Command) step, so it is one undo step, as at the command line.
- The palette shows the sets of the drawing tab that is open, and follows an undo, a redo and a change of tab.
- A set name has no spaces.
