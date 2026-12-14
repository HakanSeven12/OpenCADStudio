---
summary: Checks as-built pipe shots against design pipe lines in plan, level and grade, and as-built pit centres against design pits, and saves a conformance report as text and CSV.
related: CONFORMSTRING, CONFORMSURFACE, CREATEPOINTGROUP
---

## Usage
`CONFORMDRAINAGE` opens a dialog:

| Field | What it sets |
|---|---|
| **Design pipes (layer)** | The layer the design pipes are on: every line, 3D polyline and feature line on it is a pipe, drawn in the flow direction at invert level (a 2-point line per pipe, or a string through several). |
| **Pipe shots** | All points, or one point group. Each shot goes to the nearest pipe within the search distance. |
| **Tolerance plan (mm)** | How far a shot may be off the pipe line square to it in plan, either side; 50 mm to start with. |
| **Tolerance above / below (mm)** | How far a shot may be high or low; 10 mm each way to start with. |
| **Tolerance grade (%)** | How far the as-built grade may be from the design grade, either way; 0.5 % to start with (0.50 % to 1.50 % on a 1.00 % pipe). |
| **Shots above invert** | How far above the invert the shots were taken, in drawing units (on top of the pipe, say); 0 for shots on the invert. |
| **Search distance** | Shots further than this from every pipe are not matched to one: left out and counted; 1 m to start with. |
| **Design pits / As-built pits** | Optional: where the design pit centres and the as-built pit centres come from, each a point group or a layer (the COGO points, points and block inserts on it; design pits on one layer and as-built on another, say). Both or neither. |
| **Pit tolerance plan / level (mm)** | How far an as-built pit centre may be from the design centre in plan, and high or low; 50 mm and 10 mm to start with. |
| **Reported by** | Optional text for the header; nothing is filled in for you. |
| **Report file** | The text report; the pipe CSV goes beside it with the same name, the pit CSV with ` pits` added. Beside the drawing by default. |

The tolerances, height and search distance are remembered for the next run.

For scripts, the same as one line:
`CONFORMDRAINAGE LAYER "<layer>" [GROUP "<pipe shots>"] [PITS "<group>" | PITSLAYER "<layer>"] [PITSHOTS "<group>" | PITSHOTSLAYER "<layer>"] [PLAN <mm>] [ABOVE <mm>] [BELOW <mm>] [GRADE <%>] [HEIGHT <d>] [SEARCH <d>] [PITPLAN <mm>] [PITLEVEL <mm>] [BY "<text>"] [FILE "<report.txt>"]`
Without a tolerance, HEIGHT or SEARCH the last values are used.

## The report
- Header: date, drawing, design pipes, points, search distance, height above invert, tolerances, and who reported it if given.
- Pipes, one row per shot, pipe by pipe and in order along each pipe, with a line naming each pipe, its length and design grade: pipe, point ID, chainage along the pipe, easting, northing, offset in millimetres (square to the pipe: + right, - left of its drawn direction), measured level, design level (invert plus the height), level difference in millimetres (measured - design: + high, - low), as-built grade and design grade in %, and the result: OK, or what is wrong (OFF LINE, HIGH, LOW, NO LEVEL, STEEP, FLAT, BACK FALL).
- Grade: from the last graded shot on the same pipe at least 1 m back along it, so two shots of the same spot don't give a nonsense grade; a shot closer than that gets no grade. Grades are + falling along the pipe's drawn (flow) direction. BACK FALL is a pipe falling the wrong way.
- Shots past either end of their pipe are listed as PAST START or PAST END but not compared.
- Pits: each design pit paired with the nearest as-built shot within the search distance (closest pairs first, each used once): dE, dN, the distance in plan, dZ and the result (OK, OFF, HIGH, LOW). Design pits with no shot (NO SHOT) and shots with no design pit (NO DESIGN) are listed at the end. On a layer, a COGO point keeps its point ID; a plain point is named by its handle, a block by its name and handle.
- A difference exactly on the limit (as printed: 0.1 mm, grades 0.01 %) is inside.
- Footer: count, mean, standard deviation (n - 1), minimum, maximum and how many are within and past the tolerance, for the offset, the level difference and the grade difference; for the pits, the distance and the level difference.
- The CSVs have the tables' headings and the same rows, for a spreadsheet; the line naming a pipe is a line starting `#`.
- Nothing in the drawing changes.
