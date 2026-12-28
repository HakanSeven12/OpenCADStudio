---
summary: Writes a copy of a placed point cloud with a typed spacing between its points, and a finer one at edges, as a new LAS file, and attaches it at the same place.
related: POINTCLOUDATTACH, POINTCLOUDCLASSIFY, POINTCLOUDCROP, POINTCLOUDMANAGER, SURFACEFROMPOINTCLOUD
---

## Usage
1. Run the command. The Weed Point Cloud window opens beside the drawing, which stays usable.
2. Choose the point cloud, and type the **Spacing between points**, in millimetres or metres.
3. Type a **Spacing at edges** when kerbs, corners and wall edges are to stay finer. Leave it empty for one spacing everywhere.
4. Look at the name of the new file, and choose what becomes of the original in the drawing: **Keep**, **Hide** or **Detach**.
5. Press **Weed**. It works in the background, and **Cancel** stops it. A run that is cancelled or fails leaves no file.

The new cloud is attached at the same place and scale as the original, with its layer, colouring and crops. Attaching it and hiding or detaching the original is one undo step. Undo leaves the new file on the disk.

The file of the original is never changed. A file that is there already is written over only when that is ticked.

## Which points stay
- No two points of the new cloud are closer than the spacing. The distance is the real one in three dimensions where the cloud is placed, so a wall is weeded like a floor.
- Points are only left out. None is moved or averaged, and each one keeps everything the file has of it: coordinates, class, colour, intensity, time, returns and the values of other programs.
- With two spacings, two points are never closer than the finer spacing of the two. The spacing grows gradually from edges to flat places.

## Edges
A place is flat when the points around it are no thicker than a share of their width.

| Setting | What it is |
|---|---|
| **Look around each point by** | How far around a point its neighbours are looked at. Empty: twice the spacing. The finer spacing reaches about this far from an edge. |
| **Flat up to a thickness of** | The share of the width up to which a place is flat. Empty: 10 %. |

- Where the noise of the scan is large beside the radius, flat places look rough and stay fine. The window warns when more than half of the cloud was treated as not flat: use a larger radius or a greater thickness.
- The free end of a flat slab is flat too. It keeps the coarse spacing.
- Where a bush meets the ground is an edge as well, so the ground around it stays fine. Leave the class of the bush out to avoid it.

## Classes
Grass, bushes and trees are never flat, so they stay at the finer spacing. The window lists the classes of the cloud, and for each one what is done with it:

| Choice | What it does |
|---|---|
| **Edges kept** | Coarse on flat places, fine at edges. |
| **Coarse** | The coarse spacing everywhere. |
| **Fine** | The finer spacing everywhere. |
| **Left out** | Not in the new file. |

With one spacing a class is **Weeded** or **Left out**. Class numbers of your own are listed too.

## Saving the classes
Classes found by [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command), or set by hand with its `SET=`, last until the program closes. The new file always has the classes as they are in the program when it is written, not those of the original file, so it is the way to keep them.

Tick **Keep every point: a copy, to save the classes** to write them without losing a point. Nothing is weeded then: the new file has every point of the original, also the withheld ones.

## Notes
- The whole file is weeded, also what is cropped or hidden in the drawing.
- Points that the file marks as withheld are left out, and counted. A copy with every point keeps them.
- The new file has the version, scale, offset, coordinate system and other records of the original. A file of LAS 1.0 to 1.3 cannot hold class numbers above 31: when there are some, the new file is LAS 1.4.
- Only point clouds from LAS and LAZ files can be weeded. The new file is a LAS file, also when the original is compressed.
- A file so large that it is shown thinned out is still weeded in full. When classes were found for it in the drawing, only the points shown have one, and the others are left out and counted. A copy with every point keeps them with the class of the original file.
- When the layer of the original is locked, the original stays as it is, and the window says so.
