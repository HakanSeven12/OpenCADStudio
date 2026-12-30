---
summary: Turns the Quick Properties panel on or off for selected objects.
type: Integer
saved: Program settings
default: 0 (Off)
related: QPLOCATION, QUICKPROPERTIES, PROPERTIES, ROLLOVERTIPS
---

## Values
| Value | Meaning |
|---|---|
| 0 | The Quick Properties panel is off. |
| 1 | The panel opens when you select objects. |
| 2 | The panel opens only for the kinds of object in its list. |

## Notes
- The Quick Properties button on the status bar and the [`QUICKPROPERTIES`](QUICKPROPERTIES-Command) command switch between 0 and the value used last.
- Which properties the panel shows, and which kinds of object are in its list, is set on the **Properties** page of the [`CUI`](CUI-Command) window.
