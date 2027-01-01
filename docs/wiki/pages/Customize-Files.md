# Customize: Files and Sharing

Part of the Customize window, opened with [`CUI`](CUI-Command). Your changes are kept in a customization file of your own. Here you read how to share them, load those of others and put changes back.

![Manage changes with the list of changes](images/screens/customize-files.png)

## Example: share a toolbar with a colleague
1. Open [`CUI`](CUI-Command) and choose **Toolbars**.
2. Right-click your toolbar, choose **Move to partial file** and then **New partial file…**. The toolbar moves there, with your own commands on it.
3. Right-click the name of the new file in the tree and choose **Save partial file as…**. Save it where your colleague can reach it.
4. Your colleague loads it with [`CUILOAD`](CUILOAD-Command), or with **Customization files** › **Load partial customization file…**.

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

## Manage changes
**Manage changes** at the bottom left of the window lists every change: the loaded files, and the workspaces, toolbars, menus, right-click menus, ribbon tabs and panels, Quick Access Toolbar and commands you added (green) or changed (blue). Pick one to see what changed, before and now. A changed toolbar, menu, workspace or ribbon tab lists the entries added, changed or taken out under it; a changed ribbon panel lists its changed rows, with their buttons under them and a sub-panel's rows under the sub-panel. Each has its own check box. **Show positional changes** also lists toolbars that were only moved. Uncheck a change, or use **Revert to defaults**, to put it back when you press **OK**; **Retain** keeps them all.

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
