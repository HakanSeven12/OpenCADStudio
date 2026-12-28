# Module layers

The crate's top-level modules are arranged in layers. Code may use modules in its own layer or in lower layers. A reference from a lower layer to a higher one is an *upward dependency*: it ties code that many things rely on to code that changes often, and makes both harder to change or test on their own.

Where the layers are going (crates, and the order of the work) is in [`TARGET.md`](TARGET.md).

`scripts/arch_check.py` measures upward dependencies. CI runs it on every pull request and every push to main and reports what the change adds or removes. **A change that adds an upward dependency fails the `architecture` job.** The ones that exist today are not counted against a change; they are removed over time, and a change that removes one says so in the report.

## The layers

| Layer | Modules | What lives here |
| --- | --- | --- |
| 0 foundations | `par`, `perf`, `sys`, `sysinfo`, `i18n`, `config`, `network`, `schema_validation`, `xml_depth`, `wildcard`, `paths`, `icon_assets`, `text_match` | Helpers with no knowledge of CAD or of the app |
| 1 drawing model | `entities`, `display`, `text`, `parametric`, `filter`, `calc`, `catalog`, `media` | Entities and their geometry behaviour |
| 2 files and rendering | `io`, `scene`, `snap`, `gpu_backend`, `ifc_plan` | Reading and writing files; turning the model into pictures |
| 3 tool contract and output | `command`, `plugin_catalog`, `output`, `loader` | What a command or an add-on package is; drawing output through the renderer (plot, print, PDF, SVG and DWF export); opening a drawing into the scene |
| 4 tools | `modules`, `entity_creation` | The commands and ribbon tabs themselves |
| 5 presentation | `ui`, `input` | Windows, widgets, input handling |
| 6 app shell | `app`, `plugin`, `mcp`, `mcp_http`, `mcp_intent`, `mcp_ops`, `rest`, `cli`, `discussions`, `patreon`, `videos`, `model_tests`, `io_tests`, `scene_tests`, `commands_tests`, `ui_tests` | The application and its front doors; the tests of the drawing model and of the file code that need the scene, the scene tests that drive commands or tools, the command tests that need the whole registry, and the UI tests that drive the application |

The rule of thumb: code that many things depend on sits low and changes rarely; code that changes often sits high, and nothing depends on it.

## Crates

Each workspace crate has a layer too. A crate may depend on the crates of a lower layer. It may depend on a crate of its own layer only if the pair is in `MAY_USE`. Its dev-dependencies may also use the pairs in `TEST_MAY_USE`. The root package (`OpenCADStudio`, layer 6) may depend on every crate. Cargo itself only forbids cycles, so `scripts/arch_check.py` checks the rest.

| Layer | Crates |
| --- | --- |
| 0 | `ocs_base`, `ocs_plugin_api`, `ocs_geom`, `ocs_solid`, `ocs_constraints`, `ocs_expr`, `ocs_files`, `ocs_text`, `ocs_save`, `ocs_survey`, `ocs_tin`, `ocs_corridor`, `ocs_cloud_align`, `step-export`, `dwg-thumbnailer`, `rfd_android` |
| 1 | `ocs_model` |
| 2 | `ocs_ifc`, `ocs_io`, `ocs_session`, `ocs_render` |
| 3 | `ocs_commands` |
| 5 | `ocs_ui` |
| 6 | `ocs_prefs`, `ocs_web_worker`, `dwg-thumbnailer-win`, `ocs_mcp`, `ocs-android` |

The crates [`TARGET.md`](TARGET.md) plans are in `CRATES`; the others are in `OTHER_CRATES`. The same-layer pairs allowed are:

- `ocs_render` uses `ocs_session`: rendering reads a session.
- `ocs_io` uses `ocs_session`: source import reuses its document-only owned-object copy kernel to remap instance clip graphs. The session remains independent of file IO, rendering, commands and UI.
- `ocs_io` uses `ocs_ifc`: it re-exports the headless IFC plan adapter as `ifc_plan` and builds IFC XREFs on it.
- `ocs_base` and `ocs_text` use `ocs_files`: the settings folder, the allowed servers and the HTTP client, without the window toolkit that `ocs_base` brings.
- `ocs_base` uses `ocs_plugin_api`: the base sets the language of the plugin processes.
- `ocs_base` uses `rfd_android`: on Android it stands in for `rfd`, which has no backend there.
- `ocs_solid` uses `ocs_geom`: solids are built on the geometry crate.
- In tests only, `ocs_render` uses `ocs_io`: the renderer's tests save and reopen drawings.

The module check also runs inside the `src/` of each crate in `CRATES`. There a module that `LAYERS` does not name is in the crate's layer.

## Exceptions and choices

- **The message type is `ui`'s.** iced views return the application's message, so `Message` and the data its variants carry live in `ui::message` and `ui::messages`; `app` handles them. `ALLOWED` in `scripts/arch_check.py` is empty.
- **`scene` must not use `io`**, although both are layer 2. Rendering should not depend on file formats; the two would otherwise grow into a cycle. The libraries both of them read (linetypes, patterns, plot styles, paper sizes, visual styles, coordinate systems) are in `catalog` (layer 1), which both of them use.
- **`network`, `schema_validation`, `xml_depth` and `gpu_backend` sit low** because they depend on almost nothing: `network` is a shared HTTP agent, `schema_validation` a small validator, `xml_depth` the nesting check the XML readers in `io`, `scene` and `ui` run before parsing, and `gpu_backend` depends only on `sys` and `config`.
- **`plugin` is part of the app shell.** The plugin host drives the application (`app::plugin_host`) and merges plugin tabs with the core ones, so it sits with `app`; what a plugin may call is `ocs_plugin_api`.
- **`entity_creation` sits with the tools.** It builds entities from the creation contracts MCP and the automation API send, with the commands' own builders; only the front doors use it.
- **`snap` sits with `scene`.** Object snap runs on the wires the scene tessellates and on screen positions; nothing in the drawing model uses it.
- **`sys` stays a foundation module** even though it holds platform glue for the web build. Its calls into `io` and `scene` are reported as upward dependencies until they are restructured.

## What counts

- A file that refers to a higher module counts once for that pair, however many references it has. A crate dependency counts once, as its `Cargo.toml`, with the line of the dependency.
- The crate dependencies are read with `cargo metadata --no-deps`, so the check needs cargo.
- Test code is skipped: files named `tests.rs`, `test_support.rs` or `*_tests.rs`, files under a `tests/` or `*_tests/` folder, `#[cfg(test)] mod` blocks, and files declared with `#[cfg(test)] mod name;`.
- Comments and the contents of strings are ignored.
- Only `crate::` paths are read. A `super::` path that climbs out of a top-level module is not seen.
- `readiness` (below) reads more: items in the crate root (`src/lib.rs`), `super::` paths that climb out of a top-level module, and the macros `src/` exports. It counts each use that keeps a planned crate from building alone, test code apart, and makes no exceptions from `ALLOWED`. It never fails a change.

## Running it

```sh
python3 scripts/arch_check.py report            # counts for this checkout
python3 scripts/arch_check.py diff ../other     # added and removed, compared with another checkout
python3 scripts/arch_check.py readiness         # what blocks each crate planned in TARGET.md
python3 scripts/test_arch_check.py              # the tool's own tests
```

Add `--markdown` to any command for a table or list ready to paste.

## When a pull request adds one

The job fails and lists each new reference with its file and line. Some ways to resolve it, roughly in order of preference:

1. **Move the item down.** If a lower module needs a type or function that does not depend on anything high, move it to the lower module and re-export it from its old home, so existing callers do not change.
2. **Pass it in.** If lower code needs a value the app owns (a setting, a callback), let the caller supply it instead of reaching up for it.
3. **Change the layer.** If a module is in the wrong layer, change `LAYERS` in `scripts/arch_check.py` in the same pull request and say why in the description.
4. **Allow it.** If the dependency is by design, add the items to `ALLOWED` in `scripts/arch_check.py` in the same pull request and say why in the description.

For a crate dependency, the same choices apply: move the code to a lower crate, or pass it in. To change a crate's layer or allow a same-layer pair, change `CRATES`, `OTHER_CRATES` or `MAY_USE` in the same pull request, update the crate table above, and say why in the description.

New top-level modules and new workspace crates need a layer. The report lists any module or crate that has none, and the `architecture` job fails until it has one.
