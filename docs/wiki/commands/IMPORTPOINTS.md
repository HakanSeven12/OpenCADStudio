---
summary: Imports COGO points from a point file (CSV or text), with their numbers or names, elevations and descriptions.
related: CREATEPOINTS, CREATEPOINTGROUP, PROCESSLINEWORK, LANDXMLIMPORT
---

## Usage
1. Run `IMPORTPOINTS` (**Import Points** in the Points list) and pick the point file format: the order of the columns, **P**oint, **N**orthing, **E**asting, **Z** elevation, **D**escription.
2. Pick the file.

For scripts, the same as one line: `IMPORTPOINTS PNEZD <file>`.

## The file
- One point on each line. The columns are separated by commas, semicolons, tabs or spaces. A field in double quotes may hold the separator. Between semicolons, a decimal comma is read too (`1;6000000,5;500000,25;10,5`).
- **Point** is a whole number, or a name such as `CG01`: a point with a name gets the next free number and keeps its name. Between spaces a name cannot hold a space.
- **Elevation** may be empty: the point then has no elevation. So do the points of a format without a Z column.
- **Description** is the rest of the line.
- UTF-8, with or without a byte order mark, and the UTF-16 text a spreadsheet saves.

## Notes
- The command line says how many points were created and how many lines were skipped, and names the first ten skipped lines with the reason. A header line is skipped too.
- A number the drawing has already is replaced by the next free one. A name it has already (names are unique in a drawing, case ignored) is left out. The point itself is always imported, and the command line lists the first ten of each change.
- The points are put on the layer of the point creation settings.
- One UNDO takes the import back.
