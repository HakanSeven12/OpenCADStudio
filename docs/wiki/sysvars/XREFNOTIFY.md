---
summary: Sets whether you are told that an attached drawing reference changed on disk.
type: Integer
saved: Program settings
default: 2 (Report changed references)
related: XNOTIFYTIME, XREF, XATTACH
---

## Values
| Value | Meaning |
|---|---|
| 0 | Changed references are not reported |
| 1 | A reference whose file changed since it was loaded is reported on the command line |
| 2 | Same as 1 |

## Notes
- The check runs every [`XNOTIFYTIME`](XNOTIFYTIME-System-Variable) minutes and reports each change once, with how to reload the reference from [`XREF`](XREF-Command).
