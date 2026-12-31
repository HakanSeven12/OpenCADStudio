---
summary: Saves many drawings in another DWG or DXF version in one run.
related: SAVEAS, DXFOUT, SCRIPT, RECOVER
web: Not available in the web app, which has no access to folders.
---

## Usage
1. Run the command. The **Convert Drawings** window opens.
2. Add drawings with **Add Files...** or **Add Folder...**, with or without the subfolders. **Remove** takes the selected ones off the list.
3. Choose the version under **Convert to**, as DWG or DXF.
4. Choose where the results go:
   - **In a folder:** below it the subfolders are made as they lie below the folder you added.
   - **Beside the original, with a suffix**, such as `_2013`.
   - **Replace the originals:** each is kept with the extension `.bak`.
5. Click **Convert**. The command line shows each drawing as it is done. At the end a window lists what was converted, skipped and failed, and why.

## Command-line form
`-DWGCONVERT` asks for a drawing or a folder, the version (`2013`, or `DXF2013` for a DXF), the place of the results and whether to replace results that are there already. Each answer is a row of its own, so paths can hold spaces. The next rows of a script wait until all drawings are done, and a drawing that fails gives the exit code 1 in batch mode.

## Notes
- The drawings are read one after another in the background; you can go on working.
- A result that is there already is skipped, unless you choose to replace it.
- A damaged drawing is saved with what could be read, and the list says so. An original is never replaced by such a result.
- What the older version cannot hold is left out, and the list names it.
