---
summary: Places a table of the parts of the assemblies a layout viewport shows, with item numbers and quantities.
related: PARTSLISTEDIT, AUTOBALLOON, COUNTTABLE, DATAEXTRACTION, STEPIN
ribbon: Annotate tab › Parts panel
---

## Usage
1. On a layout, select the viewport. This step is skipped when the viewport is selected already or is the only one of the layout.
2. Specify the insertion point of the table. Choose **Level** first to list the assembly down to a level only.

Run it again on the same viewport to bring its table up to date where it stands. With a viewport selected, the command is also in the right-click menu.

## Notes
- A part is a block that holds a solid, a surface or a mesh, as an imported STEP assembly has one for each of its parts. Its name is the block's name.
- Blocks that are the same part are one item, with their quantities added up: their names differ only in a number at the end, as in `NUT`, `NUT_1` and `NUT_2`, and their solids have the same shape, also turned or moved. A mirrored part is another item, and so is one of the same shape with another name. The item has the name of the first block.
- With a level, subassemblies that deep are one item each, with their own name and quantity. At level 1 the list has what is placed in the assembly itself; at 2 those subassemblies are taken apart, and so on. Parts that lie higher are listed at every level. **All**, the default, goes down to the parts. The option is there when the assembly has subassemblies.
- An assembly alone in the view is what the list is of. When the view shows several, the assemblies themselves are level 1.
- Blocks placed in other blocks are followed down to the parts, and the quantities multiply: two subassemblies with four bolts each count eight bolts.
- The assemblies in view are counted whole, with the parts the viewport crops or others hide. Objects on layers that are off, frozen or frozen in the viewport are not counted.
- Items are numbered in the order the parts first appear in the assembly. AUTOBALLOON uses the same numbers and the same level. PARTSLISTEDIT, or a double-click on the table, changes the level, the order, the numbers, the names and which parts are listed.
- The table uses the current table style and is an ordinary table in the DWG file. It does not update by itself.
