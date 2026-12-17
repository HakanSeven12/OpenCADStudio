---
summary: Draws a feature line point by point, giving each point its elevation by grade, slope, elevation, difference or from a surface.
related: CREATEFEATURELINES, EDITFEATURELINE, OFFSETFEATURE, ADDSEGMENTLABEL
---

## Usage
1. The **Create Feature Lines** window opens. Set the **Site** (or `<None>`; the button next to it makes a new site), the **Name** (off by default; its template names lines `Feature 1`, `Feature 2`, …), the **Style** and the **Layer** (a named layer or the current layer), then press **OK**.
2. `Specify start point`.
3. `Specify elevation <z>`: type the start elevation, or press Enter for the one shown. When the drawing has a TIN surface the prompt also offers **Surface**, which takes the elevation from a surface chosen in the Select Surface list.
4. `Specify the next point or [Arc/Length/Close/Undo]`: pick or type the next point. A distance alone goes on in the direction of the last segment.
   - **Arc** draws an arc tangent to the segment before; at `Specify arc end point or [Radius/Secondpnt/Line/Close/Undo]` give the end point, a **Radius** first, a **Secondpnt** for a three-point arc, or **Line** to go back to straight segments.
   - **Length** goes on along the last segment's direction for the length you type.
   - **Close** joins the line back to its first point and ends the command; **Undo** removes the last point.
5. After each point the command line shows the segment's length, then asks for the rise to the new point:
   - **Grade** (percent), **Slope** (run over rise; the large default value means level), **Elevation** or **Difference** (from the previous point).
   - **Transition** leaves the point's elevation open: the points in a transition are graded evenly between the known points on each side.
   - **SUrface** (when the drawing has a TIN surface) asks `Surface elevation or [Select surface]` with the surface's elevation at the point as the default.
6. Press Enter at the next-point prompt to end the line.

## Notes
- The rise mode you choose stays for the next segments, and the next run of the command starts with it.
- **Length** and **Undo** are offered once the line has two points, **Close** once it has three.
- The values are shown with the drawing's precision for distances, elevations, grades and slopes.
- A transition still open when the line ends takes the line's last elevation.
