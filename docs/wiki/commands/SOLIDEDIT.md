---
summary: Edits the faces, edges and body of a 3D solid.
related: SHELL
---

## Usage
1. Choose what to edit: `F` for **Face**, `E` for **Edge** or `B` for **Body**.
2. Choose an editing option.
3. For a face or edge option, pick the faces or edges of one solid. You can also type a point that lies on the face or edge. Press Enter when done.
4. Answer the prompts of the option.

## Options
| Option | What it does |
|---|---|
| **Face** (`F`) | Extrude, Move, Rotate, Offset, Taper, Delete, Copy or coLor the picked faces. |
| **Edge** (`E`) | Copy or coLor the picked edges. |
| **Body** (`B`) | Imprint, seParate solids, Shell, cLean or Check the whole solid. Shell works as in [`SHELL`](SHELL-Command). |
| **Undo** (`U`) | While picking faces or edges, takes back the last pick. |
| **Remove** (`R`) | While picking, takes faces or edges out of the picked ones; **Add** (`A`) goes back to adding. |
| **ALL** | While picking faces, takes every face of the solid. Pick one face first. |
| **eXit** (`X`) | Ends the command. |

## Notes
- **Delete** takes away a feature: a round, a bevel, a hole, a pocket or a boss. Pick all faces of the feature; the faces around it close the gap. If they cannot, as for a side of a box, the solid stays as it was.
- If nothing is found at a typed point, the command says so and asks again.
