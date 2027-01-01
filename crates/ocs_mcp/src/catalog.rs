//! The advertised tool surface: instructions, the read/execute op lists,
//! and the `tools/list` definitions assembled from `mcp_ops` (execute
//! catalog) and `mcp_intent` (curated tools).
//!
//! The static layer (facades + intent tools) is built once and cached.
//! On top of it sits a dynamic layer: one generated tool per plugin
//! declared HostOp/Recipe command, rebuilt whenever sessions are listed
//! or a plugin reloads (`replace_dynamic`, driven from `tools.rs`). The
//! pinned digest covers the static layer only — it identifies the
//! bridge build, and the plugin set varies per session and over time.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::RwLock;

/// Where a generated plugin-command tool dispatches: the session whose
/// plugin declared it, and the command id within that plugin.
#[derive(Clone)]
pub(crate) struct DynamicRoute {
    pub(crate) session_id: String,
    pub(crate) plugin_id: String,
    pub(crate) command_id: String,
}

/// The built catalog, cached for the process lifetime.
pub(crate) struct Catalog {
    /// Static layer, leaked once at first use.
    tools: &'static Value,
    /// Generated plugin-command tools, in deterministic build order.
    dynamic: RwLock<Vec<Value>>,
    /// Generated tool name → where it dispatches.
    routes: RwLock<HashMap<String, DynamicRoute>>,
    /// Cached merged (static + dynamic) array; invalidated on replace.
    merged: RwLock<Option<Value>>,
}

impl Catalog {
    pub(crate) fn shared() -> &'static Catalog {
        static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
        CATALOG.get_or_init(|| Catalog {
            tools: Box::leak(Box::new(tool_definitions())),
            dynamic: RwLock::new(Vec::new()),
            routes: RwLock::new(HashMap::new()),
            merged: RwLock::new(None),
        })
    }

    /// The static layer only (what the pinned digest covers).
    pub(crate) fn tools(&self) -> &Value {
        self.tools
    }

    /// Static tools plus the current dynamic layer, cached until the
    /// dynamic layer is replaced.
    pub(crate) fn tools_merged(&self) -> Value {
        if let Some(cached) = self.merged.read().unwrap().clone() {
            return cached;
        }
        // Built under the cache's write lock, which `replace_dynamic` also
        // holds while it swaps the layer: a list built from the old layer
        // can never be cached after the swap.
        let mut cache = self.merged.write().unwrap();
        if let Some(cached) = cache.clone() {
            return cached;
        }
        let mut tools = self.tools.as_array().cloned().unwrap_or_default();
        tools.extend(self.dynamic.read().unwrap().iter().cloned());
        let merged = Value::Array(tools);
        *cache = Some(merged.clone());
        merged
    }

    /// Replace the dynamic layer. Returns whether the advertised tool
    /// name set changed (the caller then broadcasts `list_changed`).
    pub(crate) fn replace_dynamic(
        &self,
        tools: Vec<Value>,
        routes: HashMap<String, DynamicRoute>,
    ) -> bool {
        fn names(tools: &[Value]) -> Vec<String> {
            tools
                .iter()
                .filter_map(|tool| tool["name"].as_str().map(str::to_string))
                .collect()
        }
        let mut cache = self.merged.write().unwrap();
        let changed = {
            let mut dynamic = self.dynamic.write().unwrap();
            let changed = names(&dynamic) != names(&tools);
            *dynamic = tools;
            changed
        };
        *self.routes.write().unwrap() = routes;
        *cache = None;
        changed
    }

    /// The dispatch target for a generated tool name, if it is one.
    pub(crate) fn route(&self, name: &str) -> Option<DynamicRoute> {
        self.routes.read().unwrap().get(name).cloned()
    }

    /// Dynamic tool names in advertised order.
    pub(crate) fn dynamic_names(&self) -> Vec<String> {
        self.dynamic
            .read()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_string))
            .collect()
    }
}

/// Build the dynamic layer from per-session `plugin_commands` reads:
/// one tool per declared HostOp/Recipe command (Command-kind commands
/// run through the plugin dispatch, not `plugin_command`, so they are
/// skipped). Deterministic order: plugin, command id, session; name
/// collisions get numeric suffixes in that order.
pub(crate) fn build_dynamic(
    by_session: &[(String, Vec<Value>)],
) -> (Vec<Value>, HashMap<String, DynamicRoute>) {
    struct Entry {
        session_id: String,
        plugin_id: String,
        command_id: String,
        kind: String,
        title: String,
        input_schema: Value,
    }
    let mut entries: Vec<Entry> = Vec::new();
    for (session_id, commands) in by_session {
        for command in commands {
            let kind = command["kind"].as_str().unwrap_or("");
            if kind != "HostOp" && kind != "Recipe" {
                continue;
            }
            let (Some(plugin_id), Some(command_id)) =
                (command["plugin"].as_str(), command["id"].as_str())
            else {
                continue;
            };
            entries.push(Entry {
                session_id: session_id.clone(),
                plugin_id: plugin_id.to_string(),
                command_id: command_id.to_string(),
                kind: kind.to_string(),
                title: command["title"]
                    .as_str()
                    .unwrap_or(command_id)
                    .to_string(),
                input_schema: command["input_schema"].clone(),
            });
        }
    }
    entries.sort_by(|a, b| {
        a.plugin_id
            .cmp(&b.plugin_id)
            .then(a.command_id.cmp(&b.command_id))
            .then(a.session_id.cmp(&b.session_id))
    });
    entries.dedup_by(|a, b| {
        a.session_id == b.session_id
            && a.plugin_id == b.plugin_id
            && a.command_id == b.command_id
    });

    let mut tools = Vec::new();
    let mut routes: HashMap<String, DynamicRoute> = HashMap::new();
    for entry in entries {
        let base = generated_tool_name(&entry.plugin_id, &entry.command_id);
        let mut name = base.clone();
        let mut suffix = 2;
        while routes.contains_key(&name) {
            name = format!("{base}_{suffix}");
            suffix += 1;
        }
        let mut schema = if entry.input_schema.is_object() {
            entry.input_schema.clone()
        } else {
            json!({"type": "object", "additionalProperties": true})
        };
        if let Some(object) = schema.as_object_mut() {
            object
                .entry("type")
                .or_insert_with(|| Value::String("object".into()));
        }
        tools.push(json!({
            "name": name,
            "title": entry.title,
            "description": format!(
                "Run the declared {} command {} of plugin {} on an OpenCADStudio session \
                 (via plugin_command, under the plugin's identity).",
                entry.kind, entry.command_id, entry.plugin_id
            ),
            "inputSchema": schema,
            "outputSchema": execute_output_schema(),
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": entry.kind == "Recipe",
                "idempotentHint": false,
                "openWorldHint": false
            }
        }));
        routes.insert(
            name,
            DynamicRoute {
                session_id: entry.session_id,
                plugin_id: entry.plugin_id,
                command_id: entry.command_id,
            },
        );
    }
    (tools, routes)
}

/// `ocs_cmd_<plugin>_<command>`, sanitized to the tool-name alphabet and
/// capped at 128 chars with a hash suffix when truncation is needed.
fn generated_tool_name(plugin_id: &str, command_id: &str) -> String {
    let raw = format!("ocs_cmd_{plugin_id}_{command_id}");
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.len() <= 128 {
        return sanitized;
    }
    let mut hasher = Sha256::new();
    hasher.update(format!("{plugin_id}\0{command_id}").as_bytes());
    let digest = ocs_io::io::recovery::hex_digest(hasher.finalize());
    format!("{}_{}", &sanitized[..119], &digest[..8])
}
/// Pinned content digest of [`tool_definitions`].
///
/// The `tool_schema_digest_is_pinned` test fails whenever the MCP tool surface
/// changes, so schema drift (new params, renamed tools) is always a conscious,
/// reviewed edit — and clients can detect a stale bridge by comparing digests.
///
/// `block_delete` gained its optional `force` parameter. With API v11
/// `grip_drag` became optional-`handle` (built-in entity grips) plus optional
/// `plugin` (dragging a plugin-declared custom grip, routed to its owner).
/// Sixteen generated intent tools now follow the four facades. `node_graph`
/// joined the execute ops; the action list gained `extraction_outdated`,
/// `print_all` and `recovery_accept`.
/// `input` gained `handles`, so a selection prompt can be handed a set
/// without a round trip through `select`; the dialog actions gained
/// `dialog_discard` and `dialog_cancel`.
/// The attribute form an attributed insertion raises is answerable from a
/// script, so the action list gained `dialog_answer`.
/// Table cells are driven from a script: `table_cell_dialog`,
/// `table_cell_warning`, `table_cell_tab` and `command_submit`.
/// `set_properties` lists its `name` selector and takes a colour as a
/// number or `{"rgb":[r,g,b]}`, which its example shows on a layer.
/// `command_escape` presses Esc once, where `cancel` ends the command.
/// The Block Definition dialog is driveable from a script: its `block_def_dialog`
/// fields cover mode, annotative, orientation, uniform scale, exploding, unit,
/// description and hyperlink. `dialog_ok`, `dialog_discard` and `dialog_cancel`
/// now answer the dirty-close (`BlockEditChanges`) prompt; the Write Block
/// dialog is driveable from a script: `wblock_dialog` fields cover source,
/// block, base point, unit, object mode and path, and `dialog_ok` applies it.
/// Native dock panels are driven through `panel_input` and `panel_button`:
/// form-only input, then the declared synchronous document-bound command.
/// The attribute form pages fifteen rows at a time: `dialog_page`.
/// Layout list/read operations joined the read facade; rename, activate and
/// delete joined layout creation and page-setup writes in the execute facade.
/// Atomic entity common-property writes and direct DGN import joined execute.
/// Fresh xref reads joined the read facade; six direct-reference lifecycle
/// writes joined execute with operation-local unknown-field rejection.
/// The Text Editor tab's windows are driveable from a script: `mtext_dialog`.
/// The enhanced attribute editor joined them: `attr_editor`.
/// Find and Replace is driveable from a script: `find_replace_dialog`.
/// `save` describes its `target_version` as the DWG version.
/// `ocs_capture` / `ocs_render` gained `layout`, `aspect_fit`, and `renderer` (`document_id` on `ocs_capture`) for headless off-screen capture.
/// The surface list of the Create Points > Surface commands: `surface_list_dialog`.
/// The windows of the Create Points tools: `points_tool_dialog`.
/// The windows of the Surfaces menu: `surface_dialog`.
/// The question a drawing with large surfaces asks as it opens: `surface_detail_dialog`.
/// The windows and the layout pallet of the Parcel menu: `parcel_dialog`.
/// The Create Points pallet's bars fold, its point group list drops down and
/// picks, the picked group's properties open, and it floats and docks from a
/// script: `points_pallet`.
/// The Create Points pallet's Point Creation Settings window: `points_settings`.
/// The Traverse Editor pallet and its windows: `traverse_editor`; Traverse
/// Adjustment and its settings: `traverse_adjust`.
/// `wblock` refuses an existing target unless it is given `overwrite`.
/// `query`, `text_search`, `entities_create`, `entities_set`, `entities_transform`,
/// `set_properties`, and `embed_image` gained optional `layout` targeting;
/// the query and text_search filter is a non-empty name, as ocs_read says.
/// `batch` gained `steps_file` and `entities_create` gained `entities_file` for file-backed payloads.
/// `plot` gained `layouts` for ordered multi-layout merged PDF export.
/// `ocs_read`, `ocs_execute`, and `ocs_capture` made `ocs_session_id` optional when one session is open;
/// `ocs_find_text` gained `text` alias; intent tools gained optional `document_id`.
/// `viewport_create` joined execute for declarative Paper Space viewport creation.
/// `block_import` joined execute for importing block definitions from external DWG/DXF files.
/// `takeoff` and `check_clearances` joined `ocs_read` for quantity takeoff and spatial overlap checks.
/// `plugin_reload` joined execute for hot-reloading shadow-copied native plugins.
/// `page_setup_set` gained `roll_width` and `roll_margin` for roll media auto-fit.
/// `compare_captures` joined `ocs_read` for stateless visual diffing of cached captures (with optional `include_diff_image`).
/// `takeoff` gained optional `output_path` and `format` for direct CSV/JSON file export.
/// `draworder` joined execute for declarative front/back/above/below entity reordering.
/// `dialog_inspect` reads what any open native dialog shows: its texts and text fields, with bounds.
/// `check_clearances` gained `size`, `search_radius`, and `step` for clear-placement search near a point.
/// `measure_text` joined `ocs_read` for exact rendered text/MText bounding-box measurement.
/// `blocks` gained `include_definitions` for block definition local extents and entity counts.
/// `hatch_patterns` joined `ocs_read` for offline catalog inspection with base line spacing.
/// `records_create` joined execute for generic serde-backed creation of any document entity type.
/// `script_run` joined execute for synchronous multi-line CAD command scripts in one undo step.
/// `command` joined execute for declarative dispatch of any registered CAD command with typed args and handles.
/// `batch` now allows read-only inspection ops as steps so batches can read, bind, and mutate in one call.
/// `ocs_render` gained `document_id`; `ocs_capture`/`ocs_render` gained `include_spatial`, `fit_layer`, and `visible_layers`; `entities_delete` and `query` gained `layer_prefix` (`layers` on `query`).
/// The action list gained the actions it handled but did not list: `layout_switch`,
/// `plot_printer`, `plot_commit`, `context_menu_customize` and the `pointer_*` events.
/// `ocs_capture` and `ocs_render` gained optional `output_path` to write rendered PNGs directly to disk.
/// `pointer` gained optional `settle`: the rollover is picked while its modifier keys are held.
/// `layout_create` gained `viewport`; `save_verified` became a batch step; `layout` reaches `blocks`;
/// `response_detail: summary` counts a single operation's changes (#5332, #5335).
/// The read ops gained `cui`: the loaded customization files.
/// `page_setup_set` gained `transparency`.
/// `tx_begin`/`tx_commit`/`tx_rollback` and `checkpoint_save`/`checkpoint_restore`/`checkpoint_discard`
/// joined execute; `checkpoint_list` joined read. `batch` gained `atomic` (one held undo
/// transaction, rolled back on failure), batch-level `require`/`expect` assertions and per-step `expect`.
/// `panel_action` presses a list row and, with `toggle` or `button`, the triangle or button of one;
/// `submit` presses Enter in a text field.
/// `clip` joined execute (#5916).
/// `query` `intersections` takes sloping lines and gives their heights (#6402).
/// `action` lists every field its actions read, and `save` its `overwrite`.
#[cfg(test)]
pub(crate) const TOOL_SCHEMA_DIGEST: &str =
    "bf61861eef9081b88984fee88309875cc1a1b88c921df928b54b59918d89da53";

pub const INSTRUCTIONS: &str = "Prefer intent tools: ocs_inspect, ocs_query, ocs_run, ocs_new/open/save, ocs_render. Plugin panels: ocs_panels, ocs_panel_action. ocs_read/ocs_execute: advanced work, explicit envelopes. ocs_session_id is optional with one session. Intent calls need no request_id; reuse one, query uncertain outcomes, never replay a mutation with a new id. Read capabilities/record_schema before unfamiliar ops; entity_schema for creation, validate to preflight. Preserve document_id and revision from state. running/waiting_input are not completion: follow state.command.accepts, options, input_example. Let the geometry kernel do the math. Before delivery, audit target format/version, then save_verified/ocs_save_verified to an absolute path. Announce bridge build on connect/change. Batches: response_detail summary; bindings reuse results; atomic:true + require/expect is all-or-nothing (one undo step or rollback); tx_begin/tx_commit/tx_rollback and checkpoint_* give held transactions/checkpoints. Guides: cad://guides/{name} or ocs_read op guide (workflow, architecture, capture, plugin-panels, batch-bindings). Architecture guide before floorplan work; capture guide before screenshots.";

pub(crate) const READ_OPS: &[&str] = &[
    "state",
    "hello",
    "query",
    "civil_station_offset",
    "civil_surface_stats",
    "civil_surface_mesh",
    "list_objects",
    "get_object",
    "records",
    "record_schema",
    "capabilities",
    "tools",
    "entities",
    "blocks",
    "layers",
    "layouts",
    "xrefs",
    "page_setup_get",
    "header",
    "properties",
    "measure",
    "measure_text",
    "takeoff",
    "check_clearances",
    "snap",
    "grips",
    "history",
    "checkpoint_list",
    "commands",
    "events",
    "operation",
    "batch_result",
    "guide",
    "entity_schema",
    "hatch_patterns",
    "validate",
    "xdata_get",
    "audit",
    "text_search",
    "text_audit",
    "keytips",
    "design_center",
    "plugins",
    "cui",
    "capture",
    "compare_captures",
    "plugin_panels",
    "plugin_ops",
    "plugin_commands",
];
pub(crate) const EXECUTE_OPS: &[&str] = &[
    "new",
    "open",
    "activate",
    "switch_document",
    "run",
    "script_run",
    "command",
    "start",
    "input",
    "cancel",
    "undo",
    "redo",
    "tx_begin",
    "tx_commit",
    "tx_rollback",
    "checkpoint_save",
    "checkpoint_restore",
    "checkpoint_discard",
    "select",
    "property",
    "grip_drag",
    "click",
    "pointer",
    "key",
    "set_properties",
    "panel_input",
    "panel_button",
    "panel_action",
    "plugin_panel_action",
    "action",
    "embed_image",
    "dgn_import",
    "wblock",
    "plot",
    "entities_create",
    "records_create",
    "entities_set",
    "xref_reload",
    "xref_unload",
    "xref_detach",
    "xref_bind",
    "xref_set_path",
    "xref_set_type",
    "entities_delete",
    "clip",
    "entities_transform",
    "node_graph",
    "text_replace",
    "block_define",
    "block_delete",
    "block_import",
    "xdata_set",
    "view_focus",
    "entities_copy_to",
    "group_create",
    "selection_set_save",
    "selection_set_load",
    "user_select",
    "getpoint",
    "close",
    "sysvar",
    "plugin_call",
    "plugin_reload",
    "layout_create",
    "layout_rename",
    "layout_activate",
    "layout_delete",
    "page_setup_set",
    "viewport_create",
    "draworder",
    "plugin_command",
    "file_identity",
    "save",
    "save_verified",
    "stop",
    "batch",
];


/// Every callable tool name: the static layer's, then the dynamic
/// plugin layer's in advertised order.
pub(crate) fn available_tool_names() -> Vec<String> {
    let mut names: Vec<String> = tool_definitions_cached()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    names.extend(Catalog::shared().dynamic_names());
    names
}


#[cfg(test)]
pub(crate) fn execute_request_schema() -> Value {
    crate::mcp_ops::execute_request_schema()
}

// Local references resolve from the tool input schema root, not from request.
pub(crate) fn execute_input_schema() -> Value {
    let (request_schema, defs, dialect) = crate::mcp_ops::execute_request_schema_parts();
    json!({
        "type": "object",
        "properties": {
            "ocs_session_id": {"type": "string", "minLength": 1, "description": "Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},
            "request": request_schema,
            "wait_seconds": {"type": "number", "minimum": 0, "maximum": 60, "default": 30, "description": "Total time to wait for completion before returning."},
            "response_detail": {"type": "string", "enum": ["compact", "summary", "changed_entities", "full"], "default": "compact", "description": "compact returns only state needed for the next edit; summary also replaces batch step results and changes with counts, attention items and a read-only details request (a single operation keeps its result and gets change_count instead of changes); changed_entities also returns current geometry for changed handles; full preserves the complete editor state."}
        },
        "required": ["request"],
        "additionalProperties": false,
        "$defs": defs,
        "$schema": dialect
    })
}

pub(crate) fn read_output_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ok":{"type":"boolean"},"status":{"type":"string"},"code":{"type":"string"},
            "error":{"anyOf":[{"type":"string"},{"type":"null"}]},"document_id":{"type":"integer"},
            "revision":{"type":"integer"},"geometry_revision":{"type":"integer"},
            "camera_revision":{"type":"integer"}
        },
        "required":["ok"],"additionalProperties":true
    })
}

pub(crate) fn execute_output_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ok":{"type":"boolean"},
            "status":{"type":"string","enum":["accepted","running","waiting_input","completed","cancelled","failed"]},
            "request_id":{"type":"string"},"code":{"type":"string"},"error":{"anyOf":[{"type":"string"},{"type":"null"}]},
            "result":{"type":"object"},"changes":{"anyOf":[{"type":"array"},{"type":"null"}]},"state":{"type":"object"}
        },
        "required":["ok"],"additionalProperties":true
    })
}

pub(crate) fn capture_input_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ocs_session_id":{"type":"string","minLength":1,"description":"Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},
            "request_id":{"type":"string","description":"Optional client request id, accepted for schema compatibility and echoed in the result metadata. Captures are not idempotency-keyed."},
            "scope":{"type":"string","enum":["viewport","window"],"default":"viewport","description":"Capture only the drawing viewport by default, or the complete application window."},
            "max_dimension":{"type":"integer","minimum":256,"maximum":4096,"default":1600,"description":"Resize the longest image edge to at most this many pixels."},
            "delivery":{"type":"string","enum":["inline","resource","both"],"default":"inline","description":"Image delivery method: 'inline' embeds base64 in tool content, 'resource' returns an MCP cad:// URI reference without inlining image bytes, 'both' returns both inline image and cad:// URI."},
            "view":{"type":"string","enum":["current","extents","selection","region"],"default":"current","description":"Frame the camera before capture: extents fits all entities, selection fits selected entities, region fits explicit world bounds."},
            "bounds":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"World XY bounding box [min_x, min_y, max_x, max_y] to zoom and fit in view before capturing (used with view: 'region')."},
            "focus_handles":{"type":"array","items":{"type":"string"},"description":"Hex handles of entities to zoom and fit in view before capturing."},
            "highlight_handles":{"type":"array","items":{"type":"string"},"description":"Hex handles of entities to select/highlight before capturing."},
            "annotate":{"type":"boolean","default":false,"description":"Overlay Set-of-Marks numbered tags on visible entities for visual grounding."},
            "include_spatial":{"type":"boolean","default":true,"description":"Include _spatial grounding metadata, annotations, and visible_entities in the capture result (set false to reduce response size when only inspecting the rendered image)."},
            "output_path":{"type":"string","minLength":1,"description":"Optional local file path where a copy of the rendered PNG is written directly."},
            "fit_layer":{"type":"string","minLength":1,"description":"Fit the off-screen capture camera to the bounds of entities on this layer (case-insensitive) in the target layout."},
            "visible_layers":{"type":"array","minItems":1,"items":{"type":"string","minLength":1},"description":"Transiently isolate only matching layers (exact names or wildcard globs like 'PARC_*', case-insensitive) for this off-screen capture without mutating live layer visibility or undo history."},
            "layout":{"type":"string","minLength":1,"description":"Capture a specific layout ('Model' or any paper-space layout name) headlessly off-screen without switching the active GUI tab, moving the live camera, or mutating selection. Defaults aspect_fit to true unless aspect_fit: false is explicitly passed."},
            "aspect_fit":{"type":"boolean","default":false,"description":"Render off-screen with output pixel dimensions fitted to the aspect ratio of the framed bounds/extents (longest edge = max_dimension) instead of the live GUI viewport aspect ratio. On layout captures, defaults to true unless explicitly set false."},
            "renderer":{"type":"string","enum":["auto","gpu","cpu"],"default":"auto","description":"Off-screen rendering backend: 'auto' uses headless wgpu (WYSIWYG canvas) when available and falls back to CPU SVG/resvg, 'gpu' requires headless wgpu, 'cpu' forces vector SVG/resvg rasterization."},
            "document_id":{"type":"integer","minimum":0,"description":"Optional open document id (from ocs_sessions) to capture headlessly off-screen without activating its tab."},
            "tile":{"type":"object","properties":{"level":{"type":"integer","minimum":0,"maximum":6,"description":"Pyramid zoom level (0 = full overview, 1 = 2x2 grid, 2 = 4x4 grid, etc.)."},"x":{"type":"integer","minimum":0,"description":"Tile column index (0-indexed, left-to-right)."},"y":{"type":"integer","minimum":0,"description":"Tile row index (0-indexed, top-to-bottom)."}},"required":["level","x","y"],"description":"Fetch a specific DeepZoom pyramid tile. Automatically computes tile world bounds and frames the camera."},
            "pyramid_manifest":{"type":"boolean","default":false,"description":"If true, generates and returns the complete multiscale pyramid manifest (levels, grid dimensions, tile world spans and resource URIs) in the response metadata."}
        },
        "additionalProperties":true
    })
}

/// The static tool layer, built once for the life of the process (the
/// handshake's merged list is [`Catalog::tools_merged`]; this stays the
/// digest's input). Building allocates a large JSON tree, so it is built
/// once: every handshake and every tools/list asked for it again.
pub(crate) fn tool_definitions_cached() -> &'static Value {
    Catalog::shared().tools()
}

pub fn tool_definitions() -> Value {
    let mut tools = json!([
        {
            "name":"ocs_sessions",
            "description":"List real OpenCADStudio GUI sessions and documents. Launch the installed editor if none is running. On first use, announce the build to the user from the `bridge` object in each result (OpenCADStudio version, build_rev, tool_schema digest); announce again if a later call reports a different build.",
            "inputSchema":{"type":"object","properties":{"launch_if_none":{"type":"boolean","default":true,"description":"Launch OpenCADStudio when no live session exists."}},"additionalProperties":false},
            "outputSchema":{"type":"object","properties":{"result":{"type":"array","items":{"type":"object","properties":{"ok":{"const":true},"session_id":{"type":"string"},"document_id":{"type":"integer"},"revision":{"type":"integer"},"selection":{"type":"array","items":{"type":"string"}},"documents":{"type":"array"}},"required":["ok","session_id","document_id","revision","selection","documents"],"additionalProperties":true}}},"required":["result"],"additionalProperties":false},
            "title":"List OCS sessions","annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_read",
            "description":"Use entity_schema with parameters.type for creation fields/examples; omit type to list. Use validate with parameters.request to check an execute request without running it (no live document checks). Use guide with parameters.name to read workflow, architecture, capture, plugin-panels or batch-bindings guidance (omit name to list). Discover capabilities and record schemas, or read state, complete database records, command manifests, entities, blocks (semantic block instances with attributes, definition tags and dynamic properties), properties, kernel measurements and spatial relationships, history, events or operation status from a live OCS session. Use batch_result with parameters.request_id to retrieve retained batch details without executing steps; available only in the originating MCP connection, for up to 64 retained batches per session.",
            "inputSchema":{"type":"object","properties":{"ocs_session_id":{"type":"string","minLength":1,"description":"Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},"op":{"type":"string","enum":READ_OPS,"default":"state"},"parameters":{"type":"object","description":"Operation-specific filters.","properties":{"layout":{"type":"string","minLength":1,"description":"Layout name for op: page_setup_get; layout filter ('Model' or a Paper Space layout name) for query and text_search; for blocks, the layout whose inserts are listed ('all': model and every paper space layout)."},"request":{"type":"object","description":"Execute request to preflight without dispatch. request_id may be omitted. Batch bindings are checked structurally; result-dependent values require execution."},"name":{"type":"string","description":"Command name, block name/glob, or record name."},"names":{"type":"array","items":{"type":"string"},"description":"Block name or wildcard glob filters (e.g. ['*'], ['DOOR*']) for op: blocks."},"extract_attributes":{"type":"boolean","default":true,"description":"Extract ATTRIB values, ATTDEF defaults, and visible definition text tags (e.g. TAG, DIMS) for op: blocks."},"extract_dynamic_properties":{"type":"boolean","default":true,"description":"Extract dynamic block parameters, visibility states, and lookup values for op: blocks."},"include_anonymous":{"type":"boolean","default":false,"description":"Include unlinked internal anonymous blocks (*U..., *D..., *T...) in op: blocks."},"include_definitions":{"type":"boolean","default":false,"description":"Include block definition metadata (local_bounds, width, height, entity_count) matching name/names globs in op: blocks."},"search":{"type":"string","description":"Case-insensitive command or record-type search."},"find":{"type":"string","description":"Text query string for text_search."},"text":{"type":"string","description":"Alias for find in text_search, or text string to measure in op: measure_text."},"match_case":{"type":"boolean","default":false,"description":"Case-sensitive text search."},"whole_word":{"type":"boolean","default":false,"description":"Match only whole words."},"ignore_accents":{"type":"boolean","description":"Ignore accents/diacritics in text (defaults to true when match_case is false)."},"scope":{"type":"string","enum":["all","active_space","blocks"],"default":"all","description":"Text search scope."},"system_spellcheck":{"type":"boolean","default":false,"description":"Use native OS spell-checker (Windows, macOS, Linux)."},"language":{"type":"string","description":"Language tag for spell-checker (e.g. 'fr-FR', 'en-US', 'de-DE', 'es-ES')."},"suggest":{"type":"boolean","default":true,"description":"Include suggested corrections for misspelled words."},"check_terms":{"type":"array","items":{"type":"string"},"description":"List of terms or suspect misspellings to flag in text_audit."},"dictionary":{"type":"array","items":{"type":"string"},"description":"Known valid words for text_audit dictionary check."},"pairs":{"type":"array","description":"Find/replace pairs for dry-run simulation in text_audit.","items":{"type":"object","properties":{"find":{"type":"string"},"replace":{"type":"string"}},"required":["find","replace"]}},"dry_run_pairs":{"type":"array","description":"Alias for pairs in text_audit.","items":{"type":"object","properties":{"find":{"type":"string"},"replace":{"type":"string"}},"required":["find","replace"]}},"document_id":{"type":"integer","minimum":0},"path":{"type":"string","description":"Optional intended output path for audit; extension determines target format."},"target_format":{"type":"string","enum":["dwg","dxf"],"description":"Intended output format for audit."},"target_version":{"type":"string","enum":["R14","2000","2004","2007","2010","2013","2018","AC1014","AC1015","AC1018","AC1021","AC1024","AC1027","AC1032"],"description":"Intended CAD output version for audit."},"collection":{"type":"string","description":"Record collection, all for records, or omit to discover collections and schema types."},"class":{"type":"string","description":"AECC dictionary family for op: list_objects — a family id (point_group, grading_criteria, grading_criteria_set, grading_group, point_style, label_style) or an exact AECC_* class name; op: get_object takes handle instead. An unknown class lists empty."},"handle":{"type":"string"},"handles":{"type":"array","items":{"type":"string"},"description":"Exact entity or record handles."},"type":{"type":"string","description":"Entity or record type filter; for record_schema, returns its complete type graph and writable field paths."},"layer":{"type":"string","description":"Layer name filter for query; * and ? are wildcards."},"xdata_app":{"type":"string","description":"Only entities carrying XDATA of this application (query)."},"detail":{"type":"string","enum":["summary","geometry","full"],"default":"geometry","description":"Entity detail returned by query."},"fields":{"type":"array","items":{"type":"string"},"description":"Return only these entity fields plus handle."},"paths":{"type":"array","items":{"type":"string"},"description":"Project RFC 6901 JSON Pointer paths relative to record.properties."},"where":{"type":"array","description":"All property filters must match.","items":{"type":"object","properties":{"path":{"type":"string"},"op":{"type":"string","enum":["eq","ne","lt","lte","gt","gte","contains","starts_with","ends_with","in","exists","not_exists"],"default":"eq"},"value":{}},"required":["path"],"additionalProperties":false}},"near":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Rank planar curves by exact kernel distance to this world XY point."},"point":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"World point whose object snap the snap op reports."},"from":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Base point for perpendicular and tangent snaps (snap op)."},"contains_point":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Return closed planar curves containing this world XY point."},"bounds":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"Filter entities whose world XY bounds overlap [min_x,min_y,max_x,max_y]."},"intersections":{"type":"array","items":{"type":"string"},"minItems":2,"maxItems":2,"description":"Return exact kernel intersections between two planar curve handles."},"after":{"type":"integer","minimum":0,"description":"Event cursor."},"request_id":{"type":"string","description":"Operation id to query."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":10000},"station":{"type":"number","description":"Alignment station for op: civil_station_offset."},"offset_distance":{"type":"number","description":"Signed perpendicular distance from the alignment, positive right of travel, for op: civil_station_offset."},"types":{"type":"array","items":{"type":"string"},"description":"Entity type filters for op: takeoff."},"layer_prefix":{"type":"string","description":"Layer prefix filter for query (case-insensitive; optional trailing '*' ignored)."},"layers":{"type":"array","items":{"type":"string"},"description":"List of layer names or wildcard patterns for query (matches if any pattern matches)."},"output_path":{"type":"string","minLength":1,"description":"Optional file path to write grouped takeoff rows directly to disk (CSV or JSON) without returning bulky groups inline for op: takeoff."},"format":{"type":"string","enum":["csv","json"],"description":"Export format when output_path is set for op: takeoff (inferred from extension if omitted)."},"target_layers":{"type":"array","items":{"type":"string"},"description":"Target layer wildcards for op: check_clearances."},"obstacle_layers":{"type":"array","items":{"type":"string"},"description":"Obstacle layer wildcards for op: check_clearances."},"margin":{"type":"number","minimum":0,"description":"Clearance padding margin in drawing units for op: check_clearances."},"size":{"type":"array","items":{"type":"number","exclusiveMinimum":0},"minItems":2,"maxItems":2,"description":"Target box [width, height] for clear-placement search near parameters.near in op: check_clearances."},"search_radius":{"type":"number","exclusiveMinimum":0,"description":"Maximum radial search distance from parameters.near in op: check_clearances."},"step":{"type":"number","exclusiveMinimum":0,"description":"Radial ring step size for clear-placement search in op: check_clearances."},"height":{"type":"number","exclusiveMinimum":0,"default":2.5,"description":"Text height in drawing units for op: measure_text."},"style":{"type":"string","description":"Text style name in the document for op: measure_text (defaults to 'Standard')."},"width":{"type":"number","minimum":0,"description":"Optional MText wrapping column width in drawing units for op: measure_text."},"multiline":{"type":"boolean","default":false,"description":"Measure as MText instead of single-line Text for op: measure_text."},"hash_a":{"type":"string","minLength":1,"description":"First cached capture hash, prefix, cad:// snapshot URI, or 'latest' for op: compare_captures."},"hash_b":{"type":"string","minLength":1,"description":"Second cached capture hash, prefix, cad:// snapshot URI, or 'latest' for op: compare_captures."},"threshold":{"type":"integer","minimum":0,"maximum":255,"default":0,"description":"Per-channel max RGBA delta above which a pixel counts as changed in op: compare_captures."},"merge_distance":{"type":"integer","minimum":1,"maximum":128,"default":8,"description":"Pixel clustering cell size for changed_regions bounding boxes in op: compare_captures."},"max_regions":{"type":"integer","minimum":1,"maximum":256,"default":32,"description":"Maximum number of changed region bounding boxes returned by op: compare_captures."},"include_diff_image":{"type":"boolean","default":false,"description":"When true, renders a highlighted diff overlay PNG (changed pixels in magenta over dimmed baseline) and caches it as a cad:// snapshot resource returned in diff_uri for op: compare_captures."},"handle":{"type":"string"},"handles":{"type":"array","items":{"type":"string"},"description":"Exact entity or record handles."}},"additionalProperties":false}},"additionalProperties":false},
            "outputSchema":read_output_schema(),
            "title":"Read OCS state","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_execute",
            "description":"Execute semantic OCS actions, batch drafting, and mutations. Supports batch creation (entities_create), reference image underlays (embed_image), block definitions (block_define), and block reference insertions (INSERT). Read the architecture guide before floorplan vectorization.",
            "inputSchema":execute_input_schema(),
            "outputSchema":execute_output_schema(),
            "title":"Execute OCS action","annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_capture",
            "description":"Capture the actual current OCS drawing viewport or window as a bounded PNG with optional camera framing, entity highlighting, spatial coordinates and Set-of-Marks annotations. Works quietly in background and overlapped window states without stealing focus. Read the capture guide for annotations, resource delivery and tiling.",
            "inputSchema":capture_input_schema(),
            "title":"Capture OCS window","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        }
    ]);
    tools
        .as_array_mut()
        .expect("tool definitions array")
        .extend(crate::mcp_intent::tool_definitions());
    tools
}

pub(crate) fn tool_schema_digest() -> String {
    static DIGEST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIGEST
        .get_or_init(|| {
            let canonical = serde_json::to_string(tool_definitions_cached()).unwrap_or_default();
            let mut hasher = Sha256::new();
            hasher.update(canonical.as_bytes());
            ocs_io::io::recovery::hex_digest(hasher.finalize())
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::refuse_retired_capture_parameters;
    use crate::mcp_ops::MAX_BATCH_STEPS;
    #[test]
    fn advertises_the_shared_tools() {
        let tools = tool_definitions();
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            &names[..4],
            ["ocs_sessions", "ocs_read", "ocs_execute", "ocs_capture"]
        );
        assert_eq!(names.len(), 22);
        // The build announcement must live in the entry-point tool
        // description: global instructions don't reliably reach agents.
        assert!(
            tools[0]["description"]
                .as_str()
                .unwrap()
                .contains("`bridge`"),
            "ocs_sessions description must point at the bridge build identity"
        );
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], false);
        for tool in [&tools[1], &tools[2], &tools[3]] {
            assert!(
                tool["inputSchema"]["properties"]
                    .get("session_id")
                    .is_none()
            );
            assert!(
                tool["inputSchema"]["properties"]
                    .get("ocs_session_id")
                    .is_some()
            );
        }
        let read_schema = &tools[1]["inputSchema"];
        for op in ["guide", "entity_schema", "validate", "state"] {
            ocs_base::schema_validation::validate_shape(read_schema, &json!({"op":op}), "").unwrap();
        }
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["request"]["required"],
            json!(["op", "request_id"])
        );
        let request_variants = tools[2]["inputSchema"]["properties"]["request"]["anyOf"]
            .as_array()
            .unwrap();
        assert_eq!(request_variants.len(), EXECUTE_OPS.len());
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["request"]["properties"]["steps"]["maxItems"],
            MAX_BATCH_STEPS
        );
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["response_detail"]["default"],
            "compact"
        );
        assert_eq!(
            tools[3]["inputSchema"]["properties"]["scope"]["default"],
            "viewport"
        );
        assert_eq!(
            tools[3]["inputSchema"]["properties"]["delivery"]["default"],
            "inline"
        );
        let find_variant = |op_name: &str| {
            request_variants
                .iter()
                .map(|v| {
                    tools[2]["inputSchema"]
                        .pointer(v["$ref"].as_str().unwrap().strip_prefix('#').unwrap())
                        .expect("operation reference resolves")
                })
                .find(|v| v["properties"]["op"]["enum"][0] == op_name)
                .cloned()
                .unwrap_or_else(|| panic!("variant for {op_name} exists"))
        };
        let run_var = find_variant("run");
        assert_eq!(run_var["properties"]["cmd"]["type"], "string");
        assert!(READ_OPS.contains(&"capabilities"));
        assert!(READ_OPS.contains(&"blocks"));
        assert!(READ_OPS.contains(&"records"));
        assert!(READ_OPS.contains(&"record_schema"));
        assert!(READ_OPS.contains(&"audit"));
        assert!(READ_OPS.contains(&"text_search"));
        assert!(READ_OPS.contains(&"text_audit"));
        assert!(EXECUTE_OPS.contains(&"set_properties"));
        assert!(EXECUTE_OPS.contains(&"save_verified"));
        assert!(EXECUTE_OPS.contains(&"text_replace"));
        assert!(crate::mcp_ops::find_op("text_replace").unwrap().batchable);
        let save_var = find_variant("save_verified");
        assert_eq!(save_var["properties"]["target_version"]["enum"][0], "R14");
        assert_eq!(
            tools[1]["inputSchema"]["properties"]["parameters"]["properties"]["where"]["items"]["properties"]
                ["op"]["enum"],
            json!([
                "eq",
                "ne",
                "lt",
                "lte",
                "gt",
                "gte",
                "contains",
                "starts_with",
                "ends_with",
                "in",
                "exists",
                "not_exists"
            ])
        );
        let set_props_var = find_variant("set_properties");
        assert_eq!(
            set_props_var["properties"]["updates"]["items"]["required"],
            json!(["path", "value"])
        );
        assert!(tools[0].get("outputSchema").is_some());
        assert!(tools[1].get("outputSchema").is_some());
        assert!(tools[2].get("outputSchema").is_some());
    }

    #[test]
    fn tool_titles_are_top_level_and_annotations_allowlisted() {
        // Title lives top-level (2026-07-28 Tool shape), not nested.
        let tools = tool_definitions();
        for tool in tools.as_array().unwrap() {
            assert!(tool["title"].as_str().is_some());
            assert!(tool["annotations"].get("title").is_none());
            let annotations = tool["annotations"].as_object().unwrap();
            for key in annotations.keys() {
                assert!(
                    [
                        "readOnlyHint",
                        "destructiveHint",
                        "idempotentHint",
                        "openWorldHint"
                    ]
                    .contains(&key.as_str()),
                    "unexpected annotation key: {key}"
                );
            }
        }
    }

    #[test]
    fn schema_size_and_defs_structure() {
        let schema = execute_request_schema();
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
        assert!(schema["$defs"]["handle"].is_object());
        assert!(schema["$defs"]["point"].is_object());
        assert!(schema["$defs"]["window"].is_object());
        assert!(schema["$defs"]["batch_step"].is_object());
        let json_str = schema.to_string();
        // Generates cleanly without exponential blowup: compact schema budget
        // accounts for the execute ops (including records_create, script_run,
        // command) and batch read-step schema without duplicating $defs.
        // The declared-command run `plugin_command` (api v47, S07) joined the
        // execute facade, so the budget follows it. The held-transaction and
        // checkpoint ops plus the atomic-batch assertion params joined it
        // next, so the budget follows them too, as it does `clip` and the
        // fields of `action`.
        assert!(
            json_str.len() < 67_000,
            "schema size is {} bytes",
            json_str.len()
        );
    }

    #[test]
    fn execute_schema_shares_operations_and_resolves_local_references() {
        fn check_refs(value: &Value, root: &Value) {
            match value {
                Value::Object(object) => {
                    if let Some(reference) = object.get("$ref") {
                        let pointer = reference.as_str().unwrap().strip_prefix('#').unwrap();
                        assert!(root.pointer(pointer).is_some(), "unresolved {reference}");
                    }
                    for child in object.values() {
                        check_refs(child, root);
                    }
                }
                Value::Array(array) => {
                    for child in array {
                        check_refs(child, root);
                    }
                }
                _ => {}
            }
        }
        let schema = execute_input_schema();
        check_refs(&schema, &schema);
        let standalone = execute_request_schema();
        check_refs(&standalone, &standalone);
        assert!(schema["properties"]["request"].get("$defs").is_none());
        let variants = schema["properties"]["request"]["anyOf"].as_array().unwrap();
        let batch = schema["$defs"]["batch_step"]["anyOf"].as_array().unwrap();
        for (op, variant) in crate::mcp_ops::OPS.iter().zip(variants) {
            assert_eq!(variant, &json!({"$ref":format!("#/$defs/op_{}", op.name)}));
            assert_eq!(batch.contains(variant), op.batchable);
            assert_eq!(
                schema["$defs"][format!("op_{}", op.name)],
                crate::mcp_ops::op_schema(op)
            );
        }

        // Reconstruct the old duplicated layout using the same operation
        // definitions, so the size comparison stays meaningful as ops evolve.
        let mut old = standalone.clone();
        old["anyOf"] = json!(
            crate::mcp_ops::OPS
                .iter()
                .map(|op| crate::mcp_ops::op_schema(op))
                .collect::<Vec<_>>()
        );
        old["$defs"]["batch_step"]["anyOf"] = json!(
            crate::mcp_ops::OPS
                .iter()
                .filter(|op| op.batchable)
                .map(|op| crate::mcp_ops::op_schema(op))
                .collect::<Vec<_>>()
        );
        old["$defs"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| !key.starts_with("op_"));
        let before = old.to_string().len();
        let after = standalone.to_string().len();
        eprintln!("Execute request schema: {before} -> {after} bytes");
        assert!(after * 100 < before * 70, "expected at least 30% reduction");
    }

    #[test]
    fn tool_schema_digest_is_pinned() {
        // If this fails, the MCP tool surface changed: review the diff, then
        // update TOOL_SCHEMA_DIGEST deliberately (never blindly).
        assert_eq!(tool_schema_digest(), TOOL_SCHEMA_DIGEST);
    }

    /// Release 1 coverage (S12a): every operation of the host's registry
    /// must name the bridge call that reaches it, so an operation added to
    /// `builtin_ops()` without a bridge path fails here before it ships.
    /// The bridge pins its tool surface, so a path rides an existing tool:
    /// the two catalog reads are served directly by `ocs_read` ops, and
    /// every other operation is reached through the declared-command run
    /// `plugin_command` (`ocs_execute`), which forwards the operation frame
    /// under the declaring plugin's identity once the plugin declares a
    /// HostOp command that names the operation. The declaration each
    /// operation needs is checked with the host's own command parser, so a
    /// registry operation the validation refuses also fails here.
    #[test]
    fn every_registry_operation_has_a_bridge_path() {
        // (operation, ocs_read op): the host answers both reads from the
        // same registry the operation catalog read serves a plugin.
        const DIRECT_READS: &[(&str, &str)] = &[
            (ocs_plugin_api::ops::OP_CATALOG, "plugin_ops"),
            (ocs_plugin_api::ops::OP_COMMANDS, "plugin_commands"),
        ];
        const COMMAND_RUN: &str = "plugin_command";
        assert!(
            EXECUTE_OPS.contains(&COMMAND_RUN),
            "the declared-command run {COMMAND_RUN} left the execute facade"
        );
        for read_op in ["plugin_ops", "plugin_commands"] {
            assert!(
                READ_OPS.contains(&read_op),
                "the bridge read {read_op} left the read facade"
            );
        }
        let ops = ocs_plugin_api::ops::builtin_ops();
        for op in ops {
            if let Some((_, read_op)) =
                DIRECT_READS.iter().find(|(op_id, _)| *op_id == op.op_id)
            {
                assert!(
                    READ_OPS.contains(read_op),
                    "operation {} names the bridge read {read_op}, which the \
                     bridge does not serve",
                    op.op_id
                );
                continue;
            }
            // The path runs through `plugin_command`, and the run takes
            // only an operation a plugin may declare as a HostOp command;
            // the host's own parser is the gate the declaration passes.
            let id = format!(
                "bridge_path_{}",
                op.op_id.replace(['.', '@'], "_")
            );
            let declarations = serde_json::json!({
                "commands": [{
                    "id": id,
                    "title": "Coverage: the bridge path of one operation",
                    "kind": "HostOp",
                    "op": op.op_id,
                    "input_schema": { "type": "object" },
                    "undo_label": "Coverage",
                }]
            });
            let known = |_: &str| true;
            let (commands, problems) = ocs_plugin_api::ops::parse_declared_commands(
                &declarations,
                &ocs_plugin_api::ops::DeclaredCommandGate::kinds_only(
                    ocs_plugin_api::manifest::API_VERSION,
                    &known,
                ),
            );
            assert!(
                problems.is_empty(),
                "operation {} cannot be declared for the bridge run: {}",
                op.op_id,
                problems.join("; ")
            );
            assert_eq!(commands.len(), 1, "operation {}", op.op_id);
            assert_eq!(
                commands[0].op.as_deref(),
                Some(op.op_id),
                "operation {}",
                op.op_id
            );
        }
    }

    #[test]
    fn all_op_examples_pass_pre_dispatch_validation() {
        for op in crate::mcp_ops::OPS {
            let mut req: Value = serde_json::from_str(op.example)
                .unwrap_or_else(|e| panic!("invalid json example for {}: {e}", op.name));
            if let Some(obj) = req.as_object_mut() {
                obj.insert("request_id".into(), Value::String("example-id".into()));
            }
            let res = crate::mcp_ops::validate_request(&req, false);
            assert!(
                res.is_ok(),
                "example for op '{}' failed validation: {:?}",
                op.name,
                res.err()
            );

            if op.batchable {
                let mut batch_req: Value = serde_json::from_str(op.example).unwrap();
                if let Some(obj) = batch_req.as_object_mut() {
                    obj.remove("request_id");
                }
                let b_res = crate::mcp_ops::validate_request(&batch_req, true);
                assert!(
                    b_res.is_ok(),
                    "batch example for op '{}' failed validation: {:?}",
                    op.name,
                    b_res.err()
                );
            }
        }
    }

    #[test]
    fn capture_accepts_optional_request_id() {
        // Strict clients insist on sending request_id even though capture
        // is not idempotency-keyed: declare it optional so they can.
        let tools = tool_definitions();
        let capture = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ocs_capture")
            .unwrap();
        let prop = &capture["inputSchema"]["properties"]["request_id"];
        assert_eq!(prop["type"], "string");
        assert!(
            !capture["inputSchema"]
                .get("required")
                .and_then(Value::as_array)
                .is_some_and(|req| req.contains(&json!("request_id")))
        );
    }

    #[test]
    fn capture_does_not_advertise_a_visual_diff() {
        let tools = tool_definitions();
        let capture_tool = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ocs_capture")
            .expect("ocs_capture tool exists");
        let props = &capture_tool["inputSchema"]["properties"];
        for retired in ["diff", "diff_mode", "reset_diff_baseline"] {
            assert!(
                props.get(retired).is_none(),
                "ocs_capture still advertises '{retired}'"
            );
        }
        assert_eq!(props["delivery"]["type"], "string");

        for retired in ["diff", "diff_mode", "reset_diff_baseline"] {
            let mut arguments = json!({"ocs_session_id": "s1"});
            arguments[retired] = json!(true);
            let error = refuse_retired_capture_parameters(&arguments)
                .expect_err("the retired parameter must be refused, not ignored");
            assert!(
                error.contains(retired),
                "'{retired}' must be named in the refusal: {error}"
            );
        }
        assert!(refuse_retired_capture_parameters(&json!({"ocs_session_id": "s1"})).is_ok());
    }

    #[test]
    fn capture_schema_exposes_layout_and_aspect_fit() {
        let schema = capture_input_schema();
        let props = schema["properties"].as_object().unwrap();
        assert_eq!(props["layout"]["type"], "string");
        assert_eq!(props["layout"]["minLength"], 1);
        assert_eq!(props["aspect_fit"]["type"], "boolean");
        assert_eq!(props["aspect_fit"]["default"], false);
        assert_eq!(props["renderer"]["type"], "string");
        assert_eq!(props["renderer"]["enum"], json!(["auto", "gpu", "cpu"]));
        assert_eq!(props["renderer"]["default"], "auto");
        assert_eq!(props["document_id"]["type"], "integer");
        assert_eq!(props["document_id"]["minimum"], 0);

        let required = schema
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(!required.contains(&json!("layout")));
        assert!(!required.contains(&json!("aspect_fit")));
        assert!(!required.contains(&json!("renderer")));
        assert!(!required.contains(&json!("document_id")));
        assert!(!required.contains(&json!("ocs_session_id")));
    }

    #[test]
    fn find_text_accepts_text_alias_and_audit_accepts_document_id() {
        let tools = tool_definitions();
        let list = tools.as_array().unwrap();
        let find_text = list.iter().find(|t| t["name"] == "ocs_find_text").unwrap();
        ocs_base::schema_validation::validate_shape(
            &find_text["inputSchema"],
            &json!({"text":"DOOR","layout":"Layout1"}),
            "",
        )
        .expect("ocs_find_text accepts text alias and layout");

        let audit = list.iter().find(|t| t["name"] == "ocs_audit").unwrap();
        ocs_base::schema_validation::validate_shape(
            &audit["inputSchema"],
            &json!({"document_id": 1, "target_format": "dwg"}),
            "",
        )
        .expect("ocs_audit accepts optional document_id");
    }
}

#[cfg(test)]
mod dynamic_tests {
    use super::*;

    fn commands() -> Vec<Value> {
        vec![
            json!({
                "plugin": "test.civil.plugin",
                "id": "test.make_point",
                "title": "Make Point",
                "kind": "HostOp",
                "input_schema": {
                    "type": "object",
                    "properties": {"kind": {"type": "string"}},
                    "required": ["kind"],
                    "additionalProperties": false
                }
            }),
            json!({
                "plugin": "test.civil.plugin",
                "id": "test.rebuild_surface",
                "title": "Rebuild Surface",
                "kind": "Recipe",
                "input_schema": {"type": "object", "properties": {}}
            }),
            json!({
                "plugin": "test.civil.plugin",
                "id": "test.spawn_dialog",
                "title": "Spawn Dialog",
                "kind": "Command",
                "input_schema": {"type": "object"}
            }),
            json!({"plugin": "no.id.here", "id": "x", "kind": "HostOp"}),
        ]
    }

    #[test]
    fn build_dynamic_generates_tools_and_skips_command_kind() {
        let by_session = vec![("s1".to_string(), commands())];
        let (tools, routes) = build_dynamic(&by_session);
        // HostOp + Recipe become tools; Command-kind is skipped (it runs
        // through the plugin dispatch, not plugin_command).
        assert_eq!(tools.len(), 3);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        // Deterministic order is (plugin, command, session): the
        // no.id.here entry sorts before test.civil.plugin.
        assert_eq!(
            names,
            vec![
                "ocs_cmd_no_id_here_x",
                "ocs_cmd_test_civil_plugin_test_make_point",
                "ocs_cmd_test_civil_plugin_test_rebuild_surface",
            ]
        );
        let route = &routes["ocs_cmd_test_civil_plugin_test_make_point"];
        assert_eq!(route.session_id, "s1");
        assert_eq!(route.plugin_id, "test.civil.plugin");
        assert_eq!(route.command_id, "test.make_point");
        // Declared schemas pass through; a missing one gets the permissive default.
        assert_eq!(tools[1]["inputSchema"]["required"], json!(["kind"]));
        assert_eq!(tools[0]["inputSchema"]["type"], "object");
        // Recipes are flagged destructive; HostOps are not pre-judged.
        assert_eq!(tools[1]["annotations"]["destructiveHint"], false);
        assert_eq!(tools[2]["annotations"]["destructiveHint"], true);
        assert_eq!(tools[1]["title"], "Make Point");
    }

    #[test]
    fn build_dynamic_dedupes_collisions_and_caps_name_length() {
        let cmd = json!({
            "plugin": "p.plugin",
            "id": "same.cmd",
            "title": "Same",
            "kind": "HostOp",
            "input_schema": {"type": "object"}
        });
        let by_session = vec![
            ("s1".to_string(), vec![cmd.clone()]),
            ("s2".to_string(), vec![cmd]),
        ];
        let (tools, routes) = build_dynamic(&by_session);
        assert_eq!(tools.len(), 2);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names[0], "ocs_cmd_p_plugin_same_cmd");
        assert_eq!(names[1], "ocs_cmd_p_plugin_same_cmd_2");
        assert_eq!(routes[names[0]].session_id, "s1");
        assert_eq!(routes[names[1]].session_id, "s2");

        let long = generated_tool_name(&"p".repeat(80), &"c".repeat(80));
        assert_eq!(long.len(), 128);
        assert!(long.starts_with("ocs_cmd_"));
    }
}
