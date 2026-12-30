---
summary: Sets what the tooltip shows when several objects are selected and you rest the cursor on one of them.
type: Integer
saved: Program settings
default: 2 (All shared properties)
related: ROLLOVERTIPS
---

## Values
| Value | Meaning |
|---|---|
| 0 | No tooltip on the selected objects. |
| 1 | The general properties of the selected objects. |
| 2 | All properties the selected objects share. |

## Notes
- A change in the tooltip is then made to all selected objects.
- With one object selected, the tooltip is that of any object.
- Not used while the Quick Properties panel is open: the tooltip does not show then.
