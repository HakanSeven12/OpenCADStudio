---
summary: Sets whether objects can be selected before a command starts.
type: Integer (0–1)
saved: Program settings
default: 1 (On)
related: PICKADD, PICKAUTO, PICKDRAG
---

## Values
| Value | Meaning |
|---|---|
| 0 | Select objects after starting a command; a click outside a command selects nothing. |
| 1 | Objects selected first are what the next command works on. |

## Notes
- Set it in [`OPTIONS`](OPTIONS-Command), Selection: "Noun/Verb Selection".
