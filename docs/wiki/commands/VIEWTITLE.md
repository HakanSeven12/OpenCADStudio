---
summary: Places a title under a layout viewport with its name and scale, which follow the viewport.
related: SCALEBAR, MVIEW, PLANSHEETS, REGEN
ribbon: Annotate tab › View Labels panel
---

## Usage
1. On a layout, select the viewport. This step is skipped when the viewport is selected already or is the only one of the layout.
2. At `Enter view name`, type the name of the view, or press Enter for the name on offer. This step is skipped when the viewport has a name.
3. Click where the title goes, or press Enter to put it below the lower left corner of the viewport.

With a viewport selected, the command is also in the right-click menu.

## What the title follows
- **The scale.** A new scale of the viewport shows in the title at once: from the scale list, Properties, a view template or a zoom inside the viewport. A scale of the list shows its name. Any other scale shows its ratio, such as `1:137`.
- **The name.** The viewport keeps the name. Change it in the **Name** row of Properties or in the title: the other one follows, and so do other titles of the same viewport.
- A perspective or tilted view has no single scale. Its title shows `Not to scale`.

## Notes
- The title is an ordinary block, `OCS_VIEW_TITLE`, with the attributes `TITLE` and `SCALE`. Other programs show it, but they do not update it.
- To give all titles another look, change the block with [`BEDIT`](BEDIT-Command). Keep the two attributes. Run [`ATTSYNC`](ATTSYNC-Command) for the titles that are already placed.
- A copy of a layout has titles that follow its own viewports. A title pasted without its viewport follows nothing.
- When the viewport is erased, the title stays, and the command line says that it follows nothing.
- When another program changed the scale of the viewport, run [`REGEN`](REGEN-Command) to bring the titles up to date.
- A sheet set can give the views that it places a label block of its own. The name of the viewport does not change the sheet set; the command line says so.
