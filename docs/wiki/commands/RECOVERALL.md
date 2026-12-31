---
summary: Opens a damaged drawing and its external references with everything that can still be read.
related: RECOVER, OPEN, AUDIT, EXTERNALREFERENCES
web: In the web app the command opens the browser's file picker. A damaged file is offered for recovery when it is opened.
---

## Usage
1. Run the command and pick a drawing.
2. The drawing and its external references are read in recovery mode, with one report for all of them.
3. Save the drawing under a new name.

## Command-line form
`RECOVERALL <path>` in one line. While a script runs, the command asks for the name on the command line.

## Notes
- The files of the references are not changed. Open a damaged one with [`RECOVER`](RECOVER-Command) and save it to repair it.
