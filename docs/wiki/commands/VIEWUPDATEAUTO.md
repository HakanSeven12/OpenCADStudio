---
summary: Turns the automatic update of drawing views on or off.
related: VIEWUPDATE, VIEWBASE
---

## Usage
- `VIEWUPDATEAUTO` toggles the setting; `VIEWUPDATEAUTO ON` / `VIEWUPDATEAUTO OFF` (or `1` / `0`) set it.

## Notes
- When it is on (the default), opening a layout draws its views again if the 3D model changed since they were drawn.
- The views are worked out in the background: the layout opens at once, and its views are drawn again when they are ready and no command is running.
- The setting is saved in the drawing.
