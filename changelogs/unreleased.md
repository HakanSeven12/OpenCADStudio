# OpenCADStudio - Unreleased (2026-12-28 to Present)

> **Summary:** Point clouds attach faster and with much less memory. More for the drawings listed in the Design Center. A multileader keeps its blocks in a DXF R12. Point clouds are compared along their normals, and dense ones classified in seconds.

## Point clouds

- A point cloud (RCS, RCP) is read in parts and unpacked on all processor cores, straight into the lists that the drawing keeps. The window stands still for a shorter time, and the read takes much less memory. When a disk or network error stops the read, the message names the scan file, and attaching the cloud again reads it again (#6109).
- Attaching a point cloud reads its file once. It was read twice, for the prompt or the window and again to place it, which took twice the memory (#6109).

- `POINTCLOUDCOMPARE` also measures **along the cloud's own normals**, from the mean of the points around, which averages the noise of the scan. It can leave out a part of the surface that looks another way than the cloud (#6117).
- **Find normals only** in the same window gives normals to a cloud whose file has none, so that `POINTCLOUDSTYLIZE` › Normals works for it. **Pick scanner…** says where the scanner stood, and the normals look towards it (#6117).
- `POINTCLOUDCLASSIFY` takes seconds instead of minutes on a dense scan: its time grows with the number of points, not with how close they are (#6115, #6118).

## Speed

- **First hover in a viewport:** in a large site plan with references, finding what can be picked under the cursor looked at every object in them. It now looks only at the blocks that hold fills, on all processor cores (#5862).
- **REGENALL and opening:** a drawing made of few, very large references is drawn again on all processor cores. One core did all of it (#5862).
- **Between Model and a layout:** the lines of the blocks are prepared for the graphics card on all processor cores (#5862).

## Design Center

- The right-click menu of a drawing you loaded with **Browse** also moves it up or down in the list, and opens it in a tab (#6107).

## Layer Manager

- Drag the header of a column with the mouse to move the column. A line shows where it lands. **Move Left** and **Move Right** in the right-click menu work as before (#6055).

## IFCCAD and IFCX

- `.ifcx` is a file type of its own in Save As and in the default save format: always plain JSON, the form other IFCX programs read. The extension you type decides, also in a file dialog that puts the extension of its list behind it (#5888).
- Every dialog that picks a drawing, `-INSERT`, `-WBLOCK`, `XOPEN` and the Files palette know `.ifccad` and `.ifcx` beside `.dwg` and `.dxf`. The installers and "Set as default" cover them too (#5888).
- A drawing keeps the ids of its objects from its first save as IFCCAD on, and takes an IFCCAD reference before and right after that save. It had to be closed and opened first. A drawing with such a reference can also be inserted, taken a sheet or a layer from, and opened by `--serve` and `--export` (#5888).
- ETRANSMIT and ARCHIVE pack an IFCCAD drawing as IFCCAD. When a path in it changed, the package held a DWG named `.ifcx` or `.ifccad`, which no program could open (#5888).

## Fixes

- **Autosave** leaves a drawing alone that has not changed since its last recovery copy. It was written again at every interval (#5888).
- **SAVEAS name** without an extension keeps the type of the drawing, and gives a new drawing the default type. Both became a DXF. `-WBLOCK` and the save that Data Extraction asks for follow the default type too (#5888).
- **Dimensions:** the text in a saved dimension's block is aligned to the middle of its line, as other programs write it. It sat a trace lower, 0.006 mm on paper for a 2.5 mm text (#6070).
- **ROTATE, 3DROTATE:** a typed angle turns counterclockwise, and a negative one clockwise, wherever the cursor is. With the cursor below the base point it turned the other way (#6120).
- **Grips:** Space goes on to the next mode (Stretch, Move, Rotate, Scale, Mirror) also when it is set to `FINALIZE` in the keyboard shortcuts. It placed the grip. The letters `MO`, `RO`, `SC`, `MI`, `C` and `B` now work on the grips of circles and rectangles too (#5060).
- **Grips:** the dashed guide of a clicked grip starts at the grip's own anchor at once, not where the last one began (#6111).
- **Weed Point Cloud:** a file with another name than the one chosen in the file window is written over only after you tick it. A `site.bak` chosen there wrote over a `site.bak.las` without a question (#6116).
- **Surface contours:** no contour runs along the edge of a flat area when that edge lies exactly east-west (#6119).
- **Customize User Interface:** its window stops at a size where every page still shows its fields and buttons (#6112), and the table of the keyboard shortcuts takes the width of the window (#6113).
- **Menus:** the pointer stays on the menu over a greyed row or a separator. It disappeared there, and the drawing's crosshair moved behind the menu (#6110).
- **DXF R12:** a multileader keeps its balloon with the number, and an arrowhead that is a block (hakanaktt/acadrust#1966).
