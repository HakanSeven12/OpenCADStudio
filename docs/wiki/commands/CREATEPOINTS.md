---
summary: Creates COGO points at the locations you specify.
related: CREATEPOINTGROUP, CREATESURFACE
---

## Usage
1. Specify a location for each point; type x,y,z to give its elevation.
2. Press Enter to end.

## Notes
- Each point is a native COGO point with the next free point number, kept in the drawing's point database and in `_All Points`.
- A drawing that lacks the point style and settings gets them.
- Erasing a COGO point removes it from the point database and its point groups too.
- The point creation commands read typed elevations, distances and offsets with unit names and arithmetic (`1.5m`, `=2*3`), and their angles in degrees: see [Typing numbers](Precision-Drawing#typing-numbers). In the point creation settings, the default elevation is a length (`1.5m`) and the point numbers are whole numbers (`=100+5`).
