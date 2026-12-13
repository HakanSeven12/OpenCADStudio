---
summary: Lists volume, centroid and inertia values of selected 3D solids, and area, perimeter and centroid of selected 2D curves.
related: AREA, DIST, LIST, MEASUREGEOM
---

## Usage
1. Type `MASSPROP`.
2. If no objects are selected, select them and press Enter. The results for each object appear in the command line.

## Notes
- For 3D solids and bodies it shows volume, centroid, moments of inertia, products of inertia, radii of gyration and principal moments about the centroid. A solid with no closed body shows an error instead.
- For circles, arcs, lines, lightweight polylines and ellipses it shows area, perimeter and centroid.
- Other object types are skipped without a message.
- The values are measured in the current UCS: the centroid is given in its coordinates, and the moments, products and radii of gyration are about its origin and axes. The principal moments are about the centroid.
- The products of inertia are the integrals of xy, yz and zx over the body, so a body in the positive X, Y and Z region has positive products.
- A curve or region in the XY plane of the current UCS has a 2D centroid. Any other has a 3D centroid: for example, a region in a side plane, or one above the XY plane.
- Lengths (the centroid, the perimeter and the radii of gyration) are written in the drawing's units (`LUNITS`) with every place `LUPREC` sets. Area, volume and the moments are decimal numbers at `LUPREC`.
