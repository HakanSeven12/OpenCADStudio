---
summary: Saves the current drawing under a new file name, location, format or version.
related: SAVE, QSAVE, SAVEALL, EXPORT
web: In the web app the dialog saves through the browser; the command-line form opens the dialog instead.
---

## Usage
1. Type `SAVEAS`. The Save As dialog opens.
2. Choose the file format and version, and the file name.
3. Confirm. The drawing now uses the new file.

## Command-line form
When file dialogs are turned off ([`FILEDIA`](FILEDIA-System-Variable) is 0) or a script is running, `SAVEAS` asks at the command line instead:
1. `Enter file format [R14/2000/2004/2007/2010/2013/2018/DXF]`: press Enter to keep the current format.
2. `Save drawing as`: type the path, or press Enter to keep the name shown.
3. For DXF, `Enter decimal places of accuracy (0 to 16) or [Objects/Binary/Version/Preview]`: type the number of decimal places of the file's real values (16, the default, keeps every value exactly; some CNC machines need 4), or first choose:
   - **Objects**: select objects, then answer the same prompt without Objects; only those objects are written, as a drawing of their own, and the open drawing keeps its name and file.
   - **Binary**: write a binary DXF (smaller and faster to read; values are always exact). This ends the prompts.
   - **Version**: the DXF version, R12 to 2018. R12 cannot store [view templates](VIEWTEMPLATE-Command), so the program asks before it leaves them out.
   - **Preview**: whether the preview image goes into the file.

You can also type it in one line, for example `SAVEAS 2013 C:\drawings\plan.dwg` or `SAVEAS DXF plan`. This suits scripts.

## Notes
- The dialog starts with the format and version of the file you opened. A new drawing starts with the default format from Options.
- The dialog lists DWG and DXF versions from R14 to 2018, DWT 2018 (a template), DWS 2018 (a standards file for [`STANDARDS`](STANDARDS-Command)), and IFCCAD (`.ifcx`).
- When the path has no extension, `.dwg` or `.dxf` is added to match the format.
- Pictures and other files that a plugin fetched for this drawing go along to the new folder, in a folder beside the drawing. Other referenced files stay where they are, and the drawing keeps finding them there.
- Saving is refused in a read-only session and in a Test Block window.
