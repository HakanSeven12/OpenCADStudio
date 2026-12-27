---
summary: Puts a title block on a new or existing sheet and fills in its values in one window.
related: TITLEBLOCK, TITLEBLOCKMANAGE, LAYOUT, PLANSHEETS, INSERT
---

## Usage
1. Run `TITLEBLOCKPLACE`, or click **Place Title Block** in the **Title Blocks** group of the **View** tab.
2. Choose a title block of the drawing or of the library.
3. Choose a sheet, or **New sheet** and enter its name.
4. Fill in the values. The picture shows them in their cells.
5. Click **Place**.

A new sheet gets the paper of the title block and one viewport that shows the whole model, at the largest scale of the list that fits. If the model is larger than the scales of the list allow, the viewport gets a round scale. The viewport is locked. In a drawing without objects it is not, so that you can set it later.

## A sheet that has a title block
The new title block takes the place of the old one. Values with the same short name stay, and so do the newest revisions that have room. When other values would go, the window lists them and asks first. **Give the sheet the paper size of the title block** changes the page as well. The units and the plot scale of the sheet stay.

## A different block with the same name
When the title block of the library is not the same as the one in the drawing, choose what to do:

| Choice | What it does |
|---|---|
| **Use the one in the drawing** | The title block of the library is not used. |
| **Replace it on all sheets** | All sheets with this title block follow. Values with the same short name stay. The window lists the others and asks first. |
| **Keep both, with a new name** | The title block of the library gets a new name in the drawing. |

## Notes
- Values under **Same on every sheet** change on the other sheets too.
- One UNDO takes back the sheet, the title block and the values.
- To change the values later, use [`TITLEBLOCKMANAGE`](TITLEBLOCKMANAGE-Command).
