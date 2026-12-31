---
summary: Attaches standards files (.dws) to the drawing.
related: CHECKSTANDARDS, LAYTRANS, SAVEAS
---

## Usage
1. Run the command. The window lists the standards files of the drawing.
2. Add files with **Add Files...**, or take the selected ones off with **Remove**.
3. Click **OK**, or **Check Standards...** to go on with [`CHECKSTANDARDS`](CHECKSTANDARDS-Command) at once.

## Command-line form
`-STANDARDS` lists the files, attaches one or detaches one (`*` for all).

## Notes
- A standards file is a drawing that holds the layers, linetypes, text styles and dimension styles to follow. Save one with [`SAVEAS`](SAVEAS-Command) and the extension `.dws`.
- When a name is in more than one file, the first file in the list decides.
- The list is saved in the drawing. A file that is no longer at its path is looked for beside the drawing.
