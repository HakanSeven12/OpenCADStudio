---
summary: Adds a label to one segment of a lot line.
related: CREATEPARCELBYLAYOUT, CREATEPARCELFROMOBJECTS, ADDPARCELTABLE
---

## Usage
1. `Select a lot line to label`.
2. `Specify the label position`: where the label text goes.
3. `Press Enter to add the label or [Segment/Fraction]`: press Enter, or first set options:

| Option | What it sets |
|---|---|
| **Segment** | Which segment of the lot line the label belongs to, counted from 0 (the default). A whole number from 0. |
| **Fraction** | How far along that segment the label is anchored, from 0 up to (not including) 1. 0.5, the middle, when not given. |

## Notes
- The label takes the drawing's first two label styles; a drawing without them gets "Label Style 1" and "Label Style 2". It goes on the current layer.
- The parcel windows can also add segment labels to every new lot line (**Automatically add segment labels**).
