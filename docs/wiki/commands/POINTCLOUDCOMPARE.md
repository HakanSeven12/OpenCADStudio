---
summary: Shows how far a placed point cloud is from a surface, in the colours of the cut/fill map, with a legend and a report. Also finds normals for a point cloud whose file has none.
related: CUTFILLMAP, POINTCLOUDALIGN, POINTCLOUDSTYLIZE, SURFACEFROMPOINTCLOUD
---

## Usage
1. Run the command. The Compare Cloud with Surface window opens beside the drawing, which stays usable.
2. Choose the point cloud and the surface.
3. Untick the classes that are not to be compared, if the cloud has classes.
4. Choose how to measure, and type the **Greatest distance**.
5. Press **Compare**. It works in the background, and **Cancel** stops it.
6. Set the tolerance and the limits of the colours. The points take the new colours at once.
7. **Save report…** writes the numbers as text and as CSV. **Keep in drawing** draws the legend beside the cloud and keeps the settings on it, as one undo step.

Red is where the cloud is above the surface, blue where it is below, and the legend says so in words. The file of the point cloud is never changed.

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
| **Square to surface** | From each point to the nearest place on the surface. On a batter it is the thickness, and not the height. |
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

| Option | What it is |
|---|---|
| `CLOUD` | The name of the point cloud, or its handle. Not needed when there is only one. |
| `SURFACE` | The name of the surface, or its handle. Not needed when there is only one. |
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
- When the cloud or the surface is changed afterwards, or the file of the cloud is replaced, the window and the report say that the comparison is out of date. So they do when classes were chosen and the points got other classes. A cloud that was moved shows its own colours again.
- The report says how many points the file has and how many of them were read. A very large file may be read thinned out, and then the window and the report say so with both numbers.
- The settings and the handles of the cloud and the surface are kept on the cloud, and nothing else. The colours are not saved, and nothing is worked out while a drawing opens. After the drawing is opened again, run the command and press **Compare**: the settings are on the cloud.
- The colours belong to the file of the cloud and its place. Another open drawing with the same cloud at the same place shows them too.
- **Own colours** shows the cloud as before. So does choosing another colouring with [`POINTCLOUDSTYLIZE`](POINTCLOUDSTYLIZE-Command).
- In the visual style Wireframe 2D no point cloud is shown. The window says so, and **Show points** turns the view to Wireframe 3D.
