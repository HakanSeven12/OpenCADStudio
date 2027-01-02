---
summary: The styles of walls, doors, windows, stairs and other building parts, copied, named, edited and removed in one window.
related: PROPERTIES, PURGE
---

## Usage
`STYLEMANAGER` (**Style Manager** on the Architecture tab) opens a window. Choose the kind of object at the top left; below it are its styles, each with the number of objects and other styles that use it. With a building part selected, the window opens at its style.

These commands open the same window at one kind: `WALLSTYLE`, `DOORSTYLE`, `WINDOWSTYLE`, `DOORWINASSEMBLYSTYLE`, `CURTAINWALLSTYLE`, `CURTAINWALLUNITSTYLE`, `SLABSTYLE`, `ROOFSLABSTYLE`, `STAIRSTYLE`, `RAILINGSTYLE`, `SPACESTYLE`, `ZONESTYLE`, `MEMBERSTYLE`, `MASSELEMENTSTYLE`, `2DSECTIONSTYLE` and `MATERIALDEFINE`.

| Button | What it does |
|---|---|
| **New** | Copies the picked style. In a list without styles it makes the first one. |
| **Delete** | Removes the picked style. Only for a style that nothing uses. |
| **Purge** | Removes every unused style of this kind, except Standard. |
| **Apply** | Writes the name and the values. All objects of the style are drawn again. |

Each press is one step of `UNDO`.

## What you can edit
- **Every kind:** name and description.
- **Doors:** width and depth of the frame and the stop, thickness of the leaf and the glass, and whether the frame is as deep as the wall.
- **Windows:** width and depth of the frame and the sash, thickness of the glass, and whether the frame is as deep as the wall.
- **Stairs:** thickness of treads, risers and landings.
- **Walls:** the layers, each with name, priority, width, offset and material. The **x** at the end of a row removes the layer.

A width or offset of a wall layer is a length, or is worked out from the width of the wall, which is `BW`: `BW`, `BW*0.5`, `BW-0.1` or `0.02+BW*0.5`. Offsets count from the middle of the wall to the left of its direction. A `?` stands for a sum the window cannot show; left as it is, it stays in the style.

## The style of an object
Select the object and choose another **Style** in the Properties panel. A door or window keeps its middle in the wall when its frame gets another size.

## Notes
- New objects take the style Standard, or the first one of their kind.
- The other values of a style, such as the grid of a curtain wall or the shape of a structural member, cannot be edited here. They stay as they are and go into every copy.
