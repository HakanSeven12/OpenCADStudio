---
summary: Lays an image over a mesh as seen from above, such as an aerial photo over a terrain.
related: IMAGEATTACH, MESHSMOOTH, VSCURRENT
---
## Usage
1. Place the image where it belongs, for example with the **Georeferenced** option of [`IMAGEATTACH`](IMAGEATTACH-Command).
2. Run `DRAPEIMAGE` and select the meshes and the image, then press Enter. A selection made before the command is used at once.

The meshes show the image in every visual style that fills faces, such as Gouraud Shaded (see [`VSCURRENT`](VSCURRENT-System-Variable)).

To give the place of the image yourself, type the lower-left, lower-right and upper-left corner and the file on one line. Start the line with `>`, so that a space does not end it: `>DRAPEIMAGE 0,0 500,0 0,300 C:\photos\site.jpg`.

## Options
| Option | What it does |
|---|---|
| `Off` | Takes the image off the selected meshes. |

## Notes
- The image becomes a material of the mesh. The drawing stores the path to the file, not the pixels.
- The image object itself is not needed afterwards; you can erase it.
- Where the mesh reaches past the image, it keeps its own colour.
- The image goes with the mesh when you move, turn or copy it.
- Meshes on a locked layer are left alone.
