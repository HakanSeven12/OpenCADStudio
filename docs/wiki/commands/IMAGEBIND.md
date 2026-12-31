---
summary: Embeds attached images in the drawing, so it no longer needs their files.
related: IMAGEATTACH, IMAGEEMBED, IMAGECLIP
---
## Usage
1. Select the attached images and start the command, or start it first and select them.
2. If the drawing would grow by more than 50 MB, the command shows the size and asks. **Limit** makes the pictures smaller: enter the longest side in pixels.

`IMAGEBIND ALL` embeds every attached image of the model and all layouts.

## Notes
- An embedded image keeps its place, size, layer and draw order. Rotation, clipping, brightness, contrast and fade are drawn into the picture.
- The picture is stored as an embedded OLE object, which other CAD programs show and print. They show transparent areas white.
- For those programs the drawing also carries an uncompressed copy of the picture, about 3 MB for each million pixels in color and at most 20 MB. A larger picture has fewer pixels there: about 7 million in color, 20 million in gray, 160 million in black and white. This program shows the complete picture.
- Images on locked layers or inside blocks, and images whose file is missing, stay attached. The command line names them.
- [`UNDO`](UNDO-Command) restores the attached images. `OLEEXPORT` saves an embedded picture as a file again.
