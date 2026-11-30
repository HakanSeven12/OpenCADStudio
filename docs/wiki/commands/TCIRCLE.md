---
summary: Encloses selected single-line and multiline text with circles, slots or rectangles.
related: TEXTMASK, TCASE, CIRCLE
---

## Usage
1. Select the text objects, then press Enter (skipped if you selected them before starting).
2. Type the options on one line, in any order, or press Enter for the defaults:
   `TCIRCLE [Circles / Slots / Rectangles] [offset factor] [Constant / Variable] <Circles 0.35 Variable>:`

For example `S 0.5 CO` draws slots half a text height away from each text, all of the same size.

## Options
| Option | What it does |
|---|---|
| **Circles** (`C`) | A circle around the text's box. |
| **Slots** (`S`) | A closed polyline with half-circle ends. |
| **Rectangles** (`R`) | A closed rectangular polyline. |
| *offset factor* | Gap between the text and the enclosure, as a multiple of the text height. Default `0.35`. |
| **Constant** (`CO`) | Every enclosure gets the size of the largest one. |
| **Variable** (`V`) | Each enclosure fits its own text. Default. |

## Notes
- The enclosures are drawn on the current layer with the current properties and follow the text's rotation.
- Objects other than text and multiline text are ignored.
- The command can be undone in one step.
