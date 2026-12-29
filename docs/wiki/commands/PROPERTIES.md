---
summary: Shows or hides the Properties palette, where you view and change the properties of the selected objects.
related: QUICKPROPERTIES, MATCHPROP, PROPS, PARAMETERS
ribbon: View tab › Palettes panel; Home tab › Properties panel (arrow in the title bar)
---

Run `PROPERTIES` to open the Properties palette. Run it again to close it.

## Notes
- If the palette is open but tucked away (for example on an auto-hiding edge, or behind another palette in the same group), the command brings it into view instead of closing it.
- Select objects to see and edit their properties in the palette.
- A value typed in an object's row is read with the row's kind. A length or coordinate takes unit names and is in the drawing's unit (`1cm`). An angle is in the drawing's angle unit unless the text names one (`100g`). A scale, ratio, width factor, area, axis direction or count takes arithmetic but no unit names (`=3/2`). A value of the wrong kind, such as `45d` in a radius, changes nothing. While you type such a value, the box has a red edge; rest the pointer on it to see why. If you press Enter, the text stays in the row and the command line says why. Press Esc or click elsewhere to drop it. See [Typing numbers](Precision-Drawing#typing-numbers).

## Link a size to a drawing parameter

1. Create a named parameter in **PARAMETERS**, for example `detail_size = 4`.
2. Select one or more dimensions. In **Arrow size** or **Text height**, type `detail_size` and press Enter. You can use the same name for **Text height** on ordinary, non-annotative multiline text. The row must be editable.
3. Changing `detail_size` updates each linked property. The palette shows the resulting number and an **fx** marker. With more than one object selected, the marker shows only when all of them use the same parameter. Focus the row to see or edit its parameter name.

A parameter name links even when it is also a calculator name such as `pi`. Enter a number to keep that size independently. Clear a linked dimension override to inherit its dimension style again. Escape cancels an edit. Arithmetic entered directly in Properties gives a one-time value. Put a formula in PARAMETERS to keep it live.

Save in a modern DWG or DXF format to keep the drawing parameters and links. Other editors can read the ordinary drawing sizes. A paste into a drawing with a different fingerprint keeps those sizes independently. If the drawing no longer has the linked parameter, for example after another editor deleted it, the size stays as it is. A new parameter with that name links it again.
