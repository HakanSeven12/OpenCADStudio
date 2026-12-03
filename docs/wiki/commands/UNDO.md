---
summary: Undoes the last action, or the given number of actions.
related: REDO, OOPS, U
---
## Usage
- Type `UNDO` to take back the last command.
- Type `UNDO <number>` to take back that many commands at once, for example `UNDO 5`.

## Notes
- If you ask for more steps than there are, everything that can be undone is undone. `UNDO 0` does nothing.
- When there is nothing left, the command line shows `Nothing to undo.`
- One undo step takes back everything that one command did. For example, after a `LINE` with five segments, one `UNDO` removes all five. A command that you start inside another command with an apostrophe (for example `'ZOOM`) is part of the step of that command.
- The text that you type in the editor that a command opens as it ends is part of the step of that command. For example, one `UNDO` after [`MLEADER`](MLEADER-Command) removes the multileader and its text.
- While a drawing command is running, undo steps that command back first, one change at a time (for example, it removes the last vertex of a polyline you are drawing or the last segment of a line) instead of undoing earlier work.
- While you edit a table cell, undo works on the text you are typing.
- Each drawing tab has its own undo history.
- Use [`REDO`](REDO-Command) to bring back what you undid.
