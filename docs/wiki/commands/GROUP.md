---
summary: Creates a named group from the selected objects, or lists, renames and edits groups.
related: UNGROUP
ribbon: Draw tab › Groups panel
---

## Usage
1. Select objects, then press Enter. If objects are already selected, this step is skipped.
2. Enter group name: type a name, or press Enter to use the suggested name shown in brackets.

The command line confirms that the group was created.

## Command-line form
Type `GROUP` followed by a keyword to manage existing groups. These forms suit scripts.

| Form | What it does |
|---|---|
| `GROUP LIST` (or `GROUP ?`) | Lists every group with its number of objects. |
| `GROUP RENAME <old name> <new name>` | Renames a group. The new name must not already be used. |
| `GROUP ADD <name> [handle ...]` | Adds objects to a group, by handle, or the selected objects if no handles are given. |
| `GROUP REMOVE <name> [handle ...]` | Removes objects from a group, by handle, or the selected objects if no handles are given. |

### -GROUP
`-GROUP` asks its questions on the command line in a fixed order, the way scripts and LISP routines drive it:

`Enter a group option [?/Order/Add/Remove/Explode/REName/Selectable/Create] <Create>:`

| Option | Then asks for |
|---|---|
| `Create` | a name (`*` makes an unnamed group, named `*A1`, `*A2`, ...), a description, then the objects |
| `Add` / `Remove` | the group's name, then the objects to add or remove |
| `Explode` | the group's name; the group goes, its objects stay |
| `REName` | the group's name, then its new name |
| `Selectable` | the group's name, then whether to switch it between selectable and unselectable |
| `Order` | the group's name, the position of the first object to move, the position to move it to and how many objects move; `Reverse order` reverses the whole group |
| `?` | the names to list (wildcards allowed) |

A name or description with spaces is typed in double quotes, for example `-GROUP C "Beam 1" "Top bars"`.

## Notes
- Objects on locked layers are left out of a new group.
- [`PICKSTYLE`](PICKSTYLE-System-Variable) controls whether picking one member selects the whole group, and [`GROUPDISPLAYMODE`](GROUPDISPLAYMODE-System-Variable) controls how a picked group is shown.
