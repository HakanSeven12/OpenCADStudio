---
summary: Sets the units of an inserted block or drawing whose own insertion units are Unitless.
type: Integer (0–24)
saved: Program settings
default: 0
related: INSUNITS, INSUNITSDEFTARGET, INSERT, UNITS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Unitless: a side with no units is not converted, so nothing is scaled. |
| 1 to 24 | The units of [`INSUNITS`](INSUNITS-System-Variable): 1 Inches, 2 Feet, 4 Millimeters, 6 Meters, and so on. |

## Notes
- The value is used for an inserted block or drawing whose units are 0 (Unitless): a block whose insertion unit is Unitless, or a drawing or reference whose [`INSUNITS`](INSUNITS-System-Variable) is 0. The scale of the inserted reference is then the ratio of the two units, as for content with its own units.
- The default is 0, so a unitless block keeps its size. Set 1 (Inches) to scale it as the Reference Application does by default.
- Set it in **Options** › **User Preferences** › **Insertion scale** › **Source content units**.
