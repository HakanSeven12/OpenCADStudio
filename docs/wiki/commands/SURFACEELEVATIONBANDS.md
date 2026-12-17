---
summary: Draws the outlines of the parts of a TIN surface that fall within equal elevation bands, each band in its own colour.
related: SURFACESLOPEBANDS, SURFACEASPECTS, SURFACEEXTRACT
---

## Usage
1. `Pick a point on the surface`: click on the surface.
2. `Number of elevation bands`: type how many bands, or press Enter for 5.

The range from the surface's lowest to its highest point is split into equal bands. Each band's outline is drawn on the current layer as closed 3D polylines, the lowest band in colour 1, the next in colour 2, and so on.

## Notes
- Each triangle goes to the band of its mean elevation, so the outlines follow the triangle edges. For exact band edges draw contours with SURFACEEXTRACT.
