---
summary: Sets whether the drawing is imperial or metric, for the sizes of hatch patterns and linetypes from the program's library.
type: Integer
saved: Drawing
default: 1 (Metric) for a new drawing; 0 (Imperial) for a file that does not store it
related: INSUNITS, HATCH, LINETYPE, UNITS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Imperial: a new hatch uses each pattern of the program's library at its size in inches, and a linetype loads from the library at its size in inches. |
| 1 | Metric: patterns and linetypes keep their size in millimetres, as the library holds them. |

## Notes
- The ISO patterns and linetypes keep their millimetre size in both. A pattern or linetype from your own file keeps its size.
- Changing the variable does not change hatches or linetypes already in the drawing: they keep their stored definitions.
- It also picks the metric or imperial defaults of center marks and of the dimension break size. In a drawing with no insertion unit, 1 picks the metric annotation scale list.
