---
summary: Opens the Keyboard shortcuts page of the Customize window, where you view, add, change and remove key bindings.
related: ALIASEDIT, CUIEXPORT, CUIIMPORT, OPTIONS
ribbon: Manage tab › Customization panel
---

## Usage
1. Start the command. [`CUI`](CUI-Command) opens on its **Keyboard shortcuts** page, with every key and the command it runs.
2. Change a binding, add a new one, or reset all shortcuts to the defaults.
3. Press **Apply** or **OK** to keep the changes; **Cancel** drops them. While a key is used twice nothing is applied: the window stays open and names the command that already has it.

While you type a command, a list offers the names that match: pick one with a click, or with the arrow keys and Enter. Esc closes the list. Esc also takes out a new row that is not finished.

After a click on a row, the Up and Down arrow keys select the row above or below, among the rows shown. While the page waits for a key combination, the arrow keys belong to the shortcut.

## Command-line form
You can also manage shortcuts without the page:
- `SHORTCUTS LIST` (or `SHORTCUTS ?`) opens the page.
- `SHORTCUTS SET <key> <command>` binds a key, for example `SHORTCUTS SET CTRL+D DIST`.
- `SHORTCUTS CLEAR <key>` removes a binding (`DELETE` and `REMOVE` work too).

## Notes
- The mouse buttons have a page of their own, **Mouse** in [`CUI`](CUI-Command). `SHORTCUTS SET CTRL+RIGHTCLICK LINE` puts the command there, and so does a file of keys with such a line: `RIGHTCLICK` or `MIDDLECLICK`, alone or after `SHIFT+`, `CTRL+` or both.
- A key you give to a command of the customization file is saved in your customization file, other keys with your settings.
- A key in your customization file wins over the key OCS comes with, also for keys such as F3, Ctrl+S and Delete. When you take it out of the file, the key does again what it did. A key you changed in your settings stays.
- To take your shortcuts to another computer, use [`CUIEXPORT`](CUIEXPORT-Command) and [`CUIIMPORT`](CUIIMPORT-Command).
- A key follows your own command when you rename it, and goes when you delete it.
- A plugin can have function keys of its own, such as Shift+F1, that work while its ribbon tab is shown. Keys on this page come first: give such a key a command here, and it runs that command on every tab.
- The page is also reachable from the Options dialog.
