---
summary: Creates a mass haul line for a sample line group from station and cumulative volume pairs.
related: CREATESAMPLELINES, CREATESECTIONVIEWS, SURFACEBOUNDEDVOLUME
---

## Usage
1. `Select a sample line group for the mass haul line`.
2. `Specify station,cumulative volume or press Enter to end`: type one pair per line, for example `0,0`, `100,250`, `200,-80`; press Enter after the last.
3. `Press Enter to create the mass haul line or [Free haul]`: press Enter, or type `F` first to set the free haul distance (0 when not given).

## Notes
- The pairs are sorted by station before they are written. With no pairs the command ends without a line.
- The line is named `Mass Haul Line <n>` and goes on the current layer.
- The drawing needs a mass haul line style; without one the command stops with a message.
- The volumes are the ones you type: the command does not work them out from the sections.
