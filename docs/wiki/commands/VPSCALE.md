---
summary: Sets or reports the scale of a layout viewport.
related: MVIEW, ANNOSCALE, SCALELISTEDIT, ANNOAUTOSCALE, ALIGNSPACE
---

## Usage
1. Switch to a paper layout. Enter or select the viewport. If you do neither, the command uses the first viewport of the layout.
2. Type `VPSCALE` and the scale on the same line, for example `VPSCALE 1:50`.

`VPSCALE ?` shows the current scale of the viewport.

## Values
| Value | Meaning |
|---|---|
| A name from the scale list, or a ratio such as `1:40` | A sheet scale |
| A plain number such as `0.02` | Paper units for one model unit, as in `ZOOM` `0.02XP` |

## Notes
- When [`ANNOAUTOSCALE`](ANNOAUTOSCALE-System-Variable) is greater than 0, the annotative objects that had the old scale of the viewport also get the new one, and stay visible in the viewport. When it is off, an annotative object without the new scale no longer shows there.
- A ratio that is not in the scale list sets the scale of the view only. It does not join the list, and the viewport keeps its annotation scale.
- A viewport with a locked display keeps its scale. Unlock the display first.
- One undo takes back the new scale of the viewport and of the objects.
