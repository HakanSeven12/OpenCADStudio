---
summary: Draws the cross sections along an alignment on sheets of paper, one layout per sheet, with a table of levels under each section and the sheets numbered "SHEET 3 OF 26" again on every rebuild.
related: SECTIONVOLUMES, CREATESAMPLELINES, CREATESECTIONVIEWS, PUBLISH, PRINTALL, LAYOUT
---

## Usage
Run `SECTIONSHEETS` (**Section Sheets** in the Civil tools) to open its panel.

| Setting | What it sets |
|---|---|
| **Sets in this drawing** | A set made before. **Load** puts its settings in the panel; **Rebuild** makes it again with them. |
| **Alignment** | The road the sections are square to. |
| **Stations from a sample line group**, **Interval**, **Start chainage**, **End chainage**, **Also at the alignment's key points**, **Extra chainages**, **Smallest gap**, **Left width**, **Right width** | Where the sections are, as in [`SECTIONVOLUMES`](SECTIONVOLUMES-Command). |
| **Surfaces** | Each surface with its colour number (1 to 255). **Drawn**: its line is drawn in the section. **Table row**: it has a row of levels in the table. **Corners**: the table has a column at each of its corners (usually the design's). The rows follow the order of the surfaces. |
| **Cut and fill row** | A row of **To (design)** less **From (base)** under the levels: positive is fill. |
| **Write crossfalls** | Writes the crossfall of each segment of one surface along it. Read away from the centre line (falling away is negative). Flatter than **As 1:x past (%)** it is a percentage, steeper it is 1:x. |
| **Horizontal scale 1:** | Metres of offset to millimetres of paper. |
| **Vertical exaggeration** | Levels are drawn this many times larger. |
| **Columns on a sheet**, **Centre line from column (mm)** | The sheet is split into equal columns; every section's centre line is this far from its column's left side. |
| **Table every (offset)** | A table column at every multiple of this offset. With the surfaces' **Corners**, or instead of them. |
| **Merge columns closer than** | Table columns closer than this (across, in metres) become one: a column of the interval stays, a corner goes. Empty: only columns at the same place become one. |
| **Decimals**, **Text height (mm)** | Of levels, offsets and differences, and of all text. |
| **Datum rounded to** | The datum line of a section is its lowest level rounded down to a multiple of this. |
| **Paper width (mm)**, **Paper height (mm)**, **Margin (mm)** | The sheet, and the space round its border. |
| **Title block height (mm)** | The band kept along the foot for the title block. |
| **Plan title** | Written in the title block. |
| **My own title block** | A block of the drawing put at the border's bottom left corner instead of our plain one. Its attributes are filled by tag: `TITLE`, `SCALE`, `SHEET`, `SHEETS`, `CHAINAGE` and `DATE`; other tags keep their defaults. |
| **First sheet number**, **Total sheets** | When the set is part of a bigger set of plans. An empty total is this set's last number. |
| **Name of the set** | The layouts are named after it: `<set> 01`, `<set> 02` … Empty: `<alignment> sheets`. |

**Make sheets** makes the layouts at once. Nothing has a built-in scale, size or interval: the panel says what is still needed.

For scripts, the same as one line:
`SECTIONSHEETS ALIGNMENT "<name>" SURFACE "<name>" COLOUR <n> [DRAWN YES|NO] [ROW YES|NO] [CORNERS YES|NO] [SURFACE ..] [FROM "<surface>" TO "<surface>"] [CROSSFALL "<surface>" STEEP <%> SLOPEDECIMALS <n>] (INTERVAL <d> [START <ch>] [END <ch>] | GROUP "<sample line group>") [KEYPOINTS YES|NO] [EXTRA <ch,ch,..>] [GAP <d>] [LEFT <d>] [RIGHT <d>] SCALE <n> EXAGGERATION <n> COLUMNS <n> CENTRE <mm> [TABLE <d>] [MERGE <d>] DECIMALS <n> TEXT <mm> DATUM <d> PAPER <w>,<h> MARGIN <mm> TITLEHEIGHT <mm> [TITLE "<text>"] [BLOCK "<block>"] [FIRST <n>] [TOTAL <n>] [NAME "<set>"]`

`SECTIONSHEETS REBUILD "<set>"` makes a set again with the settings it was made with, for example after the surfaces changed.

## A sheet
- The border, the legend of the drawn surfaces at the top left, the title block along the foot with the chainages of the sheet, the scales, the date and **SHEET n OF t**.
- Each section: the surfaces in their colours (a gap in a surface stays a gap), the datum line with its level at the left, the crossfalls, thin lines down to the table, and the chainage under the table.
- The table: a row per surface with its levels, written upright in the surface's colour, the cut and fill, and the offsets, with the row names at the left. Texts that would touch are moved apart and joined to their place by a short leader; none is left out.

## Sheets and their numbers
- Each sheet is a layout holding the sections drawn on its paper (no viewport onto the model), with its page set to the paper size at 1:1. [`PUBLISH`](PUBLISH-Command) or [`PRINTALL`](PRINTALL-Command) prints them all into one PDF.
- Making a set again under the same name (or **Rebuild**) takes the place of everything the set drew, numbers every sheet again and adds the layouts it needs. Layouts of the set it no longer needs are removed when nothing else is on them; one holding something of yours is kept and named on the command line. Nothing you add on a sheet is touched.
- One UNDO takes back the whole run.

## Notes
- The settings are kept on the set's own objects in the drawing; erasing them all forgets the set.
- What could not be drawn as wanted is said on the command line: a section too wide or too high for a column, a table with more columns than room, crossfalls on segments too short to write them on.
- Layers: `SECTION-SHEET-FRAME` (border, title block), `SECTION-SHEET-LINES` (surfaces, datum), `SECTION-SHEET-TABLE` (table and drop lines), `SECTION-SHEET-TEXT` (texts). Their line weights and plot styles are yours to set.
- A corridor's surfaces can be drawn like any other; see [`SECTIONVOLUMES`](SECTIONVOLUMES-Command).
- At most 2 000 sheets a run.
