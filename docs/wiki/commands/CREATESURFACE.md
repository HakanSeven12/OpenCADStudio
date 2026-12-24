---
summary: Creates an empty surface from the Create Surface window; -CREATESURFACE builds a TIN surface from points on the command line.
related: CREATEPOINTS, CREATEPOINTGROUP, CORRIDOREXTRACTSURFACES, CREATEDETACHEDGRADINGSURF
---

## Usage
1. Run the command (Civil > Create Ground Data > Surfaces > Create Surface).
2. Choose the type, the surface layer (the layer button opens Object Layer: a base layer from the drawing's layers or a new one, and a prefix or suffix modifier), the name template (the button opens Name Template), the description, the style and the render material.
3. Press **OK**.

## Notes
- A TIN surface is made empty, on C-TOPO by default; a grid type takes C-TOPO-GRID. [`ADDSURFACEBREAKLINES`](ADDSURFACEBREAKLINES-Command) then fills it from lines, polylines and 3D polylines.
- The name template's Next Counter field takes the lowest number from its starting number, in steps of its increment, that names no surface yet: Surface1, Surface2…
- An asterisk in the layer modifier stands for the surface's name; a layer that does not exist is made.
- The grid spacings are lengths in the drawing unit (`50cm`), the orientation is in degrees whatever the angle unit of the drawing, the cut and fill factors take arithmetic but not a unit name, and the name template's starting number and increment are whole numbers. A box whose text does not read shows a red edge.
- Grid and volume surfaces are listed but cannot be written yet. A volume surface asks for a base and a different comparison surface.
- **-CREATESURFACE** builds a TIN surface on the command line: select COGO points or point objects, then breaklines, then a closed polyline as the outer boundary (each may be skipped with Enter except the points). It needs three or more points apart in plan; triangles outside the boundary are hidden.
