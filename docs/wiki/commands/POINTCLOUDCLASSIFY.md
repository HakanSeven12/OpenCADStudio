---
summary: Finds the ground and the classes (vegetation, building, noise) of an attached point cloud in the background, with progress and Cancel. The cloud can then be coloured by class and a surface made from its ground points only.
related: POINTCLOUDSTYLIZE, SURFACEFROMPOINTCLOUD, STOCKPILEVOLUME, POINTCLOUDATTACH, POINTCLOUDMANAGER
---

## Usage
1. Select one point cloud (or run the command and pick it when asked).
2. Type the settings on the command line as `NAME=value`, all on one line or over several runs: `POINTCLOUDCLASSIFY CLOTHSIZE=0.5 THRESHOLD=0.5 ...`. The settings are kept for the rest of the session.
3. When every setting is typed, the run starts in the background. The status bar shows how far it has got. `POINTCLOUDCLASSIFY CANCEL` stops it; nothing is kept then.
4. At the end the command line gives the number of points in each class and the time taken, and names the raised patches with steep sides to check (see Notes).

No setting has a default: each one is a size, a count or a limit that differs from job to job. While some are missing, the command names them and does not start. `POINTCLOUDCLASSIFY LIST` lists every setting, what it does, and the value typed.

The classes are the standard LAS class numbers: 1 not classified, 2 ground, 3 low, 4 medium and 5 high vegetation, 6 building, 7 low noise, 18 high noise.

## Options
| Word | What it does |
|---|---|
| `NAME=value` | Types a setting (see the table below). A wrong value is refused with the reason, and nothing on that line is kept. |
| `LIST` | Lists the settings. |
| `REPORT=<file.txt>` | Saves a text report and a CSV beside it (same name, `.csv`) at the end of each run: points per class, the settings and the time. `REPORT=OFF` stops it. |
| `CANCEL` | Stops the run going on. |
| `SET=<class>` | Changes class by hand: the points of the selected cloud inside the selected closed outlines (polylines or circles) get this class. See below. |
| `UNDO` | Takes the last change by hand back. |

## Settings
Lengths are in drawing units and take unit names and arithmetic.

| Setting | What it sets |
|---|---|
| `NEIGHBOURS` | Neighbours a point is compared with in the noise search |
| `SIGMA` | Standard deviations a point may sit from the others before it is an outlier |
| `NOISERADIUS` | Radius of the noise search |
| `MINNEIGHBOURS` | Fewest neighbours within the noise radius before a point is alone |
| `NOISEROUNDS` | Rounds of the outlier search |
| `LOWNOISE`, `HIGHNOISE` | Depth below / height above the ground for low and high noise |
| `DROP` | Depth below its neighbours for a point that hangs below the cloud |
| `CLOTHSIZE` | Distance between the nodes of the cloth |
| `RIGIDNESS` | Stiffness of the cloth, 0 loose to 1 stiff |
| `ITERATIONS`, `STEP` | Steps of the falling cloth, and how far it falls in one |
| `THRESHOLD` | Greatest distance from the cloth for a ground point |
| `SEARCHRADIUS` | Radius in which points hold up a node of the cloth |
| `MARGIN` | Clearance of the cloth above the cloud at the start |
| `MAXSLOPE` | Steepest ground, as a rise over a run (1 is 45°) |
| `SUPPORTRADIUS` | Radius in which the ground holds up a point |
| `SLOPEFIT`, `SLOPEPASSES` | Height difference and passes of the slope post-processing; `SLOPEFIT=OFF` turns it off |
| `PLANEFIT`, `PLANEPOINTS`, `PLANEPASSES` | Radius, fewest points and passes of the plane fit on steep breaks; `PLANEFIT=OFF` turns it off |
| `INDEXCELL` | Cell size of the neighbour search. It only decides which of two neighbours at the same distance comes first, and does not change the time. |
| `SURFACECELL` | Cell size of the ground surface the heights are measured from |
| `LOWVEG`, `MEDIUMVEG`, `HIGHVEG`, `VEGTOP` | Heights above ground where low, medium and high vegetation start, and where high vegetation ends. They have to rise in that order. |
| `BUILDINGHEIGHT` | Height above ground where the building search starts. A lower block with upright sides, such as a loading dock, stays ground. |
| `BUILDINGRADIUS`, `FLATNESS`, `BUILDINGSIZE`, `BUILDINGPOINTS` | Plane fit of the roofs: radius, greatest distance from the plane, smallest size and fewest points |

## Changing classes by hand
Select the point cloud and one or more closed outlines around the points to change, then type for example `POINTCLOUDCLASSIFY SET=GROUND FROM=LOWVEG,MEDIUMVEG LOW=18 HIGH=21`.

| Word | What it does |
|---|---|
| `SET=<class>` | The class the points get |
| `FROM=<class>,<class>` | Only points that have one of these classes now (optional) |
| `LOW=<level> HIGH=<level>` | Only points between these levels (optional, both together) |

A class is a name (`UNCLASSIFIED`, `GROUND`, `LOWVEG`, `MEDIUMVEG`, `HIGHVEG`, `BUILDING`, `LOWNOISE`, `HIGHNOISE`) or a LAS class number. The change starts from the classes found before, else from those of the LAS file; a cloud without any starts with every point not classified. The command line says how many points changed; `POINTCLOUDCLASSIFY UNDO` takes the last change back. A new classification run replaces the changes by hand.

## How it works
- Noise: a point whose mean distance to its nearest neighbours is far above the others, or that has too few neighbours, or hangs below them, is a suspect. A suspect that is alone and below or above the ground becomes low or high noise.
- Ground: a cloth simulation filter (Zhang et al. 2016). The cloud is turned upside down and a cloth falls onto it; points within `THRESHOLD` of the cloth are ground. A roof or a canopy that stands apart from the ground does not hold the cloth up. A roof is also set apart when its walls were scanned: what stands more than `BUILDINGHEIGHT` above its surroundings, with steep sides along more than half of its rim and no way up that is as gentle as `MAXSLOPE`, is not ground.
- Vegetation: the height above the ground surface sorts the rest into the three vegetation bands.
- Buildings: points above `BUILDINGHEIGHT` that lie on flat planes are building. Walls, small roofs and steep roofs can be missed.

## Notes
- The attached file is never changed. The classes are kept with the open program, for that file as it is on disk. Closing the program forgets them; a file that changes on disk drops them. A LAS file that has classes shows its own until a run or a change by hand.
- Colour the cloud by class with [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command) › Classification. Make a surface from the ground with [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command) › Non-Ground Point Filtering › **Ground points only**.
- Every point of the file is used, whatever crops or hidden scans the cloud shows.
- Time and memory grow with the number of points, not with how dense the cloud is. On a made-up site with buildings, trees and cars, 10 million points took about 25 seconds and 2 GB of memory, and 40 million about 2 minutes and 7 GB, on a 16-thread computer. The cloth also covers the whole rectangle around the cloud, so a long narrow strip that runs across the corner takes extra time and memory: use a larger `CLOTHSIZE` there.
- No classifier is perfect: a hedge or a low wall can be partly called ground. Check the result coloured by class.
- Raised ground with upright walls on all sides and no ramp or slope up to it, such as a tank pad, has the shape of a building. No point tells the two apart, so it is taken for a building. The command line names such patches at the end, with size, height and place, the largest first, and the report has all of them. Give one back with `SET=GROUND`.
- A roof that the edge of the cloud cuts through is a building when its walls make up more than half of its rim. One cut off at a corner of the cloud is near that limit and can go either way; it is named in both cases. A level behind a wall that goes on to the edge of the cloud stays ground, and is named as well.
- A roof can still be called ground when it is lower than `BUILDINGHEIGHT`, or when it is built into a slope and stands no more than `MAXSLOPE` times `SEARCHRADIUS` above the ground behind it.
- Measure stockpiles on the ground points with [`STOCKPILEVOLUME`](STOCKPILEVOLUME-Command) `POINTS=GROUND`.
