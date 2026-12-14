---
summary: Checks as-built COGO points against a design string (kerb, barrier, edge line) in plan and level and saves a conformance report as text and CSV.
related: CONFORMSURFACE, CREATEFEATURELINE, CREATEALIGNMENT, CREATEPOINTGROUP
---

## Usage
`CONFORMSTRING` opens a dialog:

| Field | What it sets |
|---|---|
| **Design string** | The feature line (by name) or 3D polyline (by handle) the shots are checked against. Arcs in a feature line are followed as arcs. |
| **Alignment** | Optional: chainages come from the alignment instead of along the string. The report says whether the string runs with the alignment (chainage rising along it) or against it; either way the rows are in chainage order and IN / OUT come out the same. |
| **Points** | All points, or one point group. |
| **Road side (IN)** | Which side of the string the road is on: a shot that way is IN, the other way OUT. With an alignment it is found from the alignment's side; without one, left of the string's direction unless you pick right. |
| **Depth below design** | How far below the string the measured point is, in drawing units; negative when it is above it (-0.150 for a top 150 mm above the string). |
| **Tolerance in / out (mm)** | How far a shot may be off the string square to it in plan, toward the road and away from it; 20 mm each way to start with. |
| **Tolerance above / below (mm)** | How far a shot may be high or low; 10 mm each way to start with. |
| **Start / end chainage** | Optional: only shots between these chainages (the alignment's, else the string's) are checked. |
| **Gap between runs** | Runs of shots further apart than this along the string are separated by a line in the table; 15 m to start with, 0 for none. |
| **Search distance** | Optional: shots further than this from the string are taken as not on it and left out. Blank lists every shot. |
| **Reported by** | Optional text for the header; nothing is filled in for you. |
| **Report file** | The text report; the CSV goes beside it with the same name. Beside the drawing by default. |

The tolerances, depth and gap are remembered for the next run.

For scripts, the same as one line:
`CONFORMSTRING STRING "<name>" [ALIGNMENT "<name>"] [GROUP "<point group>"] [ROAD LEFT|RIGHT|ALIGNMENT] [DEPTH <d>] [IN <mm>] [OUT <mm>] [ABOVE <mm>] [BELOW <mm>] [START <ch>] [END <ch>] [GAP <d>] [SEARCH <d>] [BY "<text>"] [FILE "<report.txt>"]`
The string is a feature line's name or a 3D polyline's handle (`2F1`). Without DEPTH, IN, OUT, ABOVE, BELOW or GAP the last values are used.

## The report
- Header: date, drawing, design string and its length, alignment, how chainage is measured, the road side, points, chainages checked, search distance, depth, tolerances, gap, and who reported it if given.
- One row per shot, in order along the string: point ID, chainage, easting, northing, offset in millimetres (square to the string: + right, - left of its direction), measured level, design level (string level minus depth), level difference in millimetres (measured - design: + high, - low) and the result: OK, or what is wrong (IN, OUT, HIGH, LOW, NO LEVEL, e.g. `OUT HIGH`).
- Off the outside of a bend the nearest point of the string is the bend's vertex. Shots past either end of the string are listed as PAST START or PAST END, with how far past in the chainage, but not compared: they get no offset to the end vertex.
- A shot exactly on the limit (as printed, to 0.1 mm) is inside.
- Footer: count, mean, standard deviation (n - 1), minimum, maximum, and how many shots are within and past the tolerance, for the offset and for the level difference.
- The CSV has the table's headings and the same rows, for a spreadsheet; a gap between runs is a line starting `#`.
- Nothing in the drawing changes.
