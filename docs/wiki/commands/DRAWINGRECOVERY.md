---
summary: Lists the recovery copies of drawings that a session left unsaved when it ended, and the drawings it had open, to open them again.
related: OPEN, AUDIT, QSAVE
web: The web app keeps its own autosave snapshots and offers them when it starts.
---

## Usage
1. Run the command. The Drawing Recovery window lists the recovery copies, newest first, then the drawings the ended session had open.
2. Click **Open** to open a copy or a drawing in a tab of its own, or **Delete** to remove a copy.
3. Save an opened copy under a name of your own: Save asks for a new file, so the copy is never written over.

## Notes
- The program writes a recovery copy (`.sv$`) of each changed drawing every [`SAVETIME`](SAVETIME-System-Variable) minutes, in the [`SAVEFILEPATH`](SAVEFILEPATH-System-Variable) folder. Saving or closing a drawing normally removes its copy.
- When the program starts after a session ended without exiting (a crash, a forced quit, a power cut), the window opens by itself.
- A drawing you open again leaves the list. A copy stays until you delete it, so you can compare it with the drawing first.
- Opening a drawing whose recovery copy is newer than the file also says so on the command line.
