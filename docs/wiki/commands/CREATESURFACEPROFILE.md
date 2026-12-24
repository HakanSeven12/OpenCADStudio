---
summary: Creates a profile of an alignment sampled from a TIN surface.
related: CREATEPROFILE, CREATESURFACE, CREATEPROFILEVIEW
---

## Usage
1. Select an alignment.
2. Select the TIN surface to sample.
3. Specify the offset from the alignment at which it samples: positive to the right, negative to the left (0 along the alignment).

## Notes
- The profile samples the surface along the whole alignment.
- Along the alignment itself (offset 0), on a surface that covers its whole length, the profile stores the elevations it samples, and a profile view draws it.
- Otherwise it stores the surface and the offset only: its elevations are computed when the profile is rebuilt, and OpenCAD Studio does not draw it yet.
- The alignment is written again with the profile in its list, so it must be one OpenCAD Studio can write again.
