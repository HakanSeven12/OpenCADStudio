---
summary: Sets whether Dynamic Input shows command prompts and typed input at the crosshairs.
type: Integer (0–1)
saved: Program settings
default: 1 (At the crosshairs)
related: DYNMODE, DYNPIVIS, DYNPIFORMAT, DYNPICOORDS
---

## Values
| Value | Meaning |
|---|---|
| 0 | Prompts stay on the command line; the crosshairs show them only while the command line is hidden. |
| 1 | The current prompt and what is typed show at the crosshairs. While the command line is hidden, the first matching command names show there too. |

## Notes
- A click on a name in the list runs that command. The list holds its place while the pointer is on it or next to it, and follows the crosshairs again when the pointer moves away.
- A click in the drawing closes the list and picks nothing. What is typed stays, and the next letter opens the list again.
