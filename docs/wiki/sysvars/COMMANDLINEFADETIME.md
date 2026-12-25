---
summary: Sets how long history lines stay visible above the command line before they fade out.
type: Integer
saved: Program settings
default: 3000 (milliseconds)
related: CLIPROMPTLINES, COMMANDLINEOPACITY, COMMANDLINE
---

## Values
An integer from 0 to 60000, in milliseconds. 0 keeps them: the last lines stay above the command line for good, as many as [`CLIPROMPTLINES`](CLIPROMPTLINES-System-Variable) says, and scroll up as new ones come. To show none, set `CLIPROMPTLINES` to 0.

## Notes
- Type `COMMANDLINEFADETIME` to be asked for a value, or use [`SETVAR`](SETVAR-Command).
