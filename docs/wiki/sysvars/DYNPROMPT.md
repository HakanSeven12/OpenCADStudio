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
| 1 | The current prompt, what is typed and the first matching command names show at the crosshairs. |

## Notes
- With **Options › Display › Command Line › List commands above the command line**, the matching names show above the command line instead. Hide it with Ctrl+9 to list them at the crosshairs.
- A click on a name in the list runs that command. The list stays where it opened until it closes, wherever the pointer goes.
- A click in the drawing closes the list and picks nothing. What is typed stays, and the next letter opens the list again.
