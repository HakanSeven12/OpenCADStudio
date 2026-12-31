---
summary: Converts a length between model space and paper space with the scale of a viewport.
related: VPSCALE, MSPACE, PSPACE, CHSPACE
---

## Usage
Inside a viewport of a layout:
1. Run `SPACETRANS`.
2. Type a length on the sheet, such as `3` for text that is to be 3 mm high. The command line shows the length in the model: 150 in a viewport at 1:50.

On the sheet itself it goes the other way:
1. Run `SPACETRANS`, and click the viewport if the layout has more than one.
2. Type a length in the model. The command line shows its length on the sheet.

## Notes
- Inside another command, type `'SPACETRANS` at a prompt for a height, a distance or a radius. The converted length is the answer to that prompt.
- In model space, the command only prints a message.
