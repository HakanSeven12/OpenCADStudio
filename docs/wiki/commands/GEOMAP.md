---
summary: Shows an aerial photo or a road map behind the drawing in the current viewport.
related: GEOGRAPHICLOCATION, GEOMAPMODE
ribbon: Insert tab › Location panel
---

## Usage
1. Give the drawing a place with `GEOGRAPHICLOCATION`, or let a plugin do so.
2. Run `GEOMAP` and choose **Aerial**, **Road**, **Hybrid** or **oFf**, or use **Online Map** in the Tools menu or in the **Location** group of the **Insert** tab.

## Notes
- The map comes from a loaded plugin. Without a plugin that offers this map for the place of the drawing, the command says so; the map shows as soon as one offers it.
- The map lies behind all objects, in plan and in 3D, and becomes sharper as you zoom in. It is not an object: it cannot be selected, snapped to or counted, and `ZOOM` Extents leaves it out.
- The choice belongs to the current viewport: the Model view, or the active viewport of a layout. It is saved in the drawing as `GEOMAPMODE`; the pictures themselves are not saved.
- The map is not plotted.
