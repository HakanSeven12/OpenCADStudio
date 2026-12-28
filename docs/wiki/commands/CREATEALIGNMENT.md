---
summary: Creates an alignment from a line or polyline.
related: CREATEPROFILE, CREATEOFFSETALIGNMENT
---

## Usage
1. Select a line or 2D polyline.
2. Press Enter, or first set options:
   - **Radius**: a curve of this radius at each corner (0 for none).
   - **Spiral length**: spirals of this length on each side of each curve (0 for none).
   - **Type**: Centerline (the default), Utility or Rail (type part of a name, or `?` to list them).
   - **Gauge**: the track gauge of a rail alignment (1.435 when not given).

## Notes
- The alignment is a native alignment of fixed lines with free curves; the polyline stays in the drawing.
- An arc segment of the polyline becomes a fixed arc. The first segment must be straight.
- The drawing must be in the format of DWG 2007 or later. For an older drawing the command asks you to save it as DWG 2018 first.
- When a drawing with civil objects was saved in another version or as DXF, those objects can come back as proxies. If they are in the form of the drawing's own version, the command works on them as usual. If not, it names the version to save the drawing as; open that file and run the command again.
