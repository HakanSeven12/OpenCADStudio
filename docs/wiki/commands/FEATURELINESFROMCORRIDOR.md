---
summary: Extracts feature lines from a corridor's feature lines, by picking them, by corridor, or inside a polygon.
related: CREATECORRIDOR, CREATEFEATURELINES, CORRIDOREXTRACTSURFACES
---

## Usage
1. `Select corridor feature lines or [All/by Regions/within Polygon]`: pick corridor feature lines one by one and press Enter. Or:
   - **All**: every feature line of every corridor in the drawing.
   - **by Regions**: `Select corridor regions or [All/within Polygon/Feature line]`; each corridor picked gives all its feature lines.
   - **within Polygon**: `Select polygons: or [All/by Region/Feature line]`; pick closed polylines, and only the parts of the corridor feature lines inside them are taken.
2. The **Extract Corridor Feature Lines** window lists the lines found, by code with the number of runs. Tick the ones to extract and set each one's **Site**, **Style** and **Layer** (`<None>`, the code's style and the feature line layer to start with).
3. Press **Extract**.

## Notes
- Each run of a corridor feature line becomes its own feature line, with straight segments through the corridor's points.
- The command line reports each line added and the code it came from.
- A drawing without corridors shows "There are no corridors in the current drawing." and the command ends.
- Picking a line already selected reports "No new feature line selected" with the total so far; Enter with nothing selected ends the command.
- **Join feature lines in adjacent regions** and the **Settings** (dynamic link, smoothing, name template, code set style) are shown but not applied yet: the extracted lines are unnamed, unjoined and do not follow the corridor.
