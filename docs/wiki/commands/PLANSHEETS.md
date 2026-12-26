---
summary: Splits a plan too large for one sheet over several layouts, at any paper size and any scale, with one locked viewport on each.
related: MVIEW, LAYOUT, PAGESETUP, VPSCALE, PUBLISH, SECTIONSHEETS
---

## Usage
1. In model space, pick two corners around the plan.
2. Enter the paper size. Type the width and the height (`420,297`, `24in,36in`), a paper name (`A1`, `ANSI D (22.00 x 34.00 Inches)`), or the name of a layout to use its page.
3. Enter the scale. Choose one of the list or type any ratio (`1:75`, `1:73.5`, `2:1`, `1/4"=1'-0"`).
4. Enter the margin between the edge of the paper and the viewport.
5. Enter the overlap: how much of the plan two neighbouring sheets both show, measured on the paper.
6. The prompt shows the number of sheets, and the drawing shows their outlines. Enter a name for the set.

The number of sheets follows from the paper and the scale. The layouts are named after the set: `Plan 01`, `Plan 02` and so on, along the top row from the left, then the next row. The sheets are centred on the plan area.

## Options
| Option | What it does |
|---|---|
| **Change** (`C`) | At the first prompt, when the drawing has a set. Choose the set, then answer the same prompts for its plan area. Enter keeps a value. |
| **Turn** (`T`) | At the paper prompt. Changes the paper between landscape and portrait. A paper name typed after it is turned the same way. |

## Changing a set
- The sheets do not change until you use **Change**.
- **Change** moves the viewports it made and changes their size and scale. Their frozen layers and layer overrides stay, and so do your title blocks and notes.
- You can rename the layouts. The set still knows them.
- A layout the set no longer needs is removed when nothing else is on it. A layout with other objects stays without its viewport, and the command line names it.

## Notes
- One UNDO takes back the whole run.
- A distance or a paper size without a unit is in millimetres, or in inches in a drawing with imperial units. A unit name converts it (`15mm`, `0.5in`).
- In a turned plan view (`DVIEW` Twist, or a rotated UCS) the sheets are turned the same way.
- At a scale that is not in the scale list, annotative objects use the nearest scale of the list.
- A page setup you changed on a sheet stays when the paper size stays the same.
- At most 500 sheets a run.
- To print all sheets into one PDF, use [`PUBLISH`](PUBLISH-Command) or [`PRINTALL`](PRINTALL-Command).
