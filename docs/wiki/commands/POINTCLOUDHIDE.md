---
summary: Hides point clouds in the current view only, shows one alone, or shows them all again, without changing the drawing.
related: POINTCLOUDMANAGER, POINTCLOUDATTACH, VPORTS, HIDEOBJECTS, QUICKPROFILE
---

## Usage
1. Split the drawing area into views with [`VPORTS`](VPORTS-Command) if you want to see different clouds side by side.
2. Move the pointer into the view to change, and run the command.
3. `Enter an option for the current view [Hide/Only/Show/All] <Hide>:` type an option, or press Enter to hide.
4. Click the point cloud, or type its name. When point clouds are already selected, **Hide** and **Only** take those and do not ask.

## Options
| Option | What it does |
|---|---|
| **Hide** (`H`) | Hides the cloud in the current view. |
| **Only** (`O`) | Shows this cloud and hides every other one in the current view. |
| **Show** (`S`) | Shows a hidden cloud again. It cannot be clicked, so type its name; the prompt lists the hidden ones. |
| **All** (`A`) | Shows every cloud in the current view. |

In one line: `POINTCLOUDHIDE HIDE <name>`, `POINTCLOUDHIDE ONLY <name>`, `POINTCLOUDHIDE SHOW <name>` or `POINTCLOUDHIDE ALL`. A name may have spaces in it. The handle of a cloud works in place of its name. A name that several clouds have takes them all.

## In a view that hides a cloud
- Its points, its crop frame and its boundary are not drawn.
- Clicks, selection boxes, Select All and object snaps leave it out. So do an area drawn for [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command) and the picks of the `PCEXTRACT…` commands.
- Zoom Extents frames only what the view shows.

## Notes
- The [`POINTCLOUDMANAGER`](POINTCLOUDMANAGER-Command) does the same with the eyes beside the clouds.
- The choice lasts until the drawing is closed. It is not saved in the file and is not an undo step. Undo does not change it.
- Each view has its own choice. A view split from another starts with the same clouds hidden.
- **Only** hides the clouds that are in the drawing now. A cloud attached later shows in every view.
- A hidden cloud that is erased and brought back with Undo is still hidden.
- [`QUICKPROFILE`](QUICKPROFILE-Command) draws its section in its own window and shows every cloud, hidden in a view or not.
- The command works in the views of the Model tab, not on a layout.
- To hide a cloud in every view, use the check box in the Point Cloud Manager (saved in the drawing) or [`HIDEOBJECTS`](HIDEOBJECTS-Command).
