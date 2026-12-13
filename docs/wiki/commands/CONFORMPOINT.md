---
summary: Checks as-built COGO points against design COGO points (pits, piles, bolts, set-out points) in plan and level and saves a conformance report as text and CSV.
related: CONFORMSURFACE, CONFORMSTRING, CREATEPOINTGROUP, CREATEALIGNMENT
---

## Usage
`CONFORMPOINT` opens a dialog:

| Field | What it sets |
|---|---|
| **Design points** | The point group or layer holding the design points. |
| **As-built points** | Another point group or layer, or all other points: every COGO point not among the design points. |
| **Pair by** | How each shot finds its design point: the nearest design point (to start with); the design point the shot's description names (the description, or its first word, is the design point's name, else its number; case is ignored), for when the crew types the pit's ID as the code; or by description first and the nearest for a shot whose description names no design point. |
| **Search distance** | For pairing by nearest: a shot further than this from every design point has no design point. Blank or 0 for no limit; 0.5 to start with. |
| **Nearest in** | 2D (plan, to start with) or 3D; in 3D a point with no level is measured in plan. Useful when design points are stacked, such as the top and bottom of a bolt or pile. |
| **Plan check** | Radial (the 2D distance against the tolerance, a circle), dE / dN (each against the tolerance, a square), or chainage / offset (the differences in chainage and offset from an alignment, each against the tolerance). |
| **Alignment** | For the chainage / offset check. |
| **Plan tolerance (mm)** | 10 mm to start with. |
| **Check the level** | Off for a plan-only check. |
| **Tolerance above / below (mm)** | How far a shot may be high or low; 10 mm each way to start with. |
| **Reported by** | Optional text for the header; nothing is filled in for you. |
| **Report file** | The text report; the CSV goes beside it with the same name. Beside the drawing by default. |

The choices and tolerances are remembered for the next run.

For scripts, the same as one line:
`CONFORMPOINT DESIGN "<point group>" | DESIGNLAYER "<layer>" [ASBUILT "<point group>" | ASBUILTLAYER "<layer>"] [PAIR NEAREST|DESC|DESCNEAREST] [SEARCH <d>] [DISTANCE 2D|3D] [CHECK RADIAL|EN|CHOFF] [ALIGNMENT "<name>"] [PLAN <mm>] [LEVEL ON|OFF] [ABOVE <mm>] [BELOW <mm>] [BY "<text>"] [FILE "<report.txt>"]`
Without ASBUILT or ASBUILTLAYER the shots are every point not among the design points. Without PAIR, SEARCH, DISTANCE, CHECK, PLAN, LEVEL, ABOVE or BELOW the last values are used.

## The report
- Header: date, drawing, design and as-built points, how they were paired, the plan check and its tolerance, the alignment, the level tolerance (or plan only), and who reported it if given.
- One row per shot, in design point order: design ID, as-built ID, the design point's easting and northing (and chainage and offset for the chainage / offset check), dE and dN (or dCh and dOff) in millimetres, the 2D distance, the design and as-built levels and dZ, and the result: OK, or what is past its tolerance (`dE`, `dN`, `dCh`, `dOff`, `2D`, `HIGH`, `LOW`), or `NO LEVEL` / `NO CHAINAGE` when it cannot be judged.
- Every shot is reported: a design point shot twice has two rows.
- Differences are as-built minus design: + is east, north, ahead, right, high. A shot exactly on the limit (as printed, to 0.1 mm) is inside.
- At the end, design points with no shot (`NO SHOT`) and shots with no design point (`NO DESIGN`).
- Footer: count, mean, standard deviation (n - 1), minimum, maximum and how many are within and past the tolerance, for the plan differences and for dZ.
- The CSV has the table's headings and the same rows, for a spreadsheet; the lines before the unpaired points start `#`.
- Nothing in the drawing changes.
