---
summary: Checks as-built COGO points against a design surface (or a layer a set depth below it) and saves a conformance report as text and CSV.
related: CREATESURFACE, CREATEALIGNMENT, CREATEPOINTGROUP
---

## Usage
`CONFORMSURFACE` opens a dialog:

| Field | What it sets |
|---|---|
| **Design surface** | The TIN surface the shots are checked against. |
| **Alignment** | Optional: each shot's chainage and offset (+ right, - left) go in the report. |
| **Points** | All points, or one point group. |
| **Depth below design** | How far below the surface the checked layer is, in drawing units (0.430 for a layer 430 mm under finished surface in a metre drawing; 0 for the surface itself). |
| **Tolerance above / below (mm)** | How far a shot may be high or low; 15 mm each way to start with. Remembered for the next run, with the depth. |
| **Reported by** | Optional text for the header; nothing is filled in for you. |
| **Report file** | The text report; the CSV goes beside it with the same name. Beside the drawing by default. |

For scripts, the same as one line:
`CONFORMSURFACE SURFACE "<name>" [ALIGNMENT "<name>"] [GROUP "<point group>"] [DEPTH <d>] [ABOVE <mm>] [BELOW <mm>] [BY "<text>"] [FILE "<report.txt>"]`
Without DEPTH, ABOVE or BELOW the last values are used.

## The report
- Header: date, drawing, design surface, alignment, points, depth, tolerances, and who reported it if given.
- One row per shot: point ID, chainage and offset (with an alignment), easting, northing, measured level, design level (surface minus depth), difference in millimetres (measured - design: + high, - low) and the result: OK, HIGH, LOW, OFF SURFACE or NO LEVEL.
- Shots off the design surface, or with no level, are listed but not compared. A shot exactly on the limit (as printed, to 0.1 mm) is inside.
- Footer: count, mean, standard deviation (n - 1), minimum, maximum, and how many shots are above, within and below the tolerance.
- The CSV has the table's headings and the same rows, for a spreadsheet.
- Nothing in the drawing changes.
