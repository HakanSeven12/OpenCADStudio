# OpenCADStudio - Unreleased (2026-12-06 to Present)

> **Summary:** Nothing yet.

### 🚀 New Features

* **Images:** JPEG 2000 (`.jp2`) rasters can be attached (IMAGE, drag and drop) and embedded (IMAGEEMBED, stored as PNG). A GeoJP2's own georeference is used for placement, ahead of a `.j2w` world file, and a PixelIsPoint GeoJP2 is no longer placed half a pixel off. The decoder is pure Rust; its peak memory is billed against the decode budget, so an image too large for it is refused with a message.

* **MCP & Automation:** `list_objects(class)` / `get_object(handle)` read ops over the Civil 3D dictionary families — point groups (name, membership, query, draw order, overrides), grading criteria and their criteria sets, grading groups, point styles and label styles — answering from the decoded records with the civil skip-semantics (an unknown class lists empty, a wrong handle misses by name); no synthetic scene entities.
* **MCP & Automation:** `OpenCADStudio --mcp --headless` (or `OCS_MCP_HEADLESS=1`, also with `--http`) needs no display: when no editor runs, `ocs_sessions` starts a session without a window, which answers requests as the editor does — a long operation (opening a large drawing) replies `accepted` while polls and `ocs_sessions` are still answered, so a second MCP server attaches to it instead of starting another, empty one. `--read-only` makes it read-only, plugins are served between requests, tools that need the window answer `gui_required` (off-screen captures work), and it ends after 30 minutes without a request (#4457).

### ⚡ Performance

* **Opening drawings with large xrefs:** the window no longer stalls for seconds once the drawing appears. The sheets an open prepares in the background ran their parallel work on the thread pool the UI thread uses, and that pool takes work from outside it only once its own is done, so the first frame waited for the background preparation to build every block definition (2.2 s gathering the glyphs of a 271-wire sheet). Background tasks and the file-open loader now run their parallel work on a pool of their own: a project drawing with ~20 xrefs, two of them cadastral maps, held the window for ~6 s after opening and now for ~4.5 s, with its first frame built in ~0.9 s instead of ~2.4 s.
* **Save:** saving a drawing with large resolved xrefs (cadastral maps) no longer freezes the editor for seconds: dropping the xrefs' merged content from the save copy removed one entity at a time, and each removal swept every object of the drawing, so the cost grew with entities × objects (a drawing with two cadastral xrefs froze the editor for ~15 s on every save, now for about half a second). The saved file is unchanged.
