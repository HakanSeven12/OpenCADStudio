# Customize: Toolbars and Menus

Part of the Customize window, opened with [`CUI`](CUI-Command). This page is about the toolbars, the menus of the menu bar and the Quick Access Toolbar.

![The Toolbars page with a toolbar picked](images/screens/customize-toolbars.png)

## Example: a toolbar of your own
1. Open [`CUI`](CUI-Command) and choose **Toolbars**.
2. Right-click **Toolbars** in the tree, choose **New toolbar…**, type a name and press Enter.
3. Search a command in the **Command List** and drag it onto the new toolbar. Repeat for the others; drag a row to change the order.
4. **Toolbar Preview** shows the toolbar as it will float on screen.
5. Choose **Apply**. The toolbar floats in the window; drag it by its handle to a side to dock it.

A menu goes the same way on the **Menus** page, with **New menu…**.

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

The picked toolbar shows in **Toolbar Preview** as it floats on screen, also while one of its items is picked. An item you pick in the tree comes into view there.

### Properties
| Element | Properties |
|---|---|
| Toolbar | Title, Alias (the name `TOOLBAR` finds it by; Enter applies it), Position, Shown by default, Rows, X and Y when floating, Used in (the workspaces that show it, and the toolbars with a flyout that opens it) |
| Tool | Its command's properties (see [Command List](Customize-Commands#command-list)). The tooltip is the command's name |
| Flyout | The toolbar it opens, Own icon (off: it shows the last tool picked) |
| Control | Kind: Layer, Color, Linetype, Lineweight, the styles, Named view, UCS, Workspace, Viewport scale, Undo, Redo and more |

An image is the name of a built-in icon (`draw/line`), or a picture of your own picked in the **Tool image** dialog (a copy is kept in your settings folder). Leave it empty to use the command's own icon.

- A toolbar that comes with OCS can be deleted like your own. When a button in another toolbar opens it, OCS asks first, as that button goes too. **Manage changes** puts both back.
- Changing a toolbar that comes with OCS keeps your version of the whole toolbar: tools added to it by a later version of OCS show only after **Revert to default**.

## Menus
- **New menu…**: type a name and press Enter. The menu shows at the end of the menu bar.
- Pick a menu or one of its items, then **Add tool** (a command or macro), **Add submenu** or **Add separator**. The new entry goes after the picked one; drag it, or choose **Move up**, to put it before.
- **Move up**, **Move down**, **Delete**, and **Revert to default** for a menu that comes with OCS.
- **Duplicate** (right-click a menu) makes a copy of your own at the end of the menu bar.
- **Used in**, under a menu's properties, lists the workspaces that show it; a double-click on one opens it.
- A menu item has its own **Name** (empty: the command's name) and the **Shortcut** shown next to it, then its command's properties. An `&` before a letter of the name underlines it and makes it the key that picks the item; in the title of a menu it is the letter <kbd>Alt</kbd> opens it with.

## Quick Access Toolbar
Add a tool, a control or a separator after the picked item, move or delete it, or **Revert to default**. Tools and controls have the same properties as on a toolbar, so a list has a **Width** too. When the title bar is short of room, the lists give up their extra width before a button moves to the overflow list. The slider for the width of the layer list in [`OPTIONS`](OPTIONS-Command) sets the same width. The same changes made from the ribbon are kept here too.
