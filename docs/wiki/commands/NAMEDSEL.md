---
summary: Saves selection sets by name in the drawing, and recalls, changes, renames, deletes and lists them.
related: NAMEDSELOPEN, SELECT, GROUP, QSELECT, SELECTPREVIOUS
---

The [`NAMEDSELOPEN`](NAMEDSELOPEN-Command) palette does the same with buttons.

## Usage
1. Select objects, or run the command with nothing selected.
2. Type `NAMEDSEL`. The command asks for an option.
3. Choose an option, then type the name of the set. The name steps suggest the names of the saved sets.

## Options
| Option | What it does |
|---|---|
| **Save** | Saves the selected objects as a set. With nothing selected, it asks you to select objects first. A name that is in use already (in any case) replaces that set. |
| **Recall** | Adds the members of a set to the selection, with grips. |
| **Add** | Adds the selected objects to a set. Objects that are in the set already stay in it once. With nothing selected, it asks you to select objects first. |
| **Remove** | Removes the selected objects from a set. With nothing selected, it asks you to select objects first. A set with no members stays, and you can add objects to it later. |
| **Rename** | Gives a set a new name. |
| **Delete** | Deletes a set. Its objects do not change. |
| **?** | Lists the sets and the number of objects in each. |

## At "Select objects:"
Type **N** (Named) at any "Select objects:" prompt, then the name of a set. Its members are added to the selection, or removed from it in Remove mode. It works as the **G** (Group) option does.

## Command-line form
`NAMEDSEL [SAVE <name> <handle>... | RECALL <name> | ADD <name> <handle>... | REMOVE <name> <handle>... | RENAME <old> <new> | DELETE <name> | ?]`

The handles are hexadecimal. This form suits scripts.

## Notes
- A set is not a group. A set selects its objects, but they do not act as one object, and the set does not show in the group lists.
- Recall selects only the members that you can pick now: the members in the current space that are not hidden, and that are not on a locked layer while `PICKLOCKED` is off. The command line tells how many members it left out, and why.
- To see and edit the hidden and locked members of a set for a time, use **Show hidden and locked** in the [`NAMEDSELOPEN`](NAMEDSELOPEN-Command) palette.
- [`QSELECT`](QSELECT-Command) and [`FILTER`](FILTER-Command) can save their matches as a set, or add them to a set or remove them, with their **Target** row.
- An erase does not change a set. When you undo the erase, the object is in its set again.
- Save, Add, Remove, Rename and Delete are each one undo step. An Add or a Remove that changes no member takes no undo step.
- The sets are saved in the drawing, in DWG and DXF files. A drawing with no sets gets no extra data.
- A set name has no spaces and has at most 255 characters.
