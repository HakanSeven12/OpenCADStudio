---
summary: Creates a grid surface from a DEM file (ESRI ASCII or binary grid, GeoTIFF or USGS DEM).
related: CREATESURFACE, SURFACEFROMPOINTCLOUD, SURFACEEXTRACT
---

## Usage
1. Run the command; the **Grid Surface from DEM** file window opens.
2. Choose the file and press Open. The surface is made at once.

## File types
| Type | Notes |
|---|---|
| ESRI ASCII Grid (`.asc`, `.txt`) | Read from its header (`ncols`, `nrows`, the lower left corner or centre, `cellsize`, `nodata_value`). No-data cells are left as holes. |
| ESRI Binary Grid (`.adf`) | Pick any `.adf` file of the grid's folder. Floating-point grids are read; integer grids are refused. |
| GeoTIFF (`.tif`) | 16-bit integer and 32-bit floating-point rasters with a pixel scale and tie point. Other pixel types are refused. The no-data value leaves holes. |
| USGS DEM (`.dem`) | The profiles become the grid's columns. |

## Notes
- The surface is named `Grid from DEM file <file name>`, its description holds the file's full path, and it goes on the drawing's grid surface layer with the default surface style.
- Lengths are scaled to the drawing's units when the file says what its units are.
- A file that cannot be read reports "Unable to read the DEM file" with the reason.
