---
summary: Loads a partial customization file, adding its toolbars, menus and workspaces.
related: CUIUNLOAD, CUI, TOOLBAR, WSCURRENT
ribbon: Manage tab › Customization panel
web: Use the Customize window to load a file.
---

## Usage
1. Start the command. The loaded partial files are listed on the command line.
2. Pick a `.cui` or `.cuix` file.

You can also give the path directly: `CUILOAD C:\path\tools.cui`.

## Notes
- A partial file adds its toolbars, menus, right-click menus, ribbon panels and tabs, and workspaces to the ones OCS ships. Its toolbar names get the file's group name in front, for example `ET:Blocks`, so they never clash with other toolbars.
- When the file names LISP files, or has a `.mnl` file of the same name beside it, OCS asks before it loads them, and again when one has changed. See [Customize: LISP](Customize-LISP).
- A copy of the file is kept with your settings, so it stays loaded after a restart, even if the original moves.
- Loading a file whose group is already loaded replaces it. Changes that were not saved to its file are kept as `<group>.cui.bak` in the `cui` folder of your settings.
- What you change in a partial file in the Customize window is kept in OCS's copy. **Save partial file** there writes it to the file you loaded, see [Partial files](Customize-Files#partial-files).
- A `.cuix` file is a zip with the same content cut into parts. OCS reads it and keeps its copy as a `.cui`; it does not write `.cuix` files, so saving one asks for a place for a `.cui`.
- A workspace of the file shows the file's own menus, without those of OCS. A key the file writes behind a menu label is left out; the menus show the key that runs the command in OCS.
- A workspace of the file with a name that is already in use shows with the file's group name behind it, for example `3D Modeling (ET)`; yours keeps its name. The name in the file stays as it is. The command line lists the workspaces that were added.
- OCS stays in the workspace you are in, now and at the next start, also when the file marks one of its own as the default.
- Its keyboard shortcuts work where the key is still free. A key OCS, you or a file loaded earlier already use keeps doing what it did.
- Files larger than 8 MB (1 MB in the web app) are not loaded; for a `.cuix`, the size unpacked counts.
- A file that cannot be read is reported with the line where it went wrong, and for a `.cuix` the part it is in.
- Partial files written by other DWG programs load as they are: customization files share one layout. Where such a program has another name for a command OCS has too, the button runs OCS's; the file keeps the name it had, also when it is saved. Buttons and menu items whose command OCS does not have yet are greyed. What OCS does not use (the Quad, double-click actions, docked panels, a list it does not have) is kept in the file and saved back unchanged. A picture OCS has no icon for shows the icon of its command. A `.cuix` can name pictures that are in the other program itself; those cannot be shown.
- In the Customize window, a file you load or unload takes effect when you click Apply; Cancel leaves the loaded files as they were.
- [`CUIUNLOAD`](CUIUNLOAD-Command) removes a loaded file again. To copy parts of a file into your own customizations instead, use [`CUIIMPORT`](CUIIMPORT-Command).
