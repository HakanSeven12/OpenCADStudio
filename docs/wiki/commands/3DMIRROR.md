---
summary: Mirrors objects across a plane in space, given by three points, a UCS plane or a picked normal.
related: MIRROR, 3DROTATE, 3DALIGN, 3DMOVE
---

## Usage
1. Select the objects, or start the command and select them, then press Enter.
2. Specify the first, second and third point of the mirror plane, or type an option.
3. Answer `Yes` to erase the source objects, or press Enter to keep them and add a mirrored copy.

## Options
| Option | What it does |
|---|---|
| **Zaxis** (`ZA`) | The plane goes through a point and is square to the line from it to a second point. |
| **XY** / **YZ** / **ZX** (`XY`, `YZ`, `ZX`) | The plane is parallel to that plane of the current UCS and goes through a point. Press Enter for the UCS origin. |
| **X** / **Y** / **Z** (`X`, `Y`, `Z`) | Adds a copy of one selected 3D solid, mirrored across the plane square to that axis through the solid's center. Nothing more is asked. |

## Notes
- You can also type everything on one line, for example `3DMIRROR X` with a solid selected.
- Three points on one line do not give a plane; the third point is asked for again.
- Objects on locked layers are ignored.
- To mirror objects across a line you pick in the current plane, use [`MIRROR`](MIRROR-Command).
- The change can be undone in one step.
