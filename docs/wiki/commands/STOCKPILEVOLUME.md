---
summary: Measures the stockpiles of an attached point cloud in the background, with progress and Cancel - the toe found or drawn, the base a level, a plane or a surface, a pile cut in two by a line, the volume above and below the base, the toe area, and tonnes from a typed density. Text and CSV report.
related: POINTCLOUDCLASSIFY, POINTCLOUDATTACH, SURFACEFROMPOINTCLOUD, CUTFILLMAP
---

## Usage
1. Select one point cloud. With it, when wanted, select the closed outlines of toes drawn by hand (polylines or circles) and the lines that cut a pile in two.
2. Type the settings on the command line as `NAME=value`: `STOCKPILEVOLUME POINTS=GROUND TOE=FIND BASE=LEVEL LEVEL=50 ...`. They are kept for the rest of the session.
3. When every setting the run needs is typed, it starts in the background. `STOCKPILEVOLUME CANCEL` stops it; nothing is drawn then.
4. At the end the command line gives, for each pile, the volume above the base, the volume below it (a hole), the toe area and the tonnes. Toes that were found are drawn as closed polylines on the layer **Stockpile toes**, as one undo step.

No setting has a default: each is a size or a choice that differs from job to job. While some are missing, the command names them and does not start. `STOCKPILEVOLUME LIST` lists every setting, what it does, and the value typed.

## Options
| Word | What it does |
|---|---|
| `NAME=value` | Types a setting (see below). A wrong value is refused with the reason, and nothing on that line is kept. |
| `LIST` | Lists the settings. |
| `REPORT=<file.txt>` | Saves a text report and a CSV beside it (same name, `.csv`) at the end of each run. `REPORT=OFF` stops it. |
| `CANCEL` | Stops the run going on. |

## Settings
Lengths are in drawing units. Volumes, areas and tonnes are given in metres, by the drawing's units.

| Setting | What it sets | Needed |
|---|---|---|
| `POINTS` | `GROUND`: only the ground points of a LAS file with classes, or those found by [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command); `ALL`: every point | always |
| `TOE` | `FIND` the piles, or `DRAWN`: the closed outlines selected with the cloud | always |
| `BASE` | `LEVEL`: a flat level; `PLANE`: a plane fitted through the ground at each drawn toe; `SURFACE`: a surface of the drawing | always |
| `LEVEL` | Level of a flat base | `BASE=LEVEL` |
| `BASESURFACE` | Name of the surface the piles stand on, such as an earlier survey of the bare yard | `BASE=SURFACE` |
| `PILEHEIGHT` | Height above the base the ground has to stand to be a pile | `TOE=FIND` |
| `PILEAREA` | Smallest plan area of a pile | `TOE=FIND` |
| `TOETOLERANCE` | Height above the base where the toe is | `TOE=FIND` |
| `LINKRADIUS` | Points of a pile closer than this are one pile | `TOE=FIND` |
| `INDEXCELL` | Cell of the grid the points are found in (about the point spacing) | always |
| `CONTEXTRADIUS` | How far round the toe the ground is taken into the pile's surface | always |
| `METHOD` | `OVERLAY`: the pile's surface laid over the base, every triangle cut where they meet; `GRID`: on a grid; `AUTO`: overlay, else grid | always |
| `GRIDSTEP` | Step of the grid | `METHOD=GRID` or `AUTO` |
| `DENSITY` | Bulk density in tonnes per cubic metre for the tonnes; `OFF` for none | no |

`BASE=PLANE` needs drawn toes: the plane is fitted through the ground at the toe, and a toe can only be found once there is a base.

## How it works
- Found toes: points standing more than `PILEHEIGHT` above the base are pile material; material points closer than `LINKRADIUS` are one pile. The toe is the contour at `TOETOLERANCE` above the base of the pile's surface. Two piles that touch are one pile: draw a line between them to cut it in two.
- A line cuts a pile it goes right across, between its two ends; a line from toe to toe does. A line that ends inside a pile does not cut that pile, and a message names both. Each half has its own volume, and both are measured on the one surface of the whole pile, so the halves add up to the whole. One line a pile; a line that cuts no pile is named.
- The volume is measured with the program's own surface engine (the same as the cut and fill of [`CUTFILLMAP`](CUTFILLMAP-Command)). The report says which method was used.

## Notes
- A cloud attached as not georeferenced ([`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command)) is named in a warning: its levels and positions are not those of the survey.
- The attached file is never changed.
- `POINTS=GROUND` needs a cloud with classes: its LAS file has them, or it is classified first in the same session.
- The report's own text is in English.
