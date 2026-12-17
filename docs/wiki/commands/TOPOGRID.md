---
summary: Draws a coordinate grid over a rectangle: crosses at the grid nodes, a double frame, and the eastings and northings between the frames.
related: SURVEYLABEL, ADDPOINTTABLE, GRID
---

## Usage
1. Specify the first corner of the area.
2. Specify the opposite corner.
3. Enter the grid spacing, or press Enter for 10 cm on paper at the current annotation scale.

A script can give it on one line: `TOPOGRID 0,0 500,300 50`.

## Notes
- A small cross marks every point where a grid easting meets a grid northing inside the area. The grid lines fall on whole multiples of the spacing.
- The area gets two frames. Each easting is written below and above the area between the frames, each northing to its left and right, turned along the frame.
- The sizes follow the current text size (TEXTSIZE) times the current annotation scale. The coordinates use the drawing's linear precision (LUPREC).
- The grid is made of ordinary lines, polylines and text on the current layer.
