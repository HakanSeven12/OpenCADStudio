---
summary: Turns the Quick Properties panel on or off; when on, it shows the main properties of the selected objects next to the cursor.
related: PROPERTIES
ribbon: Home tab › Properties panel (expanded)
---

## Usage
1. Run the command, click the Quick Properties button on the status bar or press Ctrl+Shift+P, to switch the panel on or off.
2. Select objects. The panel appears near the cursor and lists their properties, which you can change there.

## Notes
- Close it with the ✕ or the button on the status bar. After the ✕ it stays away until you select something else.
- A double-click on an object that has no editor of its own, such as a line or a circle, opens the panel for that object, also when it is off.
- The **Properties** page of the [`CUI`](CUI-Command) window sets which properties the panel shows for each kind of object.
- Drafting Settings › Quick Properties sets where the panel opens, and can keep it to a few rows until the cursor is in it.
- The panel hides while a command runs or while you type at the command line.
- Drag the panel by its title bar to move it.
- The system variable `QPMODE` also switches the panel on (`1`; `2` for the kinds of object in its list only) or off (`0`). `QPLOCATION` `1` keeps the panel where it was last dragged instead of near the cursor.
- The setting is remembered between sessions.
