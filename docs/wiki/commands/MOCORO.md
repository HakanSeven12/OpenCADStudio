---
summary: Moves, copies, rotates and scales the selected objects from one repeating prompt, about one base point.
related: MOVE, COPY, ROTATE, SCALE
---

## Usage
1. Select the objects, or start the command, select them and press Enter.
2. Specify the base point.
3. Specify a destination to move the objects there. The base point moves with them.
4. Choose another option, or press Enter to end the command.

## Options
| Option | What it does |
|---|---|
| **Move** (`M`) | A destination moves the objects. This is the mode when the command starts. |
| **Copy** (`C`) | A destination leaves a copy there. The objects and the base point stay where they are. The command stays in Copy until you choose Move. |
| **Rotate** (`R`) | Rotates the objects about the base point. Pick a point or type the angle. |
| **Scale** (`S`) | Scales the objects about the base point. Pick a point (the distance from the base point is the factor) or type the factor. |
| **Base** (`B`) | Specifies a new base point. The drawing does not change. |
| **Undo** (`U`) | Takes back the last step: a move, a copy, a rotation, a scale or a new base point. |
| **eXit** (`X`) | Ends the command. Enter does the same. |

## Notes
- After Rotate or Scale the command returns to the destination prompt. Press Enter at the angle, factor or base point prompt to go back without a change.
- Rotate and Scale act on the selected objects, not on the copies.
- A preview of the objects follows the cursor at the destination, angle and factor prompts.
- Undo after the command takes back all of its steps in one step.
