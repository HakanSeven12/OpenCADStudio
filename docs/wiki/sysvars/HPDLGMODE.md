---
summary: Controls whether the Hatch settings panel is shown while HATCH runs.
type: Integer
saved: Program settings
default: 2
related: HATCH, HPASSOC
---

## Values
| Value | Meaning |
|---|---|
| 0 | The panel is not shown. Use the settings option of [`HATCH`](HATCH-Command) to open it. |
| 1 | The panel is always shown. |
| 2 | The panel is shown only when the ribbon does not show the **Hatch** tab, which has the same settings: with the ribbon closed or minimized, on a clean screen, or with that tab hidden. |

## Notes
- The arrow in the title bar of **Options** on the Hatch tab shows the panel beside the tab (1) and hides it again (2).
- The panel floats at the top left of the drawing area.
