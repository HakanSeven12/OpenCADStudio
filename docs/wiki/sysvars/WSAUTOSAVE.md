---
summary: Keeps the palettes, toolbars, menu bar and ribbon of a workspace when you switch to another one or close OCS.
type: Switch (0 or 1)
saved: Program settings
default: 1 (on)
related: WSCURRENT, WSSAVE, WSSETTINGS, WORKSPACE
---

## Values
| Value | Meaning |
|---|---|
| 0 | A workspace stays as it was saved; changes made while it was current are lost when you switch or close OCS. |
| 1 | Before switching, and when OCS closes, the current workspace keeps how its palettes, toolbars, menu bar and ribbon are now. |

## Notes
- The workspace is the only place the layout is kept: every palette (open or closed, docked or floating, the groups on each side and the palettes stacked in each), the toolbars and their button size, the menu bar, the ribbon and its hidden tabs and panels. With WSAUTOSAVE off, OCS starts with the workspace as it was saved.
- A menu bar or ribbon set to "Don't change" stays so.
- The changes go into your own customization file. If it cannot be written, they are kept for this session and the command line says so once.
- Save a workspace under a new name with WSSAVE.
- In the web app the workspace is kept on a switch only.
