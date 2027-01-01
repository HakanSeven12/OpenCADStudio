---
summary: Lists basic data for every object in the drawing in the command history.
related: LIST
---

## Usage
1. Start the command. No selection is needed.

The command history opens. For each object it shows the type, then one property per line: handle, layer, color and linetype, followed by details such as coordinates when available. The last line gives the number of objects.

## Notes
- Use [`LIST`](LIST-Command) to list only selected objects.
- Points are given in the current UCS, and lengths and angles in the drawing's units, as in `LIST`.
- In a large drawing the list can be very long.
