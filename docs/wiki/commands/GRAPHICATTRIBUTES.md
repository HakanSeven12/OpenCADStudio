---
summary: Shows or hides the Graphic Attributes palette, which sets the line attributes and fill of the selected objects.
related: PROPERTIES, HATCH, HATCHEDIT, LAYER
ribbon: View tab › Palettes panel (slide-out)
---

## Usage
Run the command. It needs no input. Each run shows or hides the palette.

## Notes
- The palette works on the selected objects. Besides line attributes such as transparency and lineweight, it can give closed objects a hatch or one-color or two-color gradient fill, and edit that fill.
- In the gradient editor, **Angle** is in degrees, whatever the angle unit of the drawing. A unit name converts (`50g`), and arithmetic works (`=90/2`). When the text does not read, the box shows a red edge, and **Apply** keeps the angle of each fill.
- It also offers **Set all attributes ByLayer**, **Set all attributes ByBlock**, **Remove ByLayer / ByBlock**, **Create Layer with active settings** and **Create fills on the current layer**.
- The linetype scale box applies its value when you press Enter. It is a factor: arithmetic works (`=3/2`), a unit name does not. When its text does not read, the box shows a red edge.
- Objects on locked layers are not changed.
