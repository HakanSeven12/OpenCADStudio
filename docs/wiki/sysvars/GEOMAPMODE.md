---
summary: Shows which online map lies behind the drawing in the current viewport.
type: Integer
saved: Drawing
default: 0
related: GEOMAP
---

## Values
| Value | Meaning |
|---|---|
| 0 | No map |
| 1 | Aerial photo |
| 2 | Road map |
| 3 | Hybrid |

## Notes
- Read-only. `GEOMAP` changes it.
- The value belongs to the current viewport: the Model view, or the active viewport of a layout.
