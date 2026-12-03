# OpenCAD LISP Runner & OCIDE Editor Plugin

> [!WARNING]
> **Status: Extreme Alpha / Active Development**  
> This project is in an early experimental stage and under active development. APIs, internal structures, and features are subject to rapid change. Expect rough edges and ongoing improvements.

A complete OpenCAD LISP scripting, interactive command runner, and integrated development environment (OCIDE) for **OpenCAD Studio**.

Built with Rust and [Iced](https://github.com/iced-rs/iced), this plugin enables loading, running, and debugging OpenCAD LISP routines and scripts directly inside OpenCAD Studio with zero custom modifications required to the CAD engine.

---

## Features

- **Integrated OCIDE Editor**: A full-featured native GUI development environment tailored for OpenCAD LISP:
  - Tabbed editor buffers with syntax highlighting and line numbers.
  - S-expression bracket matching, structural auto-indent, and smart Enter.
  - Classic LISP formatting conventions and symbol casing normalization.
  - In-editor Find & Replace bar (`Ctrl+F`).
  - Interactive REPL console with command history navigation.
- **Visual S-Expression Debugger**:
  - Breakpoint toggling on expressions or lines (`F9`).
  - Expression stepping: Step Over (`F10`), Step Into (`F11`), and Step Out (`Shift+F11`).
  - Live call stack frame inspection.
  - Real-time watch window (`Shift+F9`) and variable inspection.
  - Non-blocking keepalive heartbeat that maintains host connection during paused debugging.
- **Top-Level CAD Command Registration**:
  - Functions defined with `(defun c:NAME () ...)` are immediately registered and executable from the CAD command bar without any special prefix.
- **CAD Canvas Integration**:
  - Interactive point picking (`(getpoint)` / `(getdist)` / `(getangle)`) with real-time rubber-band feedback, plus transient graphics (`(grdraw)`, `(grvecs)`, `(grread)`, `(grclear)`, `(grtext)`, `(redraw)`) and analytic snapping (`(osnap)`).
  - Entity creation (`(entmake)`, `(entmakex)`), inspection (`(entget)` with standard radian angles and per-vertex `LWPOLYLINE` bulges), iteration (`(entnext)`), and updating (`(entmod)`).
  - Selection set handling (`(ssget)`, `(sslength)`, `(ssname)`, `(ssnamex)`, `(sssetfirst)`, `(ssgetfirst)`).
  - Symbol tables & dictionaries (`(tblsearch)`, `(tblnext)`, `(tblobjname)`, `(namedobjdict)`, `(dictsearch)`, `(dictadd)`, `(dictnext)`, `(dictremove)`, `(dictrename)`, plus `DICTIONARY`/`XRECORD` objects).
  - Coordinate transforms, units, & text measurement (`(trans)` WCS/UCS/OCS, `(cvunit)`, `(textbox)`, `(menucmd)` DIESEL `edtime`).
  - ActiveX object model & analytic curves (`(vlax-get-acad-object)`, `Document`/`ModelSpace`/`Layers`/`Blocks`/`Layouts`, `(vlax-for)`, `vla-*` methods including `vla-transformby` + `(vlax-tmatrix)`, lifecycle predicates, and analytic `vlax-curve-*` on `LINE`/`ARC`/`CIRCLE`/bulged `LWPOLYLINE`).
  - Cross-platform emulated registry (`(vl-registry-read)`, `(vl-registry-write)`, `(vl-registry-delete)`, `(vl-registry-descendents)`) persisted to portable JSON without touching the OS registry, plus file/string utilities (`(getfiled)`, `(vl-mkdir)`, `(vl-file-directory-p)`, `(vl-filename-mktemp)`, `(vl-string-position)`, `(vl-string-elt)`, `(vl-string-mismatch)`, `(snvalid)`, `(acad_strlsort)`, `(vl-list*)`, `(vl-list-length)`).
- **Dynamic GUI Panels & Dialogs**:
  - Custom sidebar panels via `(oc-panel-register ...)` and `(oc-panel-get ...)`.
  - Native dialog prompts (`(oc-dialog ...)`).
  - DCL files without a translation step: `(load_dialog)`, `(new_dialog)`, `(action_tile)`, `(start_dialog)`, lists and images. Slide pictures and setting the focus are not supported.
- **Dual Mode Execution**:
  - Run embedded inside OpenCAD Studio via the ribbon button or typing `OCIDE`.
  - Run standalone (`cargo run --bin opencad_lisp_ide --features ide-gui`) to edit and inspect OpenCAD LISP routines independently.
- **Native Declarative UI (`oc-*`) & One-Time DCL Translator**:
  - Full suite of native modal dialog (`oc-dialog`, `oc-dialog-show`) and dockable panel (`oc-panel-register`, `oc-panel-update`) controls using pure association-list options: `oc-text`, `oc-number`, `oc-password`, `oc-checkbox`, `oc-choice`, `oc-radio`, `oc-listbox` (single & multi-select with double-click), `oc-slider`, `oc-color`, `oc-file`, `oc-folder`, `oc-date`, `oc-table`, `oc-fields`, `oc-button`, `oc-info`, `oc-label`, `oc-styled-text`, `oc-svg`, and `oc-svg-button` (file or declarative LISP shapes), plus live property-alist updates (`enabled`, `visible`, `selected`, `options`, `value`), in-place `ReplaceDialog`, and `'((validate . T))` submit validation.
  - Built-in one-time DCL-to-OpenCAD LISP translator available via OCIDE (`File → Import DCL as Dialog...` / `Import DCL as Panel...`), LISP `(oc-dcl->lisp path [options])`, and CLI (`opencad_lisp_ide --translate-dcl file.dcl --mode dialog|panel -o out.lsp`).

---

## Architecture

This plugin bundles the native Rust LISP engine directly under `crates/`:
- **`crates/lisp-core/`**: Lexer, parser, evaluator, core LISP builtins, and `vl-*` string/list/file extensions.
- **`crates/lisp-cad/`**: `CadBridge` trait, DXF/ActiveX/curve/dictionary/emulated-registry builtins, `oc-*` UI controls, and the pure-Rust DCL parser, dialog functions and translator (`dcl/`).
- **`src/rust_lisp.rs`**: Implements the `CadBridge` trait against OpenCAD Studio's V4 host IPC.
- **`src/ide/`**: Contains the full Iced-based OCIDE interface, LSP/RPC server, and debugging coordinator.
- **`src/lib.rs`**: Exposes the OpenCAD Studio V4 C-ABI plugin entry points (`on_load`, `dispatch`, `on_notification`).

---

## Building & Installation

### Prerequisites
- Rust 1.80+ (edition 2021)
- OpenCAD Studio (v4 plugin API compatible)

### Build (Release)
```bash
cargo build --release --lib
cargo build --release --bin opencad_lisp_ide --features ide-gui
```

This compiles:
- `target/release/opencad_lisp.dll` (or `.so` / `.dylib`): The OpenCAD Studio plugin library.
- `target/release/opencad_lisp_ide.exe`: The standalone OCIDE IDE application.

### Installation in OpenCAD Studio
Copy `plugin.toml` and the compiled library into your OpenCAD Studio user plugins folder:
- **Windows**:
  - Copy `plugin.toml` &rarr; `%APPDATA%\OpenCADStudio\plugins\opencad.lisp_and_ide\plugin.toml`
  - Copy `target\release\opencad_lisp.dll` &rarr; `%APPDATA%\OpenCADStudio\plugins\opencad.lisp_and_ide\opencad.lisp_and_ide.dll`
- **Linux**:
  - Copy `plugin.toml` &rarr; `~/.config/OpenCADStudio/plugins/opencad.lisp_and_ide/plugin.toml`
  - Copy `target/release/libopencad_lisp.so` &rarr; `~/.config/OpenCADStudio/plugins/opencad.lisp_and_ide/opencad.lisp_and_ide.so`

---

## Quick Start in OpenCAD LISP

Save your `.lsp` routines in your scripts directory (e.g. `%APPDATA%\OpenCADStudio\scripts\` on Windows):

```lisp
;; Define a custom command: DRAW_BOX
(defun c:draw_box (/ pt1 pt2)
  (princ "\n=== Draw Box Routine ===")
  (setq pt1 (getpoint "\nSpecify first corner: "))
  (setq pt2 (getpoint pt1 "\nSpecify opposite corner: "))
  (if (and pt1 pt2)
    (progn
      ;; Draw 4 border lines
      (command "_.LINE" pt1 (list (car pt2) (cadr pt1) 0.0) "")
      (command "_.LINE" (list (car pt2) (cadr pt1) 0.0) pt2 "")
      (command "_.LINE" pt2 (list (car pt1) (cadr pt2) 0.0) "")
      (command "_.LINE" (list (car pt1) (cadr pt2) 0.0) pt1 "")
      (princ "\nBox created successfully!")
    )
  )
  (princ)
)
```

Type `DRAW_BOX` in the OpenCAD Studio console to run it, or open `OCIDE` to set breakpoints and step through execution!

---

## Testing

Run the full automated test suite (90 unit and integration tests):
```bash
cargo test --lib
```

---

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for pull request guidelines, repository boundaries, CAD conventions, and testing expectations. AI coding tools should also follow [AGENTS.md](AGENTS.md).

---

## License

GNU General Public License v3.0 (GPL-3.0-only).
