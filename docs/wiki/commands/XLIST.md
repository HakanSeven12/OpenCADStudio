---
summary: Tells what an object inside a block or an external reference is, with its layer, color, linetype and block name.
related: LIST, XLA, LAYFRZ, NCOPY
---

## Usage
1. Run `XLIST`.
2. Click a part inside a block or an external reference.

The command line shows the type of the object, its layer, color and linetype, and the name of the block it is in.

## Notes
- For a part on layer `0`, **Shown on layer** gives the layer of the block that decides whether it shows.
- When the block is itself in another block or in a reference, **Inside** gives the name of the reference you clicked.
- A color or linetype `ByLayer` is followed by the one of the layer.
- To freeze that layer, use [`LAYFRZ`](LAYFRZ-Command) and click the same part.
