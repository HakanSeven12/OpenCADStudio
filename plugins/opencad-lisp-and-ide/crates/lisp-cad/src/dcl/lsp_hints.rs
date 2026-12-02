//! Optional companion `.lsp` scanner for DCL migration hints.
//!
//! Reads a paired `.lsp` file using `lisp_core::parse` (never executes it) and
//! extracts per-key hints from legacy DCL calls:
//! - `(set_tile "k" "default")`
//! - `(start_list "k")` ... `(add_list "item")` / `(mapcar 'add_list '("A" "B"))`
//! - `(action_tile "k" "expr")`
//! - `(mode_tile "k" 1)`
//! - `(atof|atoi|distof (get_tile "k"))` -> infers numeric field (`oc-number`)
//! - `(done_dialog N)` (`N >= 2`) -> flags hide-dialog-to-pick canvas loop

use std::collections::{HashMap, HashSet};

use lisp_core::Value;

#[derive(Debug, Clone, Default)]
pub struct LspHints {
    /// First literal default seen in `(set_tile "k" "val")` per lowercase key.
    pub defaults: HashMap<String, String>,
    /// Static list items populated between `(start_list "k")` and `(end_list)`.
    pub list_items: HashMap<String, Vec<String>>,
    /// Action expression strings from `(action_tile "k" "expr")`.
    pub actions: HashMap<String, String>,
    /// Keys seen with `(mode_tile "k" 1)` (disabled) or dynamic mode changes.
    pub mode_tile_keys: HashSet<String>,
    /// Keys parsed with `atof` / `atoi` / `distof` around `(get_tile "k")`.
    pub numeric_keys: HashSet<String>,
    /// True if `(action_tile "accept" ...)` appears in the companion `.lsp`.
    pub has_accept_action: bool,
    /// True if `(done_dialog N)` with `N >= 2` appears (hide-and-pick canvas loop).
    pub has_hide_loop: bool,
}

pub fn scan_companion_lsp(src: &str) -> LspHints {
    let mut hints = LspHints::default();
    let Ok(forms) = lisp_core::parse(src) else {
        return hints;
    };
    let mut active_list_key: Option<String> = None;
    for form in &forms {
        walk_form(form, &mut active_list_key, None, &mut hints);
    }
    hints
}

fn sym_upper(val: &Value) -> Option<String> {
    match val {
        Value::Sym(s) => Some(s.as_str().to_ascii_uppercase()),
        _ => None,
    }
}

fn literal_str(val: &Value) -> Option<String> {
    match val {
        Value::Str(s) => Some(s.clone()),
        _ => None,
    }
}

fn walk_form(
    val: &Value,
    active_list_key: &mut Option<String>,
    enclosing_action_key: Option<&str>,
    hints: &mut LspHints,
) {
    let Some(items) = val.to_vec() else {
        return;
    };
    if items.is_empty() {
        return;
    }

    if let Some(head) = sym_upper(&items[0]) {
        match head.as_str() {
            "SET_TILE" if items.len() >= 3 => {
                if let (Some(k), Some(v)) = (literal_str(&items[1]), literal_str(&items[2])) {
                    hints.defaults.entry(k.to_ascii_lowercase()).or_insert(v);
                }
            }
            "ACTION_TILE" if items.len() >= 3 => {
                if let (Some(k), Some(expr)) = (literal_str(&items[1]), literal_str(&items[2])) {
                    let lower = k.to_ascii_lowercase();
                    if lower == "accept" {
                        hints.has_accept_action = true;
                    }
                    // Also parse the quoted LISP action string to discover nested
                    // atof/atoi/distof, mode_tile, set_tile, and done_dialog calls.
                    if let Ok(inner_forms) = lisp_core::parse(&expr) {
                        let mut nested_list_key = None;
                        for inner in &inner_forms {
                            walk_form(inner, &mut nested_list_key, Some(&lower), hints);
                        }
                    }
                    hints.actions.entry(lower).or_insert(expr);
                }
            }
            "MODE_TILE" if items.len() >= 3 => {
                if let Some(trigger) = enclosing_action_key {
                    hints.mode_tile_keys.insert(trigger.to_string());
                } else if let Some(k) = literal_str(&items[1]) {
                    hints.mode_tile_keys.insert(k.to_ascii_lowercase());
                }
            }
            "START_LIST" if items.len() >= 2 => {
                if let Some(k) = literal_str(&items[1]) {
                    *active_list_key = Some(k.to_ascii_lowercase());
                }
            }
            "END_LIST" => {
                *active_list_key = None;
            }
            "ADD_LIST" if items.len() >= 2 => {
                if let (Some(key), Some(item_s)) = (active_list_key.as_ref(), literal_str(&items[1])) {
                    hints.list_items.entry(key.clone()).or_default().push(item_s);
                }
            }
            "MAPCAR" if items.len() >= 3 => {
                // Detect `(mapcar 'add_list '("A" "B" "C"))` inside `start_list`
                if let Some(key) = active_list_key.as_ref() {
                    let is_add_list = is_quoted_sym(&items[1], "ADD_LIST");
                    if is_add_list {
                        if let Some(quoted_list) = unwrap_quoted_list(&items[2]) {
                            for el in quoted_list {
                                if let Some(s) = literal_str(&el) {
                                    hints.list_items.entry(key.clone()).or_default().push(s);
                                }
                            }
                        }
                    }
                }
            }
            "DONE_DIALOG" if items.len() >= 2 => {
                if let Value::Int(code) = items[1] {
                    if code >= 2 {
                        hints.has_hide_loop = true;
                    }
                }
            }
            "ATOF" | "ATOI" | "DISTOF" if items.len() >= 2 => {
                if let Some(inner) = items[1].to_vec() {
                    if inner.len() >= 2
                        && sym_upper(&inner[0]).as_deref() == Some("GET_TILE")
                    {
                        if let Some(k) = literal_str(&inner[1]) {
                            hints.numeric_keys.insert(k.to_ascii_lowercase());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for child in &items {
        walk_form(child, active_list_key, enclosing_action_key, hints);
    }
}

fn is_quoted_sym(val: &Value, expected_upper: &str) -> bool {
    if let Some(parts) = val.to_vec() {
        if parts.len() == 2 && sym_upper(&parts[0]).as_deref() == Some("QUOTE") {
            return sym_upper(&parts[1]).as_deref() == Some(expected_upper);
        }
    }
    sym_upper(val).as_deref() == Some(expected_upper)
}

fn unwrap_quoted_list(val: &Value) -> Option<Vec<Value>> {
    let parts = val.to_vec()?;
    if parts.len() == 2 && sym_upper(&parts[0]).as_deref() == Some("QUOTE") {
        return parts[1].to_vec();
    }
    None
}
