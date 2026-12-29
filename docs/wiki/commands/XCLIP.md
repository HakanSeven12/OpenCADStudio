---
summary: Clips block references and external references to a boundary, or changes or removes an existing clip.
related: CLIP, XATTACH, XREF, VPCLIP
---

## Usage
1. At `Select objects:`, select block references and press Enter. Other objects are left out. If you select block references before you start, this step is skipped.
2. At `Enter clipping option [ON/OFF/Clipdepth/Delete/generate Polyline/New boundary] <New>:`, press Enter for a new boundary or type an option.
3. For a new boundary on a reference that is already clipped, answer `Delete old boundary(s)? [Yes/No] <Yes>:`. **No** ends the command.
4. The command line shows the mode (`Outside mode - Objects outside boundary will be hidden.`). At `[Select polyline/Polygonal/Rectangular/Invert clip] <Rectangular>:`, choose how to give the boundary.
5. Pick two corners for a rectangle, pick points and press Enter for a polygon, or select a closed polyline.

## Options
| Option | What it does |
|---|---|
| **New boundary** (`N`) | Draws a new clip boundary. |
| **ON** / **OFF** | Turns an existing clip on or off without removing it. |
| **Clipdepth** (`C`) | Sets a front and a back clipping plane, parallel to the boundary. What lies in front of the first or behind the second is hidden. At `Specify front clip point or [Distance/Remove]:` and then the back prompt, pick a point the plane goes through, type **Distance** (`D`) to enter a distance from the boundary (negative behind it), or **Remove** (`R`) to clear that plane. |
| **Delete** (`D`) | Removes the clip boundary. |
| **generate Polyline** (`P`) | Draws a polyline along the existing clip boundary. |
| **Rectangular** (`R`) | Boundary from two corners. |
| **Polygonal** (`P`) | Boundary from three or more points; **Undo** (`U`) removes the last point. |
| **Select polyline** (`S`) | Uses a closed polyline with at least three vertices. |
| **Invert clip** (`I`) | Switches between hiding what is outside the boundary and hiding what is inside it. |

## Notes
- **ON**, **OFF**, **Clipdepth**, **Delete** and **generate Polyline** need a reference that already has a clip; otherwise you see `No clip boundary found.`
- A front plane that lies behind the back plane is not applied.
- Distances are measured from the work plane the boundary was drawn on, or from the polyline it was taken from.
- Solids are clipped too, and stay open where they are cut.
- A line that runs exactly along a rectangular boundary shows. Along a polygonal or an inverted one it is hidden.
- An inverted clip hides only what is inside its boundary, also when the block gains objects farther out later.
- A new boundary lies on the current work plane and cuts straight through it. To clip a block that stands upright, such as a facade, put the [`UCS`](UCS-Command) on it first.
- The ribbon's **Clip** tool runs [`CLIP`](CLIP-Command), which hands a selected block reference to `XCLIP`.
- [`XCLIPFRAME`](XCLIPFRAME-System-Variable) controls whether clip boundaries are shown.
- A clipping depth takes unit names and arithmetic (`50cm`); see [Typing numbers](Precision-Drawing#typing-numbers).
