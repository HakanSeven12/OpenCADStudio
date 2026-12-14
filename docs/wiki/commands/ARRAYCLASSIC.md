---
summary: Opens the Array window, where a rectangular or polar array of the selected objects is set up, previewed and changed before it is kept.
related: ARRAYRECT, ARRAYPOLAR, ARRAYPATH, ARRAYEDIT
---

## Usage
1. Select objects and press Enter, or select them before you start the command.
2. In the Array window, choose **Rectangular array** or **Polar array** and fill in the values.
3. Click **Preview** to make the copies while the window stays open. Change any value and click **Preview** again to replace them.
4. Click **OK** to keep the copies, or **Cancel** to take the preview back.

## Values
| Value | What it does |
|---|---|
| **Rows**, **Columns** | How many rows and columns the rectangular array has, counting the original. |
| **Row offset**, **Column offset** | The distance between rows and between columns. A negative value goes down or to the left. |
| **Angle of array** | Turns the whole rectangular array round the original. |
| **Center X**, **Center Y** | The point the polar array goes round. |
| **Total number of items** | How many items the polar array has, counting the original. |
| **Angle to fill** | The angle the items are spread over: 360 places them evenly round a full circle. A negative angle goes clockwise. |
| **Rotate items as copied** | Turns each polar item as it goes round. Off, the items keep the original's direction. |

## Notes
- The copies are separate objects, not an associative array. Use [`ARRAYRECT`](ARRAYRECT-Command) or [`ARRAYPOLAR`](ARRAYPOLAR-Command) for an array you can change later with its grips or in the Properties palette.
- The first offsets are 1.5 times the size of the selected objects, and the polar center starts one column offset to the left of them.
- One array can hold at most 100,000 items.
