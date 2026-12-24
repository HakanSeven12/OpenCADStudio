---
summary: Cuts cross sections along an alignment through two or more surfaces and works out the cut and fill areas in each, the end-area volumes between them (with an optional curve correction) and the mass table, as text, CSV and in the drawing.
related: CREATESAMPLELINES, CREATESECTIONVIEWS, CREATEMASSHAULLINE, CUTFILLMAP, SURFACEBOUNDEDVOLUME
---

## Usage
Run `SECTIONVOLUMES` (**Section Volumes** in the Civil tools) to open its panel.

| Setting | What it sets |
|---|---|
| **Alignment** | The road the sections are square to. |
| **Pair 1, 2 ..** | Two surfaces to compare: **From (base)** and **To (design)**. Fill is where To is above From, cut where it is below. **Add a pair** compares more; every surface named is cut in every section. |
| **Stations from a sample line group** | Off: a section at every multiple of **Interval** between **Start chainage** and **End chainage** (empty: the alignment's ends), and at the two ends of that range. On: at the stations of the chosen sample line group, with its widths. |
| **Also at the alignment's key points** | Adds a section where the alignment's lines, arcs and spirals meet. |
| **Extra chainages** | More chainages, with commas between. |
| **Smallest gap** | Sections closer than this become one (a key point stays, a regular one goes; the range ends always stay). Empty: only sections at the same place become one. |
| **Left width**, **Right width** | How far each section reaches each side. With a sample line group, typed widths stand instead of the group's. |
| **Correct volumes on curves** | Adds the curve correction to each volume (see below), and shows it in its own columns. |
| **Decimals** | Of every number in the table. |
| **Name** | What the run is called. A later run with the same name takes the place of this one. Empty: `<alignment> sections`. |
| **Draw the table** | Puts the mass table in the drawing at **Table X**, **Table Y** (its top left corner), with letters **Text height** high. |
| **CSV file** | Saves the table as CSV there, with a text copy beside it (`.txt`). |

**Work out** cuts the sections and shows the mass table in the panel; nothing is written. **Write** then puts the section lines (layer `SECTION-LINES`) and, if asked, the table (layer `SECTION-TABLE`) into the drawing and saves the CSV. Any change in the panel after **Work out** asks for it again, except the name, the table's place and the CSV file.

For scripts, the same as one line:
`SECTIONVOLUMES ALIGNMENT "<name>" FROM "<surface>" TO "<surface>" [FROM .. TO ..] (INTERVAL <d> [START <ch>] [END <ch>] | GROUP "<sample line group>") [KEYPOINTS YES|NO] [EXTRA <ch,ch,..>] [GAP <d>] [LEFT <d>] [RIGHT <d>] [CURVE YES|NO] DECIMALS <n> [NAME "<name>"] [AT <x>,<y> HEIGHT <h>] [CSV "<file.csv>"] [REPORT ONLY]`. It writes at once; `REPORT ONLY` writes nothing to the drawing.

## The mass table
A row per section: the chainage (as read on the alignment, after station equations), the cut and fill areas, the cut and fill volumes from the section before, with the curve correction the curve columns, the running totals and the mass (running cut less running fill). The note says where a section is at a key point, and where a surface is missing (`no <surface> from <offset> to <offset>`). Under the table: the totals and the net (fill less cut).

## How it is worked out
- Offsets are negative left of the alignment, positive right.
- **Areas** are exact for the two surface lines: the section is split at every break of either line and where they cross. Where a surface is missing, that part of the section is left out of the areas and named.
- **Volumes** are end areas: the mean of the two areas times the distance along the alignment between the sections.
- **Curve correction**: on a curve the material lies off the centre line, so it travels further on the outside of the bend and less on the inside. Each volume is multiplied by (length + c × turn) / length, where c is the offset of the area's centroid (the two sections' centroids weighted by their areas) and turn is how far the alignment turns between the sections, in radians. For a section that does not change this is exact on an arc, a spiral or both (Pappus' rule); on a straight it is nought.

## Notes
- A corridor's surfaces (Top, Datum) can be picked like any other; those of a corridor rebuilt here are read as they are now. After the drawing is opened again, run REBUILDCORRIDOR first.
- Areas are in square drawing units and volumes in cubic drawing units (m2 and m3 in a metre drawing).
- Nothing has a built-in interval, width, gap or number of decimals: the panel says what is still needed.
- Large jobs are worked out in the background with a progress bar; **Cancel**, or closing the panel, stops them and nothing is written.
- One UNDO takes back what **Write** put in the drawing.
- At most 100 000 sections a run.
