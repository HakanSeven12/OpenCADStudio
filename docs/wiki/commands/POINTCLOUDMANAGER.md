---
summary: Opens the Point Cloud Manager palette, which lists the drawing's point clouds and their scans, fixed and floating, and lets you show or hide them.
related: POINTCLOUDMANAGERCLOSE, POINTCLOUDATTACH, POINTCLOUDCROP, EXTERNALREFERENCES
---

## Usage
1. Run the command. The Point Cloud Manager palette opens docked on the right side.
2. Expand a point cloud to see its rows, and use each row's check box to show or hide those points.

## The palette
| Item | What it does |
|---|---|
| **Fixed** | The clouds on the coordinates of the survey, and how many there are. |
| **Floating** | The clouds attached as not georeferenced, which still have to be placed. |
| Point cloud row | Shows or hides the whole cloud. The row ends with the combined factor its plan was scaled by when it was attached, or with **Not scaled**. |
| **Regions** | Shown, but not available. |
| **Unassigned Points** | Shows or hides the points that belong to no region. |
| **Scans** | Shows or hides all scans; expand it to switch single scans. |
| **Collapse all** / **Expand all** | Folds the clouds, or unfolds the whole tree. |
| **Search** | Filters the tree by name. |
| Up and Down, after a click on a row | Select the row above or below, among the rows shown. They stop at the first and the last row, and switch nothing. A click in the drawing, a typed command or typing in **Search** gives the keys back. |

## Notes
- Which group a cloud is in comes from the **Georeferenced** box of [`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command). A cloud attached without that answer counts as fixed.
- When point clouds are selected, only those clouds are listed. Otherwise all point clouds in the drawing are listed.
- A parent check box shows a mixed state when only some of its children are on.
- Each switch is one undo step.
- Close the palette with [`POINTCLOUDMANAGERCLOSE`](POINTCLOUDMANAGERCLOSE-Command).
