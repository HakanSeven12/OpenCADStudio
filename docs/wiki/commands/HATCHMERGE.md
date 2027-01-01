---
summary: Joins several hatches into one, which takes the properties of the first one selected.
related: HATCHEDIT, HATCH, JOIN, MATCHPROP
---

## Usage
1. Select hatches to merge: pick the hatch whose properties you want to keep first, then the others, and press Enter. Hatches selected before you start the command are merged at once.

The result is one hatch with the pattern, scale, colors, layer and draw order of the first hatch. The other hatches are erased. One undo brings them back.

## Notes
- Areas that overlap or share an edge become one area with one outline. Arcs in the outline stay arcs.
- Areas apart from each other stay separate areas of the one hatch. They go on following their boundary objects when all the hatches were associative. Once areas are joined, the hatch is no longer associative.
- The hatches must lie in one plane, and none of them on a locked layer.
- In a window selection no hatch is picked first. Pick the one to keep by itself, then add the others with the window.
- The command is also on the right-click menu of selected hatches. To split a hatch again, use **Separate hatches** of [`HATCHEDIT`](HATCHEDIT-Command).
