---
summary: Sets whether 3D polylines draw their linetype, and whether the pattern runs through their vertices.
type: Integer (0–2)
saved: Program settings
default: 0
related: LINETYPE3DPLINEON, LINETYPE3DPLINEOFF, LINETYPE, LTSCALE
---

## Values
| Value | Meaning |
|---|---|
| 0 | 3D polylines are drawn continuous, whatever their linetype. |
| 1 | 3D polylines draw their linetype (by object, ByLayer or ByBlock), measured along their length in 3D. Each polyline's Linetype generation property says whether the pattern runs through its vertices. |
| 2 | As 1, and the pattern runs from one end of every 3D polyline to the other, whatever its Linetype generation. Short segments keep their dashes. |

## Notes
- It applies to every open drawing, in model space, layout viewports, plots and PDF output.
- With 1 and without the polyline's Linetype generation property the pattern starts again at each vertex; with it the pattern runs on through the vertices. A fit 3D polyline always runs on.
- [`LINETYPE3DPLINEON`](LINETYPE3DPLINEON-Command) and [`LINETYPE3DPLINEOFF`](LINETYPE3DPLINEOFF-Command) set it too.
