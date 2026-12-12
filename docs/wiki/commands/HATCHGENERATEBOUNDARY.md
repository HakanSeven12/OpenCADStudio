---
summary: Draws a polyline round every loop of the selected hatches, not associated with them.
related: HATCHEDIT, HATCH, BOUNDARY
---

## Usage
Select one or more hatches and press Enter. Objects that are not hatches are left out of the selection.

Each loop of each hatch gets a closed polyline on the hatch's plane. The hatches are not changed and do not become associative to the new polylines.

## Notes
- The polylines are drawn the way HATCHEDIT's recreate Boundary option draws them.
- If the selection holds no hatch, the command ends without drawing anything.
- The new polylines can be undone in one step.
