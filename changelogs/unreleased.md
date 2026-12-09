# OpenCADStudio - Unreleased (2026-12-06 to Present)

> **Summary:** Nothing yet.

### 🚀 New Features

* **Images:** JPEG 2000 (`.jp2`) rasters can be attached (IMAGE, drag and drop) and embedded (IMAGEEMBED, stored as PNG). A GeoJP2's own georeference is used for placement, ahead of a `.j2w` world file, and a PixelIsPoint GeoJP2 is no longer placed half a pixel off. The decoder is pure Rust; its peak memory is billed against the decode budget, so an image too large for it is refused with a message.

* **MCP & Automation:** `list_objects(class)` / `get_object(handle)` read ops over the Civil 3D dictionary families — point groups (name, membership, query, draw order, overrides), grading criteria and their criteria sets, grading groups, point styles and label styles — answering from the decoded records with the civil skip-semantics (an unknown class lists empty, a wrong handle misses by name); no synthetic scene entities.
* **MCP & Automation:** `OpenCADStudio --mcp --headless` (or `OCS_MCP_HEADLESS=1`, also with `--http`) needs no display: when no editor runs, `ocs_sessions` starts a session without a window, which answers requests as the editor does — a long operation (opening a large drawing) replies `accepted` while polls and `ocs_sessions` are still answered, so a second MCP server attaches to it instead of starting another, empty one. `--read-only` makes it read-only, plugins are served between requests, tools that need the window answer `gui_required` (off-screen captures work), and it ends after 30 minutes without a request (#4457).

### ⚡ Performance

* **Save:** saving a drawing with large resolved xrefs (cadastral maps) no longer freezes the editor for seconds: dropping the xrefs' merged content from the save copy removed one entity at a time, and each removal swept every object of the drawing, so the cost grew with entities × objects (a drawing with two cadastral xrefs froze the editor for ~15 s on every save, now for about half a second). The saved file is unchanged.
* **Opening and importing large drawings with text:** text no longer waits on one shared lock while the first view is tessellated on all cores: each worker keeps its own copy of the glyph atlas entries it has used and locks the atlas only to bake a new glyph, and the layer/style lookup and text styles are prepared on a thread of their own beside it. On a 180,000-object ČÚZK cadastral map the tessellation takes 0.44 s instead of 2.3 s, and opening it as DWG takes 4.8 s instead of 10.8 s.
* **DGNIMPORT:** importing a large DGN into a new drawing no longer holds the window: the drawing is built and its first view prepared off the UI thread, as an open prepares them (a 180,000-object ČÚZK cadastral map: the UI was blocked 7.4 s, now 2.1 s, most of it drawing the first frame). The new drawing opens at once; if it is edited, saved or closed before the import is built, the import opens in another new drawing. An import into the current drawing adds its objects in one batch, and more objects added than the view's wire set holds rebuild that set instead of patching it object by object (with the faster text tessellation above, the UI is blocked 4.6 s instead of 7.2 s).
