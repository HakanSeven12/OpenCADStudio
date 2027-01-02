# Customize: Mouse and Shortcut Menus

Part of the Customize window, opened with [`CUI`](CUI-Command). Here you set what the right-click menus hold, what the mouse buttons run and what a double-click on an object does.

![The Shortcut Menus page with the Edit menu open](images/screens/customize-shortcut-menus.png)

## Example: a command in the right-click menu
1. Right-click in the drawing with nothing selected and choose **Customize…**. The window opens on that menu, **Default**.
2. Search a command in the **Command List** and drag it into the menu, at the place where you want it.
3. Choose **Apply** and right-click in the drawing: the command is in the menu.

For a command that only makes sense for one kind of object, drag it into that object's menu, such as *Polyline Object*. It then shows when a polyline is selected.

## Shortcut Menus
The right-click menus in the drawing, edited like the menus of the menu bar. Under each file they stand in two groups, which fold shut: **General**, for the places a right-click menu opens on, and **Objects**, for the kinds of object:

| Menu | Shows |
|---|---|
| **Default** | with nothing selected and no command running |
| **Edit** | with a selection |
| **Command** | while a command runs |
| **Grips** | on a hot grip |
| **Object Snap** | on <kbd>Shift</kbd>+right-click |
| an **object menu** (*Polyline Object*, *Dimension Objects*, …) | added to Edit when such an object, or several of one kind, is selected |

OCS has object menus for text, blocks, xrefs, polylines, splines, arrays, dimensions, leaders, hatches, images, PDF, DWF and DGN underlays, point clouds, meshes, surfaces, center marks and centerlines, viewports and OLE objects.

- Drag commands from the Command List into a menu, or add an item, a submenu (one level deep) or a separator after the picked row. Move, drag or delete rows; a menu item has its own **Name** and its command's properties. An `&` before a letter of the name underlines it: that key picks the item while the menu is open. [DIESEL](Customize-Commands) in the name ticks the item or greys it out.
- **New shortcut menu…** (right-click the file, **General** or **Objects**) makes a menu of your own. Type its title and choose what it shows for. With **Objects**, tick the kinds of object: **One** for a single selected object, **Several** for more of that kind. With **General**, tick where it is used, such as with nothing selected. The line at the bottom says what the menu shows for, or what is still to tick. **Other name** is for an object OCS does not list; OCS keeps the name in the file but shows the menu only for names it knows. **Edit menu aliases** changes the ticks later. **Delete** removes a menu of your own; **Revert to default** puts back a menu that comes with OCS.
- **Duplicate** (right-click a menu) makes a copy of your own. It shows for nothing yet: say what for with **Edit menu aliases**.
- Some parts are filled in when the menu opens and are not in the list: the running command's options, **Recent Input** and **Snap Overrides** in Command; the last command in **Repeat**, Recent Input after it, what **Undo** and **Redo** undo, your saved selection filters after **Filter…**, and a picked constraint's row in Default and Edit. A row whose command cannot run now is greyed, and so is a row whose command OCS does not have yet.
- A partial file's right-click menus are listed under that file. In a workspace of the file its menu shows alone, or OCS's when the file has none for it. In OCS's and your own workspaces OCS's menu shows, followed by the file's rows that it lacks and that OCS can run. A menu the current workspace does not use says so in its properties.
- Changes you made to the right-click menu in an earlier version are carried over into your Default and Edit menus.

## Mouse
What the mouse buttons run, and what a double-click on an object does.

**Mouse buttons** has four groups, a click with no key, with <kbd>Shift</kbd>, with <kbd>Ctrl</kbd> and with both, each with the **Right** and the **Middle** button. A button without a command is grey and does what it does by itself.

- By default <kbd>Shift</kbd>, <kbd>Ctrl</kbd> (not on macOS) and both with the right button open the snap menu ([`SNAPMENU`](SNAPMENU-Command)).
- A command on the plain right button replaces the shortcut menu, Enter and the quad menu. It runs when you let go of the button without dragging.
- The middle button runs a command only while [`MBUTTONPAN`](MBUTTONPAN-System-Variable) is 0; its properties say how that stands. With the plain middle button that is the snap menu.

**Double-click actions** has a row for each kind of object: a text opens for editing, a hatch in **Hatch Edit**, a block in the Block Editor, a line or circle shows its Quick Properties. A double-click on the border of a viewport maximizes it; inside it you still enter the viewport.

- Drag a command onto a row, or right-click it and choose **Change command…**. A double-click on a tool of the Command List gives it to the picked row.
- **Do nothing** leaves a double-click on that kind of object without an effect; the row stays. **Clear** takes the command off a button. The bin above the list does the same for the picked row.
- **Add double-click action…** picks the kind of object and its command. **Other…** at the end of the list takes the DXF name of an object OCS does not list. A kind that has an action already gets the new one instead.
- **Name** is the text of the row; empty, it is the name of the kind of object.
- `PROPERTIES` opens the palette and never closes it. `QUICKPROPERTIES` shows Quick Properties for that object and leaves the setting as it is.
- **Revert to default** puts back what OCS has. An action you added yourself has **Delete**.
- A partial file's buttons and actions are listed under that file. They count only where OCS and you have none; a grey row is not in use.
