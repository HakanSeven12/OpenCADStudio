---
summary: Creates a TIN surface from the points of attached point clouds, a whole cloud or the part inside a window, polygon or closed polyline.
related: CREATESURFACE, POINTCLOUDATTACH, CREATESURFACEGRIDFROMDEM, POINTCLOUDCLASSIFY
---

## Usage
1. `Select a point cloud or [Window/polyGon/polyLIne]`: pick a point cloud, or choose how to outline an area:
   - **Window**: `Specify first corner point`, `Specify other corner point`.
   - **polyGon**: pick the corners (`Specify next polygon point or [Undo/Close]`); Enter or **Close** ends it after three points.
   - **polyLIne**: `Select closed polyline or [Point cloud/Window/polyGon]`. An open polyline is refused.
2. The **Create TIN Surface from Point Cloud** window opens with the points found:
   - **Information**: the surface's name (its button opens the name template), description, style and render material. The surface layer is shown.
   - **Point Cloud Selection**: one row per selection with the cloud's name, the points selected, the percentage to import and the **Distance Between Points**. Type a larger distance to thin the points. **Add point cloud** and **Add area** add more selections; **Remove** drops the selected row.
   - **Non-Ground Point Filtering**: **No filter** keeps every point. **Ground points only** keeps only the ground points (class 2); it is available when the clouds have classes, in their LAS files or found by [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command). Planar average and Kriging are shown but not available.
3. Press **OK**.

## Notes
- A cloud attached as not georeferenced ([`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command)) is named in a warning: its levels and positions are not those of the survey.
- The surface is built from every point the selections keep after thinning; the total is shown under the list.
- A selection starts at the finest point spacing of its cloud, so all its points are kept.
- `CREATESURFACEFROMPOINTCLOUD` runs the same command.
