//! Managed mode for the MCP adapter: with `OPENAEC_BEHEERD=1` every file an
//! agent names stays inside the work folder `OPENAEC_MAP`.
//!
//! The OpenAEC SuperCloud runs Open CAD Studio for one person, with their files
//! in one folder. An agent there may read and write those files and nothing
//! else. The adapter checks each request an agent sends ([`guard`]) before it
//! reaches the editor, by the rule its op has in [`rule`]:
//!
//! - A file field is confined ([`Mode::confine`]): its real path, after every
//!   symbolic link, must lie in the work folder. A file that does not exist
//!   yet is judged by its longest existing parent, and `..` is refused in the
//!   rest. A relative path is relative to the work folder. The work folder
//!   may hold no symbolic link and no file with more than one hard link, or a
//!   name inside it could still reach a file outside. Without a usable
//!   `OPENAEC_MAP` no file is allowed at all.
//! - An op that can reach files the adapter cannot see (keyboard shortcuts,
//!   raw pointer events, most UI actions, node graph edits) is refused.
//! - A typed command (`run`, `start`) must be one command that the host runs
//!   without files ([`HOST_COMMANDS`]), or one a loaded plugin claims by its
//!   command prefix: plugin commands confine their own file arguments.
//! - Execute requests may carry only the fields their op declares, so a field
//!   the editor reads but the schema does not list cannot carry a file.
//!
//! The check runs just before a request is sent, but the editor opens the file
//! afterwards: a link created in that window is not seen. Closing that race
//! needs the opener, not this adapter - a no-follow open in the editor, which
//! is a separate change. Managed mode therefore guards against the files an
//! agent names, not against concurrent changes to the work folder (and on
//! Windows a hard link is not counted: stable Rust exposes no link count).
//!
//! The same rules as Open Infra Studio's MCP server (`confine`, `_no_links`,
//! `work_folder`) and its plugin (`Mode::confine`, `real_path`, `no_links`).

use serde_json::{json, Map, Value};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// Where an agent's files may be.
pub(crate) enum Mode {
    /// Not managed: the adapter does not limit files.
    Free,
    /// Managed: the real work folder, or why there is none.
    Managed(Result<PathBuf, String>),
}

impl Mode {
    pub(crate) fn from_env() -> Mode {
        if std::env::var("OPENAEC_BEHEERD").as_deref() != Ok("1") {
            return Mode::Free;
        }
        Mode::Managed(work_folder(std::env::var_os("OPENAEC_MAP")))
    }

    pub(crate) fn managed(&self) -> bool {
        matches!(self, Mode::Managed(_))
    }

    /// A file an agent names: as given outside managed mode; in managed mode
    /// its real path inside the work folder, or why not.
    pub(crate) fn confine(&self, path: &str) -> Result<String, String> {
        let root = match self {
            Mode::Free => return Ok(path.to_string()),
            Mode::Managed(Err(why)) => return Err(why.clone()),
            Mode::Managed(Ok(root)) => root,
        };
        let odd = |c: char| {
            c == '"'
                || c.is_control()
                || c == '\u{2028}'
                || c == '\u{2029}'
                || (c.is_whitespace() && c != ' ')
        };
        if path.trim().is_empty() || path.chars().any(odd) || (cfg!(unix) && path.contains('\\')) {
            return Err(format!(
                "path {path:?}: empty, or with a quote, backslash, control character or whitespace other than a space"
            ));
        }
        no_links(root)?;
        let outside = || {
            format!(
                "path {path:?} is outside the work folder {}",
                root.display()
            )
        };
        let real = real_path(&plain(root).join(path)).ok_or_else(outside)?;
        if !real.starts_with(root) {
            return Err(outside());
        }
        real.into_os_string()
            .into_string()
            .map_err(|_| format!("path {path:?}: its real path is not valid UTF-8"))
    }
}

/// `OPENAEC_MAP` as a real path: an existing absolute folder.
fn work_folder(raw: Option<OsString>) -> Result<PathBuf, String> {
    raw.map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir())
        .and_then(|path| path.canonicalize().ok())
        .ok_or_else(|| {
            "managed mode without a work folder: OPENAEC_MAP is not an existing absolute folder, so no file may be used".to_string()
        })
}

/// `root` without the `\\?\` prefix Windows gives a canonical path, so an
/// agent's path joined to it is parsed as Windows parses paths (`/` and `\`
/// both separate, `..` climbs). Elsewhere `root` itself.
fn plain(root: &Path) -> PathBuf {
    let text = root.to_string_lossy();
    if cfg!(windows) {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    root.to_path_buf()
}

/// The real path of a file that may not exist yet: the longest existing
/// part resolved, the rest appended; `None` when the rest climbs (`..`).
fn real_path(path: &Path) -> Option<PathBuf> {
    let mut tail = Vec::new();
    let mut head = path.to_path_buf();
    loop {
        if let Ok(real) = head.canonicalize() {
            let mut out = real;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        let name = head.file_name()?.to_os_string();
        let mut parts = Path::new(&name).components();
        if !matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        ) {
            return None;
        }
        tail.push(name);
        head = head.parent()?.to_path_buf();
    }
}

/// Refuse a work folder that holds a symbolic link, or a file with more than
/// one hard link: a name inside the folder could then reach a file outside.
fn no_links(root: &Path) -> Result<(), String> {
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
            let path = entry.path();
            let meta =
                std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if meta.file_type().is_symlink() || (meta.is_file() && hard_links(&meta) > 1) {
                return Err(format!(
                    "{}: a symbolic or hard link in the work folder; managed mode allows none",
                    path.display()
                ));
            }
            if meta.is_dir() {
                todo.push(path);
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn hard_links(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

/// Stable Rust has no link count on Windows; the check is Unix-only there.
#[cfg(not(unix))]
fn hard_links(_: &std::fs::Metadata) -> u64 {
    1
}

/// How managed mode treats one op.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    /// Touches no file an agent names.
    Free,
    /// These fields are files: each one present is confined and replaced by
    /// its real path.
    Files(&'static [&'static str]),
    /// Can reach files the adapter cannot check: refused.
    Refused,
    /// Checked by its own code in [`guard`].
    Own,
}

/// The rule for every op the adapter forwards (`READ_OPS` and `EXECUTE_OPS`
/// in `mcp.rs`). An op without a rule is refused; a test keeps the lists and
/// this table in step.
pub(crate) fn rule(op: &str) -> Option<Rule> {
    use Rule::*;
    Some(match op {
        // Reads. `audit` uses its path only for the extension; `text_audit`
        // takes a language tag, which the editor checks itself.
        "state"
        | "hello"
        | "query"
        | "civil_station_offset"
        | "civil_surface_stats"
        | "civil_surface_mesh"
        | "list_objects"
        | "get_object"
        // `design_center` is a pure listing read that READ_OPS gained
        // without a rule here, which the forwarded-op test catches.
        | "design_center"
        | "records"
        | "record_schema"
        | "capabilities"
        | "tools"
        | "entities"
        | "blocks"
        | "layers"
        | "layouts"
        | "xrefs"
        | "page_setup_get"
        | "header"
        | "properties"
        | "measure"
        | "snap"
        | "grips"
        | "history"
        | "checkpoint_list"
        | "commands"
        | "events"
        | "operation"
        | "batch_result"
        | "guide"
        | "entity_schema"
        | "validate"
        | "xdata_get"
        | "audit"
        | "text_search"
        | "text_audit"
        | "keytips"
        | "cui"
        | "plugins"
        | "plugin_panels"
        | "plugin_ops"
        | "plugin_commands"
        | "check_clearances"
        | "measure_text" => Free,
        // Answered by the adapter itself: the built-in hatch catalog, and a
        // comparison of captures it cached.
        "hatch_patterns" | "compare_captures" => Free,
        // The capture tool writes its own temporary file; the bare read op
        // never reaches the editor.
        "capture" => Refused,
        // `takeoff` can write its rows to a file instead of answering them.
        "takeoff" => Files(&["output_path"]),

        // Drawing content, views, selections and documents already open.
        // Plugin calls and plugin panels are the plugin's to confine.
        "activate"
        | "switch_document"
        | "cancel"
        | "undo"
        | "redo"
        | "tx_begin"
        | "tx_commit"
        | "tx_rollback"
        | "checkpoint_save"
        | "checkpoint_restore"
        | "checkpoint_discard"
        | "select"
        | "grip_drag"
        | "entities_set"
        | "entities_delete"
        | "clip"
        | "entities_transform"
        | "text_replace"
        | "block_define"
        | "block_delete"
        | "xdata_set"
        | "view_focus"
        | "entities_copy_to"
        | "group_create"
        | "selection_set_save"
        | "selection_set_load"
        | "user_select"
        | "getpoint"
        | "close"
        | "sysvar"
        | "plugin_call"
        | "panel_input"
        | "panel_button"
        | "panel_action"
        | "plugin_panel_action"
        | "plugin_command"
        | "layout_create"
        | "layout_rename"
        | "layout_activate"
        | "layout_delete"
        | "xref_unload"
        | "xref_detach"
        | "xref_set_type"
        | "draworder"
        | "viewport_create"
        | "file_identity"
        | "stop" => Free,
        // A batch is checked step by step as its steps run; a file of steps
        // is confined before the adapter reads it.
        "batch" => Files(&["steps_file"]),

        "new" => Files(&["template"]),
        "open" | "embed_image" | "dgn_import" | "xref_set_path" | "save_verified" => {
            Files(&["path"])
        }
        "wblock" => Files(&["path", "template"]),
        "block_import" => Files(&["source_path"]),

        // A script is many typed commands, or a file of them the adapter
        // cannot read line by line: type them one at a time with `run`.
        // Reloading a plugin loads its code again from its own folder.
        "script_run" | "plugin_reload" => Refused,

        // A double click opens an embedded OLE package in another program,
        // and a shortcut can run any command.
        "click" | "pointer" | "key" => Refused,

        "run" | "start" | "command" | "input" | "action" | "property" | "set_properties"
        | "entities_create" | "records_create" | "plot" | "page_setup_set" | "save"
        | "xref_reload" | "xref_bind" | "node_graph" => Own,
        _ => return None,
    })
}

/// Commands an agent may type in managed mode: the host runs them without a
/// file, a dialog that picks one, or another command. Checked one by one in
/// the dispatch code. Left out on purpose: everything that reads or writes
/// a file (OPEN, SAVEAS, SCRIPT, INSERT, ATTACH, -VIEW for its background
/// image, LINETYPE, ...), aliases, and system variables.
pub(crate) const HOST_COMMANDS: &[&str] = &[
    // Draw
    "LINE",
    "PLINE",
    "CIRCLE",
    "ARC",
    "ELLIPSE",
    "POINT",
    "SPLINE",
    "RECTANG",
    "RECT",
    "POLYGON",
    "RAY",
    "XLINE",
    "3DPOLY",
    "DONUT",
    "REVCLOUD",
    "REGION",
    "BOUNDARY",
    "HATCH",
    "TEXT",
    "MTEXT",
    "MLINE",
    // Modify
    "MOVE",
    "COPY",
    "ROTATE",
    "SCALE",
    "MIRROR",
    "ERASE",
    "TRIM",
    "EXTEND",
    "OFFSET",
    "FILLET",
    "CHAMFER",
    "BREAK",
    "JOIN",
    "EXPLODE",
    "STRETCH",
    "ARRAY",
    "ARRAYRECT",
    "ARRAYPOLAR",
    "ARRAYPATH",
    "PEDIT",
    "SPLINEDIT",
    "REVERSE",
    "ALIGN",
    "LENGTHEN",
    "ADDVERTEX",
    "DELVERTEX",
    "MATCHPROP",
    "DRAWORDER",
    "TXTEXP",
    "CHPROP",
    "COLOR",
    // Inquiry
    "DIST",
    "ID",
    "AREA",
    "MEASUREGEOM",
    "LIST",
    // View
    "ZOOM",
    "PAN",
    "REGEN",
    "REGENALL",
    "UCS",
    "PLAN",
    "VSCURRENT",
    "3DORBIT",
    // Annotate
    "DIM",
    "QDIM",
    "DIMLINEAR",
    "DIMALIGNED",
    "DIMANGULAR",
    "DIMRADIUS",
    "DIMDIAMETER",
    "DIMARC",
    "DIMORDINATE",
    "DIMBASELINE",
    "DIMCONTINUE",
    "LEADER",
    "MLEADER",
    "-DIMSTYLE",
    // Parametric
    "GEOMCONSTRAINT",
    "GCCOINCIDENT",
    "GCCOLLINEAR",
    "GCPARALLEL",
    "GCPERPENDICULAR",
    "GCTANGENT",
    "GCSYMMETRIC",
    "GCHORIZONTAL",
    "GCVERTICAL",
    "GCEQUAL",
    "GCCONCENTRIC",
    "DELCONSTRAINT",
    // Model
    "BOX",
    "CYLINDER",
    "CONE",
    "SPHERE",
    "TORUS",
    "WEDGE",
    "EXTRUDE",
    "REVOLVE",
    "SWEEP",
    "LOFT",
    "UNION",
    "SUBTRACT",
    "INTERSECT",
    "PRESSPULL",
    // Layers and blocks
    "-LAYER",
    "-BLOCK",
];

/// UI actions an agent may take in managed mode: they answer prompts and
/// forms, toggle drawing aids, and commit or cancel text, but never pick,
/// open or write a file, run a typed command, or install anything.
pub(crate) const ACTIONS: &[&str] = &[
    "anno_scale_prompt",
    "close_document",
    "close_modal",
    "command_escape",
    "conversion_loss_back",
    "dialog_answer",
    "dialog_cancel",
    "dialog_discard",
    "dialog_page",
    "external_change_cancel",
    "grip_menu_pick",
    "hatch_boundary_warning",
    "hatch_panel",
    "layer_current",
    "layer_frozen",
    "layer_locked",
    "layer_visible",
    "matchprop_settings",
    "mtext_cancel",
    "mtext_commit",
    "mtext_insert",
    "redo",
    "ribbon_tab",
    "text_commit",
    "text_input",
    "toggle_grid",
    "toggle_layers",
    "toggle_ortho",
    "toggle_properties",
    "toggle_snap",
    "undo",
    "view_home",
    "zoom_extents",
];

/// Node graph actions that neither run the graph nor save or load it: a
/// graph runs after every edit, and its nodes read and write files.
const NODE_GRAPH_ACTIONS: &[&str] = &["library", "state", "show", "hide"];

/// Words that mark a record field as a file (or a font, which is read from
/// a file): `xref_path`, `file_name`, `big_font_file`, `plot_style_sheet`.
const FILE_WORDS: &[&str] = &[
    "path",
    "paths",
    "file",
    "files",
    "filename",
    "filenames",
    "filepath",
    "font",
    "fonts",
    "sheet",
    "sheets",
    "stylesheet",
    "dir",
    "directory",
    "folder",
];

/// Fields the editor reads for an op beyond its declared parameters, which
/// managed mode still accepts.
const EXTRA_FIELDS: &[(&str, &str)] = &[("save", "overwrite")];

/// Check one request an agent sent, before it goes to the editor: an
/// `ocs_read` op with its parameters, an `ocs_execute` request, or one
/// resolved batch step. File fields are rewritten to their real paths.
/// `gui` answers the read ops some rules need (`state`, `xrefs`, `plugins`);
/// `client_id` is this adapter's own, which every execute request carries.
pub(crate) fn guard(
    mode: &Mode,
    request: &mut Map<String, Value>,
    client_id: &str,
    gui: &mut dyn FnMut(Value) -> Result<Value, String>,
) -> Result<(), String> {
    if !mode.managed() {
        return Ok(());
    }
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let rule = rule(&op).ok_or_else(|| format!("op {op} has no managed-mode rule"))?;
    if crate::mcp::EXECUTE_OPS.contains(&op.as_str()) {
        let def = crate::mcp_ops::find_op(&op)
            .ok_or_else(|| format!("op {op} has no declared parameters"))?;
        for key in request.keys() {
            let declared = def.params.iter().any(|param| param.name == key.as_str())
                || crate::mcp_ops::ENVELOPE_KEYS.contains(&key.as_str())
                || EXTRA_FIELDS.contains(&(op.as_str(), key.as_str()));
            if !declared {
                return Err(format!(
                    "field {key:?} is not a parameter of {op}; managed mode accepts declared parameters only"
                ));
            }
        }
        // The editor gives a command to the client that started it; an agent
        // may not speak for another client.
        request.insert("client_id".into(), json!(client_id));
    }
    match rule {
        Rule::Free => Ok(()),
        Rule::Refused => Err(format!(
            "{op} is not available in managed mode: it can reach files outside the work folder"
        )),
        Rule::Files(fields) => {
            for field in fields {
                confine_field(mode, request, field)?;
            }
            Ok(())
        }
        Rule::Own => own(mode, &op, request, gui),
    }
}

fn own(
    mode: &Mode,
    op: &str,
    request: &mut Map<String, Value>,
    gui: &mut dyn FnMut(Value) -> Result<Value, String>,
) -> Result<(), String> {
    match op {
        "run" | "start" => {
            let cmd = request
                .get("cmd")
                .and_then(Value::as_str)
                .unwrap_or_default();
            check_command(op, cmd, &mut || plugin_prefixes(&mut *gui))?;
            if op == "run" {
                // One command per call: words the command did not take stay
                // unconsumed instead of starting the next command.
                request.insert("chain".into(), json!(false));
            }
            Ok(())
        }
        "command" => {
            // One command by name; its arguments answer that command's
            // prompts, as `input` does, and stop once it has ended.
            let name = request
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            check_command("start", name, &mut || plugin_prefixes(&mut *gui))?;
            for arg in request
                .get("args")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                check_keys(arg)?;
                if let Some(text) = arg.as_str().or_else(|| arg["text"].as_str()) {
                    check_input_text(text)?;
                }
            }
            Ok(())
        }
        // A file of definitions is confined like a `steps_file` and read
        // here, so its definitions are checked as inline ones are (#5333).
        "entities_create" | "records_create" => {
            for (field, inline) in [("entities_file", "entities"), ("records_file", "records")] {
                if request.get(field).is_some_and(|value| !value.is_null()) {
                    inline_definitions_file(mode, request, field, inline)?;
                }
            }
            check_keys(request.get("entities").unwrap_or(&Value::Null))?;
            check_keys(request.get("records").unwrap_or(&Value::Null))
        }
        "input" => match request.get("text").and_then(Value::as_str) {
            Some(text) => check_input_text(text),
            None => Ok(()),
        },
        "action" => {
            let name = request
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if ACTIONS.contains(&name) {
                Ok(())
            } else {
                Err(format!(
                    "action {name:?} is not available in managed mode; allowed: {}",
                    ACTIONS.join(", ")
                ))
            }
        }
        "property" => {
            let field = request
                .get("field")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if names_a_file(field) {
                return Err(format!(
                    "property {field:?} names a file; not in managed mode"
                ));
            }
            check_keys(request.get("value").unwrap_or(&Value::Null))
        }
        "set_properties" => {
            for update in request
                .get("updates")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let pointer = update
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if pointer
                    .split('/')
                    .any(|segment| names_a_file(&segment.replace("~1", "/").replace("~0", "~")))
                {
                    return Err(format!(
                        "property {pointer:?} names a file; not in managed mode"
                    ));
                }
                check_keys(update.get("value").unwrap_or(&Value::Null))?;
                check_keys(update.get("expected").unwrap_or(&Value::Null))?;
            }
            Ok(())
        }
        "plot" => {
            confine_field(mode, request, "path")?;
            plot_style(mode, request)
        }
        "page_setup_set" => plot_style(mode, request),
        "save" => {
            if request.get("path").is_some_and(|path| !path.is_null()) {
                return confine_field(mode, request, "path");
            }
            // Saving in place writes the drawing's own file: confine that
            // and name it, so the check and the save mean the same file.
            let state = gui(json!({"op":"state"}))?;
            let document = request
                .get("document_id")
                .filter(|id| !id.is_null())
                .cloned()
                .unwrap_or_else(|| state["document_id"].clone());
            let path = state["documents"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["id"] == document)
                .and_then(|entry| entry["path"].as_str())
                .ok_or("the drawing has no file yet; save it with a path in the work folder")?;
            let real = mode.confine(path)?;
            request.insert("document_id".into(), document);
            request.insert("path".into(), json!(real));
            Ok(())
        }
        "xref_reload" | "xref_bind" => {
            // Reload and bind read the reference where the editor found it;
            // the references listed are those of the active drawing.
            let state = gui(json!({"op":"state"}))?;
            let active = state["document_id"].clone();
            match request.get("document_id").filter(|id| !id.is_null()) {
                Some(id) if *id != active => {
                    return Err("activate that drawing first: managed mode checks the references of the active drawing".into())
                }
                Some(_) => {}
                None => {
                    request.insert("document_id".into(), active);
                }
            }
            let id = request
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let wanted =
                hex_id(id).ok_or_else(|| format!("reference id {id:?} is not hexadecimal"))?;
            let listed = gui(json!({"op":"xrefs"}))?;
            let found = listed["xrefs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["id"].as_str().and_then(hex_id) == Some(wanted))
                .ok_or_else(|| format!("no reference {id} in the active drawing"))?;
            let resolved = found["resolved_path"]
                .as_str()
                .ok_or("the reference was not found on disk, so managed mode cannot check where it would be read")?;
            mode.confine(resolved).map(|_| ())
        }
        "node_graph" => {
            let action = request
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("state");
            if NODE_GRAPH_ACTIONS
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(action))
            {
                Ok(())
            } else {
                Err(format!(
                    "node_graph {action} is not available in managed mode: the graph runs after each edit and its nodes read and write files"
                ))
            }
        }
        _ => Err(format!("op {op} has no managed-mode rule")),
    }
}

/// Confine `field` of `request` when it is present.
pub(crate) fn confine_field(
    mode: &Mode,
    request: &mut Map<String, Value>,
    field: &str,
) -> Result<(), String> {
    match request.get(field) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(path)) => {
            let real = mode.confine(path)?;
            request.insert(field.into(), json!(real));
            Ok(())
        }
        Some(_) => Err(format!("{field} must be text")),
    }
}

/// Reads the confined file of `field` into the request as its `inline`
/// array (a JSON array, or an object holding one under `inline`).
fn inline_definitions_file(
    mode: &Mode,
    request: &mut Map<String, Value>,
    field: &str,
    inline: &str,
) -> Result<(), String> {
    if request.get(inline).is_some_and(|value| !value.is_null()) {
        return Err(format!("Supply either {inline} or {field}, not both"));
    }
    confine_field(mode, request, field)?;
    let path = request
        .remove(field)
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    let raw = std::fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {field} '{path}': {error}"))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("Invalid JSON in {field} '{path}': {error}"))?;
    let definitions = match parsed {
        Value::Array(list) => list,
        Value::Object(mut map) => match map.remove(inline) {
            Some(Value::Array(list)) => list,
            _ => return Err(format!("{field} '{path}' must be a JSON array or an object with a '{inline}' array")),
        },
        _ => return Err(format!("{field} '{path}' must be a JSON array or an object with a '{inline}' array")),
    };
    request.insert(inline.into(), Value::Array(definitions));
    Ok(())
}

/// A plot style is a named style (`monochrome.ctb`, found in the drawing's
/// folder or the plot styles folder) or a file: a file is confined.
fn plot_style(mode: &Mode, request: &mut Map<String, Value>) -> Result<(), String> {
    let Some(style) = request.get("plot_style").and_then(Value::as_str) else {
        return confine_field(mode, request, "plot_style");
    };
    let named = !style.is_empty()
        && !style.contains(['/', '\\', ':'])
        && !matches!(style, "." | "..")
        && !style.chars().any(char::is_control);
    if named {
        Ok(())
    } else {
        confine_field(mode, request, "plot_style")
    }
}

/// The declared command prefixes of loaded plugins, from the `plugins` read.
fn plugin_prefixes(
    gui: &mut dyn FnMut(Value) -> Result<Value, String>,
) -> Result<Vec<String>, String> {
    let plugins = gui(json!({"op":"plugins"}))?;
    Ok(plugins["installed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|plugin| plugin["status"] == "loaded")
        .flat_map(|plugin| plugin["commands"].as_array().cloned().unwrap_or_default())
        .filter_map(|prefix| prefix.as_str().map(str::to_ascii_uppercase))
        .collect())
}

/// One typed command for `run` or `start`: a host command from
/// [`HOST_COMMANDS`], or a command in a loaded plugin's namespace (a
/// declared command prefix that ends in `_`, such as `GIS_`).
pub(crate) fn check_command(
    op: &str,
    cmd: &str,
    plugin_prefixes: &mut dyn FnMut() -> Result<Vec<String>, String>,
) -> Result<(), String> {
    if cmd
        .chars()
        .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}' || c == ';')
    {
        return Err("one command per call: no ';', line breaks or control characters".into());
    }
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let Some(first) = words.first() else {
        return Err("cmd is empty".into());
    };
    if words.iter().any(|word| word.starts_with('\'')) {
        return Err("transparent commands ('ZOOM) are not available in managed mode".into());
    }
    if op == "start" && words.len() > 1 {
        return Err("start takes one command name; answer its prompts with input".into());
    }
    let verb = first.trim_start_matches(['_', '.']).to_ascii_uppercase();
    if verb.is_empty()
        || !verb
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("{first:?} is not a command name"));
    }
    if HOST_COMMANDS.contains(&verb.as_str()) {
        return Ok(());
    }
    let claimed = plugin_prefixes()?.iter().any(|prefix| {
        prefix.len() >= 2
            && prefix.ends_with('_')
            && verb.len() > prefix.len()
            && verb.starts_with(prefix.as_str())
    });
    if claimed {
        return Ok(());
    }
    Err(format!(
        "command {verb} is not available in managed mode. Type a drawing command ({}) or a command of a loaded plugin by its prefix; plugin tools run through plugin_call",
        HOST_COMMANDS.join(", ")
    ))
}

/// Text for a prompt: one answer, not a transparent command.
fn check_input_text(text: &str) -> Result<(), String> {
    if text
        .chars()
        .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return Err("input text may not hold line breaks or control characters".into());
    }
    if text.trim_start().starts_with('\'') {
        return Err("transparent commands ('ZOOM) are not available in managed mode".into());
    }
    Ok(())
}

/// Refuse a value with a key that names a file, at any depth.
fn check_keys(value: &Value) -> Result<(), String> {
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                if names_a_file(key) {
                    return Err(format!("field {key:?} names a file; not in managed mode"));
                }
                check_keys(inner)?;
            }
            Ok(())
        }
        Value::Array(items) => items.iter().try_for_each(check_keys),
        _ => Ok(()),
    }
}

/// Whether a field name has a word from [`FILE_WORDS`]: words are split at
/// `_`, `-`, `.`, `/`, spaces and lower-to-upper case changes.
pub(crate) fn names_a_file(name: &str) -> bool {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut previous_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            words.push(std::mem::take(&mut word));
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower {
            words.push(std::mem::take(&mut word));
        }
        previous_lower = c.is_lowercase();
        word.extend(c.to_lowercase());
    }
    words.push(word);
    words.iter().any(|word| FILE_WORDS.contains(&word.as_str()))
}

fn hex_id(id: &str) -> Option<u64> {
    let digits = id.trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed(root: &Path) -> Mode {
        Mode::Managed(work_folder(Some(root.as_os_str().to_owned())))
    }

    fn folder() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        std::fs::create_dir_all(root.join("in")).unwrap();
        std::fs::write(root.join("in/plan.dwg"), b"x").unwrap();
        let real = root.canonicalize().unwrap();
        (dir, real)
    }

    fn no_gui(_: Value) -> Result<Value, String> {
        panic!("this rule needs no editor read")
    }

    /// `root/a/b/...` as the text `confine` answers.
    fn under(root: &Path, parts: &[&str]) -> String {
        let mut path = root.to_path_buf();
        for part in parts {
            path.push(part);
        }
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn confine_keeps_files_inside_the_work_folder() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let inside = under(&root, &["in", "plan.dwg"]);
        assert_eq!(mode.confine(&inside).unwrap(), inside);
        // Relative paths are relative to the work folder, new files allowed.
        assert_eq!(mode.confine("in/plan.dwg").unwrap(), inside);
        assert_eq!(
            mode.confine("out/new.dxf").unwrap(),
            under(&root, &["out", "new.dxf"])
        );
        // `..` that stays inside resolves; anything leaving is refused.
        assert_eq!(mode.confine("in/../in/plan.dwg").unwrap(), inside);
        for outside in [
            "../escape.dwg",
            "in/../../escape.dwg",
            "out/../../escape.dwg",
            "/etc/passwd",
            "missing/../../x",
        ] {
            assert!(mode.confine(outside).is_err(), "{outside} must be refused");
        }
        let sibling = under(root.parent().unwrap(), &["work-other", "x.dwg"]);
        assert!(mode.confine(&sibling).is_err());
        for odd in ["", "  ", "a\"b.dwg", "a\nb.dwg", "a\tb.dwg"] {
            assert!(mode.confine(odd).is_err(), "{odd:?} must be refused");
        }
        #[cfg(unix)]
        assert!(mode.confine("in\\plan.dwg").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn confine_refuses_a_work_folder_with_links() {
        let (dir, root) = folder();
        let mode = managed(&root);
        let outside = dir.path().join("secret.txt");
        std::fs::write(&outside, b"s").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("in/link.txt")).unwrap();
        let error = mode.confine("in/plan.dwg").unwrap_err();
        assert!(error.contains("link"), "{error}");
        std::fs::remove_file(root.join("in/link.txt")).unwrap();
        assert!(mode.confine("in/plan.dwg").is_ok());
        std::fs::hard_link(&outside, root.join("in/hard.txt")).unwrap();
        let error = mode.confine("in/plan.dwg").unwrap_err();
        assert!(error.contains("link"), "{error}");
    }

    #[test]
    fn without_a_work_folder_no_file_is_allowed() {
        for raw in [
            None,
            Some(OsString::from("relative/dir")),
            Some(OsString::from("/no/such/dir/x")),
        ] {
            let mode = Mode::Managed(work_folder(raw));
            assert!(mode.confine("a.dwg").is_err());
            let mut request = json!({"op":"open","path":"a.dwg","request_id":"r"});
            let request = request.as_object_mut().unwrap();
            assert!(guard(&mode, request, "me", &mut no_gui).is_err());
            // Ops without files still run.
            let mut undo = json!({"op":"undo","request_id":"r"});
            assert!(guard(&mode, undo.as_object_mut().unwrap(), "me", &mut no_gui).is_ok());
        }
        assert_eq!(Mode::Free.confine("/anywhere").unwrap(), "/anywhere");
    }

    /// Every op the adapter forwards has a rule: a new op is refused in
    /// managed mode until someone decides what it may touch.
    #[test]
    fn every_forwarded_op_has_a_rule() {
        for op in crate::mcp::READ_OPS.iter().chain(crate::mcp::EXECUTE_OPS) {
            assert!(rule(op).is_some(), "op {op} has no managed-mode rule");
        }
        for op in crate::mcp_ops::OPS {
            assert!(
                rule(op.name).is_some(),
                "op {} has no managed-mode rule",
                op.name
            );
        }
    }

    #[test]
    fn file_fields_are_confined_and_rewritten() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let mut request =
            json!({"op":"wblock","request_id":"r","path":"out/a.dwg","template":"in/plan.dwg"});
        let object = request.as_object_mut().unwrap();
        guard(&mode, object, "me", &mut no_gui).unwrap();
        assert_eq!(object["path"], json!(under(&root, &["out", "a.dwg"])));
        assert_eq!(object["template"], json!(under(&root, &["in", "plan.dwg"])));
        assert_eq!(object["client_id"], "me");
        let mut escape = json!({"op":"open","request_id":"r","path":"../x.dwg"});
        assert!(guard(&mode, escape.as_object_mut().unwrap(), "me", &mut no_gui).is_err());
        // A field the op does not declare cannot carry a file past the check.
        let mut hidden = json!({"op":"plot","request_id":"r","path":"out/a.pdf","plot_style_files":["/etc/x.ctb"]});
        assert!(guard(&mode, hidden.as_object_mut().unwrap(), "me", &mut no_gui).is_err());
        // Another client's id is replaced by the adapter's own.
        let mut other = json!({"op":"undo","request_id":"r","client_id":"someone"});
        let other = other.as_object_mut().unwrap();
        guard(&mode, other, "me", &mut no_gui).unwrap();
        assert_eq!(other["client_id"], "me");
    }

    #[test]
    fn plot_styles_by_name_stay_names_and_files_are_confined() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let mut named = json!({"op":"page_setup_set","request_id":"r","layout":"A","plot_style":"monochrome.ctb"});
        let named = named.as_object_mut().unwrap();
        guard(&mode, named, "me", &mut no_gui).unwrap();
        assert_eq!(named["plot_style"], "monochrome.ctb");
        let mut file =
            json!({"op":"plot","request_id":"r","path":"a.pdf","plot_style":"styles/x.ctb"});
        let file = file.as_object_mut().unwrap();
        guard(&mode, file, "me", &mut no_gui).unwrap();
        assert_eq!(
            file["plot_style"],
            json!(under(&root, &["styles", "x.ctb"]))
        );
        let mut outside =
            json!({"op":"plot","request_id":"r","path":"a.pdf","plot_style":"/etc/x.ctb"});
        assert!(guard(&mode, outside.as_object_mut().unwrap(), "me", &mut no_gui).is_err());
    }

    #[test]
    fn save_in_place_confines_the_drawing_file() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let inside = under(&root, &["in", "plan.dwg"]);
        let state = json!({"document_id":2,"documents":[
            {"id":1,"path":"/elsewhere/other.dwg"},
            {"id":2,"path":inside},
            {"id":3,"path":null}
        ]});
        let mut gui = |request: Value| -> Result<Value, String> {
            assert_eq!(request["op"], "state");
            Ok(state.clone())
        };
        let mut save = json!({"op":"save","request_id":"r"});
        let save_object = save.as_object_mut().unwrap();
        guard(&mode, save_object, "me", &mut gui).unwrap();
        assert_eq!(save_object["path"], json!(inside));
        assert_eq!(save_object["document_id"], 2);
        let mut elsewhere = json!({"op":"save","request_id":"r","document_id":1});
        assert!(guard(&mode, elsewhere.as_object_mut().unwrap(), "me", &mut gui).is_err());
        let mut unsaved = json!({"op":"save","request_id":"r","document_id":3});
        assert!(guard(&mode, unsaved.as_object_mut().unwrap(), "me", &mut gui).is_err());
        let mut overwrite =
            json!({"op":"save","request_id":"r","path":"in/copy.dwg","overwrite":true});
        guard(&mode, overwrite.as_object_mut().unwrap(), "me", &mut gui).unwrap();
    }

    #[test]
    fn xref_reload_needs_a_reference_found_inside() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let inside = under(&root, &["in", "plan.dwg"]);
        let mut gui = |request: Value| -> Result<Value, String> {
            match request["op"].as_str() {
                Some("state") => Ok(json!({"document_id":7})),
                Some("xrefs") => Ok(json!({"xrefs":[
                    {"id":"1A","resolved_path":inside},
                    {"id":"1B","resolved_path":"/etc/other.dwg"},
                    {"id":"1C","resolved_path":null}
                ]})),
                other => panic!("unexpected read {other:?}"),
            }
        };
        let mut ok = json!({"op":"xref_reload","request_id":"r","id":"0x1a"});
        let ok_object = ok.as_object_mut().unwrap();
        guard(&mode, ok_object, "me", &mut gui).unwrap();
        assert_eq!(ok_object["document_id"], 7);
        for id in ["1B", "1C", "2F"] {
            let mut refused = json!({"op":"xref_bind","request_id":"r","id":id});
            assert!(
                guard(&mode, refused.as_object_mut().unwrap(), "me", &mut gui).is_err(),
                "{id}"
            );
        }
        let mut other_document =
            json!({"op":"xref_reload","request_id":"r","id":"1A","document_id":8});
        assert!(guard(
            &mode,
            other_document.as_object_mut().unwrap(),
            "me",
            &mut gui
        )
        .is_err());
    }

    #[test]
    fn typed_commands_are_one_known_command() {
        let mut plugins =
            || -> Result<Vec<String>, String> { Ok(vec!["GIS_".to_string(), "X".to_string()]) };
        for allowed in [
            "LINE 0,0 10,10",
            "_line 0,0 10,10",
            ".CIRCLE 0,0 5",
            "-LAYER NEW A",
            "GIS_SITE",
            "gis_import \"a b.csv\"",
        ] {
            check_command("run", allowed, &mut plugins)
                .unwrap_or_else(|e| panic!("{allowed}: {e}"));
        }
        for refused in [
            "",
            "SAVEAS /tmp/x.dwg",
            "SCRIPT x.scr",
            "OPEN x.dwg",
            "-VIEW",
            "LINE 0,0 10,10; SAVEAS x",
            "LINE 0,0\nSAVEAS x",
            "LINE 'ZOOM E",
            "'ZOOM E",
            "_MTED IMPORT",
            "XREF",
            "GIS_",
            "XPLODE",
            "(command \"SAVEAS\")",
            "CENTERLTYPEFILE x.lin",
        ] {
            assert!(
                check_command("run", refused, &mut plugins).is_err(),
                "{refused:?} must be refused"
            );
        }
        check_command("start", "LINE", &mut plugins).unwrap();
        assert!(check_command("start", "LINE 0,0", &mut plugins).is_err());
        // Host commands need no plugin lookup.
        let mut unreachable = || -> Result<Vec<String>, String> { panic!("no lookup") };
        check_command("run", "MOVE", &mut unreachable).unwrap();
    }

    #[test]
    fn run_asks_for_one_command_per_call() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let mut run = json!({"op":"run","request_id":"r","cmd":"REGEN"});
        let run = run.as_object_mut().unwrap();
        guard(&mode, run, "me", &mut no_gui).unwrap();
        assert_eq!(run["chain"], false);
        let mut plugin = json!({"op":"run","request_id":"r","cmd":"GIS_SITE"});
        let mut gui = |request: Value| -> Result<Value, String> {
            assert_eq!(request["op"], "plugins");
            Ok(json!({"installed":[
                {"status":"loaded","commands":["GIS_"]},
                {"status":"disabled","commands":["PY_"]}
            ]}))
        };
        guard(&mode, plugin.as_object_mut().unwrap(), "me", &mut gui).unwrap();
        let mut disabled = json!({"op":"run","request_id":"r","cmd":"PY_EVAL 1"});
        assert!(guard(&mode, disabled.as_object_mut().unwrap(), "me", &mut gui).is_err());
    }

    #[test]
    fn input_actions_and_node_graph_follow_their_lists() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let check = |request: Value| {
            let mut request = request;
            guard(&mode, request.as_object_mut().unwrap(), "me", &mut no_gui)
        };
        assert!(check(json!({"op":"input","request_id":"r","kind":"text","text":"hello"})).is_ok());
        assert!(
            check(json!({"op":"input","request_id":"r","kind":"text","text":"'ZOOM"})).is_err()
        );
        assert!(check(json!({"op":"input","request_id":"r","kind":"text","text":"a\nb"})).is_err());
        assert!(check(json!({"op":"action","request_id":"r","name":"toggle_grid"})).is_ok());
        for name in [
            "command_submit",
            "command_type",
            "plugin_install",
            "keytips",
            "dialog_ok",
        ] {
            assert!(
                check(json!({"op":"action","request_id":"r","name":name})).is_err(),
                "{name}"
            );
        }
        assert!(check(json!({"op":"node_graph","request_id":"r","action":"state"})).is_ok());
        assert!(check(json!({"op":"node_graph","request_id":"r"})).is_ok());
        for action in ["save", "load", "run", "add", "set"] {
            assert!(
                check(json!({"op":"node_graph","request_id":"r","action":action})).is_err(),
                "{action}"
            );
        }
        for refused in ["key", "click", "pointer"] {
            assert!(
                check(json!({"op":refused,"request_id":"r"})).is_err(),
                "{refused}"
            );
        }
        // Reads pass untouched.
        assert!(check(json!({"op":"entities"})).is_ok());
        assert!(check(json!({"op":"unknown_op","request_id":"r"})).is_err());
    }

    #[test]
    fn record_fields_that_name_files_are_refused() {
        for name in [
            "xref_path",
            "file_name",
            "big_font_file",
            "true_type_font",
            "plot_style_sheet",
            "stylesheet",
            "image_filename",
            "destination_file",
            "path",
            "found_path",
            "fileName",
            "webFile",
        ] {
            assert!(names_a_file(name), "{name}");
        }
        for name in [
            "color",
            "layer",
            "linetype_scale",
            "text_style",
            "profile",
            "pathology_x",
        ] {
            assert!(!names_a_file(name), "{name}");
        }
        let (_dir, root) = folder();
        let mode = managed(&root);
        let check = |request: Value| {
            let mut request = request;
            guard(&mode, request.as_object_mut().unwrap(), "me", &mut no_gui)
        };
        assert!(check(json!({"op":"set_properties","request_id":"r","collection":"layers","name":"A","updates":[{"path":"/color","value":3}]})).is_ok());
        assert!(check(json!({"op":"set_properties","request_id":"r","collection":"block_records","name":"X","updates":[{"path":"/xref_path","value":"/etc/x.dwg"}]})).is_err());
        assert!(check(json!({"op":"set_properties","request_id":"r","collection":"objects","handle":"2A","updates":[{"path":"","value":{"inner":{"file_name":"/etc/x.png"}}}]})).is_err());
        assert!(check(json!({"op":"property","request_id":"r","field":"color","value":1})).is_ok());
        assert!(check(
            json!({"op":"property","request_id":"r","field":"font_file","value":"/etc/x"})
        )
        .is_err());
        assert!(check(json!({"op":"entities_create","request_id":"r","entities":[{"type":"Line","start":[0,0,0],"end":[1,0,0]}]})).is_ok());
        assert!(check(json!({"op":"entities_create","request_id":"r","entities":[{"type":"Line","image":{"file_path":"/etc/x"}}]})).is_err());
        // A file in the work folder is read and checked as inline (#5333).
        std::fs::write(root.join("e.json"), r#"[{"type":"Line","start":[0,0,0],"end":[1,0,0]}]"#).unwrap();
        std::fs::write(root.join("bad.json"), r#"{"entities":[{"type":"Line","image":{"file_path":"/etc/x"}}]}"#).unwrap();
        let mut inlined = json!({"op":"entities_create","request_id":"r","entities_file":"e.json"});
        guard(&mode, inlined.as_object_mut().unwrap(), "me", &mut no_gui).unwrap();
        assert_eq!(inlined["entities"][0]["type"], "Line");
        assert!(inlined.get("entities_file").is_none());
        assert!(check(json!({"op":"entities_create","request_id":"r","entities_file":"bad.json"})).is_err());
        assert!(check(json!({"op":"entities_create","request_id":"r","entities_file":"../e.json"})).is_err());
        assert!(check(json!({"op":"records_create","request_id":"r","collection":"entities","records":[{"type":"Line"}]})).is_ok());
        assert!(check(json!({"op":"records_create","request_id":"r","collection":"entities","records_file":"in/r.json"})).is_err());
    }

    /// The ops that came after managed mode was written: a file field is
    /// confined, a script or a plugin reload is refused, and `command` is
    /// one known command whose arguments are prompt answers.
    #[test]
    fn later_ops_follow_the_same_rules() {
        let (_dir, root) = folder();
        let mode = managed(&root);
        let check = |request: Value| {
            let mut request = request;
            let object = request.as_object_mut().unwrap();
            // No plugin is loaded, so no plugin prefix claims a command.
            let mut editor = |_: Value| Ok(json!({"installed": []}));
            guard(&mode, object, "me", &mut editor).map(|()| request.clone())
        };
        let import = check(json!({"op":"block_import","request_id":"r","source_path":"in/doors.dwg","source_block":"D"})).unwrap();
        assert_eq!(
            import["source_path"],
            json!(under(&root, &["in", "doors.dwg"]))
        );
        assert!(check(json!({"op":"block_import","request_id":"r","source_path":"/etc/x.dwg","source_block":"D"})).is_err());
        let batch =
            check(json!({"op":"batch","request_id":"r","steps_file":"steps.json"})).unwrap();
        assert_eq!(batch["steps_file"], json!(under(&root, &["steps.json"])));
        assert!(
            check(json!({"op":"batch","request_id":"r","steps_file":"../steps.json"})).is_err()
        );
        let takeoff = check(json!({"op":"takeoff","output_path":"out/rows.csv"})).unwrap();
        assert_eq!(
            takeoff["output_path"],
            json!(under(&root, &["out", "rows.csv"]))
        );
        assert!(check(json!({"op":"takeoff","output_path":"/tmp/rows.csv"})).is_err());
        assert!(
            check(json!({"op":"script_run","request_id":"r","lines":["LINE 0,0 1,1"]})).is_err()
        );
        assert!(
            check(json!({"op":"plugin_reload","request_id":"r","plugin":"opencad.example"}))
                .is_err()
        );
        assert!(
            check(json!({"op":"command","request_id":"r","name":"CIRCLE","args":[[5,5],3]}))
                .is_ok()
        );
        assert!(check(
            json!({"op":"command","request_id":"r","name":"OPEN","args":["/etc/x.dwg"]})
        )
        .is_err());
        assert!(check(json!({"op":"command","request_id":"r","name":"CIRCLE LINE"})).is_err());
        assert!(
            check(json!({"op":"command","request_id":"r","name":"LINE","args":["'ZOOM"]})).is_err()
        );
        assert!(check(json!({"op":"command","request_id":"r","name":"LINE","args":[{"kind":"token","text":"'ZOOM"}]})).is_err());
        for read in [
            "check_clearances",
            "measure_text",
            "hatch_patterns",
            "compare_captures",
        ] {
            assert!(check(json!({"op":read})).is_ok(), "{read}");
        }
    }
}
