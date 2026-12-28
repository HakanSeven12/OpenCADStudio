---
summary: Carries the edge of a design on at its own grade, to a distance, to a string, past a string or the face of two strings, or to a surface, as a new named 3D string. With or without an alignment; optional surface strip, batter to a surface and table.
related: GRADINGTOOLS, CREATECORRIDOR, CREATEFEATURELINES, SURFACEOFFSET
---

## Usage
`EXTENDGRADE` (**Extend Grade** in the Grading list of Civil > Parcels & Grading) opens a panel. A string that is selected already is the start string. Nothing is filled in for distances or slopes: they belong to the project. The drawing remembers the last line used, and the panel starts from it.

| Field | What it sets |
|---|---|
| **Start string** | The edge to carry on: a feature line, a survey figure, a 3D polyline, or a polyline with a level. |
| **Alignment** | Optional. With one, chainages and the way square to the road come from it. With none, the start string is the baseline: chainage 0 at its start, along it, square to it. |
| **Direction** | Without an alignment, left and right are seen along the start string; the plan preview shows an arrow. **Turned round** runs it the other way. |
| **Grade** | A typed percent (down is negative), or **Between two strings**: the slope through two strings in the section, worked out at every chainage. The start need not be one of the two. |
| **Side** | Left, right or both. Left is negative offset. |
| **Square to** | With an alignment: the alignment, or the start string (a kerb return that runs across the road). Without one it is always the start string. |
| **Longest corner** | Without an alignment: how far an outside corner of the start string may be carried on, straight out from the corner, in times the distance out (1 or more). Past it the corner is cut off square. Empty: no limit. |
| **From / To chainage** | The range; empty is all of it. |
| **Spacing** | Round chainages; every vertex of the strings in use is worked as well. Empty: the vertices only. |
| **Smallest gap** | No two chainages closer than this. |
| **Checking step** | The work is tried again at this step between two chainages, to find gaps between them, and to say how far the straight line between two chainages is from the true place. |
| **Go to** | **A distance**; **To a string**; **Past a string** by a distance; **Past a face of two strings** by a distance (from where the grade meets the face carried down: a slip-form barrier's far face); **To a surface**, no further than a typed distance. The distance past may be typed in m or mm. |
| **Name** | The new string's name. Both sides: the name with `L` and `R`. Empty: the start string's name and `EXT`. |
| **Layer** | Empty: the current layer. |
| **Surface strip** | A TIN surface `<name> strip` between the start string and the new one. |
| **Batter to a surface** | The line where a batter from the new string meets a surface, with cut and fill slopes as 1 in X and how far out to look. |
| **Table file** | The table as CSV, and as text beside it. |

**Preview** works it out and shows it on the drawing: the new strings dashed, the ends at a gap ringed, the batter dashed, and the cross section at the first chainage, which **<** and **>** step through: the start, the grade strings, the target, the new point and the batter to the surface. Every gap is listed with its chainages and the reason; **Zoom** goes to it. **Apply** draws, as one undo step.

The same as one line, for scripts and for an AI through the MCP server; the answer is text:
`EXTENDGRADE START "<string>" [ALIGNMENT "<name>"] [REVERSE YES] (GRADE <%> | GRADEFROM "<string>" GRADETO "<string>") (DISTANCE <d> | TARGET "<string>" [PAST <d>] | FACE1 "<string>" FACE2 "<string>" PAST <d> | GROUND "<surface>" REACH <d>) [SIDE LEFT|RIGHT|BOTH] [SQUARE ALIGNMENT|START] [FROM <ch>] [TO <ch>] [SPACING <d>] [GAP <d>] [CHECK <d>] [MOST <n>] [LONGEST <times>] [NAME "<name>"] [LEFTNAME "<name>"] [RIGHTNAME "<name>"] [LAYER "<layer>"] [STRIP YES] [BATTER "<surface>" CUT <x> FILL <x> BATTERREACH <d>] [FILE "<table.csv>"] [REPORT YES]`

Strings are named by their name, a 3D polyline also by its string name, or by handle (`2F1`). Distances are in drawing units. `REPORT YES` works it out and says what it would make, and draws nothing.

## Notes
- The grade is worked out at every chainage, never once for the whole road, so a changing crossfall is followed.
- A 2D target string: only its place counts. A 3D one: the level still comes from the grade, and the difference is in the table.
- Gaps are never bridged: the new string stops and starts again, and each gap is said with its chainages and reason.
- Without an alignment the start string is cut at its corners. At an outside corner the two new lines are carried on until they meet (cut off square past the longest corner; with no limit, a corner that reaches more than twice the distance out is said). Then every part of the new string nearer to the whole start string than its distance out is cut away: at an inside corner both lines are cut back to where they cross, so there is no loop.
- A piece of the start string shorter than the cut back (a chamfer, a small step, a kerb return tighter than the distance) is swallowed: it has no new line of its own, its neighbours are joined, and its chainages are said. Where two lines are joined at different levels, the difference is said when it is more than 1 mm. Where nothing is far enough from the whole start string (inside an island narrower than twice the distance), nothing is drawn there and the gap says why.
- A closed start string (a kerb island) gives a closed new string. Where a new string still crosses itself, the chainage is said.
- Run again with the same names, the old result is replaced (it is said), as one undo step.
- The new strings carry their string name for machine control.
- No distance, slope or limit is built in. `MOST` (the most chainages, 200,000 unless typed) only stops a slip of the finger from hanging the program.
