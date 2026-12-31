---
summary: Measures distance, radius, angle, area or volume, or shows live measurements as you move the cursor over geometry.
related: DIST, AREA, MEASUREAREA, MEASURELENGTH, MEASURERADIUS, MEASUREANGLE, MASSPROP
---

## Usage
1. Start the command. It opens in quick measure, or at `Enter an option [Distance/Radius/Angle/ARea/Volume/Area by point/Length/Quick/Mode/eXit] <Distance>:` when the Mode option is set to No.
2. Choose a measurement and follow its prompts. The result is printed in the command line.
3. After each result the option prompt comes back, with the last option as the default.
4. Choose eXit, or press Esc, to end.

## Options
| Option | What it does |
|---|---|
| **Distance** (`D`) | Pick two points. Shows the distance, the angle in and from the XY plane, and delta X, Y and Z. At the second point, **Multiple points** (`M`) measures a chain of points, with Arc, Length, Undo and Total. |
| **Radius** (`R`) | Select an arc, circle or circular region edge. Shows radius and diameter. |
| **Angle** (`A`) | Pick the vertex, then two ray points. **Lines** (`LINES`) measures the smaller angle between two selected lines instead. |
| **ARea** (`AR`) | Pick corner points of a boundary (line and arc segments), or use **Object** (`O`) to select objects. Shows area and perimeter (circumference for a circle). **Add area** (`A`) and **Subtract area** (`S`) keep a running total. |
| **Volume** (`V`) | Same boundary or object as ARea, then specify a height. A 3D solid gives its own volume. **Add volume** and **Subtract volume** keep a running total. |
| **Area by point** (`P`) | Click inside closed regions to list their areas and perimeters. See [`MEASUREAREA`](MEASUREAREA-Command). |
| **Length** (`L`) | Adds up the lengths of picked segments and objects in a list. See [`MEASURELENGTH`](MEASURELENGTH-Command). |
| **Quick** (`Q`) | No picks: as you move the cursor, the nearest geometry along the X and Y axes is measured live, with lengths and radii (`R`) of the objects it touches. Each value sits beside the line it measures. Where a measured edge meets another straight edge, a small square marks a right angle, and any other angle shows its value. The same square marks where a measuring line is perpendicular to the edge it reaches. Click in a closed area to fill it green and show its area and perimeter; Shift+click adds more areas. Click anywhere else to print the values. Press Enter to exit. |
| **Mode** (`M`) | Answers `Always default to quick measure behavior? [Yes/No]`. The answer is saved in your profile. |
| **eXit** (`X`) | Ends the command. |

## Notes
- While you pick points, a live readout shows the current distance or area.
- Quick writes every value in the drawing's units ([`UNITS`](UNITS-Command)). When you zoom in on a long line, its value stays on the part you can see. Two edges of the same length show it once, on the nearer edge.
- Quick shows angles between lines and straight polyline segments, not at a curve or in a block. Where several edges meet, it shows the angle on the cursor's side. An angle has the drawing's angle units ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)); with surveyor's units it is in degrees, minutes and seconds. A value with no room on the screen is left out: zoom in to see it.
- Quick measures to the true shape of a circle, arc, ellipse, spline or polyline arc, at any zoom, also in a block. The area and perimeter that a click shows follow the same true shapes.
- A spline that is not flat, and the round edges of regions, dimensions and proxy objects, and a curve right where a block is clipped, are measured on the short segments that draw them, so those values can be slightly off.
- In Quick, hold Shift and click to add areas: the box and the command line show the total area and the total perimeter. Shift+click a green area to take it away. An island inside an area is left out of it, and its edge counts in the perimeter. The areas stay while you hold Shift; without it they go when you move the cursor away from the last click.
- In Quick the prompt stays on the command line, so that it does not cover the values. It shows at the cursor only while the command line is hidden.
- In multiple-point and boundary modes, a first arc or length segment continues in the direction the last drawn line or arc ended.
- The default chord direction of an arc in an area uses the drawing's angle format ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)).
