---
summary: Sets how many minutes pass between the checks for attached drawing references changed on disk.
type: Integer
saved: Program settings
default: 5
related: XREFNOTIFY, XREF
---

## Values
| Value | Meaning |
|---|---|
| 1 to 10080 | Minutes between two checks |

## Notes
- The checks run only while [`XREFNOTIFY`](XREFNOTIFY-System-Variable) is not 0.
