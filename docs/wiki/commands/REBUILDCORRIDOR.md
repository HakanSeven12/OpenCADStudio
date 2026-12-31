---
summary: Works out corridors again from their alignment, profile and assembly, and draws them.
related: CREATECORRIDOR, EDITPROFILEGEOMETRY, EDITALIGNMENTGEOMETRY
---

## Usage
1. Select the corridors to rebuild, or press Enter for every corridor of the drawing. A corridor that was never built draws nothing to select: press Enter.

## Notes
- The corridor draws its sections' links in its code set style and a feature line along each point code.
- The result is drawn at once and is not an undo step. Saving the drawing writes it into the file, with the surfaces the corridor makes, so the corridor opens built. A corridor whose rebuild leaves something out (see below) is saved as it was.
- A corridor that is drawn follows edits of its alignments, profiles, assemblies and targets by itself; the edit and the corridor are one undo step. If it cannot follow one, the command line says so and it keeps the sections the drawing holds.
- The corridor's surfaces are worked out with it and follow it: commands that read surfaces, such as SECTIONVOLUMES, CORRIDOREXTRACTSURFACES and QUICKPROFILE, read them as they are now, and a surface the drawing has an object for is drawn again.
- A corridor surface covers only the strips between one section and the next. Where two regions or links leave a gap, it stays open; the program that made the drawing can fill it when the surface has no boundary.
- A surface with a boundary along feature lines, or with an edit OpenCAD Studio does not carry out, keeps the triangles the drawing holds, and the command line names it.
- Sections are placed at the region's frequencies, counted from station 0, at both ends of each region, and at the geometry points its settings ask for.
- Superelevation: a lane set to follow one of the alignment's cross slopes takes it, straight between critical stations; a pavement course with a slope of its own keeps it.
- Width targets: a lane or strip runs to the line, polyline, 3D polyline, feature line or alignment it names, the nearest or the farthest of several as the region asks. The target's corners are stations when the region's settings ask for them; those of an alignment are the ends of its lines, curves and spirals and the middles of its curves.
- Elevation targets: the outer edge of a lane or strip takes the level of the 3D polyline or feature line it names. The strip gets the slope that takes it there and keeps its width.
- Where a line does not reach a section, that section keeps the assembly's shape, and the command line says so.
- Crossfall from two strings: a lane or strip set in EDITCORRIDORPROPERTIES carries on at the slope between two 3D polylines or feature lines, worked out at every section. A level target on its edge wins over the strings, and they over superelevation. Where the strings give no slope the section keeps the assembly's shape, and the command line names the region, the part and the string.
- A line it follows that is gone: the corridor is not rebuilt. It keeps the shape it was last built with (or the sections the drawing holds), and the command line names the line. EDITCORRIDORPROPERTIES offers the lines known by the same name to put in its place.
- Surface targets: daylight slopes with one cut and one fill slope, slopes with benches between them, and links to a surface at an offset stop at the surface.
- Not followed: elevation targets that are profiles or surfaces, elevation targets of anything but a lane or strip, and subassemblies of other kinds with targets. These keep the assembly's shape, and the command line says so.
- A corridor another application already built keeps its own sections when something in it cannot be followed.
- Commands that read a built corridor (CREATEPOINTSFROMCORRIDOR, FEATURELINESFROMCORRIDOR) read the result once the drawing has been saved and opened again.
