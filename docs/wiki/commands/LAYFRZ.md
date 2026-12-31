---
summary: Freezes the layers of the objects you select.
related: LAYTHW, LAYOFF, LAYISO, LAYERS
ribbon: Home tab › Layers panel
---

## Usage
1. Select objects. If objects are already selected, their layers are frozen at once.
2. Otherwise, at the `Select objects or [Settings]:` prompt, pick the objects and press Enter.
3. The layers of those objects are frozen.

## Options
| Option | What it does |
|---|---|
| **Settings** (`SE`) | **Viewports**: in a viewport of a layout, freeze the layer in the current viewport only (the default) or in all of them. **Block selection**: what a click on a part of a block or an external reference means (see below). |

## Notes
- A click on a part of a block or an external reference freezes the layer that shows that part. This is the part's own layer. For a part on layer `0` it is the layer of the block. Click the reference again to add the layer of another part. A selection window takes the layer of the reference itself.
- **Block selection** changes this: **Entity** is the default just described, **Block** does it for external references only and takes the layer of the block for blocks, and **None** always takes the layer of the reference. [`LAYLCK`](LAYLCK-Command) and [`LAYOFF`](LAYOFF-Command) use the same setting.
- Layer `0` is never frozen by this command.
- Frozen layers are hidden. To thaw every layer again, use [`LAYTHW`](LAYTHW-Command).
- The change can be undone in one step.
