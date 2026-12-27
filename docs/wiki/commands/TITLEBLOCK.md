---
summary: Builds a title block with a border step by step, with your logo and the cells you choose, and keeps it in the drawing or in a library folder.
related: TITLEBLOCKPLACE, TITLEBLOCKMANAGE, BLOCK, ATTDEF, PLANSHEETS
---

## Usage
Run `TITLEBLOCK`, or click **Title Block Wizard** in the **Title Blocks** group of the **View** tab. The picture at the top of the window shows the result as you go. You can go back to a page at any time, and the drawing does not change before **Finish**.

1. **Sheet**: start from a new title block, from one of the drawing or from one of the library. Choose the paper, turn it, and set the margins.
2. **Style**: choose a strip along the bottom, a strip along the right side, or a block in the lower right corner. Set its size and the lineweight of the border.
3. **Cells**: click a cell in the picture and choose what it has.
4. **Logo**: choose an SVG, PNG or JPEG file. You can go on without one.
5. **Finish**: enter a name, and choose where to keep the title block.

To put it on a sheet, use [`TITLEBLOCKPLACE`](TITLEBLOCKPLACE-Command). **Put it on a sheet next** opens that window for you.

## Cells
| The cell has | What it shows |
|---|---|
| **Value** | A text you fill in, or one the program fills in. |
| **Fixed text** | The same text wherever the block is, such as the name of your company. |
| **Logo** | The picture of the **Logo** page. |
| **Revisions** | A table of revisions. A new one goes above the others. |
| **Empty** | Nothing. |

A value is one of these:

| Value | Meaning |
|---|---|
| **Same on every sheet** | You type it once for the drawing, such as the project or the client. It is kept in the drawing properties under the name you give it. |
| **Different on each sheet** | You type it for each sheet, such as the title. |
| **Filled in** | The program writes it: the name of the sheet or of the file, the date of the plot or of the last save, or the scale of the sheet. |

- To change the place of a cell, drag it onto another cell, or use the **Move** buttons. The two cells change places.
- **Split side by side** and **Split in two rows** make two cells of one.
- **More settings** has the width of the cell in its row, the text style, and the short name of the value.

## Logo
The logo is kept in the drawing, so the drawing needs no other file. An SVG file becomes lines and filled areas, which plot sharp at any size. An SVG file with effects that lines cannot show, such as gradients, becomes a picture. The window tells you so. A file can have at most 20 MB.

## Library
The library is a folder with one DWG file for each title block. It is the same folder as in the **Blocks** palette. You can share it with others. A title block of the library is a normal drawing, so [`INSERT`](INSERT-Command) reads it too.

## Changing a title block
Start from **Change**, or use **Change the design of** in [`TITLEBLOCKMANAGE`](TITLEBLOCKMANAGE-Command). All sheets with the title block follow in one step, and they keep their values. Copies in the model or in other blocks follow too.

- When a cell goes, the wizard lists the values that go with it and asks first.
- When a value becomes the same on every sheet and the sheets have different texts, the wizard asks which one to use.
- The paper and the margins of a title block that is on a sheet stay. For another paper, start from a copy.
- If the block was changed with the block editor, the wizard says so. Finish makes the block again without those changes.

## Notes
- One UNDO takes back what **Finish** did in the drawing. A file in the library stays.
- The title blocks are on layer `TITLEBLOCK`.
- The title block is a normal block with attributes. The other block commands work on it as well.
- A text that is too long gets narrower, down to 70 %. The command line names those that still do not fit.
