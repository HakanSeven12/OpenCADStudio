---
summary: Writes a design for machine control (TIN surfaces and named 3D lines) as a LandXML file and a matching DXF, checked first so upload pages accept them.
related: LANDXMLIMPORT, DXFOUT, CREATEFEATURELINE, CONFORMSURFACE
---

## Usage
`MCEXPORT` opens a dialog:

| Field | What it sets |
|---|---|
| **Surface** | The TIN surface to write, or (none) for lines only. |
| **Lines on these layers** | The feature lines and 3D polylines written: those on the layers ticked. A feature line keeps its name; a 3D polyline has none of its own and is named after its layer. Arcs in a feature line become chords no more than 5 mm off the arc. |
| **DXF with string names** | Each line's string name (KB, KL, CB ...) also goes into the DXF the way field controllers read line names: extended data on the 3D polyline under the name tag. Layers are not changed. |
| **Name tag** | The name your field controllers read the line names under; needed with string names (nothing is guessed). It is remembered. |
| **Surface triangles in the DXF** | The surface's triangles as 3D faces, on the surface's layer. |
| **12da files** | None; the lines and the surface in separate files (the lines as `<name>.12da`, one model per drawing layer, each line a named string; the surface as `<name> TIN.12da`); or both in one file, `<name>.12da`, the surface first. Beside the LandXML file. |
| **LandXML file** | The `.xml` file; the DXF goes beside it with the same name. Beside the drawing by default (`<drawing> MC.xml`). |

The string names choice, the name tag, the triangles choice and the 12da choice are remembered for the next run.

For scripts, the same as one line:
`MCEXPORT [SURFACE "<name>"|NONE]... [LAYERS "<layer>,<layer>"|ALL|NONE] [NAMES ON|OFF] [TAG "<name tag>"] [FACES ON|OFF] [12DA OFF|SEPARATE|ONE] [FILE "<design.xml>"]`
SURFACE may be given more than once. Without it the drawing's only surface is written (with several, name them). Without LAYERS every feature line and 3D polyline is written.

## The files
- LandXML 1.2: the units (metres, feet or US survey feet, from the drawing's units; other units are refused), then each surface with its outer edge (and any hole) as closed boundaries, its breaklines by name (named after the lines they were made from), its points (northing, easting, level) and its triangles; then the lines as named plan features.
- DXF (release 12 text): each line as a 3D polyline, the surface's breaklines that are not one of those lines as well, and the triangles as 3D faces. Every line and surface keeps the layer it has in the drawing, name for name (`DRAIN PIT` stays `DRAIN PIT`); only characters no DXF takes in a name (`< > / \ " : ; ? * | = '`) become `_`.
- 12da (text archives): the lines' file has a `model "<layer>"` section per drawing layer, each line a `string super` with its name, closed or not, and its points (easting, northing, level); the surface's file has a `model` block (the surface's layer) and a `tin` block with its points and triangles (numbered from 1). In one file, the surface's blocks come first, then the lines' models.
- Coordinates are written to 4 decimal places.

## The checks
Before anything is written the design is checked, and the command line says what was changed:
- every surface, breakline and line has a name, different from the others (an empty name becomes `Line 1`, a repeat `KERB_2`);
- triangles with no plan area, or pointing at a missing point, are left out; repeated points are merged and points no triangle uses are left out;
- each surface's edge is traced into closed loops: the outer boundary and any holes;
- lines with fewer than two points apart are left out.

Nothing in the drawing changes.
