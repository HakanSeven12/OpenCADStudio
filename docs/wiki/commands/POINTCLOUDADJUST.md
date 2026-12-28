---
summary: Adjusts all placed point clouds of a drawing together, cloud to cloud, so that a loop of scans closes. Shows what does not agree, and writes a report.
related: POINTCLOUDALIGN, POINTCLOUDMANAGER, POINTCLOUDATTACH, POINTCLOUDHIDE
---

## Usage
1. Place the scans first, to some centimetres: attach the surveyed ones on their coordinates, and fit the others onto them with [`POINTCLOUDALIGN`](POINTCLOUDALIGN-Command).
2. Run the command. The Adjust Point Clouds window opens and the Model tab shows two views: all clouds on the left, and a slice through one pair on the right.
3. Say for each cloud whether it is **Fixed**, **Moves** or is **Left out**.
4. Press **Adjust**. It works in the background: you can go on drawing, and **Cancel** stops it.
5. Look at the answer. Click a pair to see a slice through it, **Before** and **After**.
6. Press **Accept** or **Close**. **Save report…** writes the answer as text and as CSV.

No cloud moves until **Accept**, which is one undo step.

## How it works
It is the adjustment of a survey network. The clouds are the stations. Every two clouds that overlap are fitted onto each other by their own points, which gives a measured link with its accuracy. All links are then adjusted together by least squares. Fixed clouds do not move. A loop of scans gives a closure, as a traverse does.

## The window
| Item | What it does |
|---|---|
| **1. Clouds** | A georeferenced cloud that was never fitted is proposed as **Fixed**, one that was fitted or is in a group as **Moves**, and a floating one as **Left out**. |
| **2. Linked groups** | Scans that came linked from other software. **Link clouds…** keeps ticked clouds together as they lie now. A group moves as one piece. When one of the group was placed, **Bring the others along** takes the rest with it. **Take out** makes a scan a cloud of its own. Each of these is an undo step. |
| **3. Targets** | **Add target** on a cloud: click the centre of the target on it, then give its known coordinates. With **Use it** cleared, a target only checks the result. |
| **4. Level and pairs** | **Hold** keeps every cloud as level as it is. **Free** lets it tilt. **Look for other places where a pair fits** tells of repeating bays and beams. |
| **Settings** | Every number, with its unit. Lengths are in metres. |

## The answer
| Heading | What it means |
|---|---|
| **Fits together** | Everything agrees and everything is checked. |
| **Adjusted, but look at these** | Something is loose, fits at several places, or is not checked by anything. **Accept** works once **I have checked these** is ticked. |
| **Something does not agree** | A pair, a link inside a group, a loop or a target misses by more than it should. When leaving out one pair or one cloud makes the rest agree, it is named. When the clouds do not show which one is wrong, the window says that. |
| **Not adjusted** | The reason. |

- **Clouds**: how far each would move and turn, and how well it is then known in east, north, height and heading.
- **Pairs**: how far the pair is from its own best fit before and after, the misses of its points, and its overlap. Nothing is left out by itself: untick a pair and press **Adjust** again, which is quick, as the fits are kept.
- **Loops**: by how much each one closes.
- **Targets**: what each one misses by.

In the left view the pairs are lines between the clouds: green when they agree, yellow when they are to be looked at, red when they do not agree.

## Notes
- Each cloud keeps its own scale. Heights are never scaled.
- A chain of scans with no loop and no target at its end is **not checked by a loop or a target**: its numbers cannot show a mistake.
- The points of a scan share errors that their scatter does not show, so each pair gets a least accuracy on top: 1 mm at first, in Settings.
- When the links miss each other by more than expected, the accuracies are made larger by as much.
- When a cloud is changed or erased before **Accept**, the answer is thrown away and the window says so.
- The drawing keeps the groups, the targets, and how far each cloud was moved. Properties shows the group and the move.
- The clouds are thinned to one point every 0.05 m for the fit and stay in memory while the window is open: about 100 bytes for each of those points.
