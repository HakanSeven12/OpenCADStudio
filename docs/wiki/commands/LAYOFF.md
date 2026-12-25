---
summary: Turns off the layer of each object you pick.
related: LAYON, LAYFRZ, LAYISO, LAYERS
ribbon: Draw tab › Layers panel
---

## Usage
LAYOFF has two modes. It starts in the mode you used last.

**Batch** (the default)
1. At `Select objects or [Mode]:`, select objects. If objects are already selected, their layers are turned off at once and this step is skipped.
2. Press Enter. The layers of all the selected objects are turned off.

**Instant**
1. At `Select an object on the layer to be turned off or [Undo/Mode]:`, pick an object. Its layer is turned off right away.
2. Pick more objects, or press Enter or Esc to finish.

To change the mode, type `M` or click **Mode**. At `Choose when layers turn off [Instant/Batch] <Batch>:`, choose a mode. The current mode is in the angle brackets, and Enter keeps it.

## Options
| Option | What it does |
|---|---|
| **Mode** (`M`) | Asks for the mode, then continues with the command. The mode is kept for the next time. |
| **Instant** (`I`) | Turns off each layer as soon as you pick an object on it. |
| **Batch** (`B`) | Turns off the layers together when you press Enter. |
| **Undo** (`U`) | In Instant mode, turns the last layer you turned off back on. |

## Notes
- The current layer can be turned off too. A warning tells you, because new objects on it are not visible.
- In Batch mode, all the layers are one undo step. In Instant mode, each layer is one undo step.
- `LAYOFF INSTANT` and `LAYOFF BATCH` set the mode and start the command.
- In Instant mode, a click on a part of a block or an external reference turns off the layer that shows that part. This is the part's own layer. For a part on layer `0` it is the layer of the block. Click the block again to turn off the layer of the next part.
- To turn every layer back on, use [`LAYON`](LAYON-Command).
