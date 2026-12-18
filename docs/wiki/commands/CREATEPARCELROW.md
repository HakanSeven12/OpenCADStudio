---
summary: Creates right of way parcels along the alignments that cross the selected parcels.
related: CREATEPARCELFROMOBJECTS, CREATEPARCELBYLAYOUT, CREATEALIGNMENT
---

## Usage
1. `Select parcels`: select the parcels to cut and press Enter.
2. In the **Create Right Of Way** window set:
   - **Offset From Alignment**: how far the right of way lines run on each side of the alignment (20 drawing units to start with).
   - **Cleanup at Parcel Boundaries**: the fillet radius and the cleanup method (Fillet, Chamfer or None) where the lines meet the parcel's boundary.
   - **Cleanup at Alignment Intersections**: the same where two alignments meet.
3. Press **OK**.

## Notes
- For each selected parcel and each alignment of its site that crosses it, lot lines are added at the offset on both sides; the strip between them becomes the right of way parcels.
- The new lot lines and parcels go on the current layer and take the style and area label style of the parcel they cut.
- The offset must be positive and the radii must not be negative.
- The alignments must be on the same site as the parcels.
