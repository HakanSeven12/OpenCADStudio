---
summary: Places a table of the parts of the assemblies a layout viewport shows, with item numbers and quantities.
related: PARTSLISTEDIT, AUTOBALLOON, COUNTTABLE, DATAEXTRACTION, STEPIN
---

## Usage
1. On a layout, select the viewport. This step is skipped when the viewport is selected already or is the only one of the layout.
2. Specify the insertion point of the table.

Run it again on the same viewport to bring its table up to date where it stands. With a viewport selected, the command is also in the right-click menu.

## Notes
- A part is a block that holds a solid, a surface or a mesh, as an imported STEP assembly has one for each of its parts. Its name is the block's name.
- Blocks placed in other blocks are followed down to the parts, and the quantities multiply: two subassemblies with four bolts each count eight bolts.
- The assemblies in view are counted whole, with the parts the viewport crops or others hide. Objects on layers that are off, frozen or frozen in the viewport are not counted.
- Items are numbered in the order the parts first appear in the assembly. AUTOBALLOON uses the same numbers. PARTSLISTEDIT, or a double-click on the table, changes the order, the numbers, the names and which parts are listed.
- The table uses the current table style and is an ordinary table in the DWG file. It does not update by itself.
