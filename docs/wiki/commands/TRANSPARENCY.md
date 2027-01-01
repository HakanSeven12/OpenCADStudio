---
summary: Turns transparent pixels on or off for selected raster images.
related: IMAGEATTACH, IMAGEADJUST, IMAGE
---
## Usage
1. At `Select image(s):`, select one or more raster images and press Enter.
2. At `Enter transparency mode [ON/OFF/WHITE/SOURCE] <ON>:`, select or type a mode. Press Enter to keep the value shown.

## Options
| Option | What it does |
|---|---|
| **ON** (`ON`) | The transparent pixels of the image are not drawn, so objects behind it show through. |
| **OFF** (`OFF`) | Every pixel is drawn in its color. |
| **WHITE** (`WHITE`) | Hides pixels with red, green and blue all at least 250, even when the source has no alpha. It keeps the existing clip and uses any remaining source alpha. |
| **SOURCE** (`SOURCE`) | Removes the white colour key and uses the source alpha alone. |

## Mosaic backgrounds

With images preselected, `TRANSPARENCY WHITE` and `TRANSPARENCY SOURCE`
apply the mode directly.

Use the white colour key on imagery whose producer used near-white pixels
for no data. It also hides near-white detail inside the photo. For painted
edges around a photo that has whites you need to keep, use the Outline
option of [IMAGECLIP](IMAGECLIP-Command).

The selected key is saved with the raster reference. `TRANSPARENCY OFF`
shows every colour and leaves the key available for `TRANSPARENCY ON`.
OpenCAD Studio uses the key in the overview, detail reads, PDF output and
images stored in the drawing. Other CAD readers may ignore the OpenCAD Studio
key on linked images.

## Notes
- The default shown in `< >` is the current mode of the first selected image.
- Only raster images are changed. Other objects in the selection, and images on locked layers, are ignored.
- This command does not set object transparency. Use the Properties panel or a layer's transparency for that.
- You can undo the change.
