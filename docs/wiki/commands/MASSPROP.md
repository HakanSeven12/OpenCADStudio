---
summary: Lists volume, centroid and inertia values of selected 3D solids, and area, centroid, moments of inertia and section modulus of selected 2D curves and regions.
related: AREA, DIST, LIST, MEASUREGEOM
---

## Usage
1. Type `MASSPROP`.
2. If no objects are selected, select them and press Enter. The results for each object appear in the command line.
3. Choose `File` to save the report as an `.mpr` or `.txt` file, or `Table` and a point to place it in the drawing as a table. Press Enter to finish without either.

## Notes
- For 3D solids and bodies it shows volume, centroid, moments of inertia, products of inertia, radii of gyration and principal moments about the centroid. A solid with no closed body shows an error instead.
- For regions, circles, arcs, lines, lightweight polylines and ellipses it shows area, perimeter and centroid.
- A region or closed curve in the XY plane of the current UCS is also measured as a section: its bounding box, moments and product of inertia and radii of gyration about the UCS axes, the principal moments with the directions of their axes, the moments and product about the centroid, and the elastic section modulus for bending about each centroid axis (the smaller of its two sides). Holes in a region are taken out.
- Open curves, outlines that cross themselves and objects off the XY plane have no section values.
- For several objects a total follows. When each one is a section, the total has the values of all of them acting together as one built-up section. A curve drawn inside another is added, not taken out; use `SUBTRACT` on regions for a hole.
- The table keeps the values as they were; it does not follow later changes to the objects.
- Other object types are skipped without a message.
- The values are measured in the current UCS: the centroid is given in its coordinates, and the moments, products and radii of gyration are about its origin and axes. The principal moments are about the centroid.
- The products of inertia are the integrals of xy, yz and zx over the body, so a body in the positive X, Y and Z region has positive products.
- A curve or region in the XY plane of the current UCS has a 2D centroid. Any other has a 3D centroid: for example, a region in a side plane, or one above the XY plane.
- Lengths (the centroid, the perimeter and the radii of gyration) are written in the drawing's units (`LUNITS`) with every place `LUPREC` sets. Area, volume and the moments are decimal numbers at `LUPREC`; small section values take the extra places they need to keep four figures.
