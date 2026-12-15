---
summary: Draws the outlines of the parts of a TIN surface that fall within slope bands, each band in its own colour.
related: SURFACESLOPEARROWS, SURFACEEXTRACT
---

## Usage
1. `Pick a point on the surface`: click on the surface.
2. `Slope band breaks in percent`: type rising breaks separated by commas, or press Enter for 2,5,10,20,50.

Each band's outline is drawn on the current layer as closed 3D polylines, the first band (from 0 % to the first break) in colour 1, the next in colour 2, and so on; the last band runs from the last break up.

## Notes
- Each triangle goes to the band of its own slope (rise over run).
