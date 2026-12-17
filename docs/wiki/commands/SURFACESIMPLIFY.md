---
summary: Adds a copy of a TIN surface kept to fewer points as a new surface.
related: SURFACESMOOTH, CREATESURFACE
---

## Usage
1. `Pick a point on the surface`: click on the surface to simplify.
2. `Largest height difference to keep`: type a height in drawing units, or press Enter for 0.1.

A new surface named after the source with "simplified" is added on the current layer. The source surface does not change.

## Notes
- The points on the surface's edge are kept. Inner points are added back, those furthest off first, until no left-out point lies further from the new surface than the height given.
- The new surface covers the same area as the source.
