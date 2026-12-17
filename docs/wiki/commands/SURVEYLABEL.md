---
summary: Labels the vertices, sides and area of the selected polylines the way a survey plan does.
related: ADDPOINTTABLE, DIMALIGNED, AREA
---

## Usage
1. Select polylines (2D, lightweight or 3D) and press Enter.
2. Enter the text height, or press Enter for the current text size (TEXTSIZE).

## Notes
- Every vertex gets a small circle and a `number-height` label: the vertices are numbered 1, 2, 3… along the polyline, and the height is the vertex's elevation with the drawing's linear precision (LUPREC).
- Every side gets an aligned dimension. On a closed polyline the dimensions lie outside it.
- A closed polyline gets its area at its centre as `E(1,2,…,n)=area`, in square metres when the drawing's units are metres.
- The sizes are the text height times the current annotation scale, so the labels read the same at every plot scale. The labels use the current layer, text style and dimension style.
