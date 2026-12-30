---
summary: Shows the properties of an object in a tooltip when you rest the cursor on it.
type: On/Off (0/1)
saved: Program settings
default: 1 (On)
related: ROLLOVEROPACITY, ROLLOVERSELECTIONSET, ROLLOVERPARAMS, QPMODE, SELECTIONPREVIEW
---

## Values
| Value | Meaning |
|---|---|
| 0 | No tooltip. |
| 1 | Rest the cursor on an object to see its properties. |

## Notes
- The tooltip stays while the cursor is on the object or in the tooltip, so you can change a value there. It changes the object under the cursor, not the selected one.
- Drag it by its title to move it; it then stays until you close it.
- Hold Ctrl over a solid, a surface, a mesh or a polyline to see the face, edge or vertex under the cursor.
- The tooltip does not show while a command runs, or while Quick Properties is open.
- Which properties it shows is set on the **Properties** page of the [`CUI`](CUI-Command) window.
- The Rollover Tips button on the status bar and Options › Selection switch it too.
