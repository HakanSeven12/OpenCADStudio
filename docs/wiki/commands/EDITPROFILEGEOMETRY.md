---
summary: Moves a PVI of a profile in its profile view.
related: CREATEPROFILE, CREATEPROFILEVIEW, EDITALIGNMENTGEOMETRY
---

## Usage
1. Select a profile view.
2. Specify a point near the PVI to move; the nearest one of the view's design profiles is taken.
3. Specify the PVI's new place in the view.
4. Press Enter, or first set options:
   - **Station** and **Elevation**: exact values, used instead of the point's.

## Notes
- Vertical curves keep their lengths, and must still fit between the PVIs.
- The first and last PVIs keep their stations: only their elevations change. An inner PVI stays between the PVIs beside it.
- Corridors that are drawn follow the profile. The edit is one undo step.
- Surface profiles and offset profiles follow what they are made from and are not edited.
- Works with profiles made in Civil 3D. The picture Civil 3D saved of the profile and its views is dropped, and they are drawn from their data.
