---
summary: Says who has a drawing open for editing, on which computer and since when.
related: OPEN, SAVEAS, SSMSHEETSTATUS
web: Not available in the web app, which has no shared files.
---

## Usage
1. Run the command and pick a drawing.
2. The command line shows the user, the computer and when the drawing was opened, or that nobody has it open.

## Command-line form
`WHOHAS <path>` in one line. With [`FILEDIA`](FILEDIA-System-Variable) set to 0, or while a script runs, the command asks for the name on the command line.

## Notes
- The answer comes from the `.dwl` file beside the drawing. Open CAD Studio writes it, with a `.dwl2` file, for each DWG opened for editing, and removes both when the drawing closes. Other CAD programs that write these files are found as well.
- When someone else has the drawing, [`OPEN`](OPEN-Command) names them in its read-only message.
- After a crash or a power cut the file can stay behind and name someone who no longer has the drawing open.
