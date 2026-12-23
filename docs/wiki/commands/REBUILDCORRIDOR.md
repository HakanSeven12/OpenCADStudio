---
summary: Works out corridors again from their alignment, profile and assembly, and draws them.
related: CREATECORRIDOR, CREATEASSEMBLY, CREATEPROFILE
---

## Usage
1. Select the corridors to rebuild, or press Enter for every corridor of the drawing. A corridor that was never built draws nothing to select: press Enter.

## Notes
- The corridor draws its sections' links in its code set style and a feature line along each point code.
- The drawing does not change: the result is kept while OpenCAD Studio is open, is not saved, and is not an undo step. Run the command again after the drawing is opened again, or after the alignment, profile or assembly is edited.
- Sections are placed at the region's frequencies, counted from station 0, at both ends of each region, and at the geometry points its settings ask for.
- Targets and superelevation are not followed yet: widths and slopes are the assembly's, and the command line says so.
- A corridor another application already built keeps its own sections when it has targets or superelevation.
- Commands that read a built corridor (CREATEPOINTSFROMCORRIDOR, FEATURELINESFROMCORRIDOR, CORRIDOREXTRACTSURFACES) still read the drawing's records, not this result.
