---
summary: Runs batters from a base string down or up to a target surface at a cut and a fill slope, and draws where they daylight, kept up to date when either changes.
related: SURFACEINTERSECT, CREATESURFACE, CREATEFEATURELINE, QUICKPROFILE
---

## Usage
1. `Select the base string (3D polyline, feature line or survey figure)`: the top (or toe) of the batters.
2. `Select the target surface`: the TIN surface the batters run to.
3. `Select an alignment for the chainages, or Enter for the base string's own`: start and end chainages are measured along the alignment when one is picked, along the base string otherwise.
4. `Interval between batters along the base string` (1 m by default).
5. `Longest batter (plan distance)` (50 m by default): a batter that has not met the surface by then is left out.
6. `Press Enter to create the tie or [Side/Cut slope/Fill slope/Corners/Start chainage/End chainage/Batter lines/Surface]`:

| Option | What it sets |
|---|---|
| **Side** | Right, Left or Both, looking along the base string. |
| **Cut slope** / **Fill slope** | As `1 in 2`, `2:1` (horizontal to vertical) or `50%`. Cut is 1 in 2 and fill 1 in 4 to start with. |
| **Corners** (`R`) | Round: a fan of batters round the outside of a corner, about one interval apart where they daylight. Square: the two faces run on until they meet. |
| **Start chainage** / **End chainage** | Where the batters start and stop (`.` for the start or end of the string). |
| **Batter lines** | Draws each batter as a line too. |
| **Surface** | Makes a TIN surface of the base string, the daylight strings and the batters. |

## What it makes
- The daylight string: a 3D polyline where the batters meet the surface, in one object drawn at the origin.
- A batter starts at every interval along the base string and at every vertex, square to the string. Where the base string is above the surface it goes down at the fill slope; below, up at the cut slope.
- On the inside of a corner the two faces meet along a valley; batters that would run past it are cut off.
- A station whose batter finds no daylight (it runs off the surface, past the longest batter, or into a hole in the surface) is left out, the daylight string breaks there, and the command lists it with the reason.

## Live
The tie keeps its base string, target surface and settings. Edit the base string or the surface (raise it, for example) and the daylight string, the batter lines and the tie's surface are worked out again. EXPLODE leaves plain 3D polylines, which no longer follow, for export. The whole command is one UNDO step.
