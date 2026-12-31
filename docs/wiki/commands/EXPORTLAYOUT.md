---
summary: Writes the current layout, as it looks, to the model space of a new drawing.
related: CHSPACE, WBLOCK, PLOT
---

## Usage
1. Switch to the layout.
2. Run the command, or right-click the tab of the layout and choose **Export Layout to Model...**.
3. Give the new drawing a name. The open drawing stays as it is.

## Command-line form
`EXPORTLAYOUT <path>` in one line. While a script runs, the command asks for the name on the command line. With the extension `.dxf` a DXF file is written.

## What the new drawing holds
- The objects of the sheet.
- What each viewport shows, at the scale of the viewport and trimmed at its border. Layers that are frozen in a viewport are left out there. Its layer colors, linetypes, lineweights and transparency are kept on the objects.
- Dimensions with the values they have in the model. Annotative objects have the size they have in that viewport, and are not annotative any more.
- The border of a viewport, when its layer is visible.

## Notes
- Lines, arcs, circles, polylines and meshes are cut at the border. Any other object that crosses it (a block, a hatch, a text, a dimension) is clipped as with [`XCLIP`](XCLIP-Command).
- Solids, surfaces and regions become the lines that are seen of them. Shading is not kept.
- A viewport with a perspective view stays empty, and the command line says so.
