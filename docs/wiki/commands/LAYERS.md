---
summary: Opens the Layer Manager palette, where you create, rename, delete and change layers.
related: LAYER, LAYERSTATE, LAYWALK, LAYMCUR, LAYISO
ribbon: Home tab › Layers panel; View tab › Palettes panel
---

## Usage
1. Run `LAYERS` or `LA`, click **Layers** on the ribbon, or click **Layer Properties Manager** on the Layers toolbar.
2. In the Layer Manager, click **New** (+), type a layer name and press Enter.

## Notes
- The **Layers** button on the ribbon opens the palette or reveals it if collapsed. Click it again to close the palette. The command only opens it.
- In Clean Screen, `LAYERS` shows the manager while the other panels stay hidden. If its separate window has collapsed to the title bar, `LAYERS` expands it and keeps auto-hide on.
- The palette lists every layer with its name, status, on, freeze, lock, plot, color, linetype, lineweight, transparency and description. Click a cell to change that property.
- Use **New** to add a layer, **Set Current** to make the selected layer current, and **Delete** to remove it. **Rename** changes a layer's name.
- A click on a row selects it, and Ctrl or Shift adds more. **Ctrl+A** (**Cmd+A** on Mac) selects all layers that match the search and filter, including rows outside the visible area. With the pointer in the drawing it selects the objects there instead. In a text field the shortcut selects the text.
- A change to one selected layer applies to the whole selection. Click a closed padlock to unlock the selected layers. A change in a viewport column applies to that viewport alone.
- Drag the header of a column with the mouse to move the column; a line shows where it lands. **Move Left** and **Move Right** in its right-click menu do the same. The order is kept.
- A right-click on a row has **Select All**, **Invert Selection** and **Isolate Layer**, which turns off or locks every layer that is not selected, as [`LAYISO`](LAYISO-Command) does. [`LAYUNISO`](LAYUNISO-Command) brings them back.
- The tree on the left holds filters and groups: all layers, used and unused layers, layers of selected objects, xref layers, and your own property filters.
- The more menu also offers **Layer States**, **Turn all on**, **Thaw all**, **Unlock all** and similar actions.
- To change layers from the command line instead, use [`LAYER`](LAYER-Command) or `-LAYER`.
