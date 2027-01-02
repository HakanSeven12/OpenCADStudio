---
summary: Opens the Keyboard shortcuts page of the Customize window, where you view, add, change and remove key bindings.
related: ALIASEDIT, CUIEXPORT, CUIIMPORT, OPTIONS
ribbon: Manage tab › Customization panel
---

## Usage
1. Start the command. [`CUI`](CUI-Command) opens on its **Keyboard shortcuts** page: the keys on the left, and the properties of the one you pick, with the command it runs, beside them.
2. Change a key, give a command a key, or put keys back as they came.
3. Press **Apply** or **OK** to keep the changes; **Cancel** drops them.

The keys are listed by the customization file they come from, sorted by key: each row starts with the key, then its command. Type in the search box to find a key or a command, or click the keyboard in it and press the key. A key that is not as it came is marked *edited*.

### Give a command a key
Press **+**, or choose **New shortcut…** in a right-click menu, and pick the command from the list, or make a new one. Then press the key; Esc leaves it. This works for macros of your own and the commands of plugins too. A whole list of a plugin cannot have a key, the commands in it can. A command can have more than one key: make a new shortcut for it again.

### Change a key
Pick the row, click **Key(s)** or **…** beside it, and press the new key. If another command has that key, the page says which. **Use it here** takes it from that command; **Other key** lets you press a different one.

Right-click the row for **Replace command…** to let its key run another command.

### Put keys back
**Revert to default** in the right-click menu puts one key back as it came with OCS or a partial file. **Reset all to default**, in the menu of the file, does so for every key. **Delete** takes a key out.

### Built-in keys
Some keys do what no command does, such as Enter, Esc, the arrow keys, dynamic input (F12) and the next drawing (Ctrl+Tab). They are in the group **Built-in keys**. You can change or clear such a key, but not delete its row.

### Keys of plugins
A plugin can have function keys of its own, such as Shift+F1, that work while its ribbon tab is shown. They are in the group **Plugins**, by plugin, to read only. Give such a key to a command of yours, and it runs that command on every tab, the plugin's too: the plugin's key is then grey, and both keys say so when you pick them.

After a click on a row, the Up and Down arrow keys select the row above or below. While the page waits for a key, the arrow keys belong to the shortcut.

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
- A key of a command stays with it when you change its name or macro. A command that has a key cannot be deleted; take its keys out first.
- The properties of a command show its keys under **Used in**, on every page of the window. Double-click one to go to it.
- The page is also reachable from the Options dialog.
