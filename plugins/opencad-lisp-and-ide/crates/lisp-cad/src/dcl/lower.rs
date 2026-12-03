//! Semantic prototype resolution and lowering from DCL AST to `TranslatedDialog` IR.

use std::collections::{HashMap, HashSet};

use super::lsp_hints::LspHints;
use super::parser::{DclFile, DclTile, DclValue};
use super::stdlib::builtin_prototypes;
use super::{Diagnostic, DiagnosticSeverity};

#[derive(Debug, Clone)]
pub enum IrControl {
    Row {
        align_h: Option<String>,
        align_v: Option<String>,
        children: Vec<IrControl>,
        notes: Vec<String>,
    },
    Column {
        align_h: Option<String>,
        align_v: Option<String>,
        children: Vec<IrControl>,
        notes: Vec<String>,
    },
    Fields {
        id: String,
        title: String,
        children: Vec<IrControl>,
        notes: Vec<String>,
    },
    Text {
        id: String,
        label: String,
        default: String,
        notes: Vec<String>,
    },
    Number {
        id: String,
        label: String,
        default: f64,
        notes: Vec<String>,
    },
    Password {
        id: String,
        label: String,
        default: String,
        notes: Vec<String>,
    },
    Checkbox {
        id: String,
        label: String,
        default: bool,
        notes: Vec<String>,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<String>,
        default_index: usize,
        notes: Vec<String>,
    },
    Radio {
        id: String,
        label: String,
        options: Vec<String>,
        radio_keys: Vec<(String, String)>,
        default_index: usize,
        horizontal: bool,
        notes: Vec<String>,
    },
    ListBox {
        id: String,
        label: String,
        options: Vec<String>,
        selected: Vec<usize>,
        multi_select: bool,
        height: Option<f64>,
        notes: Vec<String>,
    },
    Slider {
        id: String,
        label: String,
        default: f64,
        min: f64,
        max: f64,
        step: Option<f64>,
        notes: Vec<String>,
    },
    Button {
        id: String,
        label: String,
        align_h: Option<String>,
        notes: Vec<String>,
    },
    Info {
        text: String,
        align_h: Option<String>,
        notes: Vec<String>,
    },
    Label {
        id: String,
        text: String,
        align_h: Option<String>,
        notes: Vec<String>,
    },
    Svg {
        id: String,
        width: f64,
        height: f64,
        notes: Vec<String>,
    },
    SvgButton {
        id: String,
        label: Option<String>,
        width: f64,
        height: f64,
        notes: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct InteractiveKeyInfo {
    pub id: String,
    pub kind: &'static str,
    pub legacy_action: Option<String>,
    pub mode_tile_used: bool,
    pub radio_keys: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct TranslatedDialog {
    pub dcl_name: String,
    pub title: String,
    pub submit_label: String,
    pub cancel_label: String,
    pub validate_on_submit: bool,
    pub has_hide_loop: bool,
    pub has_error_label: bool,
    pub accept_legacy_action: Option<String>,
    pub controls: Vec<IrControl>,
    pub interactive_keys: Vec<InteractiveKeyInfo>,
    pub value_keys: Vec<(String, &'static str)>,
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedTile {
    pub(super) kind: String,
    pub(super) attrs: HashMap<String, DclValue>,
    pub(super) children: Vec<DclTile>,
    pub(super) line: usize,
}

/// Strip DCL `&` mnemonic markers (`"&Width:"` -> `"Width:"`, `"A && B"` -> `"A & B"`).
pub fn strip_mnemonic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn sanitize_id(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

pub fn lower_dcl(
    file: &DclFile,
    dialog_filter: Option<&str>,
    hints: &LspHints,
) -> Result<(Vec<TranslatedDialog>, Vec<Diagnostic>), String> {
    let mut diagnostics = Vec::new();
    for w in &file.include_warnings {
        diagnostics.push(Diagnostic {
            severity: DiagnosticSeverity::Info,
            message: w.clone(),
        });
    }

    // Build prototype map: stdlib first, then file-defined prototypes override.
    let mut prototypes: HashMap<String, DclTile> = HashMap::new();
    for proto in builtin_prototypes() {
        if let Some(ref name) = proto.name {
            prototypes.insert(name.to_ascii_lowercase(), proto);
        }
    }
    for def in &file.definitions {
        if let Some(ref name) = def.name {
            prototypes.insert(name.to_ascii_lowercase(), def.clone());
        }
    }

    // Find all dialog definitions (top-level definitions resolving to base `dialog`).
    let mut dialogs = Vec::new();
    for def in &file.definitions {
        let Some(ref dcl_name) = def.name else {
            continue;
        };
        if let Some(filter) = dialog_filter {
            if !dcl_name.eq_ignore_ascii_case(filter) {
                continue;
            }
        }
        let resolved = resolve_tile(def, &prototypes, &mut HashSet::new())?;
        if !resolved.kind.eq_ignore_ascii_case("dialog") {
            continue;
        }
        let mut ctx = LowerCtx {
            prototypes: &prototypes,
            hints,
            diagnostics: &mut diagnostics,
            submit_label: "OK".to_string(),
            cancel_label: "Cancel".to_string(),
            saw_accept_button: false,
            saw_cancel_button: false,
            has_error_label: false,
            auto_id: 0,
            interactive_keys: Vec::new(),
            value_keys: Vec::new(),
            tiles: 0,
            depth: 0,
        };

        let title = resolved
            .attrs
            .get("label")
            .and_then(DclValue::as_str)
            .map(strip_mnemonic)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| dcl_name.clone());

        if resolved.attrs.contains_key("initial_focus") {
            ctx.diagnostics.push(Diagnostic {
                severity: DiagnosticSeverity::Unsupported,
                message: format!(
                    "dialog '{dcl_name}': `initial_focus` is not supported in host dialogs yet"
                ),
            });
        }

        let mut controls = Vec::new();
        for child in &resolved.children {
            if let Some(ctrl) = ctx.lower_tile(child)? {
                controls.push(ctrl);
            }
        }

        // If `ok_only` was used (accept button seen, no cancel button), hide native Cancel button.
        if ctx.saw_accept_button && !ctx.saw_cancel_button {
            ctx.cancel_label.clear();
        }

        let accept_legacy_action = hints.actions.get("accept").cloned();
        let validate_on_submit = hints.has_accept_action || ctx.has_error_label;

        dialogs.push(TranslatedDialog {
            dcl_name: dcl_name.clone(),
            title,
            submit_label: ctx.submit_label,
            cancel_label: ctx.cancel_label,
            validate_on_submit,
            has_hide_loop: hints.has_hide_loop,
            has_error_label: ctx.has_error_label,
            accept_legacy_action,
            controls,
            interactive_keys: ctx.interactive_keys,
            value_keys: ctx.value_keys,
        });
    }

    if dialogs.is_empty() {
        return Err(match dialog_filter {
            Some(name) => format!("No DCL dialog named '{name}' found in file"),
            None => "No `dialog` definitions found in DCL file".to_string(),
        });
    }

    Ok((dialogs, diagnostics))
}

pub(super) fn resolve_tile(
    tile: &DclTile,
    prototypes: &HashMap<String, DclTile>,
    visiting: &mut HashSet<String>,
) -> Result<ResolvedTile, String> {
    let base_lower = tile.base.to_ascii_lowercase();
    if is_primitive_tile(&base_lower) {
        let mut attrs = HashMap::new();
        for (k, v) in &tile.attrs {
            attrs.insert(k.to_ascii_lowercase(), v.clone());
        }
        return Ok(ResolvedTile {
            kind: base_lower,
            attrs,
            children: tile.children.clone(),
            line: tile.line,
        });
    }

    if let Some(proto) = prototypes.get(&base_lower) {
        if visiting.len() >= super::parser::MAX_DCL_DEPTH {
            return Err(format!(
                "DCL prototype chain of '{}' is longer than {} levels",
                tile.base,
                super::parser::MAX_DCL_DEPTH
            ));
        }
        if !visiting.insert(base_lower.clone()) {
            return Err(format!(
                "Circular DCL prototype inheritance involving '{}'",
                tile.base
            ));
        }
        let mut resolved = resolve_tile(proto, prototypes, visiting)?;
        visiting.remove(&base_lower);
        // Child overrides prototype attributes; child children replace or append if present.
        for (k, v) in &tile.attrs {
            resolved.attrs.insert(k.to_ascii_lowercase(), v.clone());
        }
        if !tile.children.is_empty() {
            resolved.children.extend(tile.children.iter().cloned());
        }
        if tile.line > 0 {
            resolved.line = tile.line;
        }
        return Ok(resolved);
    }

    // Unknown custom prototype: preserve its name so lowering emits a helpful diagnostic.
    let mut attrs = HashMap::new();
    for (k, v) in &tile.attrs {
        attrs.insert(k.to_ascii_lowercase(), v.clone());
    }
    Ok(ResolvedTile {
        kind: base_lower,
        attrs,
        children: tile.children.clone(),
        line: tile.line,
    })
}

pub(super) fn is_primitive_tile(kind: &str) -> bool {
    matches!(
        kind,
        "dialog"
            | "row"
            | "column"
            | "boxed_row"
            | "boxed_column"
            | "radio_row"
            | "radio_column"
            | "boxed_radio_row"
            | "boxed_radio_column"
            | "radio_button"
            | "edit_box"
            | "toggle"
            | "popup_list"
            | "list_box"
            | "slider"
            | "button"
            | "text"
            | "image"
            | "image_button"
            | "spacer"
    )
}

struct LowerCtx<'a> {
    prototypes: &'a HashMap<String, DclTile>,
    hints: &'a LspHints,
    diagnostics: &'a mut Vec<Diagnostic>,
    submit_label: String,
    cancel_label: String,
    saw_accept_button: bool,
    saw_cancel_button: bool,
    has_error_label: bool,
    auto_id: usize,
    interactive_keys: Vec<InteractiveKeyInfo>,
    value_keys: Vec<(String, &'static str)>,
    /// Tiles lowered so far and the current nesting, bounded by
    /// [`MAX_DCL_TILES`] and the parser's depth limit.
    tiles: usize,
    depth: usize,
}

/// Most tiles one dialog may expand to: prototypes that each use the previous
/// one twice would otherwise grow exponentially.
pub(super) const MAX_DCL_TILES: usize = 10_000;

impl<'a> LowerCtx<'a> {
    fn next_id(&mut self, prefix: &str) -> String {
        self.auto_id += 1;
        format!("{prefix}_{}", self.auto_id)
    }

    fn record_interactive(&mut self, id: &str, kind: &'static str, radio_keys: Vec<(String, String)>) {
        let lower = id.to_ascii_lowercase();
        let legacy_action = self.hints.actions.get(&lower).cloned();
        let mode_tile_used = self.hints.mode_tile_keys.contains(&lower);
        self.interactive_keys.push(InteractiveKeyInfo {
            id: id.to_string(),
            kind,
            legacy_action,
            mode_tile_used,
            radio_keys,
        });
    }

    fn attr_str(attrs: &HashMap<String, DclValue>, key: &str) -> Option<String> {
        attrs.get(key).and_then(DclValue::as_str).map(str::to_string)
    }

    fn map_alignment(attrs: &HashMap<String, DclValue>) -> (Option<String>, Option<String>) {
        let Some(raw) = Self::attr_str(attrs, "alignment") else {
            return (None, None);
        };
        match raw.to_ascii_lowercase().as_str() {
            "left" => (Some("left".into()), None),
            "right" => (Some("right".into()), None),
            "centered" | "center" => (Some("center".into()), Some("middle".into())),
            "top" => (None, Some("top".into())),
            "bottom" => (None, Some("bottom".into())),
            _ => (None, None),
        }
    }

    fn lower_tile(&mut self, tile: &DclTile) -> Result<Option<IrControl>, String> {
        self.tiles += 1;
        if self.tiles > MAX_DCL_TILES {
            return Err(format!("DCL dialog expands to more than {MAX_DCL_TILES} tiles"));
        }
        if self.depth >= super::parser::MAX_DCL_DEPTH {
            return Err(format!(
                "DCL tiles are nested deeper than {} levels",
                super::parser::MAX_DCL_DEPTH
            ));
        }
        self.depth += 1;
        let lowered = self.lower_tile_inner(tile);
        self.depth -= 1;
        lowered
    }

    fn lower_tile_inner(&mut self, tile: &DclTile) -> Result<Option<IrControl>, String> {
        let resolved = resolve_tile(tile, self.prototypes, &mut HashSet::new())?;
        let attrs = &resolved.attrs;

        match resolved.kind.as_str() {
            "spacer" => Ok(None),

            "row" => {
                let (align_h, align_v) = Self::map_alignment(attrs);
                let mut children = Vec::new();
                for ch in &resolved.children {
                    if let Some(c) = self.lower_tile(ch)? {
                        children.push(c);
                    }
                }
                if children.is_empty() {
                    return Ok(None);
                }
                if children.len() == 1 && align_h.is_none() && align_v.is_none() {
                    return Ok(Some(children.remove(0)));
                }
                Ok(Some(IrControl::Row {
                    align_h,
                    align_v,
                    children,
                    notes: Vec::new(),
                }))
            }

            "column" => {
                let (align_h, align_v) = Self::map_alignment(attrs);
                let mut children = Vec::new();
                for ch in &resolved.children {
                    if let Some(c) = self.lower_tile(ch)? {
                        children.push(c);
                    }
                }
                if children.is_empty() {
                    return Ok(None);
                }
                if children.len() == 1 && align_h.is_none() && align_v.is_none() {
                    return Ok(Some(children.remove(0)));
                }
                Ok(Some(IrControl::Column {
                    align_h,
                    align_v,
                    children,
                    notes: Vec::new(),
                }))
            }

            "boxed_row" | "boxed_column" => {
                let title = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_default();
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| {
                    let fallback = self.next_id("grp");
                    sanitize_id(&title, &fallback)
                });
                let mut children = Vec::new();
                for ch in &resolved.children {
                    if let Some(c) = self.lower_tile(ch)? {
                        children.push(c);
                    }
                }
                if children.is_empty() {
                    return Ok(None);
                }
                let inner = if resolved.kind == "boxed_row" && children.len() > 1 {
                    vec![IrControl::Row {
                        align_h: None,
                        align_v: None,
                        children,
                        notes: Vec::new(),
                    }]
                } else {
                    children
                };
                Ok(Some(IrControl::Fields {
                    id,
                    title,
                    children: inner,
                    notes: Vec::new(),
                }))
            }

            "radio_row" | "radio_column" | "boxed_radio_row" | "boxed_radio_column" => {
                let horizontal = resolved.kind.ends_with("_row");
                let boxed = resolved.kind.starts_with("boxed_");
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_default();
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| {
                    let fallback = self.next_id("rb");
                    sanitize_id(&label, &fallback)
                });

                let mut options = Vec::new();
                let mut radio_keys = Vec::new();
                let mut default_index = 0usize;
                let mut notes = Vec::new();

                for ch in &resolved.children {
                    let rch = resolve_tile(ch, self.prototypes, &mut HashSet::new())?;
                    if rch.kind == "radio_button" {
                        let rb_label = Self::attr_str(&rch.attrs, "label")
                            .map(|s| strip_mnemonic(&s))
                            .or_else(|| Self::attr_str(&rch.attrs, "key"))
                            .unwrap_or_else(|| format!("Option {}", options.len() + 1));
                        let rb_key = Self::attr_str(&rch.attrs, "key")
                            .unwrap_or_else(|| sanitize_id(&rb_label, "opt"));
                        let is_selected = rch
                            .attrs
                            .get("value")
                            .and_then(DclValue::as_bool)
                            .unwrap_or(false)
                            || self
                                .hints
                                .defaults
                                .get(&rb_key.to_ascii_lowercase())
                                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        if is_selected {
                            default_index = options.len();
                        }
                        radio_keys.push((rb_label.clone(), rb_key));
                        options.push(rb_label);
                    }
                }
                // Check if cluster key itself has a default value matching a radio_button key
                if let Some(cluster_def) = Self::attr_str(attrs, "value")
                    .or_else(|| self.hints.defaults.get(&id.to_ascii_lowercase()).cloned())
                {
                    if let Some(pos) = radio_keys
                        .iter()
                        .position(|(_, k)| k.eq_ignore_ascii_case(&cluster_def))
                    {
                        default_index = pos;
                    }
                }
                if options.is_empty() {
                    notes.push("TODO(dcl): radio group had no radio_button children; add options".into());
                    options.push("Option 1".into());
                }

                self.record_interactive(&id, "radio", radio_keys.clone());
                self.value_keys.push((id.clone(), "str"));

                let radio_ctrl = IrControl::Radio {
                    id: id.clone(),
                    label: if boxed { String::new() } else { label.clone() },
                    options,
                    radio_keys,
                    default_index,
                    horizontal,
                    notes,
                };
                if boxed && !label.is_empty() {
                    Ok(Some(IrControl::Fields {
                        id: format!("grp_{id}"),
                        title: label,
                        children: vec![radio_ctrl],
                        notes: Vec::new(),
                    }))
                } else {
                    Ok(Some(radio_ctrl))
                }
            }

            "edit_box" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("eb"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let default = Self::attr_str(attrs, "value")
                    .or_else(|| self.hints.defaults.get(&id.to_ascii_lowercase()).cloned())
                    .unwrap_or_default();
                let mut notes = Vec::new();
                if let Some(limit) = attrs.get("edit_limit").and_then(DclValue::as_f64) {
                    let msg = format!(
                        "edit_box '{id}': `edit_limit = {}` can be enforced in the reactive callback",
                        limit as i64
                    );
                    notes.push(format!("TODO(dcl): {msg}"));
                    self.diagnostics.push(Diagnostic {
                        severity: DiagnosticSeverity::Info,
                        message: msg,
                    });
                }
                if attrs.contains_key("password_char") {
                    self.record_interactive(&id, "password", Vec::new());
                    self.value_keys.push((id.clone(), "str"));
                    return Ok(Some(IrControl::Password {
                        id,
                        label,
                        default,
                        notes,
                    }));
                }
                if self.hints.numeric_keys.contains(&id.to_ascii_lowercase()) {
                    let num_default = default
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0);
                    self.record_interactive(&id, "number", Vec::new());
                    self.value_keys.push((id.clone(), "real"));
                    return Ok(Some(IrControl::Number {
                        id,
                        label,
                        default: num_default,
                        notes,
                    }));
                }
                self.record_interactive(&id, "text", Vec::new());
                self.value_keys.push((id.clone(), "str"));
                Ok(Some(IrControl::Text {
                    id,
                    label,
                    default,
                    notes,
                }))
            }

            "toggle" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("chk"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let default = attrs
                    .get("value")
                    .and_then(DclValue::as_bool)
                    .or_else(|| {
                        self.hints
                            .defaults
                            .get(&id.to_ascii_lowercase())
                            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    })
                    .unwrap_or(false);
                self.record_interactive(&id, "checkbox", Vec::new());
                self.value_keys.push((id.clone(), "bool"));
                Ok(Some(IrControl::Checkbox {
                    id,
                    label,
                    default,
                    notes: Vec::new(),
                }))
            }

            "popup_list" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("cmb"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let mut options = parse_dcl_list_attr(attrs);
                if options.is_empty() {
                    if let Some(hint_opts) = self.hints.list_items.get(&id.to_ascii_lowercase()) {
                        options = hint_opts.clone();
                    }
                }
                let mut notes = Vec::new();
                if options.is_empty() {
                    notes.push(format!(
                        "TODO(dcl): populate '{id}' options (legacy start_list/add_list)"
                    ));
                    options.push("Item 1".into());
                }
                let default_index = Self::attr_str(attrs, "value")
                    .or_else(|| self.hints.defaults.get(&id.to_ascii_lowercase()).cloned())
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .map(|i| i.min(options.len().saturating_sub(1)))
                    .unwrap_or(0);
                self.record_interactive(&id, "choice", Vec::new());
                self.value_keys.push((id.clone(), "str"));
                Ok(Some(IrControl::Choice {
                    id,
                    label,
                    options,
                    default_index,
                    notes,
                }))
            }

            "list_box" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("lb"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let multi_select = attrs
                    .get("multiple_select")
                    .and_then(DclValue::as_bool)
                    .unwrap_or(false);
                let mut options = parse_dcl_list_attr(attrs);
                if options.is_empty() {
                    if let Some(hint_opts) = self.hints.list_items.get(&id.to_ascii_lowercase()) {
                        options = hint_opts.clone();
                    }
                }
                let mut notes = Vec::new();
                if options.is_empty() {
                    notes.push(format!(
                        "TODO(dcl): populate '{id}' options (legacy start_list/add_list)"
                    ));
                    options.push("Item 1".into());
                }
                if attrs.contains_key("tabs") {
                    let msg = format!(
                        "list_box '{id}': `tabs` column stops are not supported; consider `oc-table` for multi-column grids"
                    );
                    notes.push(format!("TODO(dcl): {msg}"));
                    self.diagnostics.push(Diagnostic {
                        severity: DiagnosticSeverity::Info,
                        message: msg,
                    });
                }
                let height = attrs
                    .get("height")
                    .and_then(DclValue::as_f64)
                    .map(|rows| (rows * 20.0).clamp(64.0, 320.0));
                let selected = Self::attr_str(attrs, "value")
                    .or_else(|| self.hints.defaults.get(&id.to_ascii_lowercase()).cloned())
                    .map(|v| {
                        v.split_whitespace()
                            .filter_map(|tok| tok.parse::<usize>().ok())
                            .filter(|&i| i < options.len())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_else(|| if multi_select { Vec::new() } else { vec![0] });
                self.record_interactive(&id, "listbox", Vec::new());
                self.value_keys
                    .push((id.clone(), if multi_select { "list" } else { "str" }));
                Ok(Some(IrControl::ListBox {
                    id,
                    label,
                    options,
                    selected,
                    multi_select,
                    height,
                    notes,
                }))
            }

            "slider" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("sl"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let min = attrs
                    .get("min_value")
                    .and_then(DclValue::as_f64)
                    .unwrap_or(0.0);
                let max = attrs
                    .get("max_value")
                    .and_then(DclValue::as_f64)
                    .unwrap_or(100.0);
                let default = attrs
                    .get("value")
                    .and_then(DclValue::as_f64)
                    .or_else(|| {
                        self.hints
                            .defaults
                            .get(&id.to_ascii_lowercase())
                            .and_then(|s| s.trim().parse::<f64>().ok())
                            .filter(|v| v.is_finite())
                    })
                    .unwrap_or(min)
                    .clamp(min.min(max), min.max(max));
                let step = attrs
                    .get("small_increment")
                    .and_then(DclValue::as_f64)
                    .filter(|&s| s > 0.0);
                self.record_interactive(&id, "slider", Vec::new());
                self.value_keys.push((id.clone(), "real"));
                Ok(Some(IrControl::Slider {
                    id,
                    label,
                    default,
                    min,
                    max,
                    step,
                    notes: Vec::new(),
                }))
            }

            "button" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("btn"));
                let label = Self::attr_str(attrs, "label")
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_else(|| id.clone());
                let is_cancel = attrs
                    .get("is_cancel")
                    .and_then(DclValue::as_bool)
                    .unwrap_or(false);
                let lower = id.to_ascii_lowercase();
                if lower == "accept" {
                    self.saw_accept_button = true;
                    if !label.is_empty() {
                        self.submit_label = label;
                    }
                    return Ok(None);
                }
                if lower == "cancel" || is_cancel {
                    self.saw_cancel_button = true;
                    if !label.is_empty() {
                        self.cancel_label = label;
                    }
                    return Ok(None);
                }
                let (align_h, _) = Self::map_alignment(attrs);
                self.record_interactive(&id, "button", Vec::new());
                Ok(Some(IrControl::Button {
                    id,
                    label,
                    align_h,
                    notes: Vec::new(),
                }))
            }

            "text" => {
                let key = Self::attr_str(attrs, "key");
                let text = Self::attr_str(attrs, "label")
                    .or_else(|| Self::attr_str(attrs, "value"))
                    .map(|s| strip_mnemonic(&s))
                    .unwrap_or_default();
                let (align_h, _) = Self::map_alignment(attrs);
                if let Some(id) = key {
                    if id.eq_ignore_ascii_case("error") {
                        self.has_error_label = true;
                    }
                    Ok(Some(IrControl::Label {
                        id,
                        text,
                        align_h,
                        notes: Vec::new(),
                    }))
                } else {
                    Ok(Some(IrControl::Info {
                        text,
                        align_h,
                        notes: Vec::new(),
                    }))
                }
            }

            "image" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("img"));
                let width = attrs
                    .get("width")
                    .and_then(DclValue::as_f64)
                    .map(|w| (w * 8.0).clamp(40.0, 480.0))
                    .unwrap_or(160.0);
                let height = attrs
                    .get("height")
                    .and_then(DclValue::as_f64)
                    .map(|h| (h * 16.0).clamp(32.0, 320.0))
                    .unwrap_or(100.0);
                let msg = format!(
                    "image '{id}': legacy vector_image/slide_image replaced with `oc-svg` shapes placeholder (or pass `(file . \"path.svg\")`)"
                );
                self.diagnostics.push(Diagnostic {
                    severity: DiagnosticSeverity::Adapted,
                    message: msg.clone(),
                });
                Ok(Some(IrControl::Svg {
                    id,
                    width,
                    height,
                    notes: vec![format!("TODO(dcl): {msg}")],
                }))
            }

            "image_button" => {
                let id = Self::attr_str(attrs, "key").unwrap_or_else(|| self.next_id("imgbtn"));
                let label = Self::attr_str(attrs, "label").map(|s| strip_mnemonic(&s));
                let width = attrs
                    .get("width")
                    .and_then(DclValue::as_f64)
                    .map(|w| (w * 8.0).clamp(32.0, 240.0))
                    .unwrap_or(64.0);
                let height = attrs
                    .get("height")
                    .and_then(DclValue::as_f64)
                    .map(|h| (h * 16.0).clamp(24.0, 160.0))
                    .unwrap_or(40.0);
                let msg = format!(
                    "image_button '{id}': mapped to `oc-svg-button` placeholder; `$x`/`$y` click coordinates are not available"
                );
                self.diagnostics.push(Diagnostic {
                    severity: DiagnosticSeverity::Adapted,
                    message: msg.clone(),
                });
                self.record_interactive(&id, "image_button", Vec::new());
                Ok(Some(IrControl::SvgButton {
                    id,
                    label,
                    width,
                    height,
                    notes: vec![format!("TODO(dcl): {msg}")],
                }))
            }

            other => {
                let msg = format!(
                    "Unknown or unsupported DCL tile '{other}' at line {}",
                    resolved.line
                );
                self.diagnostics.push(Diagnostic {
                    severity: DiagnosticSeverity::Unsupported,
                    message: msg.clone(),
                });
                Ok(Some(IrControl::Info {
                    text: format!("[Unsupported DCL tile: {other}]"),
                    align_h: None,
                    notes: vec![format!("TODO(dcl): {msg}")],
                }))
            }
        }
    }
}

fn parse_dcl_list_attr(attrs: &HashMap<String, DclValue>) -> Vec<String> {
    let Some(raw) = attrs.get("list").and_then(DclValue::as_str) else {
        return Vec::new();
    };
    raw.split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}
