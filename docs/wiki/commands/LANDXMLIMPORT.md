---
summary: Imports the survey points of a LandXML file as point objects and its TIN surfaces as surfaces.
related: IMPORT, ZOOM
ribbon: Insert tab › Import panel (slide-out)
web: Not available in the web app.
---
## Usage
1. At `LANDXMLIMPORT  path to the .xml file:`, type the full path of the LandXML file.
2. Each `CgPoint` survey point in the file is added as a point object, and each TIN surface (`<Surface>` with a `<Definition surfType="TIN">`) is added as a TIN surface. The command line reports how many points and surfaces were imported.
3. Use [`ZOOM`](ZOOM-Command) Extents to see them.

## Notes
- You can type the path after the command, for example `LANDXMLIMPORT C:\survey\site.xml`.
- The point coordinates are read in the order northing, easting, elevation and placed at X = easting, Y = northing, Z = elevation.
- A surface keeps the file's triangles exactly as they are; nothing is re-triangulated, so cut/fill and conformance checks against it match the design. Faces marked invisible (`i="1"`) become hidden triangles, and areas without faces stay holes.
- A surface takes its name from the file. If the drawing already has a surface of that name, a number is added, for example `Ground (1)`.
- A surface definition without faces (only source data such as breaklines) is skipped. A surface whose triangles cannot be stored, for example two points at the same plan position, is reported on the command line and skipped.
- Alignments and other LandXML data are ignored.
- A file without survey points or TIN surfaces adds nothing.
- The import can be undone.
