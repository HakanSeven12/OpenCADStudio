---
summary: Moves, rotates and scales objects by a Helmert or affine transformation fitted by least squares to any number of source and destination point pairs, and lists the residual of each pair.
related: ALIGN, MOVE, ROTATE, SCALE
---

## Usage
1. Select the objects, or start the command, select them and press Enter.
2. Specify a source point, then its destination point. Repeat for every pair; press Enter after the second pair or later to finish.
3. Choose the transformation: **Helmert** or **Affine**. Press Enter for Helmert.
4. The fit is listed on the command line: its scale, rotation and move, the RMS of the residuals, the largest one, and the residual of each pair. Press Enter to apply it, or answer No to leave the objects as they are.

## Options
| Option | What it does |
|---|---|
| **Helmert** (`H`) | Move, rotate and one scale for both axes (a similarity transformation). Needs two pairs or more. |
| **Affine** (`A`) | A scale per axis and a shear as well. Needs three pairs or more that are not all on one line. |
| **Yes** (`Y`) | Applies the transformation. This is the default. |
| **No** (`N`) | Ends the command without changing the objects. |

## Notes
- The transformation works in plan (X and Y); Z values are kept.
- With more pairs than the transformation needs, the error is spread over all pairs (least squares) instead of making the first pairs exact as ALIGN does. A pair with a large residual is usually a wrong pick or a wrong control point.
- A residual is the destination point minus where the fitted transformation puts the source point.
- Lines from each source point to its destination point are shown while you pick.
