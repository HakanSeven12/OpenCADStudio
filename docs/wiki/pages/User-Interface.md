# The User Interface

![The main window](images/screens/main-window.png)

The window has the same parts in the desktop program and in the web app:

| Part | Where | What it is for |
|---|---|---|
| Application menu | Top-left button | New, open, save, export, recent drawings, plot, close. |
| Quick Access Toolbar | Beside the application menu | The commands you use all the time, plus the current layer and window switching. |
| Ribbon | Under the title bar | Every tool, arranged in tabs and panels. |
| Menu bar and toolbars | Under the title bar, at the edges or floating | The classic way to reach the tools, shown by the classic workspaces. |
| Drawing tabs | Above the drawing | One tab per open drawing. Ctrl+Tab and Ctrl+Shift+Tab move between them. |
| Drawing area | Centre | The drawing, the cursor, the ViewCube and the UCS icon. |
| Layout tabs | Under the drawing | **Model** and one tab per sheet layout. |
| Command line | Bottom | Type commands, read prompts, pick options. |
| Status bar | Very bottom | Coordinates and the drafting aids (snap, ortho, tracking and the rest). |
| Palettes | Docked at the sides, or floating | Properties, Layers, Blocks, External References, QuickCalc and others. |

## The ribbon

The ribbon groups the tools in tabs; [Ribbon Reference](Ribbon-Reference) lists every panel with pictures. Each tab is divided into panels; a small arrow on a button opens a list of related tools, and the last tool you used from a list becomes its button.

| Tab | Panels |
|---|---|
| **Draw** | Draw · Modify · Annotation · Layers · Block · Properties · Groups · Clipboard · Measurement |
| **Parametric** | Geometric · Dimensional · Manage |
| **Model** | Create · Boolean · Edges |
| **Insert** | Block · Block Definition · Reference · Import · Data · Linking & Extraction · Content |
| **Annotate** | Text · Dimensions · Centerlines · Leaders · Tables · Markup · Annotation Scaling |
| **View** | Viewport Tools · Navigate · Model Viewports · Preset · Palettes · Interface |
| **Manage** | Customization · Cleanup · Application |
| **Output** | Plot · Export |
| **Layout** | Viewport · Plot (shown while a sheet layout is active) |

Some tabs appear only when they apply: **Block Editor** while you edit a block, **Table Cell** while table cells are selected.

**Tooltips.** Hold the pointer over a ribbon or Quick Access button to see its name, a one-line description of what it does and the command it runs. The tooltips of the common solid and modify tools (Sweep, Loft, Slice, Trim, Fillet and others) also play a short preview of the command. **Options › Display › Animated Previews in Command Tooltips** turns the previews off.

**Keyboard access.** Press and release **Alt**: every tab and Quick Access button shows a key tip. Type a tab's letters to open it, then a button's letters to run it. **Esc** goes back one level. With the menu bar on, the letter of each menu is underlined instead: type it to open the menu. In the open menu, type the underlined letter of an item, or use the arrow keys and Enter.

**Search.** The search box finds any command on the ribbon, the menus or the Quick Access Toolbar by name and runs it as its button would. Commands that have no button or menu item, such as `BURST`, come last under **Command List**, with their toolbox.

The program opens maximized. To have it open as you left it, with the same size and place or maximized, turn on **Options › Display › Window Elements › Remember the size of the main window**. On Wayland only the size comes back: the desktop places the window.

Double-click the empty part of the title bar to maximize the window, and again to restore it. On macOS, GNOME and KDE the double-click does what the system's own setting says; on macOS that is **System Settings › Desktop & Dock › Double-click a window's title bar to**. A window in full screen on macOS ignores it.

To hide the ribbon, use `RIBBONCLOSE`; `RIBBON` brings it back. `CLEANSCREEN` (**Ctrl+0**) hides the ribbon and the palettes together.

## Toolbars and workspaces

A **workspace** decides what the window shows: the ribbon, the menu bar and which toolbars. Switch with the workspace control on the status bar or with [`WSCURRENT`](WSCURRENT-Command); the classic workspaces show the menu bar and toolbars instead of the ribbon.

**Toolbars** dock in rows along any edge of the drawing area, or float. Drag a toolbar by its grip to move it; drop it near an edge to dock it, anywhere else to float it. A button with a small triangle is a **flyout**: hold it to open its list, and the tool you pick becomes its button. Some toolbars carry **controls**, such as the layer, colour or linetype list.

Right-click any toolbar to show or hide toolbars, choose the **button size**, lock the toolbars in place, or open **Customize…**. Holding **Ctrl** while dragging moves a locked toolbar. [`TOOLBAR`](TOOLBAR-Command) does the same from the command line, and the [`LOCKUI`](LOCKUI-System-Variable) and [`TOOLBUTTONSIZE`](TOOLBUTTONSIZE-System-Variable) system variables keep the lock and the size.

[`CUI`](CUI-Command) opens the Customize window: change toolbars, menus, the Quick Access Toolbar, the right-click menu and workspaces. [`CUILOAD`](CUILOAD-Command) adds a partial customization file, for example one shared by a colleague, and [`CUIUNLOAD`](CUIUNLOAD-Command) takes it out again.

## The command line

Everything in the program is a command, and every command can be typed. The command line:

- **Suggests** matching commands and system variables as you type, each with a one-line description. Arrow keys move through the list; Enter runs the highlighted one, and a click runs the one under the pointer. With `DYNPROMPT` on, the list opens at the crosshairs and stays there until it closes; a click on a row there picks it. **Options › Display › Command Line › List commands above the command line** lists them at the command line instead, and at the crosshairs only while it is hidden (Ctrl+9). Every command that runs when you type its name is in the list. The steps that other commands and buttons use are not, and if you type the name of a step, the command line answers "Unknown command".
- **Accepts aliases**: `L` for `LINE`, `C` for `CIRCLE`, `TR` for `TRIM` and so on. See the [Command Reference](Command-Reference) and [Customization](Customization#command-aliases).
- **Shows options** in square brackets, for example `[Polyline/Radius]`. Type the capital letter of an option, or click it.
- **Repeats the last command** when you press Enter or Space at an empty prompt.
- **Remembers** what you typed: Up and Down walk through earlier input. **F2** opens the full command history.

**Ctrl+9** hides or shows the command line.

**Keeping the last lines in view.** The lines above the command line fade after a few seconds. To keep them, set **History fade time** to 0 in Options, with **Prompt lines** at the number you want (or `COMMANDLINEFADETIME` 0 and `CLIPROMPTLINES` 3).

**Spaces in a line.** Space submits like Enter. To keep spaces in the line (for a command with its answers, or a text), start it with `>` or turn on the **>** button beside the command line.

Press **Esc** to cancel a running command. Enter or Space ends commands that take a series of points.

## The status bar

The status bar shows the cursor coordinates and buttons for the drafting aids. Click a button to turn the aid on or off; right-click it for its settings. Use the menu at the right end of the bar to choose which buttons are shown.

| | Button | Key |
|---|---|---|
| <img src="images/icons/status/status_ortho.svg" width="20" alt=""> | Ortho Mode | F8 |
| <img src="images/icons/status/polar.svg" width="20" alt=""> | Polar Tracking | F10 |
| <img src="images/icons/status/osnap.svg" width="20" alt=""> | Object Snap | F3 |
| <img src="images/icons/status/otrack.svg" width="20" alt=""> | Object Snap Tracking | F11 |
| <img src="images/icons/status/dyn.svg" width="20" alt=""> | Dynamic Input | F12 |
| <img src="images/icons/status/ducs.svg" width="20" alt=""> | Dynamic UCS | F6 |
| <img src="images/icons/status/lwt.svg" width="20" alt=""> | Show Lineweight | |
| <img src="images/icons/status/status_transparency.svg" width="20" alt=""> | Show Transparency | |
| <img src="images/icons/status/selcycle.svg" width="20" alt=""> | Selection Cycling | Ctrl+W |
| <img src="images/icons/status/filter.svg" width="20" alt=""> | Selection Filtering | |
| <img src="images/icons/status/quickprops.svg" width="20" alt=""> | Quick Properties | |
| <img src="images/icons/status/rollovertips.svg" width="20" alt=""> | Rollover Tips | |
| <img src="images/icons/status/isolate.svg" width="20" alt=""> | Isolate Objects | |
| <img src="images/icons/status/cleanscreen.svg" width="20" alt=""> | Clean Screen | Ctrl+0 |

The bar also shows Model/Paper Space, the annotation scale and its options, the drawing units, viewport lock and scale sync on sheets, geographic coordinates when the drawing has a location, and the Quad cursor menu switch.

## Palettes

Palettes are panels that stay open beside the drawing. Dock them on any side or stack them as tabs. **Detach palette** on a docked palette's title bar (or a double-click on it) makes it float over the drawing. Drag a palette past the edge of the main window and it becomes a window of its own (on a second monitor, say); drag that window back over a dock edge to dock it again, with the usual preview. On Windows such a window snaps to the screen's edges like any other. Hold Ctrl while dragging to keep a palette from docking. A palette opens where it was last.

After a click in a palette, **Tab** moves to its next control (a text field, check box, button or drop-down list) and **Shift+Tab** to the previous one. A ring shows the control that has the focus, and **Space** works it, as a click does. In Properties, Tab in a text field goes to the next text field. While a command runs, Tab does this only when a control of the palette has the focus; otherwise it goes to the next dynamic input field.

| Palette | Command |
|---|---|
| <img src="images/icons/properties.svg" width="20" alt=""> Properties | `PROPERTIES` (Ctrl+1) |
| <img src="images/icons/layers/panel.svg" width="20" alt=""> Layer Manager | `LAYER` |
| <img src="images/icons/blocks/insert.svg" width="20" alt=""> Blocks | `BLOCKSPALETTE` |
| Files | `FILESPALETTE` |
| <img src="images/icons/tool_palettes.svg" width="20" alt=""> Tool Palettes | `TOOLPALETTES` |
| <img src="images/icons/xclip.svg" width="20" alt=""> External References | `EXTERNALREFERENCES` |
| <img src="images/icons/quickcalc/quickcalc.svg" width="20" alt=""> QuickCalc | `QUICKCALC` |
| <img src="images/icons/sheetset.svg" width="20" alt=""> Sheet Set Manager | `SHEETSET` |
| <img src="images/icons/layers/laywalk.svg" width="20" alt=""> Layer Walk | `LAYWALK` |
| Count | `COUNTLIST` |
| Point Cloud Manager | `POINTCLOUDMANAGER` |
| Command History | F2 |

## Dialogs

Dialogs never block the drawing: while one is open you can still zoom, select objects and type commands, and several dialogs can be open at once. On the desktop each dialog is a window of its own that you can move anywhere. In the web app dialogs float inside the page.

In a dialog, **Tab** moves to the next control (a text field, check box, option button, switch, button or drop-down list) and **Shift+Tab** to the previous one. **Space** then works the control, as a click does. Tab stays in the dialog that you work in; it does not go to other open dialogs or to the command line.

**Enter** presses the highlighted button, such as OK, Apply or Plot, unless the control that has the focus uses Enter itself. While a dialog shows a question, Enter gives the highlighted answer to that question. Enter does nothing when the highlighted button is greyed out, and in dialogs where you must choose yourself, for example whether to allow a server or to overwrite a file that another program changed. **Esc** closes the dialog. While a dialog shows a question or a short form inside it, such as a name row, Esc closes only that, as its Cancel does; press Esc again to close the dialog. Dialogs that ask before they drop your changes keep that: the first Esc asks, the second drops them.

## Right-click menus and the Quad

Right-clicking in the drawing opens a menu that fits what is under the cursor: with nothing selected it offers repeat, recent commands and clipboard tools; with objects selected it offers the edits that apply to them.

The **Quad** is a compact menu at the cursor. Hover an object or select some, and the Quad shows the commands that work on them, with the most likely one first. Turn it on or off with **Shift+F12** or its status bar button.

## Properties and Quick Properties

The **Properties** palette (Ctrl+1) lists the properties of the selected objects, grouped as General, Geometry, Text and so on, and lets you change them. With several kinds of objects selected, pick the kind from the list at the top, or edit what they all share.

**Quick Properties** shows a small panel with the most used properties next to the selection; turn it on from the status bar. A double-click on a line, a circle or another object without an editor of its own opens it for that object.

**Rollover Tips.** Rest the cursor on an object to see its main properties in a tooltip. Move into the tooltip to change a value; it changes the object under the cursor. Drag the tooltip by its title to keep it open. Hold **Ctrl** over a solid or a polyline for a face, an edge or a vertex. The Rollover Tips button on the status bar turns it off, and [`ROLLOVERTIPS`](ROLLOVERTIPS-System-Variable) and its relatives have the settings.

The **Properties** page of the Customize window ([`CUI`](CUI-Command)) sets, for each kind of object, which properties the two show.

## Colour theme

Switch between the dark and light themes under **Options › Display**, or with `COLORTHEME`.
