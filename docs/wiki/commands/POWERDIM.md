---
summary: Dimensions objects or points in one command, keeps the dimension lines evenly spaced, and adds a fit, a tolerance, a prefix or a suffix.
related: DIM, DIMEDIT, DIMSTYLE, SURFSYM, WELDSYM
ribbon: Annotate tab › Symbols panel
---
## Usage
1. Move the cursor over an object: the dimension it would get shows before you click. A line or polyline segment gives a linear or aligned dimension, a circle a diameter, an arc a radius.
2. Click the object, or click two points instead. Press Enter first to pick objects only.
3. Place the dimension line. It locks at whole multiples of the spacing (`DIMDLI`) from what it measures, and in line with or one spacing off the dimensions beside it. In between it moves freely, and a typed point is taken as typed.
   For a slanted line or two slanted points the place also chooses the kind: above or below gives the horizontal distance, left or right the vertical one, and beside the line itself, between its ends, the aligned one. **Horizontal**, **Vertical** and **Aligned** at the prompt choose it by name. A line that is nearly level or upright gets the aligned one wherever the cursor faces it.
4. The new dimension takes a tolerance: type it at the command line or use the **Power Dimension** ribbon tab, which shows while the command runs.
5. Click the next object or point to go on, or press Enter to leave the dimension. Esc ends the command.

Click an existing dimension at the first prompt to change its tolerance, prefix or suffix.

## Tolerances
| Type | Example for a hole of 25 mm |
|---|---|
| A hole zone in capitals (`H7`, `K7`, `JS8`) or a shaft zone in small letters (`g6`, `h7`, `js6`) | `Ø25H7` with `+0.021` over `0` |
| A fit pair, `H7/g6` | `Ø25H7/g6` |
| A symmetric tolerance, `±0.1` (or `+-0.1`) | `Ø25±0.1` |
| Two deviations, `+0.2/-0.1` | `Ø25` with `+0.2` over `-0.1` |

| Option | What it does |
|---|---|
| **Zone** (`Z`) | A zone shows its name only: `Ø25H7`. |
| **Deviations** (`D`) | A zone shows its deviations only. |
| **Both** (`B`) | A zone shows both (default). |
| **Limits** (`L`) | A zone shows the limit sizes: `25.021` over `25.000`. |
| **Prefix** (`P`) | Text in front of the value, such as `2 x `. |
| **Suffix** (`S`) | Text behind the value. |
| **Clear** (`C`) | Only the measured value again. |

## Options
At the first prompt:

| Option | What it does |
|---|---|
| **Angular**, **Baseline**, **Ordinate**, **aliGn**, **Distribute**, **Layer**, **Undo** | As in [`DIM`](DIM-Command). |
| **Chain** (`C`) | A chain of dimensions, as **Continue** in [`DIM`](DIM-Command). |
| **cHamfer** (`H`) | Pick the line of a chamfer, then the side it is measured along. The dimension reads `2 x 45°`. |
| **uPdate** (`P`) | Select several dimensions and give them all one fit; each gets the deviations of its own size. Starting POWERDIM with dimensions selected does the same. |

## Notes
- A new dimension that lies over existing ones moves those one spacing outwards, and the next ones with them. It is one undo step together with the new dimension.
- Dimensions go on the layer of `DIMLAYER`, which **Layer** sets. In a drawing without that setting they go on the layer `AM_5`, if the drawing has it, else on the current layer.
- On a layout, a dimension of model geometry seen through a viewport or of a drawing view shows the real size, whatever the scale.
- The deviations come from the ISO 286-1 tables for nominal sizes up to 500 mm, for the letters c, d, e, f, g, h, js, k, m, n, p, r, s, t and u (and the same hole letters), grades 1 to 18. The size is the dimension's measured length, read as millimetres.
- A dimension whose size has no value for the zone (above 500 mm, or a `t` zone at 24 mm and below) is left as it was, and the command line says so.
- The tolerance is stored in the dimension's text, so other programs show it too. In every mode but **Limits** the measured value stays live in it.
