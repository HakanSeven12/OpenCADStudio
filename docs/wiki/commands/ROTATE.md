---
summary: Rotates selected objects about a base point by an angle or by a reference angle.
related: MOVE, SCALE, MIRROR, 3DROTATE, MOCORO
ribbon: Home tab › Modify panel
---

## Usage
1. Select the objects, or start the command and select them at the prompt.
2. Specify the rotation center.
3. Specify the rotation angle: type a value or pick a point. A preview follows the cursor. Press Enter to use the angle shown in the prompt.

## Options
| Option | What it does |
|---|---|
| **Copy** (`C`) | Rotates a copy and leaves the original objects in place. |
| **Reference** (`R`) | Rotates from a reference angle to a new angle. Pick two points or type the reference angle, then pick or type the new absolute angle. The objects turn by the difference. |
| **Points** (`P`) | After Reference: the new angle is the direction from one point to another, anywhere in the drawing. This turns an object parallel to a line without measuring first. |

## Notes
- Angles are measured in the current UCS. A typed angle turns counterclockwise and a negative one clockwise, wherever the cursor is.
- The last angle you used is offered as the default the next time.
- The default angle and the reference angle use the drawing's angle format ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)). The reference angle is counted from [`ANGBASE`](ANGBASE-System-Variable), as you type it.
