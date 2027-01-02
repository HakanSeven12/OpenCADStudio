# Dialogs, tool windows and windows of their own

Every dialog is a **tool dialog**: it never blocks the drawing. The desktop
and the web build share one code path for it.

- The drawing, the command line, the dock pallets and other dialogs keep
  working while it is open.
- Several dialogs can be open at once. A press on one brings it to the front.
- On the desktop every dialog opens in a **window of its own**, sized to its
  content, so it can sit anywhere, for example on a second monitor.
- Dock pallets stay in the dock. Dragged past the main window's edge, any
  pallet moves into a window of its own; dragged back over the main window,
  it docks or floats again.
- A manager that is both a dialog and a pallet (Layer Manager, External
  References, QuickCalc, Sheet Set Manager, Count, Layer Walk, Point Cloud
  Manager, Command History) opens where it was last when its command, a
  ribbon button or a menu calls it: docked, floating, or in a window of its
  own. The first time it floats over the middle of the drawing. A window of
  its own is only ever the user's choice: a drag past the main window's
  edge.
- The web build has one canvas, so there dialogs and pallets stay as frames
  inside it.

## Scope: what a drawing switch does

`ModalKind::tool_scope` decides.

| Scope | Dialogs (`ModalKind`) | On a drawing switch |
|---|---|---|
| Program | About, CuiLisp, Shortcuts, Aliases, PluginManager, Options, XrefHelp, UpdateNotice, DonationPrompt, GpuWarning, AssocPrompt, Unsaved, BlockEditChanges, SaveDialog, Recovery, RecoveryPrompt, AutosaveRestore, ConversionLoss, AecDropWarning, FileInUse, ExternalChange, ImportFile, DgnImport, TdsImport, TdsMaterial, TdsMissingMap, PdfImportFile, PdfPassword, SheetSet, PluginDialog, ExtractionOutdated, DataExtractionUnsaved | stays open: program settings and notices, and flows that hold a file or tab operation half done |
| Drawing | every other dialog | closes: it works on the current drawing or on objects picked in it |

## The keyboard

A dialog that opens has the keyboard, as a modal dialog had:

- Esc closes it.
- Enter answers it where Enter did before (Block Definition, Write Block, the
  attribute form, the block questions).
- Other keys stay out of the command line.

A press on a dialog's frame gives it the keyboard. A press on the drawing, on
a viewport pane, on the ribbon or into the command line gives the keyboard
back to the drawing.

## Dialogs opened from dialogs

A dialog opened from another one (Plot Style from Plot, Style Import from a
style manager, Options from a PDF dialog, Table Style from Insert Table)
replaces it while it is up. Closing it brings the first dialog back.

The colour picker is the exception. It is drawn over the dialog it was opened
from and answers into it, so while it is up that dialog stays modal.

A plugin dialog with `DialogDef::blocking` (API v115) is the other one. The main
window, detached drawings and pallets are dimmed under it and take no clicks or
keys until it is answered. A press there brings the dialog to the front. Dialogs
opened after it stay usable, so closing the program can still ask to save.

A plugin dialog goes with the command that opened it, also when another command
replaces that one.

## How it works

Dialog code keys everything on `active_modal`: the dialog its messages work on
and the one its close path closes. Tools keep that code unchanged.

- Every message from a tool's frame or window arrives wrapped as
  `Message::ToolWindow(kind, message)`. The tool is swapped in as the active
  modal (`enter_tool`) and the message runs as it always did.
- After every update (`update_root` → `settle_tool_windows`):
  - a tool swapped in that is no longer the active modal was closed, or
    replaced by the dialog it opened, and is dropped;
  - a tool left as the active modal is parked again, keeping where its frame
    is;
  - on the desktop, windows of their own open and close to match what is
    open.
- What a tool's message starts (a file read, a save, a pick) answers as
  `Message::ToolWindowTask(kind, message)`. It runs with the tool swapped in
  again while the tool is still open, as it did while that dialog was modal.
- Automation drives a parked tool the same way: `focus_dialog` swaps it in for
  the request. The generic buttons (`dialog_ok`, `dialog_cancel`, …) press
  the front-most dialog.

## Windows of their own (desktop)

- A dialog is laid out once off screen, then its window opens at that size.
  A dialog whose window was moved or resized opens there, at that size.
- Esc in a dialog's window closes it. Enter answers it where Enter did before
  in the main window, unless a field took the Enter.
- The colour picker a dialog opens is drawn over that dialog in its window.
- A docked pallet's title bar has "Detach palette", which floats it over the
  drawing (as a double-click on the bar does). A dialog's window is only
  the dialog.
- A window of its own draws its 1 px lines (grid lines, separators,
  outlines) one pixel of the screen it is on, also when that screen's scale
  is not the main window's.
- A pallet's window has no system frame. It has the vertical title bar a
  pallet floating in the main window has (name, pin, close), on its left,
  and the app draws its resize edges. On macOS the window keeps its frame
  for the system's resizing, as the main window does, but hides the frame's
  title and buttons and draws its own title bar there.
- On Windows, dragging a pallet's window by its title bar hands the move
  to the system, so it snaps to the screen's edges and shows Snap Layouts
  like every window; the drop preview and docking below still work. A
  pallet torn out of the main window is handed over the same way within the
  same drag, as soon as its window is up and only while the button is still
  held.
- Drag the pallet's window by its title bar and it follows the pointer:
  - over an icon strip, an edge or a docked group of the main window the
    usual drop preview shows; release, and the window closes and the pallet
    docks there;
  - over the rest of the drawing area, release and the pallet floats in the
    main window at that spot;
  - anywhere else (another monitor, the ribbon) it stays a window of its own,
    where it was dropped.
  - Esc during the drag puts the window back where the drag began.
- Drag a docked or floating pallet past the edge of the main window (a few
  pixels past it, so a drag along the edge does nothing): it is torn out at
  once and opens in a window of its own under the pointer, which follows the
  pointer from then on. Released outside the main window it stays there and
  gets the focus; brought back over the main window it docks or floats as a
  pallet window dragged there does. Esc puts the pallet back where it was.
  Inside the main window nothing changes. A whole group (dragged by its strip
  band) stays in the main window.
- Hold Ctrl during either drag and nothing docks: the pallet only floats or
  moves.
- With "Allow docking" off (title-bar menu) a drag never docks the pallet: it
  only floats. The choice is the pallet's own (`docking` in its `panels`
  entry), so it holds docked, floating or in a window of its own.
- Double-click the window's title bar: the pallet floats in the main window.
- Right-click the title bar: Allow docking, Dock left, Dock right, Float in
  main window.
- With the pin off, the window folds down to its title bar when the pointer
  leaves it, and opens to its full size again after a moment on the bar,
  like a floating pallet. It always opens at its full size.
- On macOS screen places are counted in points, so a drag between screens of
  different scales lands where the pointer is.
- On native Wayland, compositors that support `xdg-toplevel-drag-v1` (such as
  KWin) drag pallets out of the main window and back into it directly, and
  `xdg_toplevel.set_parent` keeps dialogs and pallet windows above the main
  window. On Wayland compositors without `xdg-toplevel-drag-v1`, the compositor
  moves a pallet's window without docking it and a floating pallet's menu
  offers Open in its own window instead; double-click, the menu and folding
  still work.
- Closing the window from the window manager closes the dialog or hides the
  pallet.
- The next open of either comes back where it last was. Placements are kept
  in the dock section of the configuration: `detached` for pallets,
  `tool_windows` for dialogs.
- Other keys typed in a window of its own stay with its widgets. They do not
  reach the command line or the drawing's shortcuts.

## Command History pallet

The **Command History** pallet (`COMMANDHISTORY`, or the dock's pallet menu)
keeps the whole command log open beside the drawing:

- one read-only editor, so you can select across lines and copy with Ctrl+C;
- Copy and Clear buttons;
- it can dock, float, or go into a window of its own like any other pallet.
