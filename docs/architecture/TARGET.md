# Where the structure is going

The root package holds almost all of the code (about 1.16 million lines of Rust, 93 % of the workspace). It builds as one crate, so every change recompiles all of it, all tests link into one binary, and the central files are where parallel pull requests collide. The goal is a set of crates that follow the layers in [`RULES.md`](RULES.md), each one buildable and testable without the ones above it.

This page is the plan. [`RULES.md`](RULES.md) is the rule that holds today; CI enforces it (the `architecture` job).

## The crates

| Crate | Layer | What it holds |
| --- | --- | --- |
| `ocs_base` | 0 | `par`, `perf`, `i18n`, `config`, `network`, `wildcard`, `xml_depth`, `schema_validation`, `sys`, `sysinfo`, `paths`, `icon_assets`, `text_match` |
| `ocs_geom`, `ocs_solid`, `ocs_constraints` | 0–1 | as today |
| `ocs_model` | 1 | `entities`, `display`, `text`, `parametric`, `filter`, `calc`, `catalog`, `media`: the drawing model and its behaviour, what it draws as and the libraries and files it reads, with no GUI or GPU types |
| `ocs_io` | 2 | file formats; depends on the model, not on rendering |
| `ocs_session` | 2 | one open drawing being edited: the document, selection, undo, visibility and isolation, and the document operations (copy and paste, block definitions) that `Scene` and `app` hold today |
| `ocs_render` | 2 | tessellation, the render caches and the GPU pipeline; reads a session, never edits it |
| `ocs_commands` | 3–4 | the command contract and the commands, working on a session through an edit context rather than on the app, so the GUI, MCP, REST and batch runs share one path |
| `ocs_ui` | 5 | widgets, ribbon, windows |
| `opencadstudio` | 6 | the application shell, the plugin host and the front doors (`mcp`, `rest`, `cli`) |

`CRATES` in `scripts/arch_check.py` holds this table as data. A crate's tests may also use the same-layer crates in `TEST_MAY_USE`, as dev-dependencies that make no cycle: the renderer's tests save and reopen drawings through `ocs_io`, which never uses the renderer. A module the table does not name is in the crate of its layer. Layer 2 has three crates: `io` and `ifc_plan` are in `ocs_io`, `scene`, `gpu_backend` and `snap` in `ocs_render`, and `catalog` is in none yet. `python3 scripts/arch_check.py readiness` lists what keeps each crate from building alone, and the [Code Health](https://github.com/HakanSeven12/OpenCADStudio/wiki/Code-Health) page shows it for each release.

## The order

Each step builds, passes the tests and lands on `main` on its own. A step that moves code changes no behaviour, keeps history (`git mv`) and re-exports the moved items from their old path so callers need not change in the same commit.

1. **No new upward dependency.** Done: the `architecture` job fails a change that adds one, or that adds a module without a layer.
2. **Remove the upward dependencies.** Done: no module uses one above it, and `scene` no longer uses `io`. The views take the message payloads, state and preferences they show from `ui` (`ui::messages`, `ui::prefs`, their own windows); the application re-exports them. The node library moved to `modules::node_graph`, the application keeping only the host nodes. `python3 scripts/arch_check.py readiness` lists, per planned crate, what still keeps it from building alone, test code included.
3. **Process-wide state into the session.** About 180 mutable statics (atomics, mutexes, `OnceLock`) and 66 `thread_local!` blocks hold per-session state today, such as a command's last-used values. A switch that is process-wide forces tests that touch it to run serially. They move into the session or the app state they belong to.
4. **System variables from one table**: name, type, default, where the value is kept (drawing header or user profile), how it is read and set. `SETVAR`, the name lists, the settings file and the command reference are then derived from it instead of being edited in several files. Started: `entities::header_vars` holds the header variables (name, kind, field, limits), `app::sysvars` the ones kept in the application's settings (`APP_VARS`) and those with a handler of their own (`COMMAND_VARS`); SETVAR looks a name up in them and lists them. Left: the variables SETVAR still answers in its own cases (`app::sysvars::OTHER_NAMES`), and deriving the settings file and the command reference.
5. **Split the crates bottom up**: `ocs_base` (done: `crates/ocs_base`), `ocs_model` (done: `crates/ocs_model`), `ocs_io` (done: `crates/ocs_io`), `ocs_render` (done: `crates/ocs_render`, with the scene; the scene's tests that drive commands or tools sit in `src/scene_tests`). The application's tests depend on `ocs_base` with its `test-isolation` feature, which keeps them off the user's settings folder, system language and clipboard the way `cfg(test)` does inside the crate, and on `ocs_model`, `ocs_io` and `ocs_render` with their `test-hooks` features, which build in the counters, locks, fixtures and test helpers they share. What sits above the file code moved out of it first: the exports that draw through the scene (`output`), opening a drawing into the scene (`loader`), and the dimension blocks a save bakes (a registration the scene submits). The application's build details reach the file code's reports as an `ocs_base::BuildInfo` it passes in. A method on a type of a split-out crate lives in that crate; behaviour that needs a higher layer (a GPU vertex layout, say) is a free function up there. The health report measures the split-out crates' sources with `src/`.
6. **Split `Scene`** into session, view state (camera, panes), render caches and previews; then `ocs_session` and `ocs_render`. Started: 209 of Scene's 222 fields sit in seventeen structs it holds: `caches` (RenderCaches), `tessellation` (Tessellation), `epochs`, `models` (EntityModels), `view_state`, `display_settings`, `previews`, `highlights`, `selection_set`, `visibility`, `parametrics`, `content_hints`, `raster_refresh`, `table_edit`, `block_edit`, `annotation_edits` and `layout_setup`. The session's core is `crates/ocs_session`'s `Session` (the document, the current layout, the entered viewport, the layer-table flag, the selection set, undo recording, the parametric constraint sets, the named parameters, and `visibility`: isolation, LAYWALK, reference-only designations, block visibility states and REFEDIT), which Scene holds as `session` (`scene.session.document`). The parametric constraint data, the named parameters and the reference-only set are session modules; the scene keeps the constraint glyphs and the Scene methods that keep the session in step with the drawing. Next into the session: the document operations (copy and paste, block definitions) that sit on Scene and app today. Left on Scene besides: a few per-drawing memos (`block_visibility_edits`, `annotation_affects_wires`, the SDF text, hatch host, plot style, centre-line source and background image caches).
7. **The command layer:**
   - a registry in place of the name match. Started: a command started by its name alone registers a `crate::command::CommandStart` next to its type (or, for a fixed prompt, next to the code that handles its answer), and the application starts any registered one in one place;
   - a small `CadCommand` core with optional capability traits in place of one trait with 168 methods;
   - `CmdResult` split into document edits and requests to the GUI.
8. **Split `app` and `Message` by feature**: each feature owns its state, its messages (`Message::Layers(layers::Msg)`) and its view. Then `ocs_ui`. Started: about 600 of Message's variants sit in an enum in the view that sends them (`Message::Wblock(WblockMsg::Apply)`), and 25 features handle theirs in `src/app/update/<feature>.rs` (`update_<feature>`) rather than in `update_inner`'s match. `Message` itself is `ui::message::Message` (re-exported as `app::Message`), and every type its variants carry is at the `ui` layer or below (`ui::messages`), so `ui` uses nothing from `app` and `ALLOWED` is empty. Left for `ocs_ui`: the `impl` blocks `app` writes for those types move with them or become free functions, `ui`'s tests that drive the application move to `app`, and `loader` and `output` join a crate below it.

Large files are split by the step that touches them, not in a separate pass.

## For contributors

- Small upward-dependency removals (one pair, one file) are welcome as pull requests. Say in the description which pair it removes.
- Moving whole folders or splitting crates is done in a quiet window and announced first, because it touches every open pull request.
- The file formats (DWG/DXF structure, the codec) and the plugin API's wire format are not changed by any of these steps.
