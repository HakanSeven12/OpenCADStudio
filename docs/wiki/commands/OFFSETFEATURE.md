---
summary: Creates a feature line offset from a feature line, polyline or 3D polyline, raised or lowered by a difference, grade, slope or to an elevation.
related: DRAWFEATURELINE, CREATEFEATURELINES, EDITFEATURELINE
---

## Usage
1. The command line shows `Offset layer = Source` (or `Current`).
2. `Specify offset distance or [Through/Layer]`: type the distance (the last one is the default), or:
   - **Through**: the offset passes through the point you pick in step 4.
   - **Layer**: `Specify the offset layer [Source/Current]`: the new line goes on the source object's layer or the current layer.
3. `Select an object to offset`: pick a feature line, 2D polyline or 3D polyline. When the drawing has a named feature line, **Name** chooses one from the Select Feature Line list.
4. `Specify side to offset or [Multiple]` (or `Specify through point`): pick a point on the side to offset to; the offset shows as you move. **Multiple** makes several offsets of the same object, one per side point, until you press Enter.
5. `Specify elevation difference or [Grade/Slope/Elevation/Variable]`: how the offset line's elevations follow the source:
   - **Difference**: each point is the source point's elevation plus the value.
   - **Grade** (percent) or **Slope** (run over rise) over the offset distance.
   - **Elevation**: every point at the elevation typed.
   - **Variable**: a difference asked for each point in turn.
6. The new line is written, and the command asks for the next object. Press Enter to end.

## Notes
- Lines are offset parallel, arcs concentric; corners are where the offset lines meet.
- An offset of a feature line goes on the source's site with its style; an offset of a polyline goes on no site and has no style. The new line is unnamed.
- The distance, the layer choice, the rise mode and its value are kept for the next run in the session.
- "Unable to offset the object." means the offset cannot be made at that distance.
