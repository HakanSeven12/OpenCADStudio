# Customize: Commands and Images

Part of the Customize window, opened with [`CUI`](CUI-Command). Each button and menu item runs a command from the **Command List**. Here you make a command of your own, write its macro and give it a picture.

![The Command List with a tool picked](images/screens/customize-commands.png)

## Make a command of your own
This example makes a command that zooms to everything and puts it on a toolbar.

1. Open [`CUI`](CUI-Command) and choose **Toolbars** on the left.
2. In the **Command List** on the right, right-click a toolbox, such as **View**, and choose **Add tool…**.
3. Type the title `Zoom all out` and the macro `^C^C_ZOOM;_E;`. The first part cancels what runs, each `;` is an Enter.
4. Pick an image, or leave it for later, and press **OK**. The tool is in the toolbox.
5. Drag it onto a toolbar in the tree, and choose **Apply**. The button is on the toolbar.

You start a command of your own from a button, a menu or a right-click menu. To give it a key, drag it to the keys on the [Keyboard shortcuts](SHORTCUTS-Command) page. Typing its name at the command line does not run it.

To change the picture later, click the tool and use the **…** button beside its image. Every place that uses the command changes with it.

## Command List
Each command is defined once: its name, macro, help and images. Toolbar buttons, menu items, the Quick Access Toolbar and your ribbon panels refer to it, so a change to the command shows everywhere it is used. The command line and its list at the cursor, the right-click menus, the quad menu and the keyboard shortcuts show the name and picture you gave a command too, and the command line shows your Help text instead of its own description.

- The **Command List** is a tree: the main file (OCS) and each partial file you loaded, with their **toolboxes** (Draw, Modify, Dimensions, …) and the tools in each. A shipped tool you changed is marked *edited*. Each row folds by its caret; the search above narrows the tree and opens what it finds, commands without a button or menu item too.
- **Plugins**, after the files, has a toolbox for each loaded plugin, with the commands and lists of its ribbon tabs and the commands it has no button for. Drag or double-click them like the other tools. They belong to the plugin, so they have no properties here, and they are gone when the plugin is.
- **LISP**, after the plugins, has a toolbox for each LISP file that defines commands. Drag or double-click them too: that makes a tool of your own, which you can give a name and a picture. See [Customize: LISP](Customize-LISP).
- Click a tool to see its properties. Drag it into the tree of the page, or double-click it to add it after the picked row; the new button or menu item refers to that tool. Its right-click menu has the same as its first row, named after where it goes: **Add to toolbar**, **Add to menu**, **Add to ribbon panel** and so on.
- Click a file to see its name and where it is kept; click a toolbox to rename it (type the name, press Enter).
- Delete or remove a row and the next one is picked, so several can go one after another; the last of a list picks the one above, and the only one picks the row it was in.
- A row's right-click menu also opens from the **⋯** button at its end, shown while the pointer is on the row or the row is picked.
- Right-click a file to load or create a partial file, unload it, or **New toolbox…**. Right-click a toolbox for **Add tool…** (title, help, command and image) or **Delete**; right-click a tool for **Add tool…** after it, or **Delete**. A toolbox is only deleted when it is empty, and a tool only when no menu, toolbar or shortcut uses it and it did not come with OCS; otherwise a message says why.
- Drag a tool onto another toolbox to move it there (the toolbox opens), or onto a tool to put it in that place.
- **Duplicate** in a tool's right-click menu makes a copy right under it, with a name of its own and without the shortcut key. **Move to partial file** or **Copy to partial file** puts a tool, or a whole toolbox, in a partial file; one of OCS's, or one that is used elsewhere, is copied.
- On the pages for menus, toolbars, the ribbon and workspaces, the rows on the right (panels, tabs, menus, toolbars) have **Duplicate** and the partial file rows too.
- Changes to the main file's toolboxes are kept in your customization file; a partial file's toolboxes go in that file (see [Partial files](Customize-Files#partial-files)).

A command's properties are **Command name**, **Command ID** (fixed), **Command** (the macro), **Help**, **Image** (**Small image** and **Large image** when the two differ; the **…** button beside it opens the **Tool image** dialog: a built-in icon, a picture file of your own, up to three letters, or none), and **Used in** (per kind, which places use it: toolbars, ribbon panels, menus, double-clicks and mouse buttons; a click on **+25** shows the rest of a long row, a double-click on a place opens it). Changing them changes every place. A short name to type, such as `L` for `LINE`, is an alias: see the **Command aliases** page ([`ALIASEDIT`](ALIASEDIT-Command)). An alias stands for one of OCS's commands, not for a macro of your own. A shipped command you changed has **Revert to default**; a tool of your own, or a partial file's, has **Delete tool**, as in its right-click menu. Picking a button or menu item in the tree shows its command's properties, with its own properties above them.

## Add a tool
**Add tool…** in a right-click menu opens a small window; [Make a command of your own](#make-a-command-of-your-own) has the steps. Pick a command from the list, or type a title and a command or macro of your own, with a help text and an image. OK puts it at the row you opened the window from.

**Replace command…** on a button, menu item or Quick Access Toolbar item opens the same window to put another command in its place. A ribbon button stays where it is and keeps its style (large, small, with or without a name); a label and key tip of its own go, as they were about the old command. **Replace panel…**, **Replace tab…**, **Replace menu…** and **Replace toolbar…** do the same for a panel on a tab and for what a workspace shows. **Replace control…** makes a list or box of a toolbar, the Quick Access Toolbar or the ribbon another one.

## Macros
A command's macro is what it types, entry by entry:

| Mark | Means |
|---|---|
| `^C^C` at the start | Cancel what runs first |
| `;` or a space | Enter: two in a row type Enter alone |
| `\` | Wait for your input (a point, a value), then go on |
| `_` or `.` before a word | The word is OCS's own command or option name |
| `'` before the command | Run it in the middle of another command |
| `*` at the start | Runs once (it does not repeat) |

For example `^C^C_LINE;\;\;;` starts a line, waits for two points and ends the command. Command names are read in any case. A macro that starts with `$M=` is DIESEL: its value is the macro that runs. Toolbars, menus, the ribbon, the Quick Access Toolbar and the right-click menus all run macros this way.

A macro can run LISP: `^C^C(load "C:/lisp/my.lsp");MYCMD` loads a file and runs a command it defines. In a path write `/`, or put the path in quotes, as a bare `\` waits for your input; `^\` types the character itself. A command of a LISP file is grey in the menus until that file is loaded.

The **Name** of a menu item, in the menu bar or a right-click menu, may hold DIESEL too: `$(if,$(getvar,GRIDMODE),!.)&Grid` ticks **Grid** while the grid is on, and a value that starts with `~` greys the item out. `getvar` reads the drawing's system variables and those OCS keeps itself, such as `GRIDMODE`, `SNAPMODE`, `ORTHOMODE`, `TILEMODE`, `CTAB`, `CMDACTIVE`, `MENUBAR`, `STATUSBAR` and `WSCURRENT`. A label whose DIESEL cannot be worked out shows without it.
