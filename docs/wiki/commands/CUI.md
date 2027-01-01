---
summary: Opens the Customize window, where you change toolbars, menus, the Quick Access Toolbar, the right-click menus, the mouse buttons, double-clicks, keyboard shortcuts and command aliases.
related: CUILOAD, CUIUNLOAD, TOOLBAR, WSCURRENT, ALIASEDIT
ribbon: Manage tab › Customization panel
web: Available in the web app.
---

## Usage
Start the command, or right-click a toolbar and choose **Customize…** to open the window on that toolbar. **Customize…** at the bottom of the right-click menu in the drawing opens it on that menu, and **Customize…** in Interface Settings opens it on the ribbon or the toolbars, as the layout shows. **Customize…** in the ribbon's right-click menu opens it on the tab you clicked, or on the tab on show.

The pages are listed in a column on the left: under Interface **Workspaces**, **Ribbon**, **Toolbars**, **Quick Access Toolbar**, **Menus** and **Shortcut Menus** (the right-click menus), under Input **Mouse**, **Keyboard shortcuts** and **Command aliases**, and under Objects **Properties**. A page shows its tree, the properties of what is picked and the **Command List** side by side (the **Keyboard shortcuts** page has no Command List); above them the toolbar, ribbon tab or panel, or Quick Access Toolbar shows as it is on screen. The search box in the Command List finds commands; Enter (or F3) goes to the next match. After a click in the tree or the **Command List**, Up and Down pick the row above or below, as a click on it does; typing elsewhere in the window gives the arrow keys back to the field. Each partial customization file you loaded is a group of its own in the tree, under the main file's; right-click its name to save or unload it. Each group folds shut by its caret, as do the Ribbon page's **Tabs** and **Panels**.

The search box above the list on the left shows only what it finds on that page: workspaces, ribbon tabs and panels, toolbars, menus and submenus, shortcut menus, objects or mouse buttons, and LISP files or their commands. What it finds stays folded; unfold it to see all that is in it. The cross, or Esc, empties the box. Each page keeps its own search until the window closes, and while you search, rows cannot be dragged to another place.

A section of properties you changed is marked *edited*; its button puts it back as it was. The mark also goes when you change it back yourself.

Changes show in the window first. **Apply** puts them in effect and keeps them, in your own customization file; **OK** does the same and closes the window. If you close the window with **Cancel**, ✕ or Esc while changes are not applied, it asks whether to apply them, close without them, or go back. Keyboard shortcuts and command aliases wait for Apply too; while an alias is used twice, the window says which and applies nothing.

## Command List
Each command is defined once: its name, macro, help and images. Toolbar buttons, menu items, the Quick Access Toolbar and your ribbon panels refer to it, so a change to the command shows everywhere it is used. The command line and its list at the cursor, the right-click menus, the quad menu and the keyboard shortcuts show the name and picture you gave a command too, and the command line shows your Help text instead of its own description.

- The **Command List** is a tree: the main file (OCS) and each partial file you loaded, with their **toolboxes** (Draw, Modify, Dimensions, …) and the tools in each. A shipped tool you changed is marked *edited*. Each row folds by its caret; the search above narrows the tree and opens what it finds, commands without a button or menu item too.
- **Plugins**, after the files, has a toolbox for each loaded plugin, with the commands and lists of its ribbon tabs and the commands it has no button for. Drag or double-click them like the other tools. They belong to the plugin, so they have no properties here, and they are gone when the plugin is.
- **LISP**, after the plugins, has a toolbox for each LISP file that defines commands. Drag or double-click them too: that makes a tool of your own, which you can give a name and a picture. See [LISP](#lisp).
- Click a tool to see its properties. Drag it into the tree of the page, or double-click it to add it after the picked row; the new button or menu item refers to that tool. Its right-click menu has the same as its first row, named after where it goes: **Add to toolbar**, **Add to menu**, **Add to ribbon panel** and so on.
- Click a file to see its name and where it is kept; click a toolbox to rename it (type the name, press Enter).
- Delete or remove a row and the next one is picked, so several can go one after another; the last of a list picks the one above, and the only one picks the row it was in.
- A row's right-click menu also opens from the **⋯** button at its end, shown while the pointer is on the row or the row is picked.
- Right-click a file to load or create a partial file, unload it, or **New toolbox…**. Right-click a toolbox for **Add tool…** (title, help, command and image) or **Delete**; right-click a tool for **Add tool…** after it, or **Delete**. A toolbox is only deleted when it is empty, and a tool only when no menu, toolbar or shortcut uses it and it did not come with OCS; otherwise a message says why.
- Drag a tool onto another toolbox to move it there (the toolbox opens), or onto a tool to put it in that place.
- **Duplicate** in a tool's right-click menu makes a copy right under it, with a name of its own and without the shortcut key. **Move to partial file** or **Copy to partial file** puts a tool, or a whole toolbox, in a partial file; one of OCS's, or one that is used elsewhere, is copied.
- On the pages for menus, toolbars, the ribbon and workspaces, the rows on the right (panels, tabs, menus, toolbars) have **Duplicate** and the partial file rows too.
- Changes to the main file's toolboxes are kept in your customization file; a partial file's toolboxes go in that file (see [Partial files](#partial-files)).

A command's properties are **Name**, **Command ID** (fixed), **Command** (the macro), **Help**, **Image** (**Small image** and **Large image** when the two differ; the **…** button beside it opens the **Tool image** dialog: a built-in icon, a picture file of your own, up to three letters, or none), and **Used in** (per kind, which places use it: toolbars, ribbon panels, menus, double-clicks and mouse buttons; a click on **+25** shows the rest of a long row, a double-click on a place opens it). Changing them changes every place. A short name to type, such as `L` for `LINE`, is an alias: see the **Command aliases** page ([`ALIASEDIT`](ALIASEDIT-Command)). An alias stands for one of OCS's commands, not for a macro of your own. A shipped command you changed has **Revert to default**; a tool of your own, or a partial file's, has **Delete tool**, as in its right-click menu. Picking a button or menu item in the tree shows its command's properties, with its own properties above them.

## Add a tool
**Add tool…** in a right-click menu opens a small window. Pick a command from the list, or type a title and a command or macro of your own, with a help text and an image. OK puts it at the row you opened the window from.

**Replace command…** on a button, menu item or Quick Access Toolbar item opens the same window to put another command in its place. A ribbon button stays where it is and keeps its style (large, small, with or without a name); a label and key tip of its own go, as they were about the old command. **Replace panel…**, **Replace tab…**, **Replace menu…** and **Replace toolbar…** do the same for a panel on a tab and for what a workspace shows. **Replace control…** makes a list or box of a toolbar, the Quick Access Toolbar or the ribbon another one.

## Toolbars
- **New toolbar…**: type a name and press Enter. The new toolbar floats and shows.
- **Add tool**: pick a toolbar, type a command or macro (`LINE`, `ZOOM E`, `^C^C_LINE`) and press Enter. The tool goes after the picked item.
- **Add flyout…**, **Add control…**, **Add separator**: put one after the picked item. For a flyout you first pick the toolbar it opens, for a control its kind; type in the search box to narrow the list, and double-click one to take it. You can change either later in its properties.
- To put an item first, add it and drag it up, or right-click it and choose **Move up**.
- **Move up**, **Move down**, **Delete**: change the picked item.
- **Duplicate** (right-click a toolbar) makes a copy of your own, named *… copy*, that floats and shows. The toolbar it is made from stays as it is.
- **Revert to default**: puts back a toolbar that comes with OCS as it was.

A tool added by typing a command, or with the **Add tool** dialog, refers to the command with that macro; when its help or image differs, it gets a command of its own.

A flyout opens on another toolbar's tools: unfold it in the tree to see them. They are that toolbar's own, so adding, moving or deleting one there changes that toolbar, and every flyout that opens it. The toolbars a flyout opens are toolbars like any other: they are hidden at first, and you can show them from the toolbar list.

The picked toolbar shows in **Toolbar Preview** as it floats on screen, also while one of its items is picked.

### Properties
| Element | Properties |
|---|---|
| Toolbar | Title, Alias (the name `TOOLBAR` finds it by; Enter applies it), Position, Shown by default, Rows, X and Y when floating, Used in (the workspaces that show it, and the toolbars with a flyout that opens it) |
| Tool | Its command's properties (see Command List). The tooltip is the command's name |
| Flyout | The toolbar it opens, Own icon (off: it shows the last tool picked) |
| Control | Kind: Layer, Color, Linetype, Lineweight, the styles, Named view, UCS, Workspace, Viewport scale, Undo, Redo and more |

An image is the name of a built-in icon (`draw/line`), or a picture of your own picked in the **Tool image** dialog (a copy is kept in your settings folder). Leave it empty to use the command's own icon.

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

## Menus
- **New menu…**: type a name and press Enter. The menu shows at the end of the menu bar.
- Pick a menu or one of its items, then **Add tool** (a command or macro), **Add submenu** or **Add separator**. The new entry goes after the picked one; drag it, or choose **Move up**, to put it before.
- **Move up**, **Move down**, **Delete**, and **Revert to default** for a menu that comes with OCS.
- **Duplicate** (right-click a menu) makes a copy of your own at the end of the menu bar.
- **Used in**, under a menu's properties, lists the workspaces that show it; a double-click on one opens it.
- A menu item has its own **Name** (empty: the command's name) and the **Shortcut** shown next to it, then its command's properties. An `&` before a letter of the name underlines it and makes it the key that picks the item; in the title of a menu it is the letter <kbd>Alt</kbd> opens it with.

## Quick Access Toolbar
Add a tool, a control or a separator after the picked item, move or delete it, or **Revert to default**. Tools and controls have the same properties as on a toolbar, so a list has a **Width** too. When the title bar is short of room, the lists give up their extra width before a button moves to the overflow list. The slider for the width of the layer list in [`OPTIONS`](OPTIONS-Command) sets the same width. The same changes made from the ribbon are kept here too.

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

- Drag commands from the Command List into a menu, or add an item, a submenu (one level deep) or a separator after the picked row. Move, drag or delete rows; a menu item has its own **Name** and its command's properties.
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

## Properties
Which properties Quick Properties ([`QPMODE`](QPMODE-System-Variable)) and the tooltip on an object ([`ROLLOVERTIPS`](ROLLOVERTIPS-System-Variable)) show.

1. Pick a kind of object on the left, such as **Circle**, or a group such as **Dimension** to change every kind in it at once. The arrow of a group shows its kinds.
2. Tick the properties to show in the table: under **Quick** for Quick Properties, under **Tooltip** for the tooltip. Beside the table both show as they will look.
3. Choose **Apply** and select an object, or hold the pointer on it, to see the result.

- **All objects** changes every kind of object at once, also those you set before; the parts of objects keep theirs. A dash in a box means that only some kinds show the property, or only the closed objects of one.
- A kind you changed is marked *(edited)*. **Revert to default**, above the table or in the **⋯** menu of the row, puts back what OCS has.
- **Kinds of objects**, **Parts of objects** and the categories of properties fold shut with their arrow.
- At a group the table has the properties that every kind in it has.
- The copy button above the table has **Copy Quick to Tooltip** and **Copy Tooltip to Quick**, which give one place the list of the other.
- The eye above the table leaves a kind of object out of Quick Properties: the panel does not open for it while `QPMODE` is 2. While it is 1 the panel shows the properties of **Other objects** for it. **Show in Quick Properties** in the **⋯** menu of the row does the same. A tick under **Quick** lists the kind again.
- **Parts of objects** has the lists for the faces, edges and vertices of solids, surfaces, meshes, regions and polylines, which the tooltip shows while you hold <kbd>Ctrl</kbd>.
- Some properties, such as the area of a polyline, show only when the object is closed. Polylines, ellipses and splines have **Open** and **Closed** under them for that; a dash at the kind itself means that only the closed ones show it. What the open ones show, the closed ones show too.

  For example, tick **Length** under **Open** and **Area** under **Closed** of a polyline: an open polyline shows its length, a closed one its length and its area.

## Ribbon
The ribbon's tabs and panels come from the main customization file, like the toolbars and menus. On the **Ribbon** page you change them and build your own:

- **Panels**: right-click **Panels** and choose **New panel**. A panel has its **Panel Dialog Box Launcher**, a **Row** and the **‹SLIDEOUT›** line. Drag commands from the right into a row, or right-click a row for **Add command button…**, **Add split button…** and **Add toggle button…**, which pick the command in the Add tool dialog (an available tool, or a new one). Right-click a command in a split button's list for **Add command…**, which goes after it. Right-click **Panel Dialog Box Launcher** and choose **Pick launcher command…** for what the ↘ in the panel title runs, or drop a command on it; **Remove** takes it away. The same menu has **Add row** (after the picked row), **Add sub-panel** (rows stacked beside the other items of a row), a control or a separator, **Copy**, **Paste**, **Move up**, **Move down** and **Delete**. Drag an item to move it, also into a sub-panel. A row folds shut by its caret and is dragged to another place, before another row or onto another panel. Rows below the ‹SLIDEOUT› line show only when the panel is opened from its title; drag a row past the line to put it there.
- **Tabs**: right-click **Tabs** and choose **New tab**, then pick the tab: the column on the right lists all panels, with a search box. Drag a panel onto the tab, or double-click it; the **+** above the list makes a new panel. You can also right-click the tab and choose **Add panel…**, or **Copy** a panel and **Paste** it on the tab. **Duplicate** makes a copy of the tab with the same panels: a change to one of those panels shows on both tabs. Right-click a panel on a tab for **Add panel…** (after it), **Duplicate** (a copy of the panel, after it), **Move up**, **Move down** and **Remove**. **My Tools** comes with OCS. A tab without panels does not show; a new tab is added to the workspace in use. Right-click a tab of the ribbon itself and choose **Customize…** to open the window on that tab; anywhere else on the ribbon it opens on the tab on show.
- **Labels and titles**: a tab and a panel have a **Label**, the text the ribbon shows, and a **Title**, the name the tree shows. The panels that come with OCS are titled after their tab (*Home 2D - Modify*, *Annotate - Text*) and the tabs shown for a state start with *Contextual*.
- **Tabs and panels that come with OCS** are listed with the main file's and change like your own. A changed one is kept in your customization file; right-click it and choose **Revert** to put it back as it comes with OCS. **Delete** takes a panel off every tab and a tab out of every workspace; **Manage changes** puts it back where it was. My Tools and the tabs that show by themselves, such as **Text editor**, cannot be deleted. **Duplicate** or **Copy** one to start a panel of your own from it.
- **Contextual Tab States**, after Tabs and Panels, lists **Text editor**, **Table cell**, **Block editor**, **Hatch**, **Image selected** and **Layout** with the tabs that show only while you edit multiline text, pick table cells, edit a block, make or edit a hatch, have only images selected, or are on a layout. Right-click a state, or a tab under it, and choose **Add ribbon tab…** to pick one more tab, or pick a state to list all tabs on the right, and drag or double-click one to add it there; right-click a tab under a state and choose **Remove** to take it off. A tab on no state shows all the time.

The picked panel shows in **Panel Preview** as the ribbon draws it, its slideout open. While you drag a row or a command the pointer is a grabbing hand, and shows where it can't be let go. Double-click a panel on a tab to open it under **Panels**, also while Panels is folded shut. **‹ Back to** with the name of the tab, under the page's title, goes back to the tab, and folds the panel shut again if it was before.

| Element | Properties |
|---|---|
| Panel | Label, Title, KeyTip (shown on its folded button), Used in (the tabs it is on) |
| Panel on a tab | Collapse: *Automatic*, *Never collapse* (it stays full size when the ribbon narrows) or *Collapse last* (after the automatic ones); the panel's Label, Title and KeyTip are shown, changed under Panels |
| Contextual Tab State | Its tabs, in order |
| Panel Dialog Box Launcher | The command the ↘ in the panel title runs (**…** picks it), KeyTip |
| Button | Button Style, its own Label (empty: the command's name), KeyTip, then its command's properties; **…** by an image picks the command's picture |
| Toggle button | Diesel: the button is lit while the expression gives `!.`, as `$(if,$(getvar,GRIDMODE),!.)`; then as a button |
| Split button | Button Style, Title, KeyTip, Image (its own picture, from the built-in icons or a file; empty: its first tool's), Behavior. Its tools and separators are listed under it in the tree: drag tools onto it or between them, drag them to reorder, right-click to add a separator, move or delete one; pick one for its own properties |
| Control | Layer, Color, Linetype, Lineweight and the styles show their lists; the others are a button running their command |
| Tab | Label, Title, KeyTip, Used in (the workspaces that show it, and the contextual tab states it shows for) |

A double-click on a place under **Used in** opens it, as with a command.

**Button Style**: *Large with text (vertical)*, *Large with text (horizontal)*, *Small with text*, *Small without text* or *Large without text*. When the ribbon gets narrow, large buttons draw small, then the panel folds to one button that opens it.

**Behavior** of a split button, what its face does after a tool is picked from its list: *Follow the last pick* (the face becomes that tool), *Follow, keep its text* (it runs and shows that tool but keeps its own title, like **Circle ▾**), or *Keep the first tool*. A large split button lists its tools with large icons.

Your panels are drawn like the ribbon's own: the same buttons and lists, a slide-out that opens over the title, closes when the pointer leaves, and can be pinned from its footer. Text you type in a property takes effect when you press Enter, pick another row, or press Apply or OK.

Right-click a ribbon button and choose **Add to My Tools** to put its command on the last panel of My Tools (a panel is made when there is none); choose it again to take it off your panels. A command or list of a plugin goes there too, with the name and picture it has on the plugin's own tab; a list comes as the whole list. While the plugin is off, the button shows its command and is grey.

## Workspaces
The **Workspaces** node lists the workspaces and separators in the order the switch lists show them. Drag a row to move it. Unfold a workspace to see its **Menus**, **Toolbars**, **Palettes**, **Ribbon Tabs** and **On Switch** tools. Double-click a menu, toolbar or ribbon tab of yours there to open it on its own page.

The column on the right follows the row you pick: all menus, toolbars, palettes or ribbon tabs, or the Command List for **On Switch**. They stand under the file they come from, OCS or a partial file, which folds as in the Command List. Pick a menu, toolbar, palette or tab of the workspace and the list goes to it. Drag one into the workspace, or double-click it to add it after the picked row. Or right-click it and choose **Add to workspace**. A palette has **Show palette** there too, to show or hide it, also when the workspace does not place it. One that is in the list already is only picked. The **+** above the list makes a new menu, toolbar or ribbon tab: type its title, and it is added to the workspace and opens on its own page.

Right-click menus:

| Row | Choices |
|---|---|
| **Workspaces** | New workspace…, Add separator |
| A workspace or separator | New workspace…, Duplicate (a workspace), Add separator, Delete, Move up, Move down |
| Menus, Toolbars, Ribbon Tabs | Add menu…, Add toolbar…, Add ribbon tab…: pick one from a list with a search box; what the workspace has already is left out. New menu…, New toolbar…, New tab…: make one, put it in the workspace and open it on its own page |
| A menu, toolbar or tab | Show (ticked while it shows), Add another after it, Remove, Move up, Move down |
| On Switch | Add tool… |
| An On Switch tool | Add tool…, Delete tool, Move up, Move down |
| Palettes, Left, Right, Floating | Add palette…: to that side; at Palettes itself, to the right |
| A palette | Show palette (ticked when a switch shows it; where it goes stays as it is), Add palette…, Remove (a switch to the workspace then leaves the palette as it is) |

A new workspace starts with the default workspace's menus, toolbars and ribbon tabs, and leaves the palettes as they are. The workspaces OCS comes with open Properties, and the palette of their own work: Browser for 3D Modeling, Surface Explorer for Civil. The other palettes stay as you have them. Delete asks first; the last workspace cannot be deleted.

Properties:

- **Workspace**: Name, ID, Description (the tip in the switch lists), Display (whether the switch lists show it), Default (used at the first start and when the current one is gone), Menu bar and Ribbon (On, Off or Don't change), the Quick Access Toolbar (Don't change, Hidden, In title bar, Before ribbon tabs or Below ribbon) and the toolbar button size.
- **Menu**, **Toolbar**, **Ribbon tab**: which one (ID) and whether it shows. A workspace that lists menus shows only those, in that order; one that lists ribbon tabs shows only those, in that order. The ribbon tabs and panels you hide belong to the workspace you hide them in, and a menu or tab that a later version of OCS adds is added to a workspace that lists its own. The ribbon tab of a plugin shows in every workspace, until you hide it or take it out there.
- **Palette**: Display (Yes, No or Don't change) and where it goes: Floating with its place and size, docked Left or Right with its order and width, or Don't change.
- **On Switch tool**: the command it runs. The tools run in order each time you switch to the workspace, not at start-up and not when you press Apply.

Changes to the workspace in use show once applied. Switch workspaces with [`WSCURRENT`](WSCURRENT-Command) or [`WORKSPACE`](WORKSPACE-Command), the Workspace Switching gear in the status bar or the workspace list in the Quick Access Toolbar; a switch starts on the first ribbon tab. [`WSSAVE`](WSSAVE-Command) keeps what is on screen as a workspace. With [`WSAUTOSAVE`](WSAUTOSAVE-System-Variable) on, the workspace you leave keeps its palettes, menu bar and ribbon as they were.

## Customization files
The **Customization files** button at the bottom left of the window:

- **Export…** saves all your own customizations to one file, see [`CUIEXPORT`](CUIEXPORT-Command).
- **Load partial customization file…** does what [`CUILOAD`](CUILOAD-Command) does; **New partial customization file…** starts an empty one.
- **Import…** copies what you pick from another customization file into yours, see [`CUIIMPORT`](CUIIMPORT-Command).

## Partial files
A partial file is a customization file loaded beside your own, to share a setup or keep it apart. It is a group of its own in the tree and the Command List.

- What you change in it, its toolbars, menus, right-click menus, ribbon tabs and panels, commands and workspaces, goes into that file and not into your own customizations. Your keyboard shortcuts, the Contextual Tab States, the Quick Access Toolbar and the layout [`WSAUTOSAVE`](WSAUTOSAVE-System-Variable) keeps stay yours.
- **Apply** keeps the changes in OCS's own copy of the file. Until they are in the file itself, its name shows *(not saved to file)*.
- Right-click its name for **Save partial file**, which writes it back to where you loaded it from, or **Save partial file as…**, after which Save goes to the new place. Both apply the open changes first. The pictures its buttons show go along. If somebody else changed the file meanwhile, it asks before it overwrites it. A `.cuix` file, or one that cannot be written, is saved as a `.cui` in a place you pick.
- **Revert to saved file** in the same menu drops the changes that are not in the file: OCS reads it again. **Cancel** brings them back until you choose **Apply**.
- Unloading a file with changes that are not saved to it, or loading another one of the same group, asks first: save, don't save or cancel.
- Right-click a toolbar for **Move to partial file**, with the loaded files and **New partial file…**. Your own toolbar moves, with your own commands on it and the toolbars of yours its flyouts open; what something else uses too is copied. It stays where it is on the screen. A toolbar that comes with OCS, or is in another partial file, is copied.
- A menu, a right-click menu, a ribbon tab (not My Tools) and a ribbon panel have **Move to partial file** as well. A tab takes your own panels on it along, and what you move still shows where it did.
- Right-click a workspace for **Copy to partial file** and type a name for the copy. It keeps everything the workspace shows, and takes along your own toolbars, menus, ribbon tabs and commands it uses; the dialog lists them. The buttons of the Quick Access Toolbar, your keyboard shortcuts and your aliases are not in it.
- If you put a toolbar or ribbon panel of your own on something in a partial file (a flyout, a tab), the file only refers to it: move it into the file too before you share it.

## LISP
*In the desktop app only.* A customization file can name LISP files. They load in every drawing, when it opens and after **Apply** in the drawings that are open. The plugin **OpenCAD LISP & IDE** runs them; without it the files stay in the list but do not load, the page says so, and OCS asks about them once the plugin is there.

- The page lists the LISP files per customization file, with the commands each one defines. Right-click a file's name, or use its **⋯** button, for **Add LISP file…**; a LISP file has **Load** (on or off), **Show in folder** and **Remove**.
- The files load from the top down, so of two that define the same command the lowest counts. **Move up** and **Move down**, on a file's right-click menu or with the arrows above the list, change the order within a customization file; drawings that are open keep what they loaded. A `.mnl` always comes first.
- A `.mnl` file with the name of a partial file, in the same folder, loads along with it.
- The commands are in the group **LISP** of the Command List on every page. Drag one to a toolbar, a menu or the ribbon: that makes a tool for it.
- A LISP command with the name of a command of OCS replaces it. The page says which.
- LISP files you add yourself load without a question. For those of a partial file you load, OCS asks first, and again when such a file has changed: LISP can run any command in your drawings and load other files. What you do not allow stays in the list, with **Allow…** in its properties.
- A file loads once in a drawing. When you change a LISP file, the drawing has the new version after you close and open it again. After **Remove**, its commands work until the drawing closes.
- A file that is also in the startup list of `APPLOAD` loads once. That list stays as it is.
- A file is looked for at its path, then beside the customization file, then in the `Support` and `scripts` folders of your settings.
- **Save partial file as…** to another folder offers to copy its LISP files there. A file there with the same name and other contents is not overwritten.

## IDs
Every element of a customization file has an ID that says what it is:

| Element | ID starts with | Example |
|---|---|---|
| Workspace | `ws` | `wsClassic` |
| Toolbar | `tb` | `tbDraw` |
| Menu or submenu | `mn` | `mnFile`, `mnDrawArc` |
| Shortcut (right-click) menu | `cm` | `cmDefault`, `cmObjectText` |
| Ribbon tab | `rt` | `rtMyTools` |
| Ribbon panel | `rp` | `rpMyDraw` |
| Command | its name in lower_snake_case | `zoom_e`, `new_command_2` |

New elements get such an ID from their name, with a number added when it is taken. A toolbar also has an alias, `TB_` and its name (`TB_Draw` with ID `tbDraw`), which [`TOOLBAR`](TOOLBAR-Command) and flyouts find it by; a workspace may name a toolbar by either. Shortcut menus keep their fixed alias (`CMDEFAULT`, `OBJECT_TEXT`), by which OCS knows when to show them. A workspace's name is the name you see (`Civil Classic`); the workspaces that come with OCS show it translated.

## Manage changes
**Manage changes** at the bottom left of the window lists every change: the loaded files, and the workspaces, toolbars, menus, right-click menus, ribbon tabs and panels, Quick Access Toolbar and commands you added (green) or changed (blue). Pick one to see what changed, before and now. A changed toolbar, menu, workspace or ribbon tab lists the entries added, changed or taken out under it; a changed ribbon panel lists its changed rows, with their buttons under them and a sub-panel's rows under the sub-panel. Each has its own check box. **Show positional changes** also lists toolbars that were only moved. Uncheck a change, or use **Revert to defaults**, to put it back when you press **OK**; **Retain** keeps them all.

## Help
The **?** button on a page and in the small windows, or `F1`, opens this page at the heading about it.

## Notes
- A toolbar that comes with OCS can be deleted like your own. When a button in another toolbar opens it, OCS asks first, as that button goes too. **Manage changes** puts both back.
- Changing a toolbar that comes with OCS keeps your version of the whole toolbar: tools added to it by a later version of OCS show only after **Revert to default**.
- **Keyboard shortcuts** lists the keys by file, each with its command. **New shortcut…** gives a command, also a macro of your own, a key; pick a row to change its key. **Command aliases** lists the aliases. Both wait for **Apply**, as the other pages do; [`SHORTCUTS`](SHORTCUTS-Command) and [`ALIASEDIT`](ALIASEDIT-Command) open the window on these pages.
- Commands you made in an earlier version are moved into your customization file once, as commands of your own in the **Custom** group, typed by the names they had.
