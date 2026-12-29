---
summary: Saves all your own customizations to one file.
related: CUIIMPORT, CUILOAD, CUI
ribbon: Manage tab › Customization panel
---

## Usage
1. Run `CUIEXPORT`, or choose **Customization files › Export…** at the bottom left of the [`CUI`](CUI-Command) window.
2. Choose the folder and name of the file (`.cui`). In the browser the file is downloaded.

## Command-line form
`CUIEXPORT <path>` writes the file at once. This suits scripts.

With a path that ends in `.txt`, only the keyboard shortcuts are written, as text: the key, a space, then the command, one per line. [`CUIIMPORT`](CUIIMPORT-Command) loads such a file again.

## Notes
- The file holds what differs from the OCS defaults: your toolbars, menus, ribbon tabs and panels, workspaces, commands with their pictures, keyboard shortcuts and command aliases.
- It is an ordinary customization file, so you can use it as a backup, take it to another computer, or load it as a partial file with [`CUILOAD`](CUILOAD-Command).
- Partial files you loaded are not in it; the file only notes their names. Copy those files yourself.
- With the Customize window open, the file gets what the window shows, also before you press Apply. Changes on its Shortcut keys and Aliases pages count once you press Apply.
