# OpenCADStudio - Unreleased (2026-12-06 to Present)

> **Summary:** Nothing yet.

### 🚀 New Features

* **MCP & Automation:** `list_objects(class)` / `get_object(handle)` read ops over the Civil 3D dictionary families — point groups (name, membership, query, draw order, overrides), grading criteria and their criteria sets, grading groups, point styles and label styles — answering from the decoded records with the civil skip-semantics (an unknown class lists empty, a wrong handle misses by name); no synthetic scene entities.
* **MCP & Automation:** `OpenCADStudio --mcp --headless` (or `OCS_MCP_HEADLESS=1`, also with `--http`) needs no display: when no editor runs, `ocs_sessions` starts a session without a window, which answers requests as the editor does — a long operation (opening a large drawing) replies `accepted` while polls and `ocs_sessions` are still answered, so a second MCP server attaches to it instead of starting another, empty one. `--read-only` makes it read-only, plugins are served between requests, tools that need the window answer `gui_required` (off-screen captures work), and it ends after 30 minutes without a request (#4457).
