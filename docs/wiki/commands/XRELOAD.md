---
summary: Reloads all external references of the current drawing from their files.
related: XREF, XATTACH, EXTERNALREFERENCES
---

## Usage
1. Run `XRELOAD`. Every reference, including unloaded ones, is read again, and the command line reports the result for each.

## Notes
- Relative paths are resolved from the drawing's folder. In the desktop app, save a new drawing first; otherwise you see `XREF  Save the drawing first to resolve relative XREF paths.`
- In the web app, drop an updated reference file (including IFC) with the matching filename on the page first. `XRELOAD` reads the files supplied in the current browser session.
- The reload can be undone.
- In the desktop app, use `-XREF` with the **Reload** option or the External References palette to reload only some references.
