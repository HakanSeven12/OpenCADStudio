---
summary: Sets the units of the current drawing, for the scale of inserted content, when its INSUNITS is 0.
type: Integer (0–24)
saved: Program settings
default: 0
related: INSUNITS, INSUNITSDEFSOURCE, INSERT, UNITS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Unitless: a side with no units is not converted, so nothing is scaled. |
| 1 to 24 | The units of [`INSUNITS`](INSUNITS-System-Variable): 1 Inches, 2 Feet, 4 Millimeters, 6 Meters, and so on. |

## Notes
- The value is used for the current drawing when its [`INSUNITS`](INSUNITS-System-Variable) is 0 (Unitless). The scale of the inserted reference is then the ratio of the two units, as for content with its own units.
- The default is 0, so a unitless block keeps its size. Set 1 (Inches) to scale it as the Reference Application does by default.
- The same units scale a model that [`IMPORT`](IMPORT-Command) reads into such a drawing, and are the first choice of the **Unit** option of [`PDFATTACH`](PDFATTACH-Command), `DWFATTACH` and `DGNATTACH`.
- Set it in **Options** › **User Preferences** › **Insertion scale** › **Target drawing units**.
