---
summary: Attaches a point cloud scan (.rcs), scan project (.rcp) or LAS file (.las) to the drawing and places it with an insertion point, scale and rotation.
related: POINTCLOUDMANAGER, POINTCLOUDCROP, POINTCLOUDSTYLIZE, POINTCLOUDCOLORMAP, SURFACEFROMPOINTCLOUD, EXTERNALREFERENCES
ribbon: Insert tab › Reference panel (Attach Underlay drop-down)
web: Point cloud files cannot be attached in the web app.
---

## Usage
1. Pick a point cloud file in the file browser. Scan files (.rcs), project files (.rcp) and LAS files (.las), as drones and laser scanners deliver them, are accepted.
2. The Attach Point Cloud dialog opens. Check the file details and set the path type, placement and options.
3. Click **Attach**.
4. For each placement value left on **On screen**, answer the command-line prompt:
   - `Specify insertion point <0,0>:` pick or type a point. Enter uses the origin of the current UCS.
   - `Specify scale factor <1>:` type a positive factor. Arithmetic works (`=1/2`); a unit name does not. Enter uses 1.
   - `Specify rotation angle <0>:` type an angle in the drawing's angle unit, or name a unit (`100g`). You can also pick a second point to give the angle from the insertion point. Enter uses 0.

The command line reports `1 point cloud attached`.

## The Attach Point Cloud dialog
| Area | What it does |
|---|---|
| **Preview** | The project's preview picture, when the file has one. Otherwise the cloud from above. |
| **File details** | Number of scans and points, which data the file holds (RGB, intensity, normals, classification), its size, unit, and where it was found. **Browse...** picks another file. |
| **Path type** | **Full path**, **Relative path** or **No path** (file name only). The saved path is shown below. |
| **Placement** | Insertion point (X, Y, Z), scale and rotation. Each one is either typed here or, with **On screen**, asked for on the command line. |
| **Options** | **Lock point cloud** attaches it locked. **Zoom to point cloud** zooms to it after it is placed (on by default). **Use geographic location** is shown but not available. |

## Command-line form
`-POINTCLOUDATTACH` skips the file browser and the dialog. It asks for everything on the command line, which suits scripts:
1. `Path to point cloud file to attach:` type the file path. A file that does not exist is asked for again.
2. `Specify insertion point <0,0>:`
3. `Specify scale factor <1>:`
4. `Specify rotation angle <0>:`

`POINTCLOUDATTACH` followed by a file name, or with [`FILEDIA`](FILEDIA-System-Variable) set to 0, also uses these prompts.

## LAS files
Versions 1.0 to 1.4 with point formats 0 to 10 are read: the position of each point, its colour, its intensity and its class.

- The points are at the coordinates of a survey, so the dialog proposes 0,0,0 as the insertion point, no rotation, and as the scale the factor that takes the unit of the file to the drawing's (1 if the file does not say its unit). Attached like that, the cloud falls where the survey is.
- The command line says the coordinate system and the unit of the file, when it has them. It warns if the drawing is in another coordinate system ([`GEOGRAPHICLOCATION`](GEOGRAPHICLOCATION-Command)), and if the heights are in another unit than the plan. The points are not converted.
- The classes of the file colour the cloud with [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command) › Classification, and give [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command) and [`STOCKPILEVOLUME`](STOCKPILEVOLUME-Command) their ground points, without running [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command) first.
- Points that the file marks as withheld are left out.
- At most 50 million points are read. From a larger file, one point of every two is read, or one of every three, and so on, and the command line says so.
- Compressed files (.laz) are not read yet.

## Notes
- In the dialog, the insertion point takes lengths with unit names and arithmetic, the scale a factor, and the rotation an angle. A box whose text does not read has a red edge; rest the pointer on it to see why.
- The command-line form stores the path relative to the drawing. If the drawing has not been saved yet, the full path is stored and made relative on the first save.
- From the command line, the cloud is locked when the `POINTCLOUDLOCK` variable is 1.
- The points show in the 3D visual styles. In 2D Wireframe, which a new drawing starts with, only the box of the cloud shows ([`POINTCLOUD2DVSDISPLAY`](POINTCLOUD2DVSDISPLAY-System-Variable)); pick another one with [`VS`](VS-Command).
- If the file cannot be read, the command line reports `All scans are not found or invalid.` and nothing is attached.
- Attaching is one undo step.
