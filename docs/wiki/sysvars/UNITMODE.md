---
summary: Sets whether feet, inches and fractions are shown in the form they are typed.
type: Integer
saved: Drawing
default: 0
related: LUNITS, LUPREC, DIMZIN, UNITS
---

## Values
| Value | Meaning | Engineering | Architectural | Fractional | Surveyor angle |
|---|---|---|---|---|---|
| 0 | Display form | `1'-5.50"` | `1'-5 1/2"` | `17 1/2` | `N 45d E` |
| 1 | Input form | `1'5.50"` | `1'5-1/2"` | `17-1/2` | `N45dE` |

## Notes
- It applies to lengths outside dimensions, for example in [`ID`](ID-Command), [`DIST`](DIST-Command), the Properties palette and prompt defaults. Dimension text keeps the display form.
- Decimal and scientific lengths are the same in both forms.
- A length or a surveyor angle shown in the input form can be typed back as it is.
- Surveyor angles ([`AUNITS`](AUNITS-System-Variable) 4) have no spaces in the input form. Angle text in dimensions keeps the spaces.
