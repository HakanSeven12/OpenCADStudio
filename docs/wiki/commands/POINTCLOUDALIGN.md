---
summary: Fits a point cloud onto clouds that are placed already: a rough start from picked points, then a fit on all points, with its accuracy and what is not certain.
related: POINTCLOUDADJUST, POINTCLOUDMANAGER, POINTCLOUDATTACH, POINTCLOUDHIDE, POINTCLOUDCLASSIFY
---

## Usage
1. Attach the scans with [`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command). Clear **Georeferenced** for the scan that is still to be placed.
2. Right-click it in the [`POINTCLOUDMANAGER`](POINTCLOUDMANAGER-Command), under **Floating**, and choose **Align…**. Or run the command: it takes the selected cloud, or the first floating one.
3. The Align Point Cloud window opens and the Model tab shows three views: the clouds that stay (blue) on the left, the cloud to move (red) in the middle, and both on the right.
4. Pick at least two pairs of points, better three: a corner in the left view, then the same corner in the middle view.
5. Check the scale and say where the scanners stood.
6. Press **Align**. It works in the background: you can go on drawing, and **Cancel** stops it.
7. Look at the answer and at the slice in the right view, then press **Accept** or **Close**.

Nothing in the drawing changes until **Accept**. Accept places the cloud, sets its scale and lists it under **Fixed**, as one undo step. **Close** changes nothing. Both bring back the views you had.

## The window
| Item | What it does |
|---|---|
| **Move** / **Onto** | The cloud to place, and the clouds it is fitted onto. |
| **1. Points** | The pairs, and how far each one misses. The picks only give the start: the fit works on all points. **Show start** shows the cloud there. |
| **2. Scale** | The combined factor at the picks, a typed one, or none. It is proposed from the drawing's coordinate system, and never twice for a cloud that was scaled before. It is for east and north only: heights are never scaled. The fit holds it. |
| **3. Level** | **Hold** keeps the cloud as level as the scanner was. **Free** lets it lean. |
| **Where the scanner stood** | Click the point under the scanner and type its height, or type its coordinates. With both scanners known, places where points would hang where the other scanner saw through are ruled out. |
| **Nothing moved between the scans** | Off at first: vehicles, people and plants move, and then points may hang in the air in the right place. |
| **Settings** | Every number the fit uses, with its unit. Lengths are in metres. **Look for other places within** is 12 m at first. |
| **Slice in the right view** | A thin slice in plan, along a bearing, or across it. Its place and thickness are in drawing units. |
| **Show the scan colours** | Shows the clouds in their own colours, which can help with picking. |

## The answers
| Answer | What it means |
|---|---|
| **Fits** | One place, with its accuracy in east, north, height and heading. |
| **Fits, but it can slide or turn** | Nothing in the scans holds a direction, for example along a straight cutting. An arrow shows a direction it can slide in. **Accept** works once **I have checked this direction** is ticked. |
| **Several places fit about as well** | The clouds repeat, as under a bridge with equal bays, or it is not known where the scanners stood. All places are listed, with how far each is from your picks. None is chosen for you, and the right one may not be in the list. A place you choose is marked **Chosen by hand** in the drawing. **None of these** goes back to picking. |
| **Not placed** | The reason, and what to try. |

## Notes
- The accuracy is how well the points hold the cloud in place. It does not include errors of the scans that stay.
- The clouds are thinned to one point every 0.05 m for the fit. The drawing keeps all points.
- Crops and scans switched off in the Point Cloud Manager are left out of the fit.
- When a cloud is changed or erased while the fit runs, or before Accept, the answer is thrown away and the window says so.
- The drawing keeps where the scanners stood, how well the cloud fits, and onto which clouds. Properties shows it.
- A save while the window is open keeps the views you had, not the three of the window.
- The command works in the Model tab, and each cloud is placed on its own. [`POINTCLOUDADJUST`](POINTCLOUDADJUST-Command) then adjusts all of them together.
