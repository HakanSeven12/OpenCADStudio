---
summary: Works out corridors again from their alignment, profile and assembly, and draws them.
related: CREATECORRIDOR, EDITPROFILEGEOMETRY, EDITALIGNMENTGEOMETRY
---

## Usage
1. Select the corridors to rebuild, or press Enter for every corridor of the drawing. A corridor that was never built draws nothing to select: press Enter.

## Notes
- The corridor draws its sections' links in its code set style and a feature line along each point code.
- The drawing does not change: the result is kept while OpenCAD Studio is open, is not saved, and is not an undo step. Run the command again after the drawing is opened again.
- A corridor that is drawn follows edits of its alignments, profiles, assemblies and targets by itself; the edit and the corridor are one undo step. If it cannot follow one, the command line says so and it keeps the sections the drawing holds.
- Sections are placed at the region's frequencies, counted from station 0, at both ends of each region, and at the geometry points its settings ask for.
- Superelevation: a lane set to follow one of the alignment's cross slopes takes it, straight between critical stations; a pavement course with a slope of its own keeps it.
- Width targets: a lane or strip runs to the polyline or line it names, the nearest or the farthest of several as the region asks. The target's corners are stations when the region's settings ask for them.
- Surface targets: daylight slopes with one cut and one fill slope, slopes with benches between them, and links to a surface at an offset stop at the surface.
- Not followed: elevation targets, targets that are alignments or feature lines, and subassemblies of other kinds with targets. These keep the assembly's shape, and the command line says so.
- A corridor another application already built keeps its own sections when something in it cannot be followed.
- Commands that read a built corridor (CREATEPOINTSFROMCORRIDOR, FEATURELINESFROMCORRIDOR, CORRIDOREXTRACTSURFACES) still read the drawing's records, not this result.
