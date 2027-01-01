---
summary: Opens the Customize window, where you change toolbars, menus, the Quick Access Toolbar, the right-click menus, the mouse buttons, double-clicks, keyboard shortcuts and command aliases.
related: CUILOAD, CUIUNLOAD, TOOLBAR, WSCURRENT, ALIASEDIT
ribbon: Manage tab › Customization panel
web: Available in the web app.
---

## Usage
![The Customize window](images/screens/customize-window.png)

1. Start the command and choose a page on the left.
2. Pick something in the tree and change its properties, or drag a command from the **Command List** into the tree.
3. Choose **Apply**. **Manage changes** at the bottom left lists what you changed, to keep or put back.

Start the command, or right-click a toolbar and choose **Customize…** to open the window on that toolbar. **Customize…** at the bottom of the right-click menu in the drawing opens it on that menu, and **Customize…** in Interface Settings opens it on the ribbon or the toolbars, as the layout shows. **Customize…** in the ribbon's right-click menu opens it on the tab you clicked, or on the tab on show.

The pages are listed in a column on the left: under Interface **Workspaces**, **Ribbon**, **Toolbars**, **Quick Access Toolbar**, **Menus** and **Shortcut Menus** (the right-click menus), under Input **Mouse**, **Keyboard shortcuts** and **Command aliases**, and under Objects **Properties**. A page shows its tree, the properties of what is picked and the **Command List** side by side (the **Keyboard shortcuts** and **LISP** pages have no Command List); above them the toolbar, ribbon tab or panel, or Quick Access Toolbar shows as it is on screen. The search box in the Command List finds commands; Enter (or F3) goes to the next match. After a click in the tree or the **Command List**, Up and Down pick the row above or below, as a click on it does; typing elsewhere in the window gives the arrow keys back to the field. Each partial customization file you loaded is a group of its own in the tree, under the main file's; right-click its name to save or unload it. Each group folds shut by its caret, as do the Ribbon page's **Tabs** and **Panels**.

The search box above the list on the left shows only what it finds on that page: workspaces, ribbon tabs and panels, toolbars, menus and submenus, shortcut menus, objects or mouse buttons, and LISP files or their commands. What it finds stays folded; unfold it to see all that is in it. The cross, or Esc, empties the box. Each page keeps its own search until the window closes, and while you search, rows cannot be dragged to another place.

A section of properties you changed is marked *edited*; its button puts it back as it was. The mark also goes when you change it back yourself.

Changes show in the window first. **Apply** puts them in effect and keeps them, in your own customization file; **OK** does the same and closes the window. If you close the window with **Cancel**, ✕ or Esc while changes are not applied, it asks whether to apply them, close without them, or go back. Keyboard shortcuts and command aliases wait for Apply too; while an alias is used twice, the window says which and applies nothing.

## Pages
| Page | About |
|---|---|
| [Commands and images](Customize-Commands) | The Command List, adding a tool, macros, icons |
| [Ribbon](Customize-Ribbon) | Tabs, panels and buttons |
| [Toolbars and menus](Customize-Toolbars-and-Menus) | Toolbars, menus and the Quick Access Toolbar |
| [Mouse and shortcut menus](Customize-Mouse-and-Shortcut-Menus) | Right-click menus, mouse buttons, double-clicks |
| [Properties of objects](Customize-Properties) | What Quick Properties and the tooltip on an object show |
| [Workspaces](Customize-Workspaces) | What a workspace shows and runs |
| [Files and sharing](Customize-Files) | Partial files, import and export, Manage changes, IDs |
| [LISP](Customize-LISP) | LISP files that load by themselves, and buttons for their commands |
| [`SHORTCUTS`](SHORTCUTS-Command) and [`ALIASEDIT`](ALIASEDIT-Command) | Keyboard shortcuts and command aliases |

## Help
The **?** button on a page and in the small windows, or `F1`, opens the wiki page about it.

## Notes
- **Keyboard shortcuts** lists the keys by file, each with its command. **New shortcut…** gives a command, also a macro of your own, a key; pick a row to change its key. **Command aliases** lists the aliases. Both wait for **Apply**, as the other pages do; [`SHORTCUTS`](SHORTCUTS-Command) and [`ALIASEDIT`](ALIASEDIT-Command) open the window on these pages.
- Commands you made in an earlier version are moved into your customization file once, as commands of your own in the **Custom** group, typed by the names they had.
