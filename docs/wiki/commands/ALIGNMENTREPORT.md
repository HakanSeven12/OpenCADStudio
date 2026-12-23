---
summary: The geometry report of an alignment (each straight, curve and spiral with its chainages, coordinates, bearings, radius, tangent points and intersection points; the grades and vertical curves of a layout profile) and a set-out table at a typed interval and typed offsets. Shown in a panel and saved as text and CSV; set-out points in the drawing if asked for.
related: CREATEPOINTSTATIONOFFSET, CREATEPOINTMEASUREALIGN, CREATEPOINTATGEOMETRYPOINTS, ADDSTATIONEQUATIONS, CREATEPROFILE
---

## Usage
`ALIGNMENTREPORT` (**Alignment Report** in Civil > Design, next to the alignment tools) opens a panel. An alignment that is selected already is chosen. Nothing is filled in for decimals, the interval or the offsets: they belong to the job, and what the report still needs is said under the fields.

| Field | What it sets |
|---|---|
| **Alignment** | The alignment to report. |
| **Layout profile** | One of the alignment's layout profiles, or none. Its grades and vertical curves go in the report and its levels in the set-out table. Without one there are no levels. |
| **Decimals** | The places of lengths, coordinates, chainages and levels (0 to 9). |
| **Decimals of seconds** | The places of the seconds of a bearing. |
| **Set-out interval** | A station every so far along the alignment, and at every key point of the alignment and of the profile. Empty: no set-out table. |
| **Offsets left / right** | Distances, apart by spaces. A crossfall in percent after `@` (`3.5@2.5`): positive falls away from the centre line. Without one the point is at the level of the centre line. Empty: the centre line only. |
| **Text file / CSV file** | Where to save the report. Empty: not saved. |
| **Set-out points in the drawing** | Off to start. A COGO point at every point of the set-out table, on the layer new points go on, described `CH <chainage> OS <offset>` and the key points; a point with no level has no elevation. All the points are one undo step. |

**Report** works it out and shows it in the panel: **Geometry** or **Set-out table**.

The same as one line, for scripts and for an AI through the MCP server; without files the report is written to the command line:
`ALIGNMENTREPORT ALIGNMENT "<name>" [PROFILE "<name>"] DECIMALS <n> SECONDS <n> [INTERVAL <d> [LEFT "<d>[@<%>] ..."] [RIGHT "<d>[@<%>] ..."]] [TEXT "<file.txt>"] [CSV "<file.csv>"] [POINTS YES]`

## What is in the report
- The chainage equations, with the chainage either side.
- Every element: straight, arc or spiral, its start and end chainage, easting and northing, the bearing in and out (degrees, minutes, seconds), its length, and the radius and side of an arc; for a spiral its parameter A.
- Every corner: the intersection point, the deflection and its side, the tangent lengths, the radius, the shift, the arc length, and the spiral lengths.
- The key points: BOA and EOA (the ends), IP (straights meeting at a point), TP (straight to curve without a spiral), TS, SC, CS, ST (tangent to spiral, spiral to curve, curve to spiral, spiral to tangent), APEX (the middle of an arc); in the profile PVC, PVT, HIGH and LOW.
- The profile: each grade in percent with its chainages and levels, each vertical curve (parabolic, asymmetric or circular) with its PVI, start and end, length, K value, the grades either side, and its high or low point.
- The set-out table: chainage, distance along, the key point, offset (left negative), easting, northing, level, bearing and radius.

## Notes
- Chainages are the ones read on site: after the chainage equations. A profile's chainages count along the alignment from its start chainage, as the drawing keeps them, so a level past an equation comes from the right place.
- A missing level (the profile does not reach the station, or no profile) is left blank, never 0.
- The report reads the alignment as it is solved in the drawing, and works out the spirals as true clothoids. Where its geometry differs from the drawing's by more than a millimetre, this is said.
- Read from the drawing: straights, arcs (one at a corner, or several in a row: a compound or reverse curve), a spiral, arc, spiral between two straights, and an alignment that starts on an arc. A spiral that does not sit between a straight and an arc (a spiral between two arcs, two spirals meeting) is not reported, and this is said.
- Vertical curves are read as the profile was made: by length, K value, radius or, for a circular curve, length or radius. A curve made through a point is read as a symmetric parabola of its length, and this is said.
- On a spiral the offset points are square to the tangent at the station.
- Bearings are clockwise from north.
