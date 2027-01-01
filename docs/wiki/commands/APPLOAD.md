---
summary: Loads LISP files, or opens the Plugin Manager when the LISP plugin is not there.
related: PLUGINMANAGER, CUI
web: Not available in the web app; it shows a notice with a link to download the desktop app.
---

Without the plugin **OpenCAD LISP & IDE**, `APPLOAD` runs [`PLUGINMANAGER`](PLUGINMANAGER-Command). With the plugin it opens **Load/Unload Applications**, where you load a LISP file into the current drawing and keep a startup list of files that load into every drawing. See [LISP](Automation-and-Plugins#lisp).

Use `APPLOAD` to try a LISP file, or for one that is only for you. For LISP that goes with your toolbars and menus, use the [LISP page of `CUI`](CUI-Command#lisp): its files are named in the customization file, so they go along when you share it together with the LISP files. A file in both lists loads once.
