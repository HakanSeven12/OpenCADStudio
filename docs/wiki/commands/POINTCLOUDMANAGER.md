---
summary: Opens the Point Cloud Manager palette, which lists the drawing's point clouds and their scans, fixed and floating, and lets you show or hide them in the drawing or in one view.
related: POINTCLOUDMANAGERCLOSE, POINTCLOUDHIDE, POINTCLOUDALIGN, POINTCLOUDATTACH, POINTCLOUDCROP, EXTERNALREFERENCES
---

## Usage
1. Run the command. The Point Cloud Manager palette opens docked on the right side.
2. Expand a point cloud to see its rows, and use each row's check box to show or hide those points.

## The palette
| Item | What it does |
|---|---|
| **Fixed** | The clouds on the coordinates of the survey, and how many there are. |
| **Floating** | The clouds attached as not georeferenced, which still have to be placed. Right-click one and choose **Align…** to fit it onto the placed ones with [`POINTCLOUDALIGN`](POINTCLOUDALIGN-Command). |
| Point cloud row | Shows or hides the whole cloud. The row ends with the combined factor its plan was scaled by when it was attached, or with **Not scaled**. **Chosen by hand** marks a cloud whose place was chosen out of several that fitted about as well. |
| **Regions** | Shown, but not available. |
| **Unassigned Points** | Shows or hides the points that belong to no region. |
| **Scans** | Shows or hides all scans; expand it to switch single scans. |
| **Collapse all** / **Expand all** | Folds the clouds, or unfolds the whole tree. |
| **Search** | Filters the tree by name. |
| Eye on a point cloud row | Hides the cloud in one view only, or shows it there again. See **Clouds in one view**. |
| Up and Down, after a click on a row | Select the row above or below, among the rows shown. They stop at the first and the last row, and switch nothing. A click in the drawing, a typed command or typing in **Search** gives the keys back. |

## Clouds in one view
The check boxes change the drawing: a cloud switched off is off in every view, and the file keeps it. The eyes, under **CLOUDS IN THIS VIEW**, change one view of the Model tab for as long as the drawing is open.

| Item | What it does |
|---|---|
| Eye | Hides the cloud in the view. Crossed out, the cloud is hidden there; click it to show the cloud again. |
| **Show only the selected cloud or group in this view** | Click a cloud's row first, or **Fixed** or **Floating**. Every other cloud is hidden in the view. |
| **Show every cloud in this view** | Shows all the clouds in the view again. |
| Small picture of the views | Shown when there are several views. The eyes work on the highlighted one. Click a view in the picture, or click in the view itself, to change it. Moving the pointer across a view does not. |

[`POINTCLOUDHIDE`](POINTCLOUDHIDE-Command) does the same from the command line, and its page says what a view does without a hidden cloud.

## Notes
- Which group a cloud is in comes from the **Georeferenced** box of [`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command). A cloud attached without that answer counts as fixed.
- When point clouds are selected, only those clouds are listed. Otherwise all point clouds in the drawing are listed.
- A parent check box shows a mixed state when only some of its children are on.
- Each switch is one undo step. The eyes are not: they do not change the drawing.
- On a layout there are no eyes.
- Close the palette with [`POINTCLOUDMANAGERCLOSE`](POINTCLOUDMANAGERCLOSE-Command).
