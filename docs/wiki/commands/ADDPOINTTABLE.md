---
summary: Places a table of point coordinates (Point Number, Easting, Northing, Elevation, Description) for the selected COGO points, points and polyline vertices.
related: COUNTTABLE, TABLE, ID
---

## Usage
1. Select COGO points, POINT objects or polylines, and press Enter. Press Enter without selecting anything to list every COGO point and POINT in model space.
2. Specify the insertion point of the table.

## Notes
- A COGO point gives its own number and raw description. POINT objects and polyline vertices are numbered 1, 2, 3… in the order they are found; their description is empty.
- A polyline gives one row per vertex. A 2D polyline's vertices take its elevation.
- Coordinates are written with the drawing's linear precision (LUPREC).
- The table uses the current table style, as COUNTTABLE does. It is an ordinary table: it does not update when the points move.
