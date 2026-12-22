---
summary: Makes one TIN surface from several: pasted in order (the newest data wins where it exists), or the lowest or highest of them everywhere. It follows its sources when they change.
related: CREATESURFACE, SURFACEEXPLORER, SURFACEINTERSECT, SURFACETIE, CREATECROPSURFACE
---

## Usage
`CREATECOMPOSITESURFACE` opens a palette:

| Field | What it sets |
|---|---|
| **Composite** | *(new composite)*, or a composite already in the drawing to change it. |
| **Name**, **Description** | For a new composite (`New Composite Surface` to start with). |
| **Layer**, **Colour** | The layer, and a colour number or `ByLayer`. |
| **Method** | **Paste in order**, **Lowest** or **Highest** (see below). |
| **Surface** | A surface of the drawing; **Add** puts it at the end of the list. |
| **Source surfaces** | The sources in order. **Remove**, **Replace** (with the surface picked above), **Move Up** and **Move Down** work on the selected row; **Ctrl+Up** / **Ctrl+Down** move it too. |

With one composite surface selected the palette opens on it. Right-click it and pick **Edit Composite Surface...** for the same.

**Apply** makes the composite (or makes it again) and the palette stays on it, so you can change the list and apply again. **Close** leaves.

For scripts, the same as one line:
`CREATECOMPOSITESURFACE [EDIT "<composite>"] [NAME "<name>"] [DESCRIPTION "<text>"] [LAYER "<layer>"] [COLOR <1-255|BYLAYER>] [METHOD PASTE|LOWEST|HIGHEST] SOURCE "<surface>" [SOURCE|OFF "<surface>" ...]`

`OFF` in place of `SOURCE` keeps a source in its place in the list but switched off: the composite is made without it (at least one source stays on). The palette marks it *(off)*; the `SURFACEEXPLORER` panel switches sources off and on with a tick. With `EDIT` and no `LAYER`, the composite keeps its layer and colour.

## Methods
- **Paste in order**: a surface lower in the list is pasted later and wins wherever it has triangles; the surfaces above it are kept everywhere else, in its holes too. Where a pasted surface ends, the step to the surface below is a wall 1 mm wide outside its edge. Use it for the surface you set out from: existing ground, then the design, then each day's as-built.
- **Lowest**: at every point the lowest source wins, whatever the order. The sources are cut exactly along the lines where they cross, so no point of any source is below the result and there is no step at a crossing. For example the lowest of the design subgrade, the existing ground and every excavation survey is the true bottom of the dig, even where each is the lowest in a different place.
- **Highest**: the same, the highest wins (the top of fill over several surfaces).

Outside a source's area the others carry on; where no source is, the composite has a hole.

## Live
- When a source changes, the composite is made again, and so is every composite made from it (a composite can be a source of another). A deleted source is dropped from the list.
- When a composite cannot be made again (all its sources deleted, or a source with no triangles left), it keeps its old shape and the command line says so, with its name and the reason. Do not set out from it until that is put right.
- **Properties** shows a composite's method, its sources in order and its **Status**: *Up to date*, *Out of date* with the reason, or *Not checked in this session*. The drawing does not store the status, so a composite in a drawing just opened shows *Not checked in this session*, also when its last update failed before the save; **Apply** in the palette makes it again and settles it.
- A composite cannot be made from itself, directly or through another composite.
- One UNDO removes the composite (or the change).

## Notes
- **Paste in order** is stored as the drawing format's own composite: a TIN surface with one paste definition per source and automatic rebuild.
- **Lowest** and **Highest** are stored as a plain TIN surface of their own triangles; the method and the sources are kept with it, so it stays live in Open CAD Studio. Other applications see a plain surface.
- A switched-off source has no place in the drawing format's composite. A **Paste in order** composite stores only the sources that are on as its paste definitions, so other applications see the surface as it is; the full list with the switched-off ones is kept beside it the same way as for **Lowest** and **Highest**. Other applications do not show a switched-off source, and if the paste list is changed in another application, Open CAD Studio forgets which sources were off. Before this version, Open CAD Studio read a switched-off **Lowest** or **Highest** source as on.
- Two very detailed surfaces (a few hundred thousand triangles each) take a minute or more, with the program waiting, and again each time a source changes. A surface made from strings alone fills in the gaps around them with long triangles, and those take much of that time: give the sources an outer boundary.
