---
summary: Deletes a layer and erases every object on it.
related: LAYMRG, PURGE, LAYER
ribbon: Home tab › Layers panel (expanded)
---
## Usage
1. Click an object on the layer to delete. Click more objects for more layers.
2. Press Enter. The command names the layers and asks `Do you wish to continue? [Yes/No] <No>:`.
3. With Yes, the objects on the layers are erased and the layers are removed. The command line reports how many objects were erased.

You can also type the name after the command, for example `LAYDEL Old-Notes`. This deletes the layer at once, without a question. Layer names are matched without regard to case.

## Options
| Option | What it does |
|---|---|
| **Name** (`N`) | Shows the list of layers. Click one, or type its name; the list narrows down while you type. |
| **Undo** (`U`) | Takes the last layer off the list again. |

## Notes
- A click on a part of a block takes the layer that shows that part. The objects on it are erased from the block too.
- A layer of an external reference (`reference|layer`) cannot be deleted.
- Layer `0` cannot be deleted.
- The current layer cannot be deleted; make another layer current first.
- A name that is not a layer of the drawing is reported and nothing changes.
- The deletion can be undone in one step.
