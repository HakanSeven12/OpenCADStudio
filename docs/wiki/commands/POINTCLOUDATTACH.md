---
summary: Attaches a point cloud scan (.rcs), scan project (.rcp) or LAS file (.las, .laz) to the drawing and places it with an insertion point, scale and rotation.
related: POINTCLOUDMANAGER, GEOGRAPHICLOCATION, POINTCLOUDCROP, POINTCLOUDSTYLIZE, POINTCLOUDCOLORMAP, SURFACEFROMPOINTCLOUD, EXTERNALREFERENCES
ribbon: Insert tab › Reference panel (Attach Underlay drop-down)
web: Point cloud files cannot be attached in the web app.
---

## Usage
1. Pick a point cloud file in the file browser. Scan files (.rcs), project files (.rcp) and LAS files (.las, or .laz when they are compressed), as drones and laser scanners deliver them, are accepted.
2. The Attach Point Cloud dialog opens. Check the file details and set the path type, placement and options.
3. Click **Attach**.
4. For each placement value left on **On screen**, answer the command-line prompt:
   - `Specify insertion point or [Georeferencing] <0,0>:` pick or type a point. Enter uses the origin of the current UCS. **Georeferencing** asks what the two boxes of the dialog say.
   - `Specify scale factor <1>:` type a positive factor. Arithmetic works (`=1/2`); a unit name does not. Enter uses 1.
   - `Specify rotation angle <0>:` type an angle in the drawing's angle unit, or name a unit (`100g`). You can also pick a second point to give the angle from the insertion point. Enter uses 0.

The command line reports `1 point cloud attached`.

## The Attach Point Cloud dialog
| Area | What it does |
|---|---|
| **Preview** | The project's preview picture, when the file has one. Otherwise the cloud from above. |
| **File details** | Number of scans and points, which data the file holds (RGB, intensity, normals, classification), its size, unit, and where it was found. **Browse...** picks another file. |
| **Path type** | **Full path**, **Relative path** or **No path** (file name only). The saved path is shown below. |
| **Georeferencing** | **Georeferenced** and **Scaled to grid**, both ticked to start with. See [below](#georeferenced-and-scaled-to-grid). |
| **Placement** | Insertion point (X, Y, Z), scale and rotation. Each one is either typed here or, with **On screen**, asked for on the command line. |
| **Options** | **Lock point cloud** attaches it locked. **Zoom to point cloud** zooms to it after it is placed (on by default). **Use geographic location** is shown but not available. |

## Command-line form
`-POINTCLOUDATTACH` skips the file browser and the dialog. It asks for everything on the command line, which suits scripts:
1. `Path to point cloud file to attach:` type the file path. A file that does not exist is asked for again.
2. `Specify insertion point or [Georeferencing] <0,0>:`
3. `Specify scale factor <1>:`
4. `Specify rotation angle <0>:`

`POINTCLOUDATTACH` followed by a file name, or with [`FILEDIA`](FILEDIA-System-Variable) set to 0, also uses these prompts.

Type `G` (**Georeferencing**) at the insertion point to say that a cloud is not georeferenced or not scaled. A script that does not use the option attaches as if both answers were Yes. It asks:
1. `Is the point cloud georeferenced? [Yes/No] <Yes>:`
2. `Is it scaled to grid? [Yes/No] <Yes>:`
3. Only after Yes and No: `Specify combined scale factor (grid and height) <from its position>:` type the factor, or press Enter to have it worked out. If the drawing has no coordinate system, it has to be typed.
4. Then: `Specify the point that stays in place, such as the scanner <middle of the cloud>:`

The insertion point is asked for again after that.

## Georeferenced and Scaled to grid
A cloud from a scanner that was set up on survey coordinates lies where the survey is. If its lengths are the ones measured on the ground, its plan is a little too large (or too small) for the grid of the map projection. A cloud with the scanner's own coordinates still has to be placed.

| Georeferenced | Scaled to grid | What happens |
|---|---|---|
| Yes | Yes | The cloud is attached as it is. |
| Yes | No | The cloud stays in place, and its plan is multiplied by the combined factor. |
| No | Yes or No | The cloud is attached at true size and is never scaled. A warning says so, and the Point Cloud Manager lists it under **Floating**. |

- **The combined factor** is the point scale of the drawing's coordinate system ([`GEOGRAPHICLOCATION`](GEOGRAPHICLOCATION-Command)) at the middle of the cloud, times the height factor there: the mean radius of the ellipsoid divided by that radius plus the height. The dialog shows the two parts, their product and the height it was worked out with. That height is the level of the middle of the cloud, as the drawing has it. A height above sea level differs from one above the ellipsoid by the height of the geoid; 50 m of it change the factor by 8 parts in a million.
- **Type over the factor** to use another one. If the drawing has no coordinate system, no factor can be worked out and one has to be typed.
- **Only east and north are scaled.** The level of every point stays as it is.
- **The point that stays in place** is the middle of the cloud. A scan should be scaled about the scanner, which a LAS file does not name: type its east and north if you know them. A point 50 m off moves the cloud by 20 mm at a factor of 0.9996.
- **Several stations in one file** that are not scaled cannot all be right with one factor and one point. Export the scan with one file per station.
- A drawing in feet is worked out in feet. In any other unit than feet or metres, the coordinates are taken in the unit of the coordinate system.
- If a cloud is said to be georeferenced and its middle is less than 1 km from 0,0, a warning asks whether it is.
- The answers, the factor and its height are saved with the cloud, as extended data under the name `OCS_POINTCLOUD_STATE`, and Properties shows them. With both boxes ticked nothing is saved, and a cloud without this data counts as georeferenced and scaled.
- [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command), [`STOCKPILEVOLUME`](STOCKPILEVOLUME-Command) and [`QUICKPROFILE`](QUICKPROFILE-Command) say so when they use a cloud that is not georeferenced.

Properties has a **Plan scale** and a **Height scale** for a cloud. Typing one does not change the other.

## LAS and LAZ files
Versions 1.0 to 1.4 with point formats 0 to 10 are read: the position of each point, its colour, its intensity and its class. A LAZ file is a compressed LAS file and gives the same cloud.

- The points are at the coordinates of a survey, so the dialog proposes 0,0,0 as the insertion point, no rotation, and as the scale the factor that takes the unit of the file to the drawing's (1 if the file does not say its unit). Attached like that, the cloud falls where the survey is.
- The command line says the coordinate system and the unit of the file, when it has them. It warns if the drawing is in another coordinate system ([`GEOGRAPHICLOCATION`](GEOGRAPHICLOCATION-Command)), and if the heights are in another unit than the plan. The points are not converted.
- The classes of the file colour the cloud with [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command) › Classification, and give [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command) and [`STOCKPILEVOLUME`](STOCKPILEVOLUME-Command) their ground points, without running [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command) first.
- Points that the file marks as withheld are left out.
- At most 50 million points are kept in memory. From a larger file, one point of every two is taken, or one of every three, and so on, and the command line says so. A view that comes close to the cloud reads the others from the file and shows them a moment later, as far as [`POINTCLOUDPOINTMAX`](POINTCLOUDPOINTMAX-System-Variable) and [`POINTCLOUDDENSITY`](POINTCLOUDDENSITY-System-Variable) let it, and [`QUICKPROFILE`](QUICKPROFILE-Command) reads those near its line. Surfaces, volumes and the other tools work with the points in memory.
- The others are not read for a cloud coloured by classes, distances or normals that were found in the drawing, as only the points in memory have them, nor from a LAZ file compressed in one piece or in very large ones.

## Notes
- In the dialog, the insertion point takes lengths with unit names and arithmetic, the scale a factor, and the rotation an angle. A box whose text does not read has a red edge; rest the pointer on it to see why.
- The command-line form stores the path relative to the drawing. If the drawing has not been saved yet, the full path is stored and made relative on the first save.
- From the command line, the cloud is locked when the `POINTCLOUDLOCK` variable is 1.
- The points show in the 3D visual styles. In 2D Wireframe, which a new drawing starts with, only the box of the cloud shows ([`POINTCLOUD2DVSDISPLAY`](POINTCLOUD2DVSDISPLAY-System-Variable)); pick another one with [`VS`](VS-Command).
- A plot has the points of every view that shows them, as a picture under the lines, texts and fills of the drawing.
- If the file cannot be read, the command line reports `All scans are not found or invalid.` and nothing is attached.
- Attaching is one undo step.
