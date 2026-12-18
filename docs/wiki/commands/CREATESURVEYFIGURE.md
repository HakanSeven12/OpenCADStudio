---
summary: Creates survey figures from closed polylines.
related: SURFACETIE, OFFSETFEATURE, TRAVERSEEDITOR
---

## Usage
1. `Select closed polylines to make survey figures of`: select lines or polylines, then press Enter.
2. `Press Enter to create the survey figures`.

## Notes
- Each object makes one closed figure through its vertices. A last vertex that repeats the first is dropped; the figure closes itself.
- Polylines with arc segments are refused ("Survey figures of arcs are not written yet").
- Figures are named `Figure <n>`, counting on from the figures the drawing has.
- The drawing must already hold a survey figure: the new figures take its survey database, figure style, display style and site. In a drawing without one the command stops with a message.
- If one figure cannot be written, the ones made before it are kept and the message says why the rest stopped.
