---
summary: Shows the closure of a saved traverse, adjusts it by the Compass, Transit, Crandall and Grant Line methods, and writes and draws the adjustment.
related: TRAVERSEEDITOR
---

## Usage
1. Run the command, or press **Traverse Adjustment** in the Traverse Editor. The window opens on the last traverse it had.
2. **Source**: the `...` button picks a `.trv2` traverse file.
3. **Start**, **End** and **Closure**: the traverse points to adjust between and the point the traverse should close on, by name or as coordinates. A value that names no point goes back to the last one and the command line says why.
4. **Angular balance** adds an angular balance row ahead of the methods. When the closure point is another point than the start, the **Observed direction** and **Closure direction** fields open.
5. The table shows the input and each method's sides (bearing, northing, easting, distance) in the method's colour; the cards show each method's closure. Choose the method to apply.
6. **Apply <method>** writes the adjusted traverse to a new `.trv2` file (named after the source and the method) and draws it: the input sides with their bearing and length, and the adjusted sides in the method's colour.
7. **Generate Report** saves an HTML or PDF report of the current method or of all methods shown. **Done** closes the window.

## Settings
- Which methods the table shows, the one applied first (**Make default**) and each method's colour, and the angular balance colour.
- **Adjust curves**: **Across chord** adjusts an arc as its chord and keeps the arc; **At PI** adjusts its two tangents to the PI, with **Extend tangents to PI** to join a line running into an arc into one leg.

## Notes
- The adjusted sides drawn while the window is open are temporary; Done and REGEN clear them.
- Applying is one undo step. COGO points are not moved.
