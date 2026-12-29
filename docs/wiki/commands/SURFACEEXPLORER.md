---
summary: A panel listing every surface of the drawing with what each is made of (a composite's sources in order, a difference surface's two surfaces), its triangles, area and levels, and whether a composite is up to date. A composite's sources can be reordered, added, removed and switched off from it.
related: CREATECOMPOSITESURFACE, CREATESURFACE, SURFACEINTERSECT, SURFACETIE
---

## Usage
`SURFACEEXPLORER` opens the **Surface Explorer** panel (also on the Home tab of the Civil workspace, Palettes panel, and on the View list of panels). It docks like the other panels and shows the drawing in front: switch drawing tabs and it follows.

Every surface of the drawing is listed by name. Under each composite are its sources in order, the first one at the top; a composite made from another composite shows that one's sources under it in turn. Under a difference (volume) surface are its **Base** and **Comparison** surfaces. A source deleted since the composite was last made shows as *(deleted)*.

Each row shows:
- the name, and what the surface is: *TIN surface*, *Grid surface*, *Difference surface* or *Composite* with its method;
- the triangles, the plan area, the lowest and the highest level;
- on a composite, its status: *Up to date*, *Out of date* with the reason, or *Not checked in this session* (see `CREATECOMPOSITESURFACE`).

The list is made again when the drawing changes, and only the surfaces that changed are counted again, so it stays quick with many surfaces.

## Changing a composite
Click a source to select it, then:

| Control | What it does |
|---|---|
| **Move Up**, **Move Down** (or **Ctrl+Up**, **Ctrl+Down**) | Moves the source one place in its composite. |
| **Remove** | Takes the source out of its composite (a composite keeps at least one). |
| The tick beside a source | Switches the source off, or on again. A switched-off source stays in the list, marked *(off)*, and the composite is made without it. At least one source stays on. |
| The surface list and **Add** | Adds that surface at the end of the selected composite (or of the composite the selected source belongs to). |
| **Edit** | Opens the composite in the `CREATECOMPOSITESURFACE` palette. |

**Up** and **Down** move through the rows once one is clicked.

Each change makes the composite again and is one `UNDO` step. It is run as a `CREATECOMPOSITESURFACE EDIT` line, so the command history shows it and a script can do the same.

## Right-click
Right-click a row for **Zoom to**, **Select**, **Rebuild** (a composite: make it again from its sources as they are), **Properties** (selects it and opens the Properties panel) and **Edit Composite Surface...** (a composite).

## Notes
- The panel only reads the drawing; the numbers are worked out when shown and are not stored.
- How a switched-off source is kept in the drawing is described under `CREATECOMPOSITESURFACE`.
