---
summary: Opens a damaged drawing with everything that can still be read.
related: RECOVERALL, OPEN, AUDIT, DRAWINGRECOVERY
web: In the web app the command opens the browser's file picker. A damaged file is offered for recovery when it is opened.
---

## Usage
1. Run the command and pick a drawing.
2. The drawing opens in recovery mode. Damaged records are left out, and a report says what was repaired.
3. Save it under a new name: a repaired drawing is never written over the damaged file.

## Command-line form
`RECOVER <path>` in one line. While a script runs, or with [`FILEDIA`](FILEDIA-System-Variable) set to 0, the command asks for the name on the command line.

## Notes
- [`OPEN`](OPEN-Command) offers recovery by itself when it finds damage. RECOVER goes there at once, also for a drawing that opens but behaves strangely.
- A drawing without damage opens as usual.
- A script stops when an `OPEN` finds a damaged drawing. Write `RECOVER` in its place to go on with what can be read.
