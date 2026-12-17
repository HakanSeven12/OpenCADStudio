---
summary: Creates a feature line along an alignment, taking its elevations from one of the alignment's profiles.
related: CREATEALIGNMENT, CREATEPROFILE, CREATEFEATURELINES, DRAWFEATURELINE
---

## Usage
1. `Select an alignment <or press enter key to select from list>`: pick an alignment, or press Enter and choose it in the Select Alignment list. Picking another kind of object reports "Selected entity must be of type: Alignment".
2. In the **Create Feature Line from Alignment** window set the **Site**, **Name**, **Style** and **Layer** as in [`CREATEFEATURELINES`](CREATEFEATURELINES-Command), and:
   - **Profile**: the alignment profile that gives the elevations (each is listed with its kind and station range).
   - **Mid-ordinate distance** (0.1 to start with): along a vertical curve, points are added close enough that the chord between them stays within this distance of the curve.
   - **Weed points**: on by default; opens **Weed Vertices** after OK (the angle factor is off for this command).
3. Press **OK**.

## Notes
- The line has a point at each geometry point of the alignment: a curve stays one arc, a spiral follows its solved points.
- Elevation points are added at the profile's PVIs and along its vertical curves; an arc is split into arcs there.
- An alignment without a profile gives a line at elevation 0.
- **Spiral tessellation factor** and **Create dynamic link to the alignment** are shown in the window but not used yet: the line does not follow later changes to the alignment.
