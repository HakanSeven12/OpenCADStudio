---
summary: Shows the layer of an object in the current viewport only, and freezes it in every other viewport.
related: VPLAYER, LAYISO, LAYFRZ, MSPACE
---

## Usage
1. Switch to a layout and enter the viewport that is to keep the layer (double-click inside it, or use [`MSPACE`](MSPACE-Command)).
2. Run `LAYVPI`.
3. Click an object on the layer. The layer is frozen in all other viewports of all layouts.
4. Click more objects, or press Enter to finish.

## Options
| Option | What it does |
|---|---|
| **Undo** (`U`) | Takes back the last layer. |

## Notes
- A click on a part of a block or an external reference takes the layer that shows that part.
- The layer itself stays thawed. To see it in another viewport again, use **Thaw** of [`VPLAYER`](VPLAYER-Command).
