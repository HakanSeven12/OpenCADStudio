---
summary: Shows how far a placed point cloud is from a surface, or from objects of an attached IFC file, in the colours of the cut/fill map, with a legend and a report. Also finds normals for a point cloud whose file has none.
related: CUTFILLMAP, QUICKPROFILE, POINTCLOUDALIGN, POINTCLOUDSTYLIZE, SURFACEFROMPOINTCLOUD
---

## Usage
1. Run the command. The Compare Cloud with Surface window opens beside the drawing, which stays usable.
2. Choose the point cloud, and what to compare it with: a surface, or IFC objects.
3. Untick the classes that are not to be compared, if the cloud has classes.
4. Choose how to measure, and type the **Greatest distance**.
5. Press **Compare**. It works in the background, and **Cancel** stops it.
6. Set the tolerance and the limits of the colours. The points take the new colours at once.
7. **Save report…** writes the numbers as text and as CSV. **Keep in drawing** draws the legend beside the cloud and keeps the settings on it, as one undo step.

Red is where the cloud is above the surface, blue where it is below, and the legend says so in words. With IFC objects red is outside the object, so there is too much material, and blue is inside, so material is missing. The file of the point cloud is never changed.

## IFC objects
Press **IFC objects** to check what was built, a wall, a slab or a lining, against the model. The IFC file has to be in the drawing as a reference: insert it with `IFC2PLAN`.

- **Type**, **Storey** and **Name** narrow the list, and **Choose all** and **Leave out all** take everything that is listed. A tick takes one object.
- **Pick in drawing…** lets you click the lines of an object. Its name is said, and a second click leaves it out. Only the storey that the reference draws can be clicked; the list has all of them.
- The choice is kept as a rule where it can be, such as all walls of the ground floor. It still holds when a new issue of the file comes.
- The model may be on a layer that is off, so that only the cloud shows.

How it is measured:

- Each point goes to the nearest place on the faces of the objects chosen. At an edge it is the distance to the edge.
- Inside and outside come from the closed body of the object. A body that is not closed has no inside: there the side its face looks to counts, and the window and the report say which objects these are.
- Where two of the objects chosen touch or run into each other, as a slab on a wall, nobody can scan the faces between them. They are cut out, and no point is measured to them. Faces less than 1 mm apart count as touching. The report says how many square metres were left out. Only the objects chosen count, so choose the slab with the wall.
- Everything within the greatest distance is measured, also a floor or a pipe beside the wall when it was not chosen, and then it looks like too much material. Choose such neighbours too, keep the greatest distance short, or leave them out by class.
- Doors, windows and other openings are holes. A point in one goes to the edge of the opening, or nowhere when that is farther than the greatest distance.
- For a wall scanned from one side, tick **Only faces that look the way the cloud does**. Without it a point far enough inside the wall goes to its back.
- Round faces are measured as flat pieces. The report says how far these are off the true curve at most. Where the file does not state the radius, it says that too.
- **Height** is for slabs and not for walls.

The report has a row for each object: its name, type and storey, how many points were measured to it and how many of them are within the tolerance, the mean, the spread, and the farthest outside and inside. An object without points is listed as not scanned.

3D solids and meshes of the drawing cannot be chosen.

## Classes to compare
The window lists the classes the cloud has, each with its points and its colour. All are ticked at first.

- Any class counts, 0 to 255. Those from 64 up are yours to use, for a lining or a slab for example: type a name beside the number, and the report and the legend say it. The names and the ticks are kept on the cloud with the other settings.
- A class comes from the file of the cloud, or from [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command). To set your own by hand, select the cloud and closed outlines, and type for example `POINTCLOUDCLASSIFY SET=70`.
- Points of a class left out turn grey, so it shows what was left out and where. They are counted on their own, and they are not used for the normals or for the mean either.
- Once you tick a choice, a class that comes later is not in it.
- A cloud without classes is compared whole, with the cars and plants in it. The window and the report say so.

Classes found or set in the program last until it closes. Classes in the file of the cloud stay.

## How to measure
| Way | What it does |
|---|---|
| **Square to surface**, or **Nearest face** | From each point to the nearest place on the surface or the objects. On a batter it is the thickness, and not the height. |
| **Along cloud normals** | From the mean of the points around, along the normal of the cloud there. It averages the noise of the scan. Points at edges and in plants have no normal and are left out. |
| **Height** | Straight up or down. On a slope of 1 in 2 it is 12 % more than the distance square to it, on 1 in 1 it is 41 % more. |

**Only where cloud and surface look the same way** leaves out a face that looks another way than the cloud, by more than the angle typed.

## Normals
A normal is square to the plane through the points around. The window shows every number that decides it:

| Setting | What it is |
|---|---|
| **Radius for the normal** | How far around a place its points are taken. It is asked for, as it depends on the scan: larger than its noise, smaller than what is to be seen. |
| **One place every** | The points are gathered to places this far apart first. Empty: a tenth of the radius. |
| **Radius for the mean** | How far around the mean of the cloud is taken, for **Along cloud normals**. Empty: half the radius for the normal. |
| **Fewest places in the radius** | With fewer there is no normal. |
| **Greatest thickness of its width** | Where the points around are thicker than this they are not flat: an edge, or a plant. |
| **Least breadth of its length** | Where they are narrower than this they lie on a line. |

- Normals look towards the scanner when its place is known: [`POINTCLOUDALIGN`](POINTCLOUDALIGN-Command) keeps it, or **Pick scanner…** takes it. Without it a normal is only a line, and the window says that front and back cannot be told apart.
- **Find normals only** needs no surface. After it, the colouring **Normals** of [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command) works for a cloud whose file has none.

## Colours
The classes are those of [`CUTFILLMAP`](CUTFILLMAP-Command): a tolerance and limits for each side, or a step, or a fade to the largest distance when neither is typed.

## Command line
For scripts and plugins, the same as one line. **Compare** runs the line that the window builds, and writes it to the command history, where it can be copied. The command alone, or with only the handle of a cloud, opens the window. As with `CUTFILLMAP`, every distance is in drawing units, and `UNIT` only sets how they are shown.

`POINTCLOUDCOMPARE CLOUD "scan" SURFACE "Design" MAXDISTANCE 0.5 TOLERANCE 0.01 LIMITS 0.02,0.05 CLASSES 2,70 CLASSNAME "70=lining" KEEP YES REPORT "C:\out\lining.txt"`

`POINTCLOUDCOMPARE CLOUD "scan" IFC "building" TYPES "WALL@Ground floor" MAXDISTANCE 0.2 TOLERANCE 0.005 FACING 45 RADIUS 0.05 UNIT MM REPORT "C:\out\walls.txt"`

| Option | What it is |
|---|---|
| `CLOUD` | The name of the point cloud, or its handle. Not needed when there is only one. |
| `SURFACE` | The name of the surface, or its handle. Not needed when there is only one. |
| `IFC` | Instead of `SURFACE`: the name of an IFC reference, or its handle. It can be there several times, and each is followed by the objects chosen of it. |
| `TYPES` | Types of objects, as in `"WALL,SLAB@Ground floor"`: all walls, and the slabs of one storey. `*` stands for every type. |
| `NAMES` | Parts of names, as in `"lining;pier"`. |
| `OBJECTS`, `NOT` | Objects by their GlobalId: those to take, and those to leave out of the rest. |
| `MAXDISTANCE` | The greatest distance. Always needed. |
| `MEASURE` | `SQUARE` (the start value), `NORMAL` or `HEIGHT`. |
| `CLASSES` | The classes compared, as in `2,70`. Without it all of them. |
| `CLASSNAME` | Your name of a class, as in `"70=lining"`. It can be there several times. |
| `TOLERANCE` | One number for both sides, or `above,below`. |
| `LIMITS` | The limits of both sides; `ABOVELIMITS` and `BELOWLIMITS` those of one. |
| `STEP` | Bands this far apart. It counts when there are no limits. |
| `COLORS` | `REDBLUE`, `MOUNTAINDEPTH` or `BLUEYELLOW`. |
| `REDBELOW` | `YES` turns the two sides of the colours round. |
| `UNIT`, `DECIMALS` | `M` or `MM`, and how many decimals the distances are shown with. |
| `KEEP` | `YES` draws the legend and keeps the settings on the cloud. `HEIGHT` is the height of its text. |
| `REPORT` | The file of the report. The CSV goes beside it. |
| `FACING` | Only where cloud and surface look the same way, within this many degrees. |
| `RADIUS`, `SPACING`, `MEANRADIUS`, `PLACES`, `THICKNESS`, `BREADTH` | The numbers under **Normals**, in their order there. |
| `SCANNER` | Where the scanner stood, as `x,y,z`. |
| `NORMALSONLY` | `YES` finds the normals and compares nothing. |

A script waits for the answer before its next row. What does not fit is an error, and then nothing is compared.

## Points without a distance
They are grey, and the window and the report count them by their reason: cropped or hidden, farther than the greatest distance, outside the surface or over a hole, too few points around, not flat, on a line, or looking another way. They count in no other number.

A point is outside when the place of the surface nearest to it is on its rim, or on that of a hole, and the point is not square over the rim. One on the rim itself is measured.

## Notes
- The cloud is measured where it is placed, at its scale.
- When the cloud, the surface or the place of the IFC reference is changed afterwards, or the file of the cloud or the IFC file is replaced, the window and the report say that the comparison is out of date. So they do when classes were chosen and the points got other classes. A cloud that was moved shows its own colours again.
- The report says how many points the file has and how many of them were read. A very large file may be read thinned out, and then the window and the report say so with both numbers.
- The settings and the handles of the cloud and the surface, or the IFC references with the choice of objects, are kept on the cloud, and nothing else. The colours are not saved, and nothing is worked out while a drawing opens. After the drawing is opened again, run the command and press **Compare**: the settings are on the cloud.
- The colours belong to the file of the cloud and its place. Another open drawing with the same cloud at the same place shows them too.
- **Own colours** shows the cloud as before. So does choosing another colouring with [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command).
- In the visual style Wireframe 2D no point cloud is shown. The window says so, and **Show points** turns the view to Wireframe 3D.
