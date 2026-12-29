---
summary: Copies customizations you pick from another file into your own.
related: CUIEXPORT, CUILOAD, CUI
ribbon: Manage tab › Customization panel
---

## Usage
1. Run `CUIIMPORT`, or choose **Customization files › Import…** at the bottom left of the [`CUI`](CUI-Command) window.
2. Pick the file. The Customize window opens with a list of what the file holds.
3. Tick what to copy and press **Import**.
4. Press **Apply** or **OK** in the Customize window to keep it. **Cancel** drops it.

You can also give the path directly: `CUIIMPORT C:\path\mine.cui`.

## Files it reads
| File | What happens |
|---|---|
| `.cui`, `.cuix` | The list opens, with a file [`CUIEXPORT`](CUIEXPORT-Command) wrote as well as one from another CAD program |
| `.json` | The list opens with the ribbon panels, commands, shortcuts and aliases exported by an earlier version. The panels go on the **My Tools** tab |
| `.txt`, `.csv` | The keyboard shortcuts in it are loaded at once |

## The list
- Each row says whether the item is new, whether you already have it, or whether it differs from yours. What you already have starts unticked. In another program's file with workspaces, only the workspaces start ticked.
- What a ticked item uses comes along: a workspace brings its menus, toolbars, ribbon tabs and commands, a button its command and picture.
- When a ticked item differs from yours, choose **Replace mine** or **Keep both**. With Keep both the copy gets a new name, and what came with it uses the copy. Where there can be only one, such as the Quick Access Toolbar or the command for a key, yours stays.

## Notes
- [`CUILOAD`](CUILOAD-Command) loads a whole file beside yours instead of copying from it.
- A text file has one shortcut per line: the key, a space, then the command, for example `CTRL+D DIST`. Empty lines and lines that start with `#` are skipped. Shortcuts not in the file stay as they are.
- An alias for a command OCS does not have is left out, and the command line says so.
- In the browser, pictures of your own cannot be kept: the command line says how many were left out.
