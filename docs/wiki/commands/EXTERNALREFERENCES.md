---
summary: Opens the External References panel, which lists and manages the drawings, images and underlays attached to the drawing.
related: EXTERNALREFERENCESCLOSE, XATTACH, XREF, IMAGEATTACH, PDFATTACH
ribbon: Insert tab › Reference panel (arrow in the title bar); View tab › Palettes panel
web: The panel is read-only in the web app: you cannot attach or refresh files from it.
---

## Usage
1. Type `EXTERNALREFERENCES`, or click the corner launcher of the Reference panel.
2. The External References panel opens docked on the right. If it is already open, it stays open.

## In the panel
- The toolbar's **Attach DWG** button (with a menu for **Attach Image**, **Embed Image (in drawing)** and **Attach PDF**) and **Refresh** button (with **Reload All References**) attach and reload files.
- **File References** lists every reference with its status (Loaded, Unloaded, Not found, Unresolved, and so on), size, type, date and saved path. Switch between **List** and **Tree** view.
- Right-click a reference to **Open**, **Attach...**, **Unload**, **Reload** or **Detach** it, or change its path (**Select New Path**, **Find and Replace...**, **Make Absolute**, **Make Relative**, **Remove Path**).
- After a click in the list, Up and Down select the reference above or below, in the order shown, as a click does. They stop at the first and the last reference. A click in the drawing or a typed command gives the keys back.
- The **Details** and **Preview** area shows the selected reference's properties.

## Notes
- The **External References** button on the ribbon opens the palette, and closes it when it is open. The command only opens it.
- **Open** shows a drawing in its own tab, and an image, PDF or other document in the program that your computer has for it. It refuses a file of another type: a drawing can name a program as its image.
- Nested references are read-only here. Edit them in their host drawing.
- Relative paths need the drawing to be saved first.
- The panel also opens from the contextual tabs of PDF underlays and point clouds.
- Close the panel with [`EXTERNALREFERENCESCLOSE`](EXTERNALREFERENCESCLOSE-Command).
