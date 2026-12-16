---
summary: Draws the outlines of the parts of a TIN surface that face each compass direction, each in its own colour.
related: SURFACESLOPEBANDS, SURFACESLOPEARROWS
---

## Usage
1. `Pick a point on the surface`: click on the surface.
2. `Number of compass sectors`: type how many equal sectors, or press Enter for 8.

Each sloping triangle goes to the sector it faces (the way water runs off it): the first sector is centred on north (+Y), the next ones follow clockwise. Each sector's outline is drawn on the current layer as closed 3D polylines, the first in colour 1, the next in colour 2, and so on. Flat triangles belong to no sector.
