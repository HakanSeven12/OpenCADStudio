---
summary: Writes the block that is open in the Block Editor to a drawing file of its own.
related: BSAVEAS, BSAVE, WBLOCK, BEDIT
ribbon: Block Editor tab › Open and Save panel
---

## Usage
1. With a block open in the Block Editor, run `BSAVEFILE`.
2. Pick the folder and file name. The dialog starts in the `BLOCKNAVIGATE` folder, else in the library folder of the Blocks palette, else in the folder of the drawing, with the block's name as the file name.
3. Choose DWG or DXF and save.

## Notes
- The file holds the block as it stands in the editor, changes not saved with [`BSAVE`](BSAVE-Command) included.
- The parameters, actions and grips of a dynamic block are in the file too, so a block inserted from it is dynamic.
- The editor stays open, and the block definition in the drawing is not changed.
- The file of a drawing that is open cannot be overwritten.
