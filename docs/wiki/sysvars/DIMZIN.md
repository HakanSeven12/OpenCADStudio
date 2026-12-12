---
summary: Sets which zeros of primary values are left out (leading, trailing, zero feet or inches).
type: Integer
saved: Drawing (in the dimension style)
default: The current dimension style's value
related: DIMSTYLE, DIMOVERRIDE
---

## Values
| Value | Meaning |
|---|---|
| 0 | Leaves out zero feet and zero inches (`6 1/2"`, `1'`) |
| 1 | Keeps zero feet and zero inches (`0'-6 1/2"`, `1'-0"`) |
| 2 | Keeps zero feet, leaves out zero inches (`0'-6 1/2"`, `1'`) |
| 3 | Leaves out zero feet, keeps zero inches (`6 1/2"`, `1'-0"`) |
| 4 | Leaves out leading zeros of decimals (`.50`) |
| 8 | Leaves out trailing zeros of decimals (`12.5`) |

Add 4 or 8 to one of 0 to 3 to set both: 12 leaves out leading and trailing zeros, 11 keeps the zero inches and leaves out trailing zeros.

## Notes
- The zero feet and zero inches setting also applies to engineering and architectural lengths outside dimensions, for example in the Properties palette. The command line does not use DIMZIN: prompt defaults and the results of [`ID`](ID-Command), [`DIST`](DIST-Command), [`AREA`](AREA-Command), [`LIST`](LIST-Command) and [`MEASUREGEOM`](MEASUREGEOM-Command) always show the zero inches and every place (`1'-0"`, `10.0000`).
- Type `DIMZIN` with a value, or set it through [`SETVAR`](SETVAR-Command), to override the current dimension style for the dimensions drawn next. The override is dropped when another dimension style becomes current.
- Type `DIMZIN` with no value to see the value in effect and enter a new one.
- [`DIMSTYLE`](DIMSTYLE-Command) changes the style itself; [`DIMOVERRIDE`](DIMOVERRIDE-Command) changes dimensions already drawn.
