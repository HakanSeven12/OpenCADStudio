---
summary: Sets the lineweight that new objects get.
type: Integer
saved: Drawing
default: -1
related: CECOLOR, CLAYER, CELTYPE, CETRANSPARENCY
---

## Values
| Value | Meaning |
|---|---|
| -1 | ByLayer: new objects take the lineweight of their layer. |
| -2 | ByBlock: new objects take the lineweight of the block they are inserted with. |
| -3 | Default: new objects take the default lineweight. |
| 0-211 | A standard lineweight in hundredths of a millimetre (0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211). |

## Notes
- Type `CELWEIGHT` or use [`SETVAR`](SETVAR-Command). A value that is not a standard lineweight is refused.
- The change can be undone.
