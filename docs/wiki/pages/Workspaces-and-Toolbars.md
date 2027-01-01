# Workspaces and Toolbars

## Workspaces

OCS comes with eight workspaces:

| Workspace | What you get |
|---|---|
| **All Tools** | The ribbon with every tab: 2D drawing, 3D models and civil engineering. The default at the first start. |
| **Drafting & Annotation** | The ribbon with the tabs for 2D drawing, dimensions and text. |
| **3D Basics** | The ribbon with the tabs for simple 3D models. |
| **3D Modeling** | The ribbon with the tabs for 3D models, surfaces and meshes. |
| **Civil** | The ribbon with the tabs for civil engineering. |
| **Classic** | Menus and toolbars instead of the ribbon, for 2D drawing. |
| **3D Modeling Classic** | Menus and toolbars instead of the ribbon, for 3D models. |
| **Civil Classic** | Menus and toolbars instead of the ribbon, for civil engineering. |

OCS starts in **All Tools**, so you see every tool first. When you know what you work on, pick one of the others: it shows only the tabs for that work, and starts with a **Home** tab that holds what you use most in it.

**Ribbon** and **Toolbar** in Interface Settings switch between a workspace and its partner: All Tools or Drafting & Annotation and Classic, 3D Modeling and 3D Modeling Classic, Civil and Civil Classic. 3D Basics goes to 3D Modeling Classic and back. From a workspace of your own, Toolbar goes to Classic and Ribbon to All Tools, and the other one brings you back.

Switch with the Workspace Switching gear in the status bar or the workspace list in the Quick Access Toolbar. Both also have **Save Current As…** ([`WSSAVE`](WSSAVE-Command)) to keep what is on screen as a workspace of your own, **Workspace Settings…** ([`WSSETTINGS`](WSSETTINGS-Command)) and **Customize…**.

Type [`WSCURRENT`](WSCURRENT-Command) to see the current workspace, or give the new one on the same line: `>WSCURRENT Classic` (the leading `>` keeps the space in the line; see [Command Modifiers](Command-Modifiers#typing-a-whole-line-with-spaces)).

A workspace also chooses its menus, ribbon tabs and palettes, and can run commands when you switch to it; [`WORKSPACE`](WORKSPACE-Command) renames and deletes workspaces from the command line, and [`WSAUTOSAVE`](WSAUTOSAVE-System-Variable) keeps how you left a workspace when you switch away. [Customize: Workspaces](Customize-Workspaces) tells how to make and change one.

## Palettes in a workspace

A workspace keeps every palette: whether it is open, on which side it is docked or where it floats, its group on that side and its place in the group, and its width and height in pixels. Each side keeps the palette in front and whether it is open, folded to its icons or auto-hides. In the `CUI` Customize window, a workspace's **Palettes** list shows them by side (Left side, Right side, Floating, Not placed), A to Z; pick a side for its settings, or a palette to change its group, place, width or height. A palette without a height shares the room the others leave. Palettes from another program that OCS does not have are shown greyed and saved back as they are.

The file keeps the layout other DWG programs read: all palettes of a side in one stack, with OCS's group in an attribute of its own.

## Toolbars

Every ribbon panel can also be shown as a floating toolbar.

| Command | What it does |
|---|---|
| `TOOLBAR` | Lists every toolbar by tab and panel name; a dot marks the ones shown. |
| `>TOOLBAR <name>` | Shows or hides that toolbar. |
| `>TOOLBAR <name> Show` / `Hide` | Shows or hides it explicitly. |

**View › Toolbars** and **Tools › Toolbars** in the menu bar, and a right-click where toolbars dock, list the toolbars too: OCS's own and yours under **OCS**, those of each customization file you loaded under that file's name. Click one to show or hide it. The right-click menu stays open when you tick a toolbar, a palette or a lock, so you can tick several; click beside it or press Esc to close it.

Drag a toolbar by its handle to move it. [Customize: Toolbars and Menus](Customize-Toolbars-and-Menus) tells how to change one or make your own.

Ribbon panels you docked at a side of the window in an earlier version are not carried over: show the toolbar of that name there, or make one in [`CUI`](CUI-Command).

## The menu bar

`MENUBAR` set to 1 shows the classic menu bar (File, Edit, View, Insert, Format, Tools, Draw, Model, Dimension, Modify, Parametric, Express Tools, Civil, Window, Help) above the ribbon. The workspaces that come with OCS all show it. **Model**, for 3D work, is in All Tools, 3D Basics, 3D Modeling and 3D Modeling Classic; **Civil** is in All Tools, Civil and Civil Classic. [`WSSETTINGS`](WSSETTINGS-Command) adds a menu to another workspace. Press and release **Alt** to underline the letter of each menu; press that letter to open the menu, then the letter of an item to run it. The arrow keys, Enter and Esc work too.

## Showing and hiding parts of the window

| Part | Show / hide |
|---|---|
| Ribbon | `RIBBON` / `RIBBONCLOSE` |
| Command line | `COMMANDLINE` / `COMMANDLINEHIDE`, **Ctrl+9** toggles |
| Everything except the drawing | `CLEANSCREEN`, **Ctrl+0** |
| Drawing tabs | `FILETAB` |
| Layout tabs | `LAYOUTTAB` |
| Status bar buttons | The menu at the right end of the status bar |
| Floating Table Cell panel | The arrow in the title bar of **Cell Styles** on the Table Cell tab |
| Floating Hatch panel | The arrow in the title bar of **Options** on the Hatch tab, or `HPDLGMODE` |
| Palettes | Their commands, or the title bar menu of each palette |

## The Quick Access Toolbar

The small toolbar beside the application menu holds the commands you use most, the current layer and window switching. The arrow at its end adds and removes commands; **More Commands…** there opens its page in the [`CUI`](CUI-Command) window. A workspace can hide the toolbar, choose its place or leave it as it is.

## Your own ribbon panels

`CUI` lets you build your own panels, shown on a **My Tools** ribbon tab; see [Customize: Ribbon](Customize-Ribbon).
