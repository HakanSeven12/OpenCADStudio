---
summary: Draws an ellipse or an elliptical arc from the ends of its first axis, or from its center.
related: ARC, CIRCLE, PLINE
ribbon: Home tab › Draw panel
---

## Usage
1. Specify one end of the first axis, or type an option.
2. Specify the other end of that axis.
3. Specify a point to set the minor axis, or type its half-length.

The ellipse is created and the command ends.

## Options
| Option | What it does |
|---|---|
| **Arc** (`A`) | Draws an elliptical arc instead. You give the two ends of the first axis and the minor axis as above; **Center** (`C`) at the first prompt takes the center and one end instead. Then specify the start angle and the end angle, by picking points or typing angles in the drawing's angle unit ([`AUNITS`](AUNITS-System-Variable)). While you move the cursor for the end angle, the arc follows the direction you sweep in. Angles count counterclockwise from the end you picked first (with **Center**, from the axis end), or from the longer axis when the second one is longer. |
| **Center** (`C`) | Starts at the center. Specify the center, one end of the first axis, then the minor axis point or half-length. **Axis** (`AXIS`) there goes back to the two ends. |
| **Rotation** (`R`) | Offered for the minor axis. Specify an angle: the ellipse is a circle turned by that angle about its major axis. 0 gives a circle and 60 a minor axis of half the length. Angles of 89.4 to 90.6 degrees are refused. |

## Notes
- The minor axis is measured square to the major axis. It may be longer than the axis you gave first.
- The ellipse lies in the current working plane (UCS).
- When `PELLIPSE` is 1, the command creates a polyline made of arcs that follows the ellipse instead of a true ellipse.
- The ribbon drop-down offers **Center, Axes**, **Axis, End** and **Ellipse Arc**.
- The major radius in the prompt brackets uses the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)).
