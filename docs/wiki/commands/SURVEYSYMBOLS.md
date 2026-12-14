---
summary: Adds the survey point symbols to the drawing as blocks, ready to insert.
related: ADDLEGEND, SURVEYLABEL, PROCESSLINEWORK, INSERT
---

## Usage
1. Run SURVEYSYMBOLS. It has no prompts.
2. Insert the symbols from the Blocks palette or with -INSERT.

## Notes
- The symbols are CONTROL (control point), BENCHMARK, BOUNDARY (boundary mark), SPOT (spot height), TREE, POLE, LAMP (street lamp), MANHOLE, VALVE and HYDRANT (fire hydrant). Each is one drawing unit across with the surveyed point at its base point, so the insertion scale is its size.
- A symbol whose name the drawing already uses as a block is left as it is.
- PROCESSLINEWORK takes a symbol named in its code table from here when neither the drawing nor the table's library has that block.
- ADDLEGEND lists each inserted symbol with its description.
