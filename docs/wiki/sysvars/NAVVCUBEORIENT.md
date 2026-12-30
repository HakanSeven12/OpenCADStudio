---
summary: Sets whether the ViewCube turns with the current UCS or keeps to the world directions.
type: Integer
saved: Program settings
default: 1
related: NAVVCUBE, NAVVCUBEOPACITY, UCS
---

## Values
| Value | Meaning |
|---|---|
| 0 | The cube keeps to the world: TOP is always the top of the drawing, whatever plane you draw or sketch on. A click on it goes to the world view of that name. |
| 1 | The cube turns with the current UCS: TOP looks straight at the plane you draw on. |

## Notes
- **Options** › **Modeling** › **Display Tools** has the same setting.
- The compass around the cube shows the world directions with both values.
- Type `NAVVCUBEORIENT` to be asked for a value, or use [`SETVAR`](SETVAR-Command).
