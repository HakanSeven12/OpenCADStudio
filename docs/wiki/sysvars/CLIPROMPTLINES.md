---
summary: Sets how many temporary prompt lines of the running command are shown above the command line.
type: Integer
saved: Program settings
default: 3
related: COMMANDLINEFADETIME, COMMANDLINEOPACITY, COMMANDLINE
---

## Values
An integer from 0 to 50.

## Notes
- The lines go after [`COMMANDLINEFADETIME`](COMMANDLINEFADETIME-System-Variable). With that at 0 they stay: `CLIPROMPTLINES` 3 and `COMMANDLINEFADETIME` 0 always show the last three lines, also over a palette docked at the bottom.
