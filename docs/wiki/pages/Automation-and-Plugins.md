# Automation and Plugins

Repetitive work can be handed to the program: command scripts for sequences of commands, command-line conversion for batches of files, an automation API for other programs and AI assistants, and plugins that add new commands and panels.

## Command scripts

A script (`.scr`) is a plain text file of what you would type at the command line. Each line is one command line: a command, optionally followed by its answers separated by spaces. An empty line presses Enter. Lines starting with `;` or `#` are comments.

```
; draw a frame and save
LINE 0,0 5000,0 5000,4000 0,4000 C
ZOOM E
QSAVE
```

Run it with `SCRIPT` (`SCR`), or from the command line:

| Command line | What it does |
|---|---|
| `OpenCADStudio --script setup.scr drawing.dwg` | Opens the drawing and runs the script in the editor. |
| `OpenCADStudio --batch job.scr` | Runs the script with no window and exits; the exit code is 1 if a line failed. |
| `OpenCADStudio --each job.scr a.dwg b.dwg c.dwg` | Runs the script on each drawing in turn, with no window. What the script does not save is not saved. |

Use the `-` versions of commands (`-LAYER`, `-INSERT`, `-PLOT`) in scripts: they ask at the command line instead of opening a dialog.

## Command-line conversion

The desktop program converts drawings without showing a window:

```bash
OpenCADStudio --export input.dwg output.dxf
OpenCADStudio --export input-r12.dxf output.dwg --target-version R14
```

The output type follows the file extension; `--target-version` sets the DWG or DXF version.

## The automation API

The same editing core can be driven by other programs:

| Start with | What you get |
|---|---|
| `OpenCADStudio --serve` | A headless automation server that takes one JSON request per line, over standard input and output or a local TCP port (`--port 4242`). |
| `OpenCADStudio --http <port>` | The same API as a REST server on `http://127.0.0.1:<port>`, for ordinary HTTP clients. |
| `OpenCADStudio --mcp` | A Model Context Protocol server for AI assistants, connected to the live editor. |

Through these you can open and save drawings, read every object and property, create and change objects as one undoable step, run commands, measure, select, and take pictures of the drawing. `audit` and `save_verified` check that a save kept everything before you rely on it.

The full reference is in the repository: [automation guide](https://github.com/HakanSeven12/OpenCADStudio/blob/main/docs/automation/README.md) and [API specification](https://github.com/HakanSeven12/OpenCADStudio/blob/main/docs/automation/API-SPEC.md).

## Plugins

Plugins add commands, ribbon tabs, palettes, grips, object types and file formats. Each plugin runs in its own process, so a faulty plugin cannot take the program down with it. Plugins are available in the desktop program, not in the web app.

<img src="images/icons/ui/gear.svg" width="20" alt=""> `PLUGINMANAGER` (or `PLUGINS`) opens the Plugin Manager:

- **Installed** lists your plugins; **Enable**, **Disable** or **Uninstall** them.
- **Available plugins** lists the plugins published by the community. **Install** downloads the build for your system and installs it.

The marketplace list is curated in [`plugins/registry.json`](https://github.com/HakanSeven12/OpenCADStudio/blob/main/plugins/registry.json). Listing a plugin there is not a security review: a plugin runs its own native code, so install only plugins you trust.

A number box in a plugin's dialog, panel or table takes arithmetic (`=3/2`), but not a unit name: the plugin's label names its unit.

### LISP

The bundled OpenCAD LISP plugin loads and runs LISP routines (`.lsp` files) in the open drawing. Its commands are also on the **OpenCAD LISP** ribbon tab. It comes with the Windows installer (`.msi`), the Linux AppImage and the macOS app. On Windows you can also [make a portable copy with LISP](Installation#portable-windows-with-opencad-lisp) from the MSI without installing it.

| Command | What it does |
|---|---|
| `APPLOAD` | Opens **Load/Unload Applications**: pick a `.lsp` file to load into the current drawing, and keep a list of startup scripts that load into every drawing. `APPLOAD <path>` loads that file at once. |
| `LSP <name or path>` | Loads a script from the scripts folder by name, or any `.lsp` file by its path. |
| `LSPRUN <expression>` | Evaluates one LISP expression. An expression typed at the command line, such as `(+ 1 2)`, is evaluated too. |
| `OCIDE` | Opens the OpenCAD LISP IDE: tabbed editor, console, and a debugger with breakpoints (F9), stepping (F10, F11) and watches. |
| `LSPLIST` | Lists the commands the loaded routines define and the scripts in the scripts folder. |
| `LSPRELOAD` | Loads the scripts folder again. |
| `LSPDIR` | Shows where the scripts folder is. |
| `LSPERR` | Shows the last LISP error. |

A routine defined with `(defun c:NAME () ...)` becomes the command `NAME`: type it at the command line like any other command. In [`CUI`](CUI-Command) you can put it, or an expression such as `(load "C:/lisp/my.lsp")`, on the ribbon, a toolbar or in a menu. In a menu the command is grey until its file is loaded.

At a `getreal` or `getint` prompt the answer takes arithmetic (`=2*4`), read as at any number prompt; `getint` still wants a whole number. A keyword set with `initget` is read as typed.

When the program starts, it loads every `.lsp` file in the scripts folder that defines a function, except files whose name starts with `_`, then the files in its `autoload` folder. The scripts folder is `scripts` in the program's settings folder; `LSPDIR` prints its path.

### Python

The bundled Python plugin runs Python code against the open drawing through an `ocs` module: read and change objects, layers and blocks, all through the same checked interface as other plugins. `PY_EVAL` runs a line of Python and `PY_RUN` a script file.

`SCRIPTCOMMANDS` controls whether scripts may run program commands.

### Writing a plugin

Plugins are written in Rust against the versioned plugin API (`ocs_plugin_api`). Start from the [plugin template](https://github.com/HakanSeven12/OpenCADStudio/tree/main/docs/plugin-template) and the [example plugin](https://github.com/HakanSeven12/opencad-example-plugin), and read the [plugin architecture](https://github.com/HakanSeven12/OpenCADStudio/blob/main/docs/plugin-architecture.md). To list your plugin in the marketplace, open a pull request that adds it to `plugins/registry.json`.

## Node graph

<img src="images/icons/ui/node_graph.svg" width="20" alt=""> The node graph builds geometry and edits from connected nodes instead of commands: nodes for points, curves, transformations and drawing objects, wired together, with the result updating as inputs change. Open it from its button next to the drawing.

An object node's rows are the Properties rows of its object, and a value typed in one is read as in Properties: a length takes unit names (`2cm`), an angle is in the drawing's angle unit unless it names one (`100g`), and arithmetic works in each (`=3/2`). A typed point, such as `(2cm, 1.5, 0)`, takes lengths. The Formula node is graph math: its trigonometry is in radians and it takes no unit names.
