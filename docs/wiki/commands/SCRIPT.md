---
summary: Runs the commands in a script (.scr) file, one row after another.
related: SCR, ACTRECORD, FILEDIA
web: In the web app you pick the script file through the browser; typed paths are not read.
ribbon: Manage tab › Applications panel
---

## Usage
1. Type `SCRIPT`. A file dialog opens for script files (`*.scr`).
2. Pick the file. The command line reports how many commands it will run, and each row runs in turn.

You can also give the path directly: `SCRIPT "C:\scripts\setup.scr"`.

## Notes
- Each row is fed to the command line as if you typed it.
- Rows that start with `#` or `;` are comments and are skipped.
- A blank row presses Enter for the running command.
- The text of [`MTEXT`](MTEXT-Command) and [`MLEADER`](MLEADER-Command) can stand on the same row after the points (`MLEADER 0,0 10,10 a note`), or on the rows after it. Then each row is a line of the text, and a blank row or the end of the script ends it.
- When an [`OPEN`](OPEN-Command) in the script fails, the script stops there: its next rows were written for that drawing, not for the one that is open. In batch mode the exit code is then 1. For damaged drawings use [`RECOVER`](RECOVER-Command) in the script.
- A script that names a step that other commands and buttons use does not run. The command line answers "Unknown command" before the first row.
- While a script runs, file commands such as [`SAVEAS`](SAVEAS-Command) and [`OPEN`](OPEN-Command) ask at the command line instead of opening a dialog.
- The program can also run a script at startup or in batch mode from its own command-line flags (desktop only).
