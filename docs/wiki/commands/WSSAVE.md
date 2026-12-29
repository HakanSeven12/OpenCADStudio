---
summary: Keeps what is on screen (the menu bar, the ribbon, the toolbars and the palettes) as a workspace and makes it current.
related: WSCURRENT, WSSETTINGS, WORKSPACE, WSAUTOSAVE, CUI, TOOLBAR
---

## Usage
- Type `WSSAVE` and enter a name, or pick **Save Current As…** in the status bar's Workspace Switching gear or the Quick Access Toolbar's workspace list.
- Type `WSSAVE <name>` as one line to save without the prompt.

## Notes
- A new name makes a new workspace with an ID of its own; the name of one that exists saves over it and keeps its ID.
- The workspace keeps whether the menu bar and the ribbon show, whether the Quick Access Toolbar shows and where, which toolbars show and where and their button size, the ribbon tabs and panels you hid, and every palette: open or closed, docked or floating, the groups on each side with the palettes stacked in each, the group in front and whether a side is folded or auto-hides.
- It is saved in your customization file, so it shows in the Customize window's Workspaces page and in every workspace list.
- Workspaces you saved in an earlier version, which kept them in the settings, move into your customization file at the first start: their name, the ribbon or the toolbars, and the ribbon tabs and panels you hid. One whose name is taken by another workspace is left out.
