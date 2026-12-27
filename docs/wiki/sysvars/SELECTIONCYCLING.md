---
summary: Controls stepping through the objects and vertices under the cursor, and the list to pick from.
type: Integer
saved: Program settings
default: 0 (Off)
related: SELECTIONMODES, DSETTINGS, DYNDIGRIP, GRIPSIZE, PICKBOX
---

## Values
| Value | Meaning |
|---|---|
| 0 | Off. A click picks one object. |
| 1 | On, without the list. A badge at the cursor shows where objects overlap; Tab steps through them. |
| 2 | Same as 1, and a click where objects overlap opens a list of the objects under the cursor. |

## Notes
- Tab highlights the next object under the cursor and Shift+Tab the one before; Shift+Space also highlights the next. A click picks the highlighted object. The highlight stays while the cursor moves inside the pick box (`PICKBOX`).
- After the objects, Tab goes on to the vertices near the cursor: the ends of lines and arcs and the vertices of polylines, the nearest first. The vertex shows as a hot grip and nothing is selected yet. A click selects its object and picks up that grip alone, even where other vertices lie on it; its dimensions then show (`DYNDIGRIP`). Shift+click leaves the grip hot without picking it up. One object and one vertex are enough.
- To step through the parts of objects (segments, edges, faces) instead, hold Ctrl over them, let go and press Tab; this works with the variable at 0 too. See `SELECTIONMODES`.
- A vertex is near within the pick box or the size of a grip, whichever is larger (`PICKBOX`, `GRIPSIZE`). Objects on locked layers and groups picked whole offer no vertices, and neither does a selection over `GRIPOBJLIMIT`. While a command selects objects, Tab steps through objects only. The badge and the list are for objects only.
- Tab keeps its other jobs first: command suggestions, object snaps, dynamic input fields, table cells and grip menus.
- Hatches and shaded solids are among the objects. The members of a group count as one object while groups are picked whole (`PICKSTYLE`).
- You can also turn it on in the Selection Cycling tab of [`DSETTINGS`](DSETTINGS-Command), in Options › Selection, or from the status bar.
