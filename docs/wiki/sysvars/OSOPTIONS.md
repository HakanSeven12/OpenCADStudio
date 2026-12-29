---
summary: Sets what the object snaps leave out, such as the strokes of hatch patterns.
type: Integer (sum of bits, 0–7)
saved: Program settings
default: 3
related: OSMODE, OSNAPZ, HATCH
---

## Values
| Bit | Meaning |
|---|---|
| 1 | Object snaps skip the strokes of hatch patterns. Without this bit they find the ends, midpoints, crossings and nearest points of the strokes. |
| 2 | Kept for scripts that set it; it has no effect. |
| 4 | Kept for scripts that set it; it has no effect. |

## Notes
- `2` (or `0`) makes the pattern strokes available to object snaps, `3` leaves them out again. It applies to every open drawing at once.
- Solid and gradient fills have no strokes to snap to.
- A line or polyline around a hatch keeps its own object snaps, whatever the value.
- In a drawing with many dense patterns, snapping needs more memory while the strokes are available.
