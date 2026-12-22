---
summary: Controls stepping through objects that overlap under the cursor, and the list to pick from.
type: Integer
saved: Program settings
default: 0 (Off)
related: DSETTINGS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Off. A click picks one object. |
| 1 | On, without the list. A badge at the cursor shows where objects overlap; Tab steps through them. |
| 2 | Same as 1, and a click where objects overlap opens a list of the objects under the cursor. |

## Notes
- Tab highlights the next object under the cursor and Shift+Tab the one before; Shift+Space also highlights the next. A click picks the highlighted object. The highlight stays while the cursor moves inside the pick box (`PICKBOX`).
- Tab keeps its other jobs first: command suggestions, object snaps, dynamic input fields, table cells and grip menus.
- Hatches and shaded solids are among the objects. The members of a group count as one object while groups are picked whole (`PICKSTYLE`).
- You can also turn it on in the Selection Cycling tab of [`DSETTINGS`](DSETTINGS-Command), in Options › Selection, or from the status bar.
