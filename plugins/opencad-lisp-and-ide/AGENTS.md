# AI Agent Guidelines — OpenCAD LISP & IDE Plugin

This file defines the mandatory engineering standards for AI agents modifying `plugins/opencad-lisp-and-ide/` (including `crates/lisp-core`, `crates/lisp-cad`, `src/`, `locales/`, and `scripts/`).

---

## 1. Adhere to CAD Industry Standards

- **Standard CAD LISP & Visual LISP parity:** Any implementation of standard CAD LISP functions (`entget`, `entmod`, `entmake`, `entmakex`, `entnext`, `ssget`, `tblsearch`, `dictsearch`, `getpoint`, `initget`, `trans`, `command`, DXF group codes, etc.) and Visual LISP extensions (`vl-*`, `vlax-*`, `vla-*`) MUST follow established CAD industry semantics and expectations:
  - Angles in DXF / entity data and math functions are in **radians** unless a function explicitly specifies degrees.
  - Honor `nil` vs `T`, empty list `'()` equivalence to `nil`, case-insensitive symbol and alist key matching, 2D/3D point conventions, and WCS/UCS/OCS transforms.
  - Respect undo grouping, interactive cancellation (`Esc`/Cancel), and per-tab namespace isolation.
- **Keep host & plugin terminology clean:** Use "OpenCAD LISP", "Visual LISP", and "OpenCAD Studio" in code, comments, UI copy, and docs—avoid third-party vendor or proprietary CAD product names (keep only standard technical LISP/DXF identifiers such as `vlax-get-acad-object` or `acad_strlsort` where required for compatibility).

---

## 2. Naming Rule: `oc-` Prefix for Non-Standard Functions

- Every new built-in function that is **not** part of standard CAD LISP or Visual LISP (`vl-*` / `vlax-*` / `vla-*`) **MUST begin with `oc-`** (for example: `oc-dialog`, `oc-slider`, `oc-dcl->lisp`).
- Do **not** introduce unprefixed custom builtins or alternative prefixes (such as `ocs-` or `cad:`) for new extensions.

---

## 3. Do Not Add Redundant Built-in Functions

- **Avoid unnecessary helper builtins:** Do **not** add a new `oc-*` (or other) built-in function when the same task can already be accomplished cleanly in a few lines of standard CAD LISP using existing primitives.
- Reserve new `oc-*` builtins strictly for capabilities that genuinely require host/UI/platform integration or cannot be expressed cleanly or performantly in standard LISP (e.g., native declarative dialogs/panels, host batch operations, or one-time DCL translation).
- Before adding any new builtin, ask: *"Would a seasoned CAD LISP programmer expect this to be a built-in, or just write 3–5 lines of standard LISP?"* If the latter, do not add the builtin.

---

## 4. Pure Association-List (`alist`) API Design for `oc-*`

- All `oc-*` options, declarative control definitions, and live UI property updates MUST use clean, consistent LISP association lists (`'((key . value) ...)`), e.g.:
  - Options: `'((default . 50.0) (min . 0.0) (max . 100.0) (step . 5.0))`
  - Live updates: `(list (cons "eb_height" '((enabled . nil) (visible . T) (value . 250.0))))`
- Never leak internal host wire encodings (such as `"id:enabled"` colon suffixes) or raw embedded HTML/XML strings into the LISP surface when a structured alist works cleanly.
- Anywhere an optional options alist is accepted, also accept `'()` (`nil`) as an empty alist.

---

## 5. Mandatory Pre-Commit Veteran CAD LISP Audit

Before committing any change, **audit every line of added or modified Rust and LISP code from the perspective of a veteran CAD LISP programmer**:

1. **Real-world LISP idioms & edge cases:**
   - Check how existing real-world CAD LISP routines actually call the function (quoted vs evaluated arguments, `nil`/empty lists, nested `oc-fields`/`oc-row` layouts, multiline strings, optional arguments omitted or passed as `nil`, integer vs real numeric promotion).
   - Verify callbacks and interactive commands never swallow errors silently—surface actionable diagnostics to the command line and OCIDE console.
   - Confirm modal dialogs cannot be accidentally cancelled by stray canvas/keyboard input and cannot be left stranded if a command exits.
2. **No bloat or workarounds:**
   - Verify no redundant wrapper functions were added where standard LISP already suffices.
   - Verify every non-standard builtin starts with `oc-` and follows the pure-alist convention.
3. **Documentation, i18n, and Host API parity:**
   - Document every new builtin in `src/ide/api_docs.rs` with accurate signatures and pure-alist snippets.
   - Keep `locales/en-US/opencad_lisp.ftl` and `locales/es-ES/opencad_lisp.ftl` in full parity.
   - Keep `plugin.toml` `api_version` matched to `crates/ocs_plugin_api/src/manifest.rs` (`API_VERSION`), and verify cross-crate wire compatibility whenever `ui_types.rs` changes.
4. **Clean verification before commit:**
   - Zero new compiler warnings in touched files.
   - All plugin tests passing:
     ```sh
     cargo test --locked -p lisp-cad --lib -- --test-threads=1
     cargo test --locked -p opencad-lisp-and-ide --features ide-gui --lib -- --test-threads=1
     cargo check --locked --bin opencad_lisp_ide --features ide-gui
     ```
