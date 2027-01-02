# Open CAD Studio — Plugin Architecture

**Status:** Accepted
**Author:** Open CAD Studio contributors
**Date:** June 2026

This document is the **authoritative spec** for how add-on packages integrate
with Open CAD Studio. The model follows [QGIS](https://plugins.qgis.org/)-style
extensibility: a small metadata file, a single entry point, an optional separate
engine crate, and user-installable packages from a curated index.

> Plugins are **out-of-process dynamic libraries** (`cdylib`). The host loads
> first-party packages from its application resources and third-party packages
> from the user plugins folder. Both use the generic runtime
> (`src/plugin/`, `src/app/plugin_host.rs`) and the stable contract crate
> (`crates/ocs_plugin_api`). A user package with the same id explicitly
> overrides a bundled package.

---

## Design goals

| Goal | Rationale |
|------|-----------|
| **One package, one entry point** | Manifest, ribbon tab and commands ship together in the plugin crate; no edits to the host. |
| **Stable contract** | Authors target the semver-versioned `ocs_plugin_api` crate, not `OpenCADStudio` internals. |
| **Out-of-tree by default** | Third-party plugins remain independent; selected first-party plugins may build and ship with OCS. |
| **DWG round-trip** | Domain data lives on entities as XDATA, not in an opaque side database. |
| **Engine reuse** | A headless `std`-only engine crate can run in WASM/CLI without the CAD host. |

## Non-goals

- Signature verification (installing a plugin runs native code; the user trusts
  the repos they install from). Process isolation limits the blast radius of a
  buggy or malicious plugin, but it is not a security sandbox.
- Cross-toolchain binary compatibility — see [Compatibility](#compatibility--abi).
- Sandboxed scripting (Python/Lua); replacing the `opencadcodec` entity model.

---

## Three layers

```
┌────────────────────────────────────────────────────────────────────┐
│  Layer A — Host (OpenCADStudio)                                     │
│  iced UI · Scene · Document · Undo · Command line                   │
│  Core ribbon tabs from assets/cui/main.cui (NOT plugins)           │
│  Generic plugin runtime: discovery, spawn, dispatch                │
└───────────────────────────────┬────────────────────────────────────┘
                                │ IPC over local socket (ocs_plugin_api)
┌───────────────────────────────▼────────────────────────────────────┐
│  Layer B — Plugin process  (external repo, cdylib)                  │
│  host spawns itself in runner mode · Cargo.toml · plugin.toml       │
│  PluginManifest · CadModule ribbon · BuiltinPlugin · export_plugin! │
└───────────────────────────────┬────────────────────────────────────┘
                                │ pure Rust API
┌───────────────────────────────▼────────────────────────────────────┐
│  Layer C — Domain engine crate (optional)                          │
│  hydraulics / COGO / … — `std` only, no iced/opencadcodec              │
└────────────────────────────────────────────────────────────────────┘
```

| Layer | Lives in | May depend on |
|-------|----------|---------------|
| **A — Host** | this repo: `src/`, `crates/ocs_plugin_api` runtime | everything |
| **B — Plugin** | a separate repo (cdylib), spawned by the host in runner mode | `ocs_plugin_api` + optional engine |
| **C — Engine** | the plugin's own crate or crates.io | `std` only (WASM/CLI-capable) |

**Hard rules**

1. The host (`src/plugin/`) imports no plugin code — it only knows the contract.
2. Engine crates import neither `iced`, `opencadcodec`, nor `OpenCADStudio`.
3. A plugin never edits host source; it runs entirely from its own crate.

---

## The contract crate — `ocs_plugin_api`

[`crates/ocs_plugin_api`](../crates/ocs_plugin_api) is the semver-versioned API a
plugin compiles against. Two tiers:

- **Dependency-free core** (default): `PluginManifest` / `ApiVersion` and the
  ribbon vocabulary — `CadModule`, `ToolDef`, `RibbonGroup`, `RibbonItem`,
  `IconKind`, `ModuleEvent`, `StyleKey`. Engine crates and tooling depend on this
  cheaply.
- **`host` feature** (pulls `opencadcodec`): the runtime surface — the `HostApi`
  trait, the `BuiltinPlugin` entry-point trait, the `export_plugin!` macro, and
  the out-of-process plugin runtime (`PluginProcess`, `runner`).

A plugin enables the `host` feature.

The ribbon tabs that come with OCS are read from the shipped customization file
(`assets/cui/main.cui`), where users change them in Customize; the host has no
copy of them in code (only Layout, the side toolbar, is a `CadModule` of the
host). A core tab is added to `main.cui`, not as a module: see the note at the
top of `crates/ocs_commands/src/modules/mod.rs`. A plugin's tab is still a
`CadModule`: it is added after them and is not part of the customization file.

### Compatibility from API v14

A plugin built for API v14 or later runs the runner loop in its own code: the
host's runner process loads the library and calls its C entry point
`ocs_plugin_run` (emitted by `export_plugin!`) with the socket name, and the
plugin talks to the host over IPC from there. No Rust type crosses the library
boundary, so **the plugin's compiler and codec commit no longer have to match
the host's**, and `plugin.toml` needs neither `rustc_version` nor
`acadrust_source`.

What both sides still share is the shape of the codec types they exchange.
The host passes its fingerprint of those shapes (`version_info::wire_schema`,
a hash of the embedded type registry) to the runner in `OCS_WIRE_SCHEMA`; a
plugin whose own fingerprint differs stops with a message naming both. Codec
commits that do not change those shapes, which is most of them, leave a
plugin working. Rebuild against a newer `ocs_plugin_api` when the message
says so.

A plugin that exchanges **no** codec type is not matched on the fingerprint at
all and keeps working when the codec types change; see
[Plugins free of the codec types](#plugins-free-of-the-codec-types-api-v90).

Name the fingerprint in each release's `plugin.toml` (`[opencad] wire_schema`)
and declare `repository`, and an update of the program takes the plugin along:

- The update notice says which installed plugins have a release for the new
  version and which have none yet, and then puts waiting first.
- At the first start of the new version, however it was installed, a plugin
  refused for its wire schema gets its newest matching release and is loaded
  at once. Only plugins the user approved and has not turned off.

The gates below apply to API v4 to v13 plugins only.

### Build-time ABI metadata (API v4 to v13)

For API v4 to v13 the host records two pieces of build-time metadata that
affect whether a prebuilt plugin can safely be loaded:

- `acadrust_source` — the exact git source of the `opencadcodec` crate the host was
  built against.
- `rustc_version` — the output of `rustc --version` for the compiler that built
  the host.

A plugin's `plugin.toml` declares the same values under `[opencad]`. For API v4
and later, `rustc_version` is required and the host refuses to load the plugin
unless it matches exactly — omitting it is treated as a mismatch, not skipped.
This turns the current silent runner crash into a one-line diagnosis such as:

```
Plugin built with rustc 1.96.0, host requires 1.98.0 - rebuild required
```

`acadrust_source` is also required for API v4 and later. Missing, empty, or
mismatched metadata makes the package incompatible.

### `PluginManifest`

```rust
pub struct PluginManifest {
    pub id: &'static str,              // reverse-DNS: "opencad.example"
    pub name: &'static str,
    pub version: &'static str,
    pub description: &'static str,
    pub api_version: ApiVersion,       // host ABI major; must match the host
    pub ribbon_order: i32,             // sort key among add-on tabs
    pub xdata_apps: &'static [&'static str],
    pub command_prefixes: &'static [&'static str],
}
```

### `BuiltinPlugin` — the entry point

```rust
pub trait BuiltinPlugin: Send + Sync {
    fn manifest(&self) -> &'static PluginManifest;
    fn ribbon(&self) -> Box<dyn CadModule>;            // the ribbon tab
    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool;
    fn on_load(&mut self, host: &mut dyn HostApi) {}
    fn entity_classes(&self) -> Option<&'static EntityClasses> {} // API v10
    fn on_custom_grip_event(                                           // API v11
        &mut self,
        host: &mut dyn HostApi,
        event: CustomGripEvent,
    ) -> CustomGripResponse {}
}
```

### `HostApi` — the plugin-facing runtime surface

`dispatch` receives `&mut dyn HostApi`, so a plugin never touches the host's
concrete types:

| Category | Methods |
|----------|---------|
| Document | `document()` / `document_mut()` return a **local cached copy** of the document (API v3); the first access in a dispatch clones the full `Document` over IPC. Use `add_entity()` / `write_record()` for host-visible mutations. `add_entity()`, `bump_geometry()` |
| Query (V14) | `query_entities(json)` returns one page (`EntityPage { entities, count, next_offset }`) of the entities matching a control-API `query` filter: `layer` with `*`/`?` wildcards, `type`, `bounds`, `xdata_app`, `where`, `offset`/`limit`. One IPC message carries at most 64 MiB, so size pages and write batches below it. |
| XDATA | `read_record(handle, app)`, `write_record(handle, record)`, `remove_record(handle, app)` — keyed by entity handle; `write_record` registers the APPID so data round-trips through DWG/DXF |
| Tab state | object-safe `plugin_state_any*` helpers exist for in-process use; out-of-process plugins should keep state inside the plugin crate because `dyn Any` is not serializable |
| Command line | `push_info`, `push_output`, `push_error` |
| Undo / dirty | `push_undo`, `set_dirty`; `begin_undo_group(label)` / `end_undo_group()` (V14) make one undo step of edits spread over several messages, worker-thread writes included |
| Tab | `tab_index()` |
| Document identity (V5) | `document_path(tab_id)` returns the saved path for a document tab. |
| Notifications (V4) | `on_notification` receives `HostNotification::SelectionChangedV4 { tab_id, handles }` when the active tab's selection changes, plus `DocumentChangedV4` / `DocumentTabClosed`. |

### `export_plugin!` — the C-ABI export

```rust
ocs_plugin_api::export_plugin!(MyPlugin);
```

emits the two symbols the loader looks for:

- `ocs_plugin_api_version() -> u32` — checked **first**, so an API-incompatible
  build never runs its code.
- `ocs_plugin_register() -> *mut Box<dyn BuiltinPlugin>` — constructs the plugin
  and hands ownership to the host.

---

## Writing a plugin

A plugin is a standalone crate that builds a `cdylib`:

```toml
# Cargo.toml
[lib]
crate-type = ["cdylib"]

[dependencies]
ocs_plugin_api = { git = "https://github.com/HakanSeven12/OpenCADStudio", features = ["host"] }

# Match the host's acadrust so the loaded library is binary-compatible.
[patch.crates-io]
acadrust = { git = "https://github.com/hakanaktt/acadrust", branch = "main" }
```

Your release build must also use the same `rustc` as the host. Record it in
`plugin.toml` (see below) and pin the toolchain in your CI matrix so every
published asset matches the host's compiler.

```rust
// src/lib.rs
use ocs_plugin_api::host::{BuiltinPlugin, HostApi};
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};
use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

static MANIFEST: PluginManifest = PluginManifest {
    id: "opencad.example", name: "Example Plugin", version: "0.1.0",
    description: "…", api_version: ApiVersion::CURRENT,
    ribbon_order: 50, xdata_apps: &[], command_prefixes: &["EX_"],
};

struct ExampleModule;
impl CadModule for ExampleModule {
    fn id(&self) -> &'static str { "example" }
    fn title(&self) -> &'static str { "Example" }
    // Returns a slice, not an owned Vec — build once into a static and hand
    // back a reference, rather than rebuilding (and dropping) it every call.
    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| vec![RibbonGroup { title: "Demo", tools: vec![RibbonItem::LargeTool(ToolDef {
            id: "EX_HELLO", label: "Hello", icon: IconKind::Glyph("◆"),
            event: ModuleEvent::Command("EX_HELLO".to_string()),
        })]}]})
    }
}

struct ExamplePlugin;
impl BuiltinPlugin for ExamplePlugin {
    fn manifest(&self) -> &'static PluginManifest { &MANIFEST }
    fn ribbon(&self) -> Box<dyn CadModule> { Box::new(ExampleModule) }
    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool {
        match cmd { "EX_HELLO" => { host.push_info("Hello"); true } _ => false }
    }
}

ocs_plugin_api::export_plugin!(ExamplePlugin);
```

A button comes in three sizes, which can stand in one panel:

| Size | Icon | In the height of a panel | `RibbonItem` |
|---|---|---|---|
| Large | 32 px | 1 | `LargeTool`, `LargeDropdown` |
| Medium (API v117) | 24 px | 2 | `MediumTool`, `MediumDropdown`, with `show_label` for the name beside the icon |
| Small | 16 px | 3 | `Tool`, `Dropdown`; with the name `LabeledTool`, `LabeledDropdown` |

Items of one size that follow each other share a column until it is full; another
size starts a new column. In a narrow window the host draws large and medium
buttons small. A host older than v117 can't read the medium ones, so a plugin that
uses them declares API v117.

```toml
# plugin.toml — shipped beside the binary; values mirror MANIFEST
[plugin]
id = "opencad.example"
name = "Example Plugin"
version = "0.1.0"
description = "…"

[opencad]
api_version = 14
ribbon_order = 50
command_prefixes = ["EX_"]
xdata_apps = []
# Optional: the Save As format new drawings are first saved in, for a plugin
# whose work belongs in one format. Options names the plugin that asked; a
# format the user picks there comes first, and existing drawings keep theirs.
# default_save_format = "IFCCAD"

# Optional: function keys, alone or with Shift, Ctrl or Alt, that run a command
# while one of the plugin's ribbon tabs is shown.
[shortcuts]
"Shift+F1" = "EX_FOO"
"Shift+F2" = "EX_BAR"
```

A key that is already in the key table (the `SHORTCUTS` command) keeps what it does
there. That covers plain F1 to F12 and Shift+F12, which OCS uses itself, and every
key the user has assigned. Two plugins can therefore use the same key, and the tab
that is shown decides which of them gets it. The **Keyboard shortcuts** page lists
them under **Plugins**, by the names of their ribbon buttons. Hosts that do not know
the section ignore it.

(API v4 to v13 plugins also declare `rustc_version` and `acadrust_source`,
filled at release-build time.)

The full, buildable scaffold is in [`docs/plugin-template/`](plugin-template);
the live reference is the
[`opencad-example-plugin`](https://github.com/HakanSeven12/opencad-example-plugin)
repository.

### Commands

A plugin owns its `command_prefixes` (e.g. `EX_`). The host's command router
calls `try_dispatch` first; a returning `true` consumes the command. A plugin
tool fires `ModuleEvent::Command("EX_FOO")`, which round-trips to
`dispatch(host, "EX_FOO")`.

`ModuleEvent::PluginFileDialog { command, title, filter_name, extensions }` lets a
tool request a native file picker; on selection the host dispatches
`"<command> <path>"` back with the path's original case preserved.
`ModuleEvent::PluginFolderDialog { command, title }` (API v30) does the same with
a folder picker.

A leading `>` or the persistent literal-input toggle preserves both spaces
and case. Automation and `ModuleEvent::PluginFileDialog` already preserve
case without this prefix.

### Interactive (click-to-place) commands

For tools that collect points — placing a structure, drawing a pipe — call
`host.start_interactive(Box::new(my_cmd))` from `dispatch`, where `my_cmd`
implements `ocs_plugin_api::host::InteractiveCommand`:

```rust
fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
    // … return NeedPoint, Commit(entity), CommitAndEnd(entity), Done, or Cancel
}
```

The host drives it through its normal point-collection flow, so the **same**
command works by clicking in the viewport and by feeding coordinates over the
`--serve` automation API (`run "MY_CMD 0,0 10,10"`). This is what bumped the
API to **v2** — the added `HostApi` method changes the contract's vtable, so v1
binaries are refused at load.

A plugin may also call `start_interactive` outside `dispatch`, say when its
panel reports a button press (`HostNotification::PanelAction`) or from another
`on_notification_with_host`. The host then starts the command on the drawing
the notification is for, unless another command is running or no drawing is open: the plugin's
command object is dropped and the command line says why.

To reference **existing** geometry (e.g. connect a pipe between two structures),
set `needs_object_pick() -> true`; the host then calls
`on_object_pick(handle, pt)` with the clicked entity's handle (read its
XDATA/geometry via `HostApi`). Over `--serve` the pick is supplied as a hex
handle: `run "MY_CMD 2F 30"`.

A command that collects several points can take a mid-command Ctrl+Z itself
(API v24): implement `on_undo_step` to drop the last point and return the next
step (usually `NeedPoint`); the prompt and preview then follow the shortened
state, as when PLINE pops its last vertex. Returning `None` (the default)
leaves Ctrl+Z to the document undo. Plugins whose manifest declares an older
API are never asked.

### Clicks and drags in a preview (API v114)

A `Sketch` or an `Svg` in a dialog or a panel is a picture only, until you ask for
the pointer:

```rust
DialogDef::new("Title block")
    .with_control(sketch)               // its id is "picture"
    .pointer("picture", PointerUse::Drag) // with_pointer on a PanelDef
```

Your plugin then gets these actions of the left button, in `on_dialog_action` for a
dialog and in `HostNotification::PanelAction` for a panel. The value is a
`DialogValue::PreviewPoints`:

| Action | Points | `Click` | `Drag` | `Live` |
| --- | --- | --- | --- | --- |
| `click` | the place, if the button comes up within 4 pixels of it | yes | yes | yes |
| `drag` | the start, the place now | | | as it starts, then at most every 60 ms |
| `drop` | the start, the end | | yes | yes |
| `drag_cancel` | the start | | | yes |

- **What is at a place, only your plugin knows.** The points of a `Sketch` are in the
  units of its marks, also when it draws smaller in a narrow panel. An `Svg` is scaled by the host, so its points are parts of the
  picture: `[0, 0]` is the top left corner and `[1, 1]` the bottom right one.
- A drag can end outside of the picture. Its points are then outside of it too.
- The right button, Escape or another window in front breaks a drag off. There is no
  `drop` then.
- Take `Drag` when nothing has to change while the pointer moves. A dialog waits for each
  answer. A panel does not, so a slow plugin still gets old places after the drag.
- A drag ends without an event when your answer hides, disables or replaces the preview, or
  adds or removes a row above it. Do not change the rows in answer to a `drag`.
- Use a `Sketch` for a picture that changes during a drag: a `DialogValue::Sketch`
  update replaces its marks. An `Svg` changes only with the whole dialog.
- Offer another way too, such as a list and buttons, for people who do not use a mouse.

A client of the automation API does the same with the action `plugin_dialog`:
`picture=10,20` is a click and `picture=10,20>30,40` a drag.

### A dialog that blocks the window (API v115)

A dialog lies beside the drawing: the ribbon, the pallets and the drawing go on
working. When your command can't go on without the answer, ask for a blocking one:

```rust
DialogDef::new("Choose an area").with_control(area).blocking(true)
```

The main window is then dimmed and takes no clicks or keys until the dialog closes,
for example because your command goes on to a pick in the drawing. A press on the
main window brings the dialog to the front. A host older than v115 opens the dialog
as before.

Blocking or not, a dialog of a command closes when another command replaces that
command. Your command is dropped then, and `on_dialog_response` is not called.

### AI tools (API v25)

A plugin can offer typed operations to AI clients that drive OCS over its
MCP / automation bridge. `tools()` returns `PluginTool { name, description,
input_schema }`, the schema being a JSON Schema of the arguments object as
JSON text; `call_tool(host, name, arguments)` runs one and returns its result
as JSON text, or an `Err` message. See `docs/plugin-template/src/lib.rs`
(`add_point`).

- Clients find the tools with `ocs_read` op `plugins` (each installed plugin
  lists its `tools`) and call one with `ocs_execute` op
  `plugin_call {plugin, tool, arguments}`. A disabled plugin's tools are not
  callable; the Plugin Manager lists each plugin's tools on its card.
- The host checks `arguments` against `input_schema` before the call and
  wraps the whole call in one undo step named `<plugin id> <tool>`; the
  plugin's own `push_undo` calls join it.
- Only plugins whose manifest declares v25 or newer are asked; older ones
  simply offer no tools.

### More ribbon tabs and contextual tabs (API v31)

`ribbon()` is the plugin's main tab. `ribbon_tabs()` returns more, each a
`RibbonTab { module, contextual }`; the module's `id` must be unique within
the plugin (the host names the tab `<plugin id>:<tab id>`), and all of them
sit at the plugin's `ribbon_order`.

A tab with `contextual: Some(ContextualTab { xdata_app, value_prefix })` is
shown only while the selection holds an entity with an XDATA record of
`xdata_app` whose string values include one starting with `value_prefix`
(any record of the app when `None`). When such a tab appears it is brought
forward; when the selection stops matching, the ribbon returns to the tab
that was active before. Only plugins declaring v31 or newer are asked.

The main tab's title is the ribbon module's `title()` for plugins declaring
v34 or newer, as for the extra tabs; older plugins' main tab carries the
manifest's `name`.

### Translations

The host starts every plugin runner with `OCS_LANGUAGE` set to its UI
language (`de-DE`, `tr-TR`, ...); `ocs_plugin_api::host_language()` reads
it. A plugin that ships its own `.ftl` files picks its labels from it when
it builds its manifest, ribbon and dialogs; from v34 that includes the main
tab's title, its ribbon module's `title()`. When the user changes the UI
language, the host starts every loaded plugin again with the new
`OCS_LANGUAGE` and rebuilds their ribbon tabs; nothing else is needed from
the plugin. The restart waits while a plugin command or plugin dialog is
open. Like a restart of OCS, it clears what the plugin held in memory; a
panel the plugin registers again keeps its place and stays open.

### XDATA — domain persistence

Store domain data on entities as XDATA (under your `xdata_apps` ids), not in a
side database, so it round-trips through DWG/DXF. `write_record` also registers
the APPID. Document your schemas in the plugin's own `PLUGIN.md`.

A record the program does not read itself changes the document, not the
drawing: writing or removing one, or undoing that, redraws nothing, and plugins
are told which entity changed (`modified`, and the pair in `records`). A record
the program does read (`ACAD`, a class stamp, …) redraws as an edit does.

### Coordinates of your own on an object

A record can hold points in world coordinates, such as the place of a label. When
the user moves the object, the record goes along unchanged, and by the time the
plugin hears of it the object already stands at its new place. Ask how it got there
(API v104, #5967):

- After a `DocumentChangedDelta`, call `drawing.edits@1` with `{"after": version}`,
  the version of the change you dealt with before. Each edit has a `matrix` and the
  `handles` it moved, or `copies`: pairs of an object and the copy made of it.
- Apply the edits in order to the points you keep on those objects. For a copy, use
  the points of the source.
- After `"operation": "history"` (an undo or redo) forget the edits before it: the
  records came back with their objects.
- With `"complete": false` some edits are no longer kept; work the points out again.
- Write the records in a group opened with `begin_undo_group_joining`, so one undo
  takes back the move and the records.

Grip edits, STRETCH and edits of a part of an object have no matrix for the whole
object and are not in the list. The next version comes with the answer.

### Saying that the graphics are there

A program that drives the host waits before it plots (`plugin_wait`). When your
graphics for a document change are published, call `drawing.drawn@1` with
`{"version": version}` of that change (API v104). Do so for every change, also when
there was nothing to draw.

### A save waits until your records are right (API v107)

Data you move after the user's edit (the point of a label in a record) can miss a
save that comes right behind it: the file then has the new geometry and the old
record. Send `{"version": version, "before_save": true}` once for a drawing, on
`DocumentOpened` for example, and every save of it waits until you have called
`drawing.drawn@1` for its last change. Your own writes are a change too, so call it
for those as well.

The host goes on answering your requests meanwhile. It waits for five seconds at
most, and no longer when your process ends; then it saves the drawing as it is and
names your plugin in the command line. `"before_save": false` ends the waiting. An
automatic save does not wait. An older host answers `InvalidRequest`.

`"before_plot": true` (API v110) does the same for a plot, an export or a preview of
the drawing. Ask for it when you keep something on a sheet that follows the drawing,
such as a legend or a table: a plot right behind a change then shows the new one. When
you are not done with the last change, `PlotWaits` tells you that a plot waits for you, so
work that only paper needs, such as counting a whole drawing, can wait for that moment.

### Title blocks for new sheets (API v108)

A plugin can offer title blocks where the user makes plan sheets. Add
`"sheet_setup": true` to your declarations and answer two calls.

`sheet_setups` says what you have for a paper. The request gives its width and
height in millimetres, as the sheet lies:

```json
{"paper": {"width": 420.0, "height": 297.0}}
```

Answer with one entry for each title block that fits. The margins, in
millimetres, keep the views clear of it:

```json
[{"id": "office-a3", "label": "Office A3",
  "margins": {"left": 25.0, "right": 15.0, "top": 15.0, "bottom": 60.0}}]
```

The `id` is yours: up to 255 bytes, without control characters, and different
for each entry. The user sees the label with the name of your plugin after it. An
entry is left out when a margin is negative or missing, or when the margins leave
no room for a view.

The window does not wait for you. It shows the choices of a plugin that answers
within two seconds, and asks again when the paper changes. Until you answer you can
read the drawing and send messages; every other request is refused, for the user
has not decided anything yet.

`on_sheets_made` comes when the sheets are there, with the `id` the user chose:

```json
{"id": "office-a3", "set": "SITE",
 "sheets": [{"number": 3, "layout": "SITE-3", "viewport": "2F1"}],
 "kept": [{"number": 1, "layout": "SITE-1", "viewport": "2A0"}]}
```

`sheets` are new. `kept` were in the set before the user changed it, and their
viewports have moved to the margins of this `id`: move or replace the title block
you put there. `viewport` is a handle in hexadecimal.

The host holds one undo step open around this call, so the sheets and what you draw
undo together. An undo group of yours joins that step, and undo is refused: do not
use `U` to take back failed work, but remove what you added and return an error. The
sheets then stay, and the command line shows your text.

### Ground: what the drawing lies on

A terrain, an aerial photo or a point cloud lies above most of a flat drawing,
and in a shaded style it hides the lines and text under it. Mark such an object
as ground, and seen straight from above (parallel projection) it hides nothing
that is not ground, whatever its height. The mark is XDATA on the object: the
application `OCS_BACKDROP` with a first value of 1 (group 1070).

It works on meshes, solids, images and point clouds, and on an insert for all of
those in its block. Among themselves, and in every other view, marked objects
keep their true height; the 2D wireframe keeps the draw order. The point clouds
of a view go beneath the drawing together, once every one of them is marked.

### A follow-up in the undo step of the change it answers (API v87)

A plugin that repairs the drawing after the user's change (closing the gap an
erased element leaves, clearing results that no longer hold) can make its
writes part of that change's undo step, so one undo takes back both:

```rust
HostNotification::DocumentChangedDelta { tab_id, version, deleted, .. } => {
    host.begin_undo_group_joining("Close gap", tab_id, version);
    // ... writes ...
    host.end_undo_group();
}
```

The group joins the change when `end_undo_group` closes it and that change is
still the newest step of the drawing. With anything in between (another
command, another group, an undo), a `version` the host no longer remembers (it
keeps the last few), or a group that changed nothing, the group is a step of
its own, as with `begin_undo_group`. A plugin that sends it declares
`api_version = 87`.

### Rows in Properties for the selection (API v86)

A plugin can show what it knows about the selected objects without storing it
in the drawing. The host does not ask, so a click never waits for a plugin:

1. The selection changes: the plugin gets
   `HostNotification::SelectionChangedDigest { tab_id, revision, count }`.
2. It looks up its data and calls
   `host.set_selection_properties(tab_id, revision, sections)` with
   `PropertySection { title, rows: Vec<PropertyRow { label, value }> }`.

The sections stand at the end of the Properties palette (API v122 can put them
at the top), read-only, until the selection changes. A call with an older `revision` returns `false`, so a late
answer never lands on another object. They stay when a selected object is
edited: a plugin that shows a value of the geometry sends its rows again. At
most 200 rows per plugin. Data that belongs to the object goes in its XDATA instead, so it stays with the drawing.

### Editable rows in Properties for the selection (API v88)

A plugin can also give rows the user edits, for some or all of the selected
objects (several INSERTs of different blocks that the plugin reads as one kind,
for example):

1. On `SelectionChangedDigest` it calls
   `host.set_editable_selection_properties(tab_id, revision, sections)` with
   `EditablePropertySection { id, title, targets, rows }`. Each
   `EditablePropertyRow { id, label, value, display, editor }` has a
   `PropertyValue` (`Mixed`, `Text`, `Number`) and a `PropertyEditor`
   (`ReadOnly`, `Text`, `Number { min, max }`, `Choice(options)`); `display`
   is what the row shows for the value (empty shows the value itself).
2. The palette shows each section under its title, with `(12/15)` after it
   when its `targets` are not the whole selection. A `Mixed` row shows
   *VARIES* and sends nothing until a value is typed or picked.
3. Enter, leaving the field or a pick in the list commits the row. The host
   checks the value against the editor (a number that reads and lies within
   `min..=max`, one of the choices), that the selection is still the one the
   rows were given for and that no target is on a locked layer, and reports a
   refused value on the command line. A value equal to the row's own sends
   nothing.
4. The plugin that gave the row, and no other, gets
   `HostNotification::SelectionPropertyEdited { tab_id, revision, section_id,
   row_id, targets, value }`, once, for the changed row only. It checks its own
   data again, applies the change as one undo step with
   `update_entities_transaction` (nothing changes when it fails), or refuses
   with `push_error`, and then gives the rows again with the new values.

The call returns `false` for an older `revision`, nothing selected, a target
that is not selected, an empty or repeated section or row id, more than 200
rows or a text over 4096 bytes. The read-only rows of v86 stay as they are;
both kinds go away when the selection changes or the plugin is unloaded, and
none of it is saved with the drawing.

### Where those rows stand (API v122)

`host.set_selection_properties_layout(tab_id, revision, layout)` says how the
plugin's sections, read-only and editable, stand among the other rows:

```rust
SelectionPropertiesLayout {
    placement: SectionPlacement::Top,
    covered_attributes: vec![(mark, vec!["NUMBER".into(), "REMARK".into()])],
}
```

- `placement`: `End` (as without the call) or `Top`, above *General*. Several
  plugins at the top follow each other by plugin id.
- `covered_attributes`: for a selected object, a block reference or a
  multileader with block content, the tags of the attributes the plugin shows
  in a section of its own. The palette puts those rows of the block under one
  *Show All* line that names them and opens them again. A tag counts where every
  object shown lists it; case does not matter. Nothing is written to the
  drawing, and Quick Properties and other programs see the attributes as before.

It comes before or after the rows, for the same `revision`, lasts as long as
they do, and does nothing while the plugin shows no rows. The call returns
`false` for an older `revision`, nothing selected, an object that is not
selected, more than 200 tags for one object or a tag over 4096 bytes. A plugin
that sends it declares `api_version = 122`.

The palette remembers a section the user folded after a restart too: an
editable one by the plugin's id and the section's `id`, a read-only one by its
title, and the attributes of all blocks together.

### Raised only to be seen in 3D (API v112)

A plugin that lifts flat linework to its true height, a map outline onto its
terrain, takes it off the plane the user draws on: HATCH finds no boundary
there any more. Say which objects were raised and how far along Z with
`drawing.marks@1`, once they are there:

```json
{"raised": [["1A3", 2.5], ["1A4", 2.5]]}
```

HATCH, GRADIENT and BOUNDARY then take them as if they still lay where they
were drawn. This counts while an object keeps the height it had when you said
it: after an undo of the raising, or a move along Z, it does not, and after a
redo it does again. The distance 0 takes it back for an object, and
`"clear": true` for all of the drawing. A copy of a raised object is not raised
until you say so. TRIM of a hatch does not look at it.

Nothing of it is saved with the drawing: say it again after `DocumentOpened`.
It goes away when the plugin is disabled.

### Texts that read over a photo (API v113)

A plugin that lays texts over an aerial photo, plot numbers or street names,
names their layers with the same `drawing.marks@1`:

```json
{"halo_layers": ["PARCEL-NUMBERS", "STREET-NAMES"]}
```

Every text on those layers then has a halo, about half a millimetre on paper:
the colour of the background, or of the paper on a sheet, and the opposite tone
around a text that has that colour itself. The list takes the place of the one
the plugin gave before, so an empty list ends it, as `"clear": true` does. It
is the layer a text shows on that counts: a text on layer 0 of a block has the
halo of the block reference's layer. The texts of dimensions, leaders, tables
and attributes count too, and so do those of an external reference, whose layers
go by their name in the drawing (`REFERENCE|LAYER`). A layer that comes later
gets it as well; one that is renamed no longer does.

The halo shows in the drawing and the viewports of a sheet, and goes out in PDF,
SVG and picture files and to a printer. On screen a text too small to read has
none. Left out are DWF files, the line under or through a text, and the
preview of a text while it is being moved.

Nothing of it is saved, exactly as above.

### Layers hidden on the Model tab alone (API v121)

A plugin that draws two systems over each other, each with its own sheet, can
take one of them out of sight while the user works on the other. Turning the
layers off would empty the sheet of that system too; `drawing.marks@1` does not:

```json
{"model_hidden_layers": ["CEILING-PIPES", "CEILING-TEXT"]}
```

Objects on those layers are then not shown on the Model tab, and cannot be
picked or snapped to there. Sheets and their viewports show them, also a
viewport the user has entered, and so does every plot and export, the one of the
Model tab included. The layer table stays as it is: no undo step, and the
drawing does not count as changed.

The list takes the place of the one the plugin gave before; an empty list ends
it, as `"clear": true` does. Layers go by name, so one that is made later is
hidden too. It lasts through layer commands, erasing and a look at a sheet, and a
layer walk the user opens only hides more. Selected objects that go out of sight
are deselected.

Nothing of it is saved, exactly as above.

### Entity class display labels (API v10)

A plugin can give its XDATA-stamped entities human type names in the host UI.
The split between *identity* (in the drawing) and *labels* (in the plugin) is
the point:

- **Identity** — the plugin stamps one string value into an entity's XDATA
  record: `"<class_prefix><KEY>"`, e.g. `"CVIFC-CLASS:LINE"`. The key is
  stable, meaningless to the host, and round-trips the DWG/DXF verbatim.
- **Labels** — the plugin declares a table and exposes it through
  `BuiltinPlugin::entity_classes()`:

```rust
use ocs_plugin_api::manifest::EntityClasses;

static ENTITY_CLASSES: EntityClasses = EntityClasses {
    app_id: "CVIFC",                    // one of the manifest's xdata_apps
    class_prefix: "CVIFC-CLASS:",
    labels: &[
        ("LINE", "Linear Element"),
        ("CIRCULARARC", "Circular Arc Element"),
    ],
};

impl BuiltinPlugin for MyPlugin {
    fn entity_classes(&self) -> Option<&'static EntityClasses> {
        Some(&ENTITY_CLASSES)
    }
    // ...
}
```

The host resolves them at display time only: the single-entity Properties
panel title becomes `"Linear Element (Line)"`, and the records/automation
`display_type` field takes the same form. The rule is display-only — a label
never governs behavior, and the raw schema fields (`type`, `dxf_name`,
`record_type`, the command-line `LIST` output) stay native so existing scripts
and filters keep working.

**Gating.** Declarations are consulted through the live plugin manager, never
cached: a plugin that is not installed, is disabled, is excluded by
`OCS_PLUGIN_MAX_API_VERSION`, failed at load, has been removed, or whose
process has died contributes nothing — its entities display as their bare
native type ("Line"), immediately, with no re-open needed. An `app_id` claimed
by more than one loaded plugin resolves through the first-loaded declaration;
later duplicates are ignored (debug-logged). A class key that is empty,
missing from the table, or mapped to an empty label falls back to the native
type. Because labels are display text resolved from the loaded plugin, they
are plugin-localizable and fixable without rewriting drawings — and
`plugin.toml` (the pre-load discovery file) deliberately does not carry them.

### Plugin grip surface (API v11, hardened in v12)

Three additive surfaces, one rule: **plugin DECLARED, plugin OWNED**. The host
renders, hit-tests and drags plugin-declared grip points, but it never
interprets them — no entity change, constraint or record of its own ever
follows from a custom grip. All semantics live in the declaring plugin.

**1. Reading built-in grips.** `HostApi::entity_grips(handle)` enumerates an
entity's grips with full viewport parity — the same per-entity enumeration the
selection cache is built from (`shape` and field semantics match the
automation `grips` read; `moves_entity` is the translate-grip flag). It is
generic over every entity type: an arc answers its center / endpoints / its
mid-arc radius grip, a spline its control points, and so on. Reference-only
entities and locked layers answer an empty list — the same answer the
viewport gives.

**2. Programmatic grip edit.** `HostApi::grip_drag(handle, grip_id, to)`
performs the same edit an interactive drag performs: the entity-typed grip
modes, snaps/ortho/polar off for the move, exactly one undo step labeled like
the interactive grip step ("GRIP"), byte-exact restore on undo, and the
interactive path's refusals (unknown entity/grip, reference-only, locked
layer, point out of view). The viewport, the automation `grip_drag` op and
this method all drive ONE shared pipeline.

**3. Plugin-declared custom grip points.**
`HostApi::set_plugin_grips(plugin_id, grips)` declares (or, with an empty
batch, clears) the calling plugin's grips: `grip_id` (a plugin-chosen stable
id), `anchor` (any live entity handle — ownership scoping and hit-test
legibility only), `point` (**absolute world** — the host never moves, offsets
or auto-follows it when the anchor entity moves), `axis` (an optional
hard-constrained drag direction), and `shape`. The declaration lifecycle:

- **Session-only display state.** Nothing of a custom grip is persisted in
  the drawing file; the plugin re-declares after its own notification
  boundaries (the pull model — `on_notification` marks the safe refresh
  points). Whole batches REPLACE the plugin's previous set, applied as a
  diff keyed by `grip_id`: an unchanged re-declare costs nothing.
- **The one-undo-step contract.** Drags ride the viewport's existing grip
  drag lifecycle: press engages, the cursor streams move events, mouse-up
  settles, Esc cancels. Move events are coalesced (at most one in flight,
  superseded positions dropped); the plugin answers each with a
  `CustomGripResponse` whose `preview` REPLACES its live preview wires — the
  only feedback the host shows (no host ghost; the anchor entity never
  moves by host action mid-drag). The settle event carries the final point
  and gives the plugin its ONLY write window: from inside
  `on_custom_grip_event` the plugin can read the document and write —
  including opening its own `push_undo` scope — and a settled drag totals
  exactly the plugin's one labeled undo step. The host records nothing of
  its own; cancel means zero writes, zero undo steps, byte-identical
  drawing. Every callback is panic-guarded: a buggy handler is contained and
  reported, never fatal.
- **Reference-only and locking.** Custom grips never render on reference-only
  designated entities, never mutate entities through built-in paths, and
  never bypass layer locks — the plugin's own settle writes go through the
  same HostApi as any other plugin write. A grip coincident with
  click-through (reference-only) geometry stays fully hittable and wins the
  hit, because grips are tested before any wire pick.
- **Visibility.** Always visible while the declaring plugin is loaded, alive
  and not disabled (the same live-manager gating as the entity-class
  labels), with hover highlighting through the same overlay the built-in
  grips use, in a distinct accent. Death/unload removes the grip — and
  nothing else. Hit-testing scales through a per-tab spatial grid with
  viewport culling (never a linear scan per cursor move); per-plugin and
  per-tab caps (4 096 / 16 384) keep the budget machinery honest — custom
  grips are not subject to the selection grip budget.
- **Ownership.** Over the plugin IPC the host attaches the speaking
  process's own manifest id and refuses mismatches, so a plugin cannot
  declare grips in another plugin's name — and only the declaring plugin
  ever receives its grips' events. The declaration requires the V4
  transport (the settle's nested writes ride the multiplexed link).
- **Live geometry (v11.2).** A begin/move answer may also carry
  `live_entities: Vec<(handle, entity)>` — the plugin-directed visual
  channel, computed by the plugin exactly as the settle will commit it.
  The host swaps those entities in through the same visual-only semantics
  its own grip drags show: the elements visibly move, ZERO history steps
  mid-drag, the originals are restored byte-identically before the settle,
  and a cancel discards the phase untouched. The payload is capped at 256
  entities per response (a larger set is refused with an error line); a
  response carrying only `preview` behaves exactly as before.
- **Grip deliveries cannot freeze the host silently (v11.1).** Every
  delivery — begin, move, settle, cancel — is issued WITHOUT waiting and
  collected at pump ticks (coalescing unchanged: at most one move in
  flight, newest point delivered next). Nested COMMAND frames
  (`run_command` / `execute_command`) are REFUSED inside grip deliveries
  with an honest `Err`: their execution would need the host's message
  loop, which a delivery on the UI thread cannot pump — the freeze the
  consumer's settle-replay wedge exhibited. Every other nested request
  (reads, `push_undo`, direct writes, `entities_batch`) keeps its full
  inline serving, so the settle callback stays the plugin's complete write
  window. A delivery that outlives its settle deadline is abandoned: the
  plugin's connection is torn down, any partially-open scope is closed
  (no dangling history), the drag ends as a cancel, and an error line
  names the plugin. The UI loop keeps painting throughout — it never
  waits on plugin answers.
- **Cheap refresh reads (v11.1).** `entities_batch(&[handle])` answers
  live per-entity reads so a write-then-reread refresh pass never re-clones
  the invalidated full-document snapshot (the per-boundary quadratic the
  consumer's live PI-marker pass hit). Prefer it in every refresh path.
- **Live geometry never re-solves constraints (v13).** The visual phase
  swaps entities through the restyled bump policy: no parametric solve, no
  associative re-resolve — the plugin returns every affected entity
  (markers included) exactly as the settle will commit, and bonded
  partners never move by host action mid-drag. The consumer's captured
  defect (radius 15 → 14.39 mid-drag, then its own settle drift gate
  refused) is structurally gone; the elements follow the drag again.
- **Constraints as HostApi (v13).** `constraint_create(PluginConstraint)`
  creates coincident/tangent constraints through the interactive commands'
  own machinery — no command line, no prompt echo, the solver behaves
  identically — and joins the caller's open `push_undo` scope like every
  other write (the driver's `begin_undo` no longer closes a plugin scope:
  a re-bond composed of writes + constraints + command replays is the
  plugin's ONE labeled step). `CommandRequest::RunQuiet` is the interim
  twin for command replays that must stay silent: the same machinery as
  `Run`, with the command-line echo suppressed (errors still surface).
- **Deterministic notification attach (v13).** The runner acks
  `PluginNotification::ChannelReady` at main-loop entry; the host defers a
  process's boot-window broadcasts until the ack and flushes them then
  (a grace window covers older runners that never ack, logged once). A
  fresh boot's `DocumentChanged` can no longer race the runner's startup
  and vanish — the silent 4-in-5 attach flake is closed by the same
  determinism the dispatch table already has.
- **Dirty regions (v13).** `DocumentChangedRegions` rides every boundary
  notification next to `DocumentChanged`: the touched entity handles and
  (entity, app) record pairs since the previous boundary. Boundary work is
  O(changed), not O(store); empty sets mean "too much changed / unknown —
  walk everything" (an honest degradation, never a wrong claim).
- **Batched record walks (v13).** `read_xrecords`, `update_xrecords` and
  `list_xrecords_with_entries` collapse the list-then-read/write-per-record
  store walk into one frame per pass — the record-carrier twin of
  `entities_batch`. With dirty regions, a boundary pass is 2–3 frames
  instead of dozens.
- **Categorized document delta (v27).** `DocumentChangedDelta`
  (discriminant 15) is the exact categorized successor of
  `DocumentChangedRegions`: the host routes it INSTEAD OF the Regions
  notification, per plugin, to every endpoint whose manifest API is 27 or
  newer — no endpoint receives a duplicate Regions + delta stream, and
  legacy APIs keep the byte-identical Regions stream:
  - `added` handles are absent before the boundary and present after;
    `modified` handles are present on both sides whose relevant data
    changed; `deleted` handles are present before, absent after — a deleted
    handle STAYS in the list even though lookup now fails (the deletion
    itself is the information).
  - A same-handle replacement (erase + recreate reusing the handle) is
    `modified`; a replacement through a new handle is
    `deleted(old) + added(new)`.
  - Repeated changes to one handle within ONE boundary fold into the net
    classification via first-event start presence vs last-event end
    presence: created-then-erased nets to nothing, erased-then-recreated
    nets to `modified`. The lists are ascending and deduplicated.
  - `records` preserves the v13 behavior: the same (entity, app-name)
    XDATA/XRecord touch pairs the Regions notification carried.
  - `full_refresh_required` is the honesty flag: `true` means the host
    cannot prove the incremental sets are complete (journal gap, overflow,
    or an unattributable whole-document mutation) and the plugin MUST
    resynchronize the whole document; `false` with all lists empty is an
    EXACT "nothing relevant changed" — distinct from the legacy
    empty-set-unknown of `DocumentChangedRegions`.
  - `snapshot` (`DocumentDeltaSnapshot { version, generation }`) correlates
    the boundary with the tab's V4 snapshot store: `version` matches the
    `DocumentChangedV4` notification's version for the same boundary;
    `generation` increments when the backing file mapping is replaced
    (resize/reopen) — versions from different generations are never
    comparable, so a plugin seeing a foreign generation re-fetches the
    store path and re-opens. `snapshot: None` = no V4 store open for the
    tab (legitimate, not a failure).
  - Coverage is central-journal based, so every boundary is captured the
    same way: built-in commands, direct editing and grips, multi-entity
    operations, undo/redo (resulting-state semantics — the folded lists
    reflect the state after the whole boundary), and plugin HostApi
    operations.
  - Multi-document: per-tab state is keyed by stable tab ids (never UI
    array indices). Every delta carries the `tab_id`; a wholesale document
    replacement rides `DocumentOpened` plus a full-refresh delta
    (`full_refresh_required=true`); `DocumentTabClosed` is the final
    notification for a tab — deltas queued for a closing tab die with it.

**MCP parity.** Plugin-declared grips appear in the automation `grips` read
(each entry marked with its owning `plugin`), and `grip_drag` takes a `plugin`
parameter to drag one: `{"op":"grip_drag","plugin":"opencad.civil_ifc",
"grip_id":7,"point":[10,0,0]}` routes through the same live machinery — the
consumer can drive declare → read → drag → settle end-to-end. MCP stays a
thin view over the same internals; plugins themselves speak HostApi and IPC
frames only, never the automation bridge.

**Custom grips never carry host-side semantics.** The host stores a point, a
shape and an axis — nothing else. What a grip *means* (an alignment's implied
PI, a pipe endpoint, a widening handle) is entirely the declaring plugin's,
resolved in its own `on_custom_grip_event` from the event's grip id and point.

## Derived display, parametric chains, and plugin class objects (API v14)

The parametric display split established the pattern the class objects
generalize. One law governs both: **the record layer is the file's only
truth, the host derives the display, and the plugins never run the
derivation math.**

**Parametric chains (v14, the v2 shapes).** `stage_parametric_chain(reference, chain,
tolerance)` carries the record layer's declared parameters only — curve
definitions (`length`, the driving-quantity `ramp`, optional `cross_slope`
data) plus the continuity fields (start point, start direction radians,
±2π-legal) — never evaluated geometry. The driving quantity is the plan
curvature in the plan plane and the profile slope in the profile plane, and
the ramp is declared DATA (`Ramp::Polynomial` at most cubic, `Ramp::Piecewise`
of up to six ascending knots in [0,1], or `Ramp::Sampled` of up to 4096
slots — the vocabulary any alignment library restates its own laws with).
The host knows no species and validates the STRUCTURE only; the record-model
consistency checks are the declaring plugin's own. The host evaluates, then
audits seams *at the instance's own declared tolerance* (the evaluated
end of segment i must restate segment i+1's declared start — point,
direction/gradient, where the profile's declared start slope is the next
ramp's own start value — and the same `PluginClassInstance.tolerance`
number bounds the chord carriers: point seams read it as meters, the
plan's bearing seam as radians, the profile's slope seam as the
gradient family); a refusal names the audited pair and changes nothing (no entities,
no undo step). Passing designs stage as exact carriers derived GENERICALLY
(a constant plan curvature as `Line` (zero) or `Arc`; a profile ramp that
is an at-most-quadratic polynomial as an exact clamped Hermite spline of
degree up to 3 — one from-end-states builder whose degree-2 mid control
rides the start-tangent line's mid value, exactly the mean-gradient law) or
as `LwPolyline` chords refined to the declared tolerance (every table law
and every law without an exact generic carrier: the plan law integrates via
a hard-coded 16-node Gauss–Legendre table, the Fresnel series is the tests'
independent oracle). The staged set is **reference-only** (picks pass
through, box selections skip it, no grips/edges; the designation applies
through the same pending-scope machinery as `set_reference_only`) and the
undo composition is the entity-write contract: the plugin's open `push_undo`
scope is joined, otherwise one labeled step ("Stage parametric chain").
`sample_parametric(chain, s)` exposes the same engine as a pure read
(point/direction at chain position *s*; validates every segment per call —
the seam audit belongs to staging, not to the pure read; no
document state, no undo, no publish). Regulations: `MAX_PLUGIN_LIVE_ENTITIES`
caps the staged set; an empty chain refuses; a declared tolerance above
`MAX_DECLARED_TOLERANCE` (1e-2) refuses naming the ceiling — the honors
scheme trusts the plugin's declaration, the ceiling is the host law.
The lane's bench
(`cargo bench --bench parametric_display_staging`) pins the budgets:
50-segment staging far under 5 ms, sampling at sub-µs scale, and the
Sampled-arm reads ride the stage-time cumulative-integral table (a lookup
plus the moved tail's exact trapezoid per re-integration).

**Plugin class objects.** `register_plugin_class(plugin_id,
declaration)` declares a plugin-owned entity class: a stable identity key
(the XDATA class key staged instances carry), a monotone schema version, a
class-scoped grip schema (grip id → the parameter name of the class the grip
drives), and the parameter set lives in the plugin's own record layer. The
registry is tab-scoped display-session state — **the store dies with its
plugin's process** (re-declared per load; nothing persists) — and is keyed
by declaring plugin: the plugin id never travels the wire (the runner
supplies the serving process's own id, the grip anti-impersonation rule).
Re-registration is idempotent for an equal schema and refuses a mismatch: a
schema change is a *re-stage of the instances*, never a hot swap.
`stage_plugin_class_instance(plugin_id, instance)` stages one instance whose
payload is identity only — class id, schema version, layer, `design_record`
linkage — plus a **host-evaluated design descriptor**
(`PluginDisplayDescriptor`): the v14 engine is the first host-known kind
(`ParametricChain`), so a chain design stages through exactly the
audited-seam / cap / refusal / undo contract above; the descriptor enum
appends kinds at the end (an unknown — newer — kind refuses at the contract
instead of guessing). The staged set is reference-only and XDATA-stamped
with the class identity key (the stamp carries the schema version and the
record linkage; `write_record` auto-registers the APPID so DXF/DWG round
trips keep the stamp byte-identical).

**Grip editing on the derived path.** Custom-grip drags stream per-move
geometry when the declaration is unserved (the v11/v12 lane: the plugin
answers `CustomGripEvent`s with `preview` wires and `live_entities`, the
host coalesces moves, settle stays the plugin's one write window).
`CustomGripResponse.descriptor` (a serde-default field — the
`live_entities` precedent) LANDED the descriptor path the branch's drag
arc (the squash of the v15/v16 layers): a Begin answer hands the host a
live *design* plus the per-move tolerance, and when the whole declaration
is serviceable (the profile chain, the END-side drive row, the segment in
range, the class stamp resolving a non-empty display set) the host
re-derives the display set LOCALLY per coalesced cursor move along the
record model's own laws — **zero Move frames crossing the IPC**; a
refused move keeps the last good design with one headline, and every
unserved declaration keeps the streaming path. Measured on the bench's
grip-edit section: the per-move re-derivation (a clothoid's Fresnel
re-integration + chord refinement per move) sits in the tens of
microseconds against a 16.7 ms frame (the staging bench's grip-edit
section measures it: ~18 µs/move for the declared-ramp carrier, sub-µs
for the bezier-carrier cubic), so host-local re-derivation wins on both
latency and traffic. The
drag's settle keeps the plugin's one write window: the byte-identical
restore of the live set BEFORE the settle lands, records first, then the
re-stage — exactly one plugin-labeled undo step. Editing class parameters
travels the records, not the descriptor: a parameter write goes through
`update_xrecords`, the plugin sees the record-dirty notification and
re-stages from its own schema. The grip-edit correctness contract is
pinned engine-side and session-side (no new code — the tests): a grip
drag revises one DECLARED parameter, the plugin's honest re-declare
propagates the moved joint from `sample_parametric` (never a duplicated
constant), the audited seam law holds on the edited chain, and the
display set re-applies over the SAME handles in place — count-stable,
stamps and reference-only designations intact, one undo step
round-tripping the original. The session pair crosses the wire where the
reader is concerned: `PluginClassInstanceProperties` frames (additive,
API v14) serve a plugin's read, and the python `ocs` surface names it
`plugin_class_instance_properties`.

**Class parameter schema and the properties pair.** A declaration can
now declare its parameters in the schema (`PluginClassParameter`: name +
value kind — `Real`/`Integer`/`Text`, appended at the end — + `editable`;
serde default, so declarations without the field read as an empty schema;
empty/duplicate names refuse at registration). The declaration says WHAT
the parameters are; the values stay on the instance's design record row —
the record layer keeps the truth, the schema only makes it addressable. Two
session methods ride the same core the host's properties panel uses:
`plugin_class_instance_properties(handle)` reads a stamped entity's
declared rows (the design record resolves under the NOD root, then one
sub-dictionary level — the identity stamp names the record, never its
path), and `update_plugin_class_instance_parameter(handle, name, value)`
writes ONE declared, editable parameter's (name, value) pair in place: the
layout is alternating (String name, value) entries — the pair layout the
declaration owns — the value entry's group code and everything else on the
record stay untouched, the write composes as one undo step through the
existing XRecord update path, and the record's dirty notification asks the
declaring plugin to re-stage. Refusals — unknown name, read-only row, an
unparseable or non-finite value, a stale stamp, an unresolvable record —
happen before any change and record nothing. The properties panel (a user
surface, not a plugin call) reuses the core for selections whose XDATA
carries a registered class key: a "Plugin class parameters" section
renders the declared rows and the owning-record source line; an editable
row commits through the same one-undo-step write; host-staged
(reference-only) instances render read-only; the host never invents
semantics for a name or a value kind the declaration does not spell.

**Ramps as declared data — the generic kernel (v2).** The host carries no
per-species math wall: the plan's transcendental path is one generic
Gauss–Legendre executor over the declared ramp, and the three ramp arms are
the whole vocabulary — every alignment library's laws restate into them as
DATA (the civil-ifc plugin restates the IFC blend lexics: the spirals as
linear/polynomial curvature ramps, the cosine/sine/bloss/helmert/viennese
half-waves as dense sampled or low-degree polynomial tables, bespoke blend
shapes as piecewise tables; the record-model consistency checks for those
readings are the plugin's own). The driving ramp IS the law: kappa = ramp
for the plan plane, gradient = ramp for the profile; a law's deflection is
its own ramp's integral W(1), nothing normalized behind the declaration.
Bank/cant corrections do not bend the plane curve — the secondary sheet
rides along as declared `cross_slope` data. New blend shapes — the cant
family, custom transitions — join as declared data, never as per-shape
host code.

**The descriptor-backed grip drag.** The drag pipeline's host-local tier
(api 14): a class's grip schema may declare a drive —
`PluginGripSchemaEntry.drives`, a `PluginGripAnchor` naming the segment,
its end and the record-model anchor law the grip re-anchors — and the
Begin answer may hand the host the live design plus the same
tolerance the plugin staged its instance with. When the whole declaration
is serviceable (the profile chain, the END side), the host re-derives the
display set LOCALLY per coalesced cursor move through the declared anchor
law's own generic solve: the ramp's end-sensitive value re-derives per its
arm's closed integral gain, the EndCurvatureScale route bisects with the
same 16-doubling + 60-bisect discipline, the downstream joints re-declare
from the engine's own sampling (each arm's shape preserved), and the
chain's own audit gates every move's design. No Move frames cross
the IPC; the per-move restage patches the staged handles in place
through the visual-only dynamic phase (originals stashed once, zero
history steps, the byte-identical restore before the settle); the
plugin's settle callback stays the only write window — records first,
then the re-stage, exactly one plugin-labeled undo step. Unserved
declarations (the plan plane, the START side, an out-of-range segment, a
missing tolerance) fall back to the v12 streaming path with one headline
in the error queue; older hosts read the new fields as the serde
defaults and never change behavior.

## Quad surface (API v15)

The quad cursor menu ([`docs/quad-menu.md`](quad-menu.md)) is the host's
cursor-anchored command surface; API v15 lets a plugin contribute panels to
it. The flow follows the same declarative end-to-end pattern as dialog
panels and grips — manifest → registration call → host store → per-target
build → event broadcast:

```
plugin.toml (api_version = 15)
        │  BuiltinPlugin::on_load (or any moment holding a HostApi)
        ▼
HostApi::register_quad_panels(plugin_id, &[QuadPanelDef]) -> Vec<bool>     per-panel ok; same-owner replace; ownership from the transport
        │  PluginRequest::RegisterQuadPanels (validated IPC)
        ▼
host quad store — per-plugin session state (one owner per panel id;
        │  the plugin lifecycle pump reaps dead/disabled owners like grips)
        │  quad re-resolved when the cursor target changes — no per-hover traffic
        ▼
quad build: the panel's tab shows when QuadPanelDef.applies_to matches the target
        ▼
pick ── Command(String): the item's verb dispatches host-side through the
│        quad pick path (never the generic command dispatcher, so the scheme
│        is unreachable by typed/automation input), selection aligned to the
│        quad target (a hovered-but-unselected entity is force-selected
│        first); ordinary host-side undo rules apply
└──────── Callback: HostNotification::QuadAction{ panel_id, control_id, handles,
         type_keys, pick_point } → BuiltinPlugin::on_quad_action (default no-op
         — v14 plugins are untouched); writes belong in the plugin's own
         `push_undo` scope, as in every plugin-directed write window
```

Rules and budgets:

- **Shape**: `QuadPanelDef { panel_id, title, applies_to, items }` with
  `QuadItemDef { control_id, label, icon, action }`,
  `QuadActionDef::{Command(String), Callback}`. `applies_to` keys are the
  canonical `entity_type_name()` strings ("Line", "Insert", …), plugin
  `class_id`s, or empty/`"*"` for universal; plugin-declared entity classes
  participate exactly like built-in types.
- **Budgets**: 16 panels per plugin, 64 items per panel; visible panel ids
  are namespaced `plugin:<plugin_id>:<panel_id>` and registering a panel id
  the plugin already owns replaces it. Re-registration is the supported way
  to add or remove items, and panels also vanish when the plugin unloads
  (the session store reaps dead/disabled owners at the plugin lifecycle
  pump, the same law as grips/classes). Explicit teardown rides
  `HostApi::unregister_quad_panels(plugin_id, &[panel_id]) -> Vec<bool>` —
  the ownership law runs both ways: a `panel_id` another plugin owns is
  refused, not removed, and over the plugin IPC the id comes from the
  transport (the protocol's `UnregisterQuadPanels` request carries only the
  ids), exactly like `register_quad_panels`.
- **Icons**: `QuadItemDef.icon` reuses the ribbon `IconKind`, so custom
  SVG bytes ride the same `OwnedIconKind` wire encoding as ribbon tools.
  Quad items draw that SVG at 24 px as it is (see "Plugin icons" below for
  what that means for the artwork); icons are parsed once at registration
  and cached, never per frame. An icon over the
  **8 KiB** budget or failing to parse does not abort registration — the item
  renders the glyph fallback (label-derived abbreviation) instead.
- **v14 compat**: plugins compiled against v14 or older keep working
  unchanged; a plugin without a quad registration contributes no quad tab —
  the generic "auto" tab was removed by user decision, and its plain
  commands are reachable through the command line / auto-complete only.
- Runnable reference: [`docs/plugin-template-v2/`](plugin-template-v2) —
  panel bound to `Insert`, one `Command` item and one `Callback` item with a
  custom SVG icon.

## Plugin icons

A plugin sends one SVG per tool (`IconKind::Svg`). Where it ends up decides
how it is drawn:

- **Ribbon, command search, QAT, menus**: drawn like the built-in icons.
  - *Size*: draw on the OCS pixel grid, `width="16" height="16"
    viewBox="0 0 16 16"`, with 1 px strokes on half-pixel coordinates
    (`M3.5 2.5H12.5`) and fills on whole pixels. The host recognises that
    art by its viewBox and fits it to the screen's pixels at every size and
    scale, so lines stay one or two pixels wide and sharp. Any other viewBox
    (24×24, say) is scaled as it is and looks soft.
  - *32 px slots*: the built-in icons have a separate 32 px drawing; a
    plugin cannot send one, so its 16 px art is fitted to the large slot.
  - *Colour*: use the OCS palette, which the host maps to the active theme:
    `#ffffff` for lines and text-coloured parts, `#888888` for secondary
    parts, `#4a9eff` for the accent, `#4ccf6f` (success), `#f0c040`
    (warning) and `#e05050` (danger). The full list is `semantic_color` in
    `src/ui/icons.rs`. Other colours are drawn as they are. `currentColor`
    is not filled in and renders black.
- **Quad menu items**: drawn at 24 px as they are, without fitting or
  recolouring (see [quad-menu.md](quad-menu.md)). Draw them on a 24×24
  viewBox in their final colours.

## HostApi vs MCP — the two surfaces

The host exposes exactly two programmatic surfaces, and they are separate
protocols over one shared pipeline: plugins speak **HostApi** (in-process or
over the plugin IPC frames) and **never** the automation bridge; automation
clients speak **MCP** (sessions, `session_id`, `request_id`) and never the
plugin transport. Where both touch the same machinery — grip enumeration, the
drag apply, hit-testing, the preview channel — they call the same internals,
so their answers agree structurally (a drift test pins the grip read).

Which surface carries what:

| Capability | MCP op | HostApi |
|---|---|---|
| Built-in grip read / drag | `grips` / `grip_drag{handle,…}` | `entity_grips` / `grip_drag` |
| Custom grip read / drag | `grips` → `plugin_grips` / `grip_drag{plugin,…}` | via `set_plugin_grips` + `on_custom_grip_event` |
| Custom grip declaration | — (a view; only the owner declares) | `set_plugin_grips` |
| Entity CRUD, blocks, text | `entities_*`, `block_*`, `text_replace` | `add/update/remove_entity`, `solid/table_operation` |
| Selection | `select` (handles **and** type/vertex modes), selection sets | `selection` / `set_selection` (explicit handles) |
| Undo | `undo`, `redo` — drives the user's stack | `push_undo` scopes, `update_entities_transaction` |
| Commands | `run`, `start`, `input`, `cancel` | `run_command` (incl. the echo-free `RunQuiet`) |
| Constraints | only command replays (with echo) | `constraint_create` (no command line, joins the caller's scope) |
| Entity XDATA | `xdata_get` / `xdata_set` | `read_record` / `write_record` / `remove_record` |
| NOD XRecords | — | `create/read/update/delete/list_xrecord` + the v13 batches |
| Bulk data | `batch` (batched **ops**) | `entities_batch`, record batches (batched **data**) |
| Notifications | `events` (the session journal) | `on_notification` (`DocumentChanged`, `DocumentChangedRegions`, v27 upgrades it to `DocumentChangedDelta`, …) |
| Viewport automation | `click`, `pointer`, `key`, `getpoint`, `user_select`, `view_focus`, `capture` | — (a plugin's grip events are its gestures) |
| Reference-only designation | — | `set_reference_only` |
| Parametric chain staging / sampling (v14) | — (`query` reads the staged entities) | `stage_parametric_chain` / `sample_parametric` |
| Plugin class objects | — (future: a class/instance browser view) | `register_plugin_class` / `stage_plugin_class_instance`; the instance's declared rows read across the wire (`plugin_class_instance_properties`, the python `ocs` surface names it too) |
| Files | `new/open/save/save_verified/wblock/plot` | `document_path`, tab lifecycle |

Semantic traps worth knowing before writing a consumer on either side:

- **MCP `records` is not records.** It is the automation session's operation
  journal; entity data lives in `entities`/`query`/`properties`/`xdata_get`.
  A plugin's NOD XRecords (its real carrier) are HostApi-only — automation
  must assert them through undo/audit/file, not direct reads.
- **Undo is deliberately asymmetric.** Automation drives the user's stack
  (`undo`/`redo`); plugins compose labeled `push_undo` scopes. A settled
  custom-grip drag totals exactly the plugin's one labeled step, and a later
  MCP `undo` pops it like any user step.
- **`grip_id` namespaces differ but are labeled.** Built-ins are entity-local
  indices; custom grips are plugin-chosen ids routed by `(plugin, id)`. The
  MCP payload marks the owner so the two can never be confused.
- **Selection scoping differs.** The MCP `grips` read reflects the current
  selection's cached grips; `entity_grips` answers per handle, generically
  over every entity type (boxed variants included), no selection needed.
- **The never-interpret rule holds on both surfaces.** Even where MCP touches
  custom grips it only routes; the sole writer of meaning is the owning
  plugin, at settle, in its own scope.

---

## Release 1 — the host-operated operation API (API v47–v52)

Release 1 ("civil editing") replaces ad-hoc plugin/host bargains with one
registry of **operations**: a plugin runs a host operation through the op
frames added in API v47 (`PluginRequest::OpInvoke` / `PluginResponse::OpResult`),
and every later operation is a new registry entry, never a new wire variant.
The registry lives in the contract crate (`ocs_plugin_api::ops::builtin_ops`);
the host answers each request under the caps the entry declares.

| Operation | Effect | What it does | Bridge path (MCP) |
|---|---|---|---|
| `ops.catalog@1` | Read | The operation registry with each op's caps, the kind-catalog fingerprint and the read-grant maxima | `ocs_read` op `plugin_ops` |
| `entity.describe@1` | Read | One kind's field catalog: paths, types, units, field references; cached against the catalog fingerprint | `ocs_execute` op `plugin_command` (declared HostOp command) |
| `entity.get@1` | Read | One object's fields by handle, under a read grant | `plugin_command` |
| `entity.page@1` | Read | One collection of an object in bounded pages, under a read grant | `plugin_command` |
| `entity.resolve@1` | Read | Names to handles (no grant needed) | `plugin_command` |
| `entity.aggregate@1` | Read | One field over a collection (count, min, max, sum, mean), under a read grant | `plugin_command` |
| `entity.dependents@1` | Read | What an object belongs to (e.g. a point's groups), under a read grant; answers a `dependents_token` | `plugin_command` |
| `entity.list@1` | Read | The objects of one kind in bounded pages, under a read grant | `plugin_command` |
| `entity.create@1` | Mutate | Create objects of a served kind; carries its undo settings | `plugin_command` |
| `entity.update@1` | Mutate | Change objects; the only op that accepts best-effort items | `plugin_command` |
| `entity.delete@1` | Mutate | Delete objects; all-or-nothing | `plugin_command` |
| `ops.commands@1` | Read | The calling plugin's own declared commands | `ocs_read` op `plugin_commands` |
| `entity.read_grant@1` | Control | Open, extend or drop a read grant | `plugin_command` |
| `entity.stage@1` | Stage | Stage a provisional preview overlay | `plugin_command` |
| `entity.stage_discard@1` | Stage | Discard a staged overlay | `plugin_command` |
| `entity.graphics_set@1` | Stage | Show graphics with existing objects while the drawing is open (API v89) | `plugin_command` |
| `entity.graphics_clear@1` | Stage | Take those graphics away (API v89) | `plugin_command` |
| `solid.boundary@1` | Read | A solid's faces with their surfaces, the edges round each and the faces each edge joins, under a read grant (API v82) | `plugin_command` |
| `drawing.read@1` | Read | The drawing's objects in the contract's own types, in pages, under a read grant (API v90) | `plugin_command` |
| `drawing.layers@1` | Read | The layers, in pages, under a read grant (API v90) | `plugin_command` |
| `drawing.records@1` | Read | The drawing's XRecords in the contract's own types, in pages, under a read grant (API v91) | `plugin_command` |
| `drawing.edits@1` | Read | How whole objects were moved, turned, scaled, mirrored or copied since a document change (API v104) | `plugin_command` |
| `drawing.drawn@1` | Stage | The plugin is done with a document change (API v104) | `plugin_command` |
| `drawing.write@1` | Mutate | Make, change and erase objects, layers and records in the contract's own types; all-or-nothing (API v90, records v91) | `plugin_command` |

Frame caps apply to every op (an op may be tighter): 256 items per request,
64 KiB of JSON per item, 256 KiB per request, 1 MiB per response; reads that
scan document data declare the shared scan cap of 100,000 rows examined.
`drawing.write@1` takes 4,096 items and 64 MiB per request, because a long
object arrives in many items; a host before that takes the common caps, and
`ops.catalog@1` says which. `write_drawing` asks it and splits accordingly.
Writes run under the declaring plugin's identity and only for the kinds its
manifest capability names (`entity.write.cogo_point@1`,
`entity.write.alignment@1`, `entity.write.point_group@1`,
`entity.write.tin_surface@1` in this release). The kinds of release 1 are the
civil records: COGO points, alignments, profiles, point groups and TIN
surfaces.

### Why the plugin API was changed

Before the operation API, a plugin that worked with civil data kept its own
copy of the drawing, changed the copy itself, pushed the result back, and drew
its own panels and tables on a canvas it owned. Every plugin had to get the
host's rules right by itself: undo grouping, validation, what a change means
for dependent objects, how much may be read at once. Two plugins could
disagree with the host and with each other, and the user could not tell which
of them had made a change.

The host-operated design turns this around: the host holds the drawing and
stays its single writer. A plugin sends a request; the host checks it against
its own rules, applies it whole or not at all, lands it as one undo step
carrying the request's label, and bounds every read with a scan cap and a
read budget. The user interface is drawn by the host from the plugin's
declarations, so a plugin writes no drawing code for its controls. The cost
to a plugin author: only operations that exist can be used — a kind the
registry does not serve cannot be written in this release — and a bounded
read needs a read grant held first (see below).

### The relation to the panel scene

A **panel scene** (`ocs_plugin_api::scene::PanelScene`, the panel surface
API of v29) is the panel a plugin draws itself: an ordered root element list
in paint order — groups, rectangles, paths, text — every element carrying a
plugin-assigned `StableId`, with no document reference of its own. The
plugin composes the scene and publishes, or replaces, it with
`HostApi::panel_surface_publish(panel_id, scene)`; the host renders it on
that panel's surface and answers a `SceneRevision`, which rises monotonically
per panel, or a `SurfaceReject` with a code — for a stale base, the host's
current revision, which the sample point editor retries above. A change is a
new scene at a new revision. The host bounds the scene itself (decode budget:
64 levels of nesting, 10,000 elements, 4,096-byte texts) and checks it
structurally before drawing. The bundled sample point editor (`civpt`)
builds its whole panel this way: labels, row rectangles, buttons, its own
pagination and selection highlight, republished on every change.

Release 1 adds the other side of a panel: controls the host draws and fills
itself from the drawing — the host-paged table control of v51, whose child
rows the host pages through the owning plugin's read grant, tree rows, the
object list, row activation, and the panel fields `cell_errors` and `kpis`
served through `update_panel_values` — and declared commands that the host
places in the ribbon and the quad menu.

How the two relate: a publish carries one surface — the scene snapshot, the
semantic widget tree, or the typed-table surface (`PanelSurface`); within a
published scene the plugin draws everything itself, because the scene
element list has no element that embeds a host-served control. The
host-served controls of release 1 ride their own channels (dialog controls
and panel updates), not the scene element list, and the code states no way
to embed one in a scene. So: a scene for what the plugin lays out and draws
itself; host-served controls for showing and editing drawing data with the
host's bounds — the read budget, validation, one undo step — where the host
keeps the view current instead of the plugin republishing. The release 1
commits changed no line of the scene module; the panel scene API is
untouched.

### What a plugin can offer a user with release 1

- Read and page through objects of the served kinds under a bounded budget,
  resolve names to handles, aggregate one field over a collection, and ask
  what an object belongs to.
- Create, change and delete civil records as whole, validated, one-undo-step
  requests (best-effort application for changes on request).
- Declare a command of its own and (once bound, see below) let the user run
  it from the ribbon, the quad menu or the command line, with the arguments
  validated against the command's schema.
- Show host-drawn tables that page through its data and forms of controls,
  including the `cell_errors` and `kpis` panel fields.
- Receive object picks as references and attach custom grips anchored to a
  reference.
- Show provisional previews staged through the host and discard them.
- Keep a validated page cache on the plugin side, served from the cache while
  the revision and catalog fingerprint still match.

### Why the ribbon and menu bindings were touched

The first part of stage S07 gave a plugin declared commands, but a declared
command appeared in no menu and no ribbon: nothing in the user interface
reached it, so a user could not run it. The second part places declared
commands in the ribbon (a declared tab and group) and in the quad menu, and
enables a command by the kinds of the current selection (`applies_to`), so
the host draws and enables the buttons instead of each plugin drawing its own.
One route serves the ribbon, the quad menu and the command line; a command of
kind `Command` is handed to the host's command dispatch, a command of kind
`HostOp` runs its operation under the declaring plugin's identity. A form
shown by the host is **not** part of release 1.

### Declared commands and bindings

A plugin declares up to 256 commands with the keys `id`, `title`, `kind`
(`Command`, `HostOp` or — API v54 — `Recipe`), `op` (HostOp only: the
operation it runs), `input_schema` (HostOp and Recipe: an object schema of
its arguments), `recipe` (Recipe only: the dialect's plan the host runs,
see "The recipe dialect (API v54)") and `undo_label`;
the placement keys `applies_to`, `ribbon` and `quad` say where the host places
and enables the command.
An id is at most 128 characters and one visible word; title and undo label at
most 200 characters; an argument schema at most 10,000 nodes, 32 levels deep
and 256 pattern characters; every other key is refused with a reason, never
ignored. The same limits are checked at load and before a run, from one copy
in the contract crate. The MCP bridge reaches a HostOp command with the
`ocs_execute` op `plugin_command`: it validates the arguments against the
declared schema, then runs the operation under the declaring plugin's
identity, its write capabilities, inside the command's undo step. A command
of a disabled plugin or one whose process is gone is refused, as the list
read refuses it.

The placement keys bind a command to the host's user interface. `applies_to`
names the kinds the command applies to — an absent or empty list is every
kind; at most 16 kinds, each a kind this host serves, of at most 128
characters, and no kind named twice. `ribbon` places a button in the plugin's
own commands tab — `{"tab": …, "group": …, "size": "small"}` with `"size"`
also `"large"`, the titles at most 200 characters — under the `ui.ribbon@1`
capability; one plugin declares one commands tab: the first accepted binding
names it, and a binding naming another tab is dropped with a reason, its
command staying served by the command line and the bridge. `"quad": true`
declares a context-menu entry under the `ui.quad@1` capability, offered for
the kinds of `applies_to`. The host synthesizes the commands tab at load and
joins the quad entries to its quad feed, every button and entry dispatching
the scheme `plugincommand:<plugin id>:<command id>` — one route serves the
ribbon click, the quad pick and typed input alike. The command line
uppercases a typed verb whole, and the route compares the uppercase forms of
both ids, the way the parse refuses a repeated id, so an id is the same in
any letter case, a multi-byte letter included. The host re-enables the
buttons on every selection change: a command with kinds is enabled exactly
while the selection carries one of them, and a command without a list stays
enabled. From that route, a command of kind `Command` — one the plugin
carries out itself — is handed to the host's command dispatch, while kind
`HostOp` runs its operation under the declaring plugin's identity.

### Reads: grants, tokens and the page cache

Six reads take the budget (`entity.get@1`, `entity.page@1`,
`entity.aggregate@1`, `entity.dependents@1`, `entity.list@1`,
`solid.boundary@1`);
`entity.resolve@1`, `entity.describe@1`, `ops.catalog@1` and `ops.commands@1`
do not. `entity.read_grant@1` opens a grant per drawing tab and plugin; a
request above the maxima (1,000,000 rows, 64 MiB, one hour) is cut to the
maximum. A read without a budget left is refused with its reason:
`ReadBudgetExhausted`, no grant held, unknown grant, or expired grant.

`entity.dependents@1` answers a **dependents token** (`dependents_token`,
prefix `OCST1-`), a cursor of the existing page-cursor codec bound to the
revision it was computed at; the host keeps no state for it and recomputes the
closure when it comes back. The closure is known for alignments and profiles
only in this release, so the token binds whatever closure the lookup returns.

The **page cache** is a plugin-side module of the contract crate, with no new
frame: an entry is served only while the revision and the catalog fingerprint
still match, or its stored cursor replays; otherwise it is an ordinary read.
The host sends no field-level change hints; a plugin finds the changed fields
itself from the existing notice of changed objects plus one bounded read of
its cached field paths. Note for authors: the revision of reads and the
version number of the document delta are different counters.

### Picks, grips and previews (API v52)

An object pick is answered as a reference (`ObjectPickRef`, carried by the
new `InteractiveEvent::ObjectPickRef` and the `InteractiveCommand` trait
method at the tail of that trait); the naming of the picked element sits with
the kind registry, the generic pick code names no kind. A custom grip may
anchor to a reference (`PluginGrip::reference`, a serde-default trailing
field an older plugin's bytes decode without). `entity.stage@1` stages a
bounded provisional preview overlay — the existing preview wires, with an
optional `expected_rev` — that the host draws and discards at the end of the
command; `entity.stage_discard@1` discards it earlier. Staging touches no
document data and lands no undo step; an applied stage answer carries no
internal field.

### Graphics shown with existing objects (API v89)

An application that keeps its marks in the data of an ordinary object (an
elevation mark on a polyline) can have them drawn without a single new entity.
The plugin works them out from the drawing and publishes them with
`entity.graphics_set@1`, one item per object:

```json
{ "owner": "2F1", "mode": "append", "expected_rev": 12,
  "parts": [
    { "kind": "line", "a": [1000, 0, 0], "b": [1000, 350, 0] },
    { "kind": "polyline", "points": [[1000, 350, 0], [1800, 350, 0]] },
    { "kind": "fill", "points": [[1000, 0, 0], [950, 80, 0], [1050, 80, 0]], "color": 1 },
    { "kind": "text", "at": [1400, 500, 0], "anchor": "middle_center",
      "value": "+2,500", "height": 175, "style": "Standard" } ] }
```

- **Parts:** `line` (`a`, `b`), `polyline` (`points`, `closed`), `circle`
  (`center`, `radius`), `arc` (`center`, `radius`, `start_deg`, `end_deg`,
  counter-clockwise), `fill` (`points`: three or four, round the edge) and
  `text` (`at`, `value`, `height`, `style`, `rotation_deg`, `width_factor`,
  `anchor`: `baseline`, `bottom`, `middle` or `top`, then `_left`, `_center` or
  `_right`). A part may name a `color` index; everything else, the layer's
  visibility, lock and freeze included, comes from the object.
- **Lineweights (API v107):** a `line`, `polyline`, `circle` or `arc` may name a
  `lineweight` as `drawing.write@1` takes it: millimetres of the list a drawing
  file stores (`0.15`, `0.6`), `"bylayer"`, `"byblock"` or `"default"`. It shows
  with `LWDISPLAY` on and plots as that of a line of the drawing; without it the
  part has the object's. An older host answers `InvalidPart`.
- **Masks (API v106):** `wipeout` (`points`: a polygon of up to 1,000 points at
  one height that does not cross itself; no `color`) hides what is drawn before
  the object, in the background's colour and without a frame, on screen and on a
  plot. The object's own lines, the other parts and what is drawn after the
  object stay in view. A mask alone is not picked, snapped to or counted in ZOOM
  Extents. An older host answers `InvalidPart`.
- **Paper units:** with `"paper_anchor": [x, y, z]` the parts are offsets from
  that point in paper units, drawn times the annotation scale of each view, so
  a 3.5 high label is 3.5 on paper in a 1:75 and in a 1:100 viewport.
- **Parts for one scale (API v107):** `"scales": [{"scale": 50, "parts": [...]}]`
  gives views of that annotation scale a list of their own, for graphics whose
  shape changes with it, such as the strokes of a strip with fixed ends.
  `scale` is how many drawing units a paper unit is: 50 for 1:50. All other
  views show `parts`. At most 32 scales, none twice; every list counts for the
  caps. With a `paper_anchor` these parts are offsets in paper units too.
  Publish them once: a view takes its list by itself, on screen, for a pick and
  on a plot.
- With `append`, the default mode, the object is drawn too. Its parts are
  drawn, plotted, highlighted, picked, window-selected and snapped to with it,
  and count in ZOOM Extents.
- `"mode": "replace"` (API v100) shows the parts in place of the object's own
  lines, for an object that is only the anchor of a symbol. The hidden lines are
  not plotted, highlighted, picked or snapped to; grips, properties, editing and
  the saved file stay the object's. The owner is a line, polyline, circle, arc,
  ellipse, spline, point or text (`UnsupportedOwner` otherwise). One plugin at a
  time replaces an object: a second one gets `OwnerReplaced`, while its `append`
  still works. Switching back to `append`, an empty `parts`, a clear or the end
  of the plugin shows the object again. A host before v100 answers
  `InvalidRequest`, on which a plugin can send the item again with `append`.
- An item replaces what the plugin showed with that object; an empty `parts`
  takes it away, as `entity.graphics_clear@1` does with `{"owner": handle}` or
  `{"all": true}`. The same parts again change nothing.
- With `expected_rev` a request worked out from an older revision is refused
  (`StaleRevision`). All items of a request are applied or none. An object in a
  block definition is refused.
- Caps: 256 parts per object, 100,000 per plugin and drawing, 2,000 points in a
  polyline, 1,000 characters in a text.

Nothing is saved, no undo step opens, the revision and the modified mark stay,
and no document-change notification follows. A plugin may publish from any
notification handler. The graphics follow neither an edit of the object nor a
copy of it: the plugin publishes again on `DocumentChangedDelta`, undo and redo
included. They go with the plugin when it is disabled or stops, and with the
drawing when it is closed or replaced, so publish on `DocumentOpened`, and when
the plugin starts while a drawing is open.

### Plugins free of the codec types (API v90)

The codec's types (`EntityType` and what it holds) change with the file format,
and a plugin that exchanges them is built again each time. A plugin can do
without them:

1. `BuiltinPlugin::codec_free` returns `true`.
2. `plugin.toml` says `wire_schema = "none"` and `api_version = 90` or later.
3. It reads and writes the drawing with `drawing.read@1`, `drawing.layers@1`,
   `drawing.records@1` (API v91) and `drawing.write@1`. Their types are in
   `ocs_plugin_api::drawing`, with `read_drawing`, `read_records` and
   `write_drawing` for whole pages and long objects.

Every host from v90 on loads such a plugin, whatever its own wire schema is.
Everything else works as in any plugin: ribbon, panels, dialogs, interactive
commands, grips, notifications, `ExecuteCommand` and the other operations. The
calls that take or give an entity, a document, a record or a layer in the
codec's types are refused on the plugin's side with a message that names the
call, also when the schemas happen to agree, so the author sees it at once. An
interactive command ends with `Dispatch` of a command of the plugin, which
writes the result, in place of `Commit`.

A read names what it wants and answers one page:

```json
{ "kinds": ["line", "polyline"], "layer": "A-WALL*", "space": "Model",
  "bounds": [0, 0, 5000, 5000], "xdata": ["MY_APP"], "limit": 200 }
```

```json
{ "rev": 12, "next": "2F1", "objects": [
    { "handle": "2F1", "space": "Model", "layer": "A-WALL", "color": "bylayer",
      "linetype": "ByLayer", "linetype_scale": 1.0, "lineweight": "bylayer",
      "visible": true,
      "shape": { "kind": "line", "start": [0, 0, 0], "end": [1000, 0, 0] } } ] }
```

A write is a list of `create`, `update`, `append_points`, `erase` and `layer`
items, from API v91 on also `append_loops`, `append_mesh`, `record`,
`append_record` and `erase_record`, applied in order as one undo step or not at all. The plugin's
declarations list the capability `drawing.write@1`.

```json
{ "update": { "handle": "2F1", "layer": "A-WALL-NEW", "color": [200, 30, 30],
              "xdata": { "MY_APP": [{ "type": "real", "value": 3.5 }] } } }
```

- **Shapes:** `point`, `line`, `circle`, `arc`, `ellipse`, `polyline`,
  `polyline3d`, `spline`, `text`, `mtext` and `block_ref`; from API v91 on also
  `hatch`, `mesh`, `face3d`, `solid`, `image` and `viewport`. Points are world
  coordinates and angles are degrees. Any other object is read as `other` with
  its DXF name: its properties and extended data can be changed and it can be
  erased, its geometry can't be written.
- **An update** changes the fields it names; a `shape` replaces the geometry
  whole and must be of the object's own kind.
- Objects on locked layers, in block definitions' spaces for new objects, and
  unknown layers, linetypes, styles and blocks are refused.
- An answer carries at most 500 vertices of one object, and of a mesh 800
  vertices and faces together. `points_total` says how many there are and
  `points_from` asks for the next ones.
- **Old kinds:** a heavy 2D polyline is read as a `polyline`, a fitted one by the
  vertices it is drawn with, and a polyface mesh as a `mesh`. Their geometry
  can't be written. A hatch bounded by an ellipse or a spline is `other`.

#### Records (API v91)

XRecords hold a plugin's own data in the drawing. A record has a name in a
dictionary, given by its path from the drawing's root:

```json
{ "record": { "path": ["MY_APP", "Roads"], "name": "A1", "entries": [
    { "code": 1, "type": "text", "value": "Main road" },
    { "code": 40, "type": "real", "value": 7.5 },
    { "code": 310, "type": "bytes", "value": [1, 2, 3] } ] } }
```

`record` writes over a record of that name and makes the dictionaries that are
missing, `append_record` goes on with one, and `erase_record` takes one away. The
group code says what kind of value the file stores, and an entry of another
kind is refused. `drawing.records@1` answers the records of a dictionary by name,
`{"path": ["MY_APP", "Roads"]}`, or with `"list_only": true` their names; the
dictionaries inside it are named on the first page. A record longer than one
answer comes in parts, with `entries_total` and `entries_from`.

`tab_id` asks for the records of another open drawing (API v101), such as the one
an object was copied from: what a plugin keeps in that drawing's dictionaries
does not come along with a pasted object. The `tab_id` of a notification names a
drawing, and `host.tab_id()` the one the plugin is called on. The other drawing is only read,
the drawing on screen stays, and `rev` is that of the drawing asked for. The
read grant is the one of the drawing the plugin is called on. A tab that is
closed is refused with `UnknownDrawing`.

#### A folder that belongs to the drawing

A plugin that keeps files for one drawing, such as pictures it fetched, puts
them in a folder beside that drawing and says so in the drawing itself: a record
in the dictionary `OCS_OWN_FOLDERS`, with the folder as its first text:

```json
{ "record": { "path": ["OCS_OWN_FOLDERS"], "name": "MY_APP",
              "entries": [{ "code": 1, "type": "text", "value": "plan_MYAPP" }] } }
```

When the drawing is saved in another folder, that folder goes along and the
drawing refers to the copy. A file that is there already is never replaced: when
it differs, the copy is called `plan_MYAPP-2`. Files outside such a folder stay
where they are, as other drawings may use them.

A drawing without a file has no place beside it. Write the full path of a
folder of your own instead, whose last part is a name for the drawing's folder,
such as `.../drafts/7/MYAPP`. At the first save the files that the drawing refers
to are copied to `<drawing>_MYAPP`, and the record then has that name. So read
the folder from the record each time. A full path counts at the first save only:
in a drawing that has a file, it could have come from someone else and name any
folder of this computer.

#### Records of an object (API v93)

Many programs keep their data in an object's own (extension) dictionary, beside
its extended data. `owner`, the object's handle, addresses a record there; the
path starts at that dictionary, which a write makes when the object has none:

```json
{ "record": { "owner": "2F1", "path": [], "name": "my.mark",
              "entries": [{ "code": 1, "type": "text", "value": "+1.815" }] } }
```

`append_record`, `erase_record` and the query of `drawing.records@1` take
`owner` the same way. A `create` or an `update` writes records together with
the object, which is the way to give a new object its records in one item:

```json
{ "create": { "shape": { "kind": "polyline", "vertices": [[0, 0], [0, 0]] },
              "xdata": { "MY.APP": [{ "type": "int16", "value": 1 }] },
              "records": [{ "name": "my.mark",
                            "entries": [{ "code": 1, "type": "text", "value": "0.000" }] }] } }
```

The object's other records, its handle and its extended data stay as they are.
An object that is gone or on a locked layer is refused, and with it the whole
request. Reading an object does not answer its records; ask
`drawing.records@1` for them with its handle. The plugins hear the owner as a
changed object.

Within `@1` only additions are made: an optional field, or a new shape kind,
which an older plugin reads as `Shape::Unknown`. Any other change is a new
operation beside this one, and the host serves both for a while.

### The recipe dialect (API v54)

A plugin may now declare a command whose kind is `Recipe`. It carries no
operation id; it carries a `recipe` — a plan the host runs on resident data
while the plugin process takes no part. This description carries what the
host serves today: the kinds' catalogs name the paths a recipe can write,
and the alignment kind is read-only in this version — the example is the
point group's member list, the one collection a recipe's writes land
through today:

```json
{ "id": "cvifc.group.members", "title": "Set group members", "kind": "Recipe",
  "input_schema": { "type": "object", "properties": {
      "group": { "type": "string" }, "group_rev": { "type": "integer" },
      "members": { "type": "array", "items": { "type": "integer" } } } },
  "recipe": { "dialect": "recipe@1", "steps": [
    { "op": "Set", "kind": "point_group", "ref": "$args.group",
      "expected_rev": "$args.group_rev", "path": "/civil/point_numbers",
      "value": "$args.members" } ] },
  "undo_label": "Set group members", "applies_to": ["point_group"] }
```

The steps are `Set` (a whole-field set), `SetWhere`, `InsertRows`,
`RemoveRows`, `Create` and `Delete`. Values are literals, argument
references (`$args.NAME`), and references to the declared result of an
earlier step (`$steps.N.ref`, `.kind`, `.rev` — only a `Create` step
declares one, and a created object addresses no selector). A recipe
addresses only objects passed in as arguments or produced by an earlier
step; a literal handle addresses nothing. Caps: 256 steps, 64 KiB of
recipe source, and a per-step affected-row cap of 10,000 that a declared
`row_cap` may only lower.

The registration checks the plan at load beside the host's own field
catalog: the kinds a step names (and, for a delete, the kind of the object
its reference resolves to at run time), the `entity.write.<kind>@1`
capabilities the declarations must list, and every path the steps name — a
host-assigned field, an unknown path, and a field or collection the catalog
marks read-only are refused at registration and refused again at run time.

The run turns each step into the same registry request a direct op serves
(`entity.update@1`, `entity.create@1`, `entity.delete@1`), under the
declaring plugin's identity, inside the one undo step the command's
`undo_label` names, and rolls the whole recipe back when any step refuses
or fails — nothing of it is written. Every existing-object step holds to
the pre-recipe revision: a document that moved since the arguments were
read refuses the whole run with `Conflict`. Selectors resolve once, at
that revision, so a later step's own membership does not turn on an
earlier step's inserted or removed rows.

One recipe run answers one item — `steps`, `applied` and the drawing
revision, or the refusal with the step that carried it — so a recipe over
a station range of a 255-element alignment answers within 4 KiB, whatever
it wrote. The bridge's `plugin_command` reaches a recipe by manifest id
and command id.

### Known limits of this release

- The alignment kind is read-only and the change op serves whole-field sets
  of the kinds it serves, so a recipe's row-form step resolves its rows and
  then serves only through a collection whose write route this version
  carries (the point group's member list); the rest refuse with the op's own
  answer, and the rungs that serve row collections widen the same recipes
  without changing the dialect.
- Only the civil kinds are served; the delete op refuses a kind it does not
  serve by name. `alignment.adjust_gradient@1` does not exist: the host has
  no function for it yet.
- `entity.update@1` refuses a point group that carries record-level overrides
  (`locked`, point style, elevation, raw description): the host's setter would
  silently drop them, so such a group cannot be changed through the plugin
  API in this version. An item that only reorders a point group's member list
  (a set) is applied as no change and lands no undo step.
- The dependents closure is known for alignments and profiles only; a
  dependents token binds whatever closure the lookup returns.
- A table of child rows cannot have direct write bindings: the update
  operation writes whole fields, so a commit on such a table is delivered to
  the plugin instead of applied by the host.
- A real plugin process was not exercised in the tests: they use stand-ins
  for the process, the socket and the drawn user interface.
- Schemas (record and command) are bounded by structure — nodes, depth,
  references, patterns — with no size measure in bytes.
- The read-grant maxima are the host's declared values; a request above them
  is cut to the maximum, not refused.
- A rule that closes or discards state at the end of a command must name
  whose command it is: a LISP batch keeps one undo group across several
  commands of the same plugin.

---

## Region decoders (API v66)

A plugin can read rasters the host does not: an image whose file has an
extension the plugin declares is drawn through the plugin, whole and again
for the part a view or a plot shows, at the pixels it needs, up to the
file's own (the `ocs_model::media::region_decoder` registry, which the
built-in TIFF reader also serves).

- **Declare** the extensions under `region_decoders` in the plugin's
  declarations: `{"region_decoders": [{"name": "ecw", "extensions": ["ecw"]}]}`.
- **Implement** `BuiltinPlugin::region_info(path)` (size and the file's own
  georeference, or `None` for a file the plugin does not read) and
  `BuiltinPlugin::decode_region(path, [x, y, w, h], (out_w, out_h))`
  (exactly `out_w × out_h` RGBA pixels, top row first).
- **Where it runs.** The views and the plot ask from their worker threads.
  The host starts a second instance of the plugin, for decoding alone, the
  first time a file of a declared extension is asked for: a decode then
  neither waits for a command of the plugin (its connection refuses calls
  while one runs) nor holds the connection the user's commands go through.
  That instance serves no document and its notifications are dropped, so
  the two methods must not rely on state a command or a panel set up. One
  that cannot start, or stops, is not started again until the plugins load
  again.
- **Pixels** travel through a file the host creates at its full length for
  each request; the runner maps it and writes the rows
  (`HostRequest::DecodeRegion { pixels }`), and the host reads it back and
  removes it.
- **Lifetime.** The decoders follow the plugins: they are registered when
  plugins load, reload or restart, and removed with the plugin.

## Building & distribution

Build per platform and publish to **GitHub Releases**:

```
cargo build --release        # → target/release/lib<crate>.so | <crate>.dll | lib<crate>.dylib
```

A release attaches one binary per platform plus `plugin.toml`, with the platform
in the asset name so the host can pick the right one:

```
opencad.example-linux-x86_64.so
opencad.example-windows-x86_64.dll
opencad.example-macos-aarch64.dylib
plugin.toml
```

A GitHub Actions matrix workflow (see the example repo / template) cross-builds
and uploads these on a `v*` tag. It also fills `plugin.toml`'s `rustc_version`
and `acadrust_source` placeholders from the CI run's actual toolchain and
resolved dependency, rather than hand-editing them per release — see
`docs/plugin-template/.github/workflows/release.yml` for the exact `sed`
substitutions, including reading `acadrust_source` out of `Cargo.lock`'s
resolved `opencadcodec` package entry (`source = "git+...#<hash>"`) since that's
the same value the host embeds at its own build time. The template's CI pins
`rust-toolchain@stable`, which is a floating target — a real release pipeline
should pin the exact toolchain version the host was built with (check
`crates/ocs_plugin_api/src/version_info.rs`'s embedded value, or the host's
own CI config) rather than trusting "whatever's current stable today" to
keep matching it.

---

## Loading

On startup the host scans `<config>/OpenCADStudio/plugins/<id>/` for a
`plugin.toml` + native library (`src/plugin/external.rs`):

```
<config>/OpenCADStudio/plugins/
  opencad.example/
    plugin.toml
    libocs_example_plugin.so      # any name with the platform extension
```

For each compatible package the host spawns **itself** in runner mode
(`--ocs-plugin-runner <socket> <cdylib>`). The child process loads the `cdylib`
in its own address space and connects back to the host over an `interprocess`
local socket. The runner checks `ocs_plugin_api_version` and refuses on
mismatch, then calls `ocs_plugin_register` to obtain the boxed `BuiltinPlugin`.
Each plugin runs in a separate OS process, so a plugin crash or memory
corruption cannot affect the host or other plugins. Plugin processes stay
**resident for the session**; external plugins merge into the same ribbon and
`try_dispatch` path the host uses and honour the enable/disable set
(`disabled_plugins` in `settings.txt`).

Two timeouts protect the host from a stuck runner:

| Timeout | Env var | Default | Floor | Cap |
|---|---|---|---|---|
| Spawn (connection) | `OCS_PLUGIN_SPAWN_TIMEOUT_SECS` | 90 s (a cold-start AV scan on Windows can legitimately take that long) | — | — |
| Per-call | `OCS_PLUGIN_CALL_TIMEOUT_SECS` | 30 s | `GetManifest`/`GetRibbon` ≥ 5 s, `Dispatch` ≥ 10 s, interactive events/prompt/pick ≥ 2 s | UI-blocking preview ticks (`CursorMove`/`CustomGripMove`) ≤ 2 s, one-step interactive probes ≤ 10 s |
| Proxy read/write (per direction) | `OCS_PLUGIN_PROXY_TIMEOUT_SECS` | 30 s | — | — |

A request routed through the TCP request proxy (the external Python REPL is
the documented consumer) is additionally bounded in TOTAL wall time: four
times the proxy timeout (2 minutes at the default), after which it answers
`TimedOut` ("proxy request exceeded its total deadline") instead of retrying
forever.

A call timeout covers the full round-trip, including any nested plugin→host
requests handled inline. When it fires the host kills the runner's whole
process tree, marks the plugin dead, and reports a `CallTimeout` error via the
normal plugin error path. Nested traffic renews the per-call deadline (a
debugger-paused plugin answers keep-alives), so an ABSOLUTE call budget also
applies to one request: 10× the per-call timeout by default, overridable with
`OCS_PLUGIN_CALL_MAX_SECONDS` (`0` disables the cap). Preview ticks are
capped at 2 s and per-step interactive probes at 10 s regardless of the
global setting, so a slow plugin degrades a command with an honest timeout
instead of freezing the UI for the global budget.

`<config>` is `%APPDATA%` (Windows), `~/Library/Application Support` (macOS), or
`$XDG_CONFIG_HOME` / `~/.config` (Linux).

## Failure handling

| Failure | Behavior |
|---|---|
| Plugin panics | Caught inside the plugin runner child; an error response is returned to the host and stays alive. |
| Plugin crash / hang / malformed message | The host detects a dead process via `try_wait` on the next dispatch or ribbon rebuild; the tab is dropped and an error is logged. |
| Slow or non-responsive call | The per-call timeout (`OCS_PLUGIN_CALL_TIMEOUT_SECS`) fires, kills the runner, and surfaces a `CallTimeout` error. |
| Spawn failure | Reported per-plugin during startup and surfaced in the Plugin Manager / command line. |
| Oversized message | The length-framed transport rejects messages larger than 64 MiB. |

---

## Marketplace

The desktop **Plugin Manager** (`PLUGINS` / `PLUGINMANAGER`, or the Start-page
button) installs plugins from GitHub Releases. In the browser, the same entry
points show a desktop-download notice because marketplace packages are native
dynamic libraries:

- **Curated registry** — [`plugins/registry.json`](../plugins/registry.json) in
  this repo lists discoverable plugins. The host fetches it from `main` at
  runtime and shows each entry under *Available plugins*. To list a plugin, open
  a PR adding `{ "repo", "name", "description" }` (see
  [`plugins/README.md`](../plugins/README.md)); merged PRs reach every user with
  no app update.
- **Manual link** — *Add a repository* (`owner/repo`) for unlisted or private
  dev repos; linked repos persist in `settings.json`.
- **Install / upgrade / reinstall** — pick a release from the dropdown and
  *Install*; the host downloads the platform asset + `plugin.toml` into the
  plugins folder, checking `api_version` first. Reinstalling overwrites and
  clears any stale library; picking a newer release upgrades. Changes take effect
  on the next restart (the running library stays resident).
- **Uninstall** — removes the package folder (effective next restart).
- **Enable/disable** — toggles a loaded plugin's ribbon tab + dispatch without
  uninstalling.

One linked repository is one marketplace entry. A release can carry more
plugins than its own: every `<anything>-<platform>.zip` asset (e.g.
`open-infra-civiel-windows-x86_64.zip`) is a bundle holding one `plugin.toml`
plus library per plugin, at the zip's root or in one folder per plugin, and
*Install* installs them along with the release's own library and
`plugin.toml`. Each plugin keeps its own id, version and API check, and gets
its own entry under the installed plugins. The release's own `plugin.toml`
asset is what the release list reads, so keep it on every release.

---

## Compatibility & ABI

Plugins are loaded as `cdylib`s by a plugin-runner child process. The host spawns
this child from its own executable (`--ocs-plugin-runner` mode), so the runner
and host always share the same `ocs_plugin_api` build. The runner checks
`ocs_plugin_api_version` before any plugin code runs. Each plugin runs in its
own OS process, so a plugin crash or memory-corruption bug cannot take down the
host process itself. The runner loads the plugin library in-process, however,
so API v4+ requires matching `rustc_version` and `acadrust_source` metadata.

A future hardening step is a `#[repr(C)]` vtable (a true C ABI) so binaries built
by any toolchain interoperate — required before trusting prebuilt binaries from
arbitrary build environments.

---

## Roadmap

Done:

- [x] Stable `ocs_plugin_api` crate — dependency-free core + `host` feature
      (`HostApi` / `BuiltinPlugin` / `export_plugin!`).
- [x] Runtime discovery + out-of-process loading (host spawns itself in runner
      mode) with an `api_version` gate and `interprocess` local-socket IPC.
- [x] XDATA helpers, `ModuleEvent::PluginFileDialog`, per-tab plugin state.
- [x] Marketplace — curated registry + manual repo link, install / upgrade /
      reinstall / uninstall, enable/disable.
- [x] Interactive command round-trip over IPC (prompt, point/enter/object-pick).
- [x] Spawn and per-call IPC timeouts so a stuck runner cannot freeze the host.
- [x] External automation (`--mcp` — local stdio MCP/JSON-RPC server for AI
      clients; `--serve` — headless JSON automation server; both drive OCS
      from a separate process without the GUI, per `src/cli.rs`/
      `crates/ocs_mcp/src/mcp.rs`/`app::serve`). This closes the "drive OCS headless from a process" goal
      of issue #29; this line previously and incorrectly listed it as not yet
      started.
- [x] Batched record walks + dirty regions + deterministic attach (v13).
- [x] Parametric display staging + sampling: ramps declared as data
      (polynomial/piecewise/sampled), audited seams, exact carriers, 
      reference-only derived display (v14; the species vocabulary lives in
      plugins — the v2 reshaping of the v14 envelope).
- [x] Plugin class objects: tab-scoped class registry, host-evaluated design
      descriptors (the chain kind first), XDATA identity stamps (squashed
      into the API v14 arc); the grip-edit descriptor hook rides
      `CustomGripResponse` (inert default).

Landed in this branch:

- [x] Descriptor-backed grip drags: the Begin descriptor consumed per
      coalesced move (zero Move frames; the declared `drives` row — the
      v2 `PluginGripAnchor` with its anchor law — plus the response's
      per-move tolerance engage the profile-chain END re-anchor through
      the generic solver; unserved declarations keep the v12 streaming
      path) — the drag's settle stays the plugin's one write window and
      the session tests mirror the grip-edit restage arc.
- [x] Properties-panel parameter editing for plugin class entities: a
      `PluginClassParameter` schema on the declaration, the panel section
      bound to selected class-stamped entities, edits through the session's
      `update_plugin_class_instance_parameter` (XRecord update; one undo
      step), the plugin re-stages from the record-dirty notification.
- [x] The generic ramp kernel (v2): the ramp arms are the whole declared
      vocabulary (polynomial/piecewise/sampled); the exact carriers derive
      generically (the constant plan classes as Line/Arc, the profile
      polynomial-slope class as the one from-end-states Hermite), table
      laws stage measured chords, the Sampled arm carries the stage-time
      cumulative-integral table, and the plan integrator's swing budget
      (65 536 half-radian sub-intervals) keeps the surface hang-free past
      legal-but-absurd curvature data.
- [x] Quad surface (API v15): `register_quad_panels` +
      `BuiltinPlugin::on_quad_action` with `QuadPanelDef`/`QuadItemDef`/
      `QuadActionDef` — entity-bound plugin tabs in the host's quad cursor
      menu (§ "Quad surface (API v15)"), custom icons riding the
      `OwnedIconKind` encoding, command items dispatching host-side with
      target-aligned selection; see [`docs/quad-menu.md`](quad-menu.md) for
      the host P0/P1 (toggles, hover/selection/No-Selection quads, MRU,
      sysvars).

---

## Reference

| Piece | Location |
|-------|----------|
| Contract crate + runtime | [`crates/ocs_plugin_api`](../crates/ocs_plugin_api) |
| Internal API architecture | [`crates/ocs_plugin_api/ARCHITECTURE.md`](../crates/ocs_plugin_api/ARCHITECTURE.md) |
| Plugin runner implementation | [`crates/ocs_plugin_api/src/runner.rs`](../crates/ocs_plugin_api/src/runner.rs) |
| Host spawn logic | [`crates/ocs_plugin_api/src/process.rs`](../crates/ocs_plugin_api/src/process.rs) |
| Host plugin integration | `src/plugin/`, `src/app/plugin_host.rs` |
| Core module registry generator | `build.rs` (writes to `OUT_DIR`, included by `src/modules/registry.rs`) |
| Marketplace + registry | `src/plugin/marketplace.rs`, [`plugins/registry.json`](../plugins/registry.json) |
| Template scaffold | [`docs/plugin-template/`](plugin-template) |
| Live example plugin | [`opencad-example-plugin`](https://github.com/HakanSeven12/opencad-example-plugin) |
