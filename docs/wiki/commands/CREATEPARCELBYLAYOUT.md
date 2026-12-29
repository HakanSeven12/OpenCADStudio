---
summary: Opens the Create Parcels palette to draw lot lines and to subdivide, join and edit parcels.
related: CREATEPARCELFROMOBJECTS, CREATEPARCELROW, ADDPARCELSEGMENTLABEL, ADDPARCELTABLE, CREATESITE
---

## Usage
1. Run the command (Civil › Parcels & Grading › Parcel › Parcel Creation Tools). The **Create Parcels** palette opens at the right edge, docked like **Create Points**, and the command line asks `Select from the layout tools or [eXit]`.
2. Pick a tool in the palette. The tools are in groups that fold open one at a time: **Lot Lines**, **Subdivide** and **Edit**. The row of the running tool is lit. The first drawing tool asks for **Create Parcels - Layout**: the site, parcel style, layers and label styles the new lot lines take (the same settings as [`CREATEPARCELFROMOBJECTS`](CREATEPARCELFROMOBJECTS-Command)). **Create Parcels - Layout** at the foot of the palette opens this window at any time.
3. Follow the tool's prompts. A drawing tool starts again after each lot line, ready for the next.
4. Type `X` (eXit) or press Esc to end; closing the palette ends the command too.

## Tools
| Tool | What it does |
|---|---|
| **Add Fixed Line - Two Points** | A lot line point by point (`Specify start point`, `Specify next point`). |
| **Fixed Curve (Three point)** / **(Two points and radius)** | A curved lot line through three points, or between two points with a radius (or degree of curvature) and a direction (Clockwise / cOunterclockwise). |
| **Draw Tangent-Tangent with No Curves** | A lot line of straight segments; returns to the tools' prompt after one line. |
| **Slide Line - Create** / **Edit** | Subdivides a parcel with lines at an angle (or bearing / azimuth) to the frontage, sized by the layout parameters; Edit moves an attached line. |
| **Swing Line - Create** / **Edit** | Subdivides a parcel with lines that swing about a point. |
| **Free Form Create** | A line from an attachment point on the boundary, square to it or in a direction you give, to the boundary it meets. |
| **Insert PI** / **Delete PI** / **Break Apart PI** | Adds or removes a vertex of a lot line, or parts the line at a vertex by a distance. |
| **Delete Sub-entity** | Removes one segment of a lot line. |
| **Parcel Union** / **Dissolve Parcel Union** | Joins parcels into a destination parcel, or undoes a union. |
| **Pick Sub-entity** / **Sub-entity Editor** | Shows a lot line piece's geometry in **Parcel Layout Parameters**. |
| **Undo** / **Redo** | Steps back and forward through the edits the palette made. |

## Slide and swing lines
1. `Select parcel to be subdivided or [Pick]` (**Pick** to click inside the parcel instead).
2. `Select start point on frontage` and `Select end point on frontage`: the frontage runs along the parcel's boundary between them, the way round the pointer showed.
3. Slide: `Specify angle or [Bearing/aZimuth]`. Swing: `Specify swing point`.
4. The solved lines show in red with their measures. `Accept result? [Yes/No] <Yes>`.
5. When no solution meets the parameters: "No solution found." and `Adjust parcel layout parameters or [Angle/eXit] <eXit>`.

## Layout parameters
The slide and swing tools size the new parcels by the values under two bars of the palette. Click a bar to fold it open.

- **Parcel Sizing:** Minimum Area, Minimum Frontage, Use Minimum Frontage At Offset, Frontage Offset, Minimum Width, Minimum Depth, Use Maximum Depth, Maximum Depth and Multiple Solution Preference.
- **Automatic Layout:** Automatic Mode and Remainder Distribution.

## Notes
- Each edit is one undo step of the drawing as well.
