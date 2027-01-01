---
summary: Shows the type, handle, layer, color, linetype and main geometry of the selected objects in the command history.
related: ID, DIST, AREA, PROPERTIES, DBLIST
ribbon: Home tab › Properties panel (expanded)
---

## Usage
1. Select objects. If objects are already selected, they are listed at once.
2. Otherwise, at the `Select objects:` prompt, pick the objects and press Enter.
3. The command history opens with one entry per object: its type, then one property per line. Select any part of it to copy it.

## Notes
- Each entry shows the object type, its handle, layer, color and linetype.
- For many object types, its geometry follows, for example the start, end and length of a line, or the center, radius and area of a circle.
- A block reference is listed with its attributes, tag and value. A dynamic block shows the name of its definition, with the anonymous name (`*U…`) behind it if its parameters were changed.
- Points are given in the current UCS, as [`ID`](ID-Command) gives them. Angles, such as the start and end of an arc, are measured in the current UCS from `ANGBASE` in the direction `ANGDIR` sets.
- Lengths and angles are written in the drawing's units (`LUNITS`, `AUNITS`) with every place `LUPREC` and `AUPREC` set.
- To see which object an entry tells about, point at the zoom button beside it above the command line: the object lights up in the drawing. A click zooms to it.
- In the open command history, click in an entry to light its object, then press Enter or **Zoom Object**. This also works from another drawing or layout; if the object is gone, the command line says so.
