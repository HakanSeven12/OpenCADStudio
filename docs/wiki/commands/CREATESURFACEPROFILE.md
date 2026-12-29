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
- A profile view draws the ground at that offset, with a point at every triangle edge crossed. Where the surface has a hole or ends, the line is open.
- The line follows the surface and the alignment: when one of them is edited, the profile view, its labels that read the profile and its profile data band show the ground as it is now. The view keeps the elevations it was made with. Line labels on the ground profile itself are left out once the ground has moved.
- Make the profile before the profile view: a view shows the profiles the alignment had when it was made.
- The drawing also keeps the elevations sampled when the profile was made, along the longest part without a hole. OpenCAD Studio shows them when the surface is no longer in the drawing; a corridor made on a surface profile reads them, and does not follow later edits of the surface.
- A surface profile made by another program shows the elevations it holds, also after its surface is edited, because it can be one that is kept as it was. So do the profiles of **Keep in drawing** in [`QUICKPROFILE`](QUICKPROFILE-Command), and those made in earlier versions that hold elevations.
- Of an alignment with a part that is not drawn (a transition of a kind OpenCAD Studio does not read), the ground shows up to that part.
- The alignment is written again with the profile in its list, so it must be one OpenCAD Studio can write again.
