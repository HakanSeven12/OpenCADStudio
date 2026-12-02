//! Idiomatic OpenCAD LISP code generator for translated DCL dialogs and panels.
//!
//! Uses pure association-list (`alist`) option and property-update conventions
//! throughout so every generated file is clean, readable, and immediately runnable.

use super::lower::{IrControl, TranslatedDialog};
use super::{Diagnostic, DiagnosticSeverity, TranslateOptions, TranslateTarget};

fn lisp_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn lisp_num(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 {
        format!("{:.1}", n.round())
    } else {
        let s = format!("{n:.6}");
        let trimmed = s.trim_end_matches('0');
        if trimmed.ends_with('.') {
            format!("{trimmed}0")
        } else {
            trimmed.to_string()
        }
    }
}

fn lisp_ident(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == '_' || ch == '-' || ch.is_whitespace()) && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "dcl-ui".to_string()
    } else {
        trimmed
    }
}

/// `s` with its line breaks turned into spaces, for the end of a `;;`
/// comment: a newline from a DCL string would otherwise end the comment and
/// put the rest of the line into the generated code.
fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

fn emit_notes(out: &mut String, indent: usize, notes: &[String]) {
    let pad = " ".repeat(indent);
    for note in notes {
        for line in note.lines() {
            out.push_str(&format!("{pad};; {line}\n"));
        }
    }
}

fn emit_commented_block(out: &mut String, indent: usize, prefix: &str, text: &str) {
    let pad = " ".repeat(indent);
    let mut lines = text.lines();
    if let Some(first) = lines.next() {
        out.push_str(&format!("{pad};; {prefix}{first}\n"));
        for line in lines {
            out.push_str(&format!("{pad};;   {}\n", line.trim()));
        }
    }
}

fn emit_control(out: &mut String, indent: usize, ctrl: &IrControl, panel_prefix: Option<&str>) {
    let pad = " ".repeat(indent);
    match ctrl {
        IrControl::Row {
            align_h,
            align_v,
            children,
            notes,
        } => {
            emit_notes(out, indent, notes);
            out.push_str(&format!("{pad}(oc-row"));
            let mut opts = Vec::new();
            if let Some(h) = align_h {
                opts.push(format!("(align-h . {})", lisp_str(h)));
            }
            if let Some(v) = align_v {
                opts.push(format!("(align-v . {})", lisp_str(v)));
            }
            if !opts.is_empty() {
                out.push_str(&format!(" '({})", opts.join(" ")));
            }
            for ch in children {
                out.push('\n');
                emit_control(out, indent + 2, ch, panel_prefix);
            }
            out.push(')');
        }
        IrControl::Column {
            align_h,
            align_v,
            children,
            notes,
        } => {
            emit_notes(out, indent, notes);
            out.push_str(&format!("{pad}(oc-column"));
            let mut opts = Vec::new();
            if let Some(h) = align_h {
                opts.push(format!("(align-h . {})", lisp_str(h)));
            }
            if let Some(v) = align_v {
                opts.push(format!("(align-v . {})", lisp_str(v)));
            }
            if !opts.is_empty() {
                out.push_str(&format!(" '({})", opts.join(" ")));
            }
            for ch in children {
                out.push('\n');
                emit_control(out, indent + 2, ch, panel_prefix);
            }
            out.push(')');
        }
        IrControl::Fields {
            id,
            title,
            children,
            notes,
        } => {
            emit_notes(out, indent, notes);
            out.push_str(&format!(
                "{pad}(oc-fields {} {}",
                lisp_str(id),
                lisp_str(title)
            ));
            for ch in children {
                out.push('\n');
                emit_control(out, indent + 2, ch, panel_prefix);
            }
            out.push(')');
        }
        IrControl::Text {
            id,
            label,
            default,
            notes,
        } => {
            emit_notes(out, indent, notes);
            out.push_str(&format!(
                "{pad}(oc-text {} {} {})",
                lisp_str(id),
                lisp_str(label),
                lisp_str(default)
            ));
        }
        IrControl::Number {
            id,
            label,
            default,
            notes,
        } => {
            emit_notes(out, indent, notes);
            out.push_str(&format!(
                "{pad}(oc-number {} {} {})",
                lisp_str(id),
                lisp_str(label),
                lisp_num(*default)
            ));
        }
        IrControl::Password {
            id,
            label,
            default,
            notes,
        } => {
            emit_notes(out, indent, notes);
            if default.is_empty() {
                out.push_str(&format!(
                    "{pad}(oc-password {} {})",
                    lisp_str(id),
                    lisp_str(label)
                ));
            } else {
                out.push_str(&format!(
                    "{pad}(oc-password {} {} '((default . {})))",
                    lisp_str(id),
                    lisp_str(label),
                    lisp_str(default)
                ));
            }
        }
        IrControl::Checkbox {
            id,
            label,
            default,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let b = if *default { "T" } else { "nil" };
            out.push_str(&format!(
                "{pad}(oc-checkbox {} {} {b})",
                lisp_str(id),
                lisp_str(label)
            ));
        }
        IrControl::Choice {
            id,
            label,
            options,
            default_index,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let opts_lisp: Vec<String> = options.iter().map(|o| lisp_str(o)).collect();
            let def_str = options
                .get(*default_index)
                .map(|s| lisp_str(s))
                .unwrap_or_else(|| "0".to_string());
            out.push_str(&format!(
                "{pad}(oc-choice {} {} '({}) '((default . {})))",
                lisp_str(id),
                lisp_str(label),
                opts_lisp.join(" "),
                def_str
            ));
        }
        IrControl::Radio {
            id,
            label,
            options,
            default_index,
            horizontal,
            notes,
            ..
        } => {
            emit_notes(out, indent, notes);
            let opts_lisp: Vec<String> = options.iter().map(|o| lisp_str(o)).collect();
            let def_str = options
                .get(*default_index)
                .map(|s| lisp_str(s))
                .unwrap_or_else(|| "0".to_string());
            let orient = if *horizontal { "horizontal" } else { "vertical" };
            out.push_str(&format!(
                "{pad}(oc-radio {} {} '({}) '((default . {}) (orientation . {})))",
                lisp_str(id),
                lisp_str(label),
                opts_lisp.join(" "),
                def_str,
                lisp_str(orient)
            ));
        }
        IrControl::ListBox {
            id,
            label,
            options,
            selected,
            multi_select,
            height,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let opts_lisp: Vec<String> = options.iter().map(|o| lisp_str(o)).collect();
            let mut alist = Vec::new();
            if *multi_select {
                alist.push("(multi-select . T)".to_string());
                let idx_strs: Vec<String> = selected.iter().map(|i| i.to_string()).collect();
                alist.push(format!("(selected . ({}))", idx_strs.join(" ")));
            } else if let Some(&first) = selected.first() {
                alist.push(format!("(selected . {first})"));
            }
            if let Some(h) = height {
                alist.push(format!("(height . {})", lisp_num(*h)));
            }
            if alist.is_empty() {
                out.push_str(&format!(
                    "{pad}(oc-listbox {} {} '({}))",
                    lisp_str(id),
                    lisp_str(label),
                    opts_lisp.join(" ")
                ));
            } else {
                out.push_str(&format!(
                    "{pad}(oc-listbox {} {} '({}) '({}))",
                    lisp_str(id),
                    lisp_str(label),
                    opts_lisp.join(" "),
                    alist.join(" ")
                ));
            }
        }
        IrControl::Slider {
            id,
            label,
            default,
            min,
            max,
            step,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let mut alist = vec![
                format!("(default . {})", lisp_num(*default)),
                format!("(min . {})", lisp_num(*min)),
                format!("(max . {})", lisp_num(*max)),
            ];
            if let Some(st) = step {
                alist.push(format!("(step . {})", lisp_num(*st)));
            }
            out.push_str(&format!(
                "{pad}(oc-slider {} {} '({}))",
                lisp_str(id),
                lisp_str(label),
                alist.join(" ")
            ));
        }
        IrControl::Button {
            id,
            label,
            align_h,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let mut alist = Vec::new();
            if let Some(prefix) = panel_prefix {
                let cmd = format!("(c:{prefix}-{})", lisp_ident(id));
                alist.push(format!("(action . {})", lisp_str(&cmd)));
            }
            if let Some(h) = align_h {
                alist.push(format!("(align-h . {})", lisp_str(h)));
            }
            if alist.is_empty() {
                out.push_str(&format!("{pad}(oc-button {} {})", lisp_str(id), lisp_str(label)));
            } else {
                out.push_str(&format!(
                    "{pad}(oc-button {} {} '({}))",
                    lisp_str(id),
                    lisp_str(label),
                    alist.join(" ")
                ));
            }
        }
        IrControl::Info {
            text,
            align_h,
            notes,
        } => {
            emit_notes(out, indent, notes);
            if let Some(h) = align_h {
                out.push_str(&format!(
                    "{pad}(oc-info {} '((align-h . {})))",
                    lisp_str(text),
                    lisp_str(h)
                ));
            } else {
                out.push_str(&format!("{pad}(oc-info {})", lisp_str(text)));
            }
        }
        IrControl::Label {
            id,
            text,
            align_h,
            notes,
        } => {
            emit_notes(out, indent, notes);
            if let Some(h) = align_h {
                out.push_str(&format!(
                    "{pad}(oc-label {} {} '((align-h . {})))",
                    lisp_str(id),
                    lisp_str(text),
                    lisp_str(h)
                ));
            } else {
                out.push_str(&format!(
                    "{pad}(oc-label {} {})",
                    lisp_str(id),
                    lisp_str(text)
                ));
            }
        }
        IrControl::Svg {
            id,
            width,
            height,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let w_i = (*width - 4.0).max(8.0);
            let h_i = (*height - 4.0).max(8.0);
            out.push_str(&format!(
                "{pad}(oc-svg {} '((width . {}) (height . {}) (shapes . ((rect 2 2 {} {} ((stroke . \"#888\") (fill . \"none\")))))))",
                lisp_str(id),
                lisp_num(*width),
                lisp_num(*height),
                lisp_num(w_i),
                lisp_num(h_i)
            ));
        }
        IrControl::SvgButton {
            id,
            label,
            width,
            height,
            notes,
        } => {
            emit_notes(out, indent, notes);
            let w_i = (*width - 4.0).max(8.0);
            let h_i = (*height - 4.0).max(8.0);
            let mut alist = Vec::new();
            if let Some(lbl) = label.as_deref().filter(|s| !s.is_empty()) {
                alist.push(format!("(label . {})", lisp_str(lbl)));
            }
            if let Some(prefix) = panel_prefix {
                let cmd = format!("(c:{prefix}-{})", lisp_ident(id));
                alist.push(format!("(action . {})", lisp_str(&cmd)));
            }
            alist.push(format!("(width . {})", lisp_num(*width)));
            alist.push(format!("(height . {})", lisp_num(*height)));
            alist.push(format!(
                "(shapes . ((rect 2 2 {} {} ((stroke . \"#5af\") (fill . \"none\")))))",
                lisp_num(w_i),
                lisp_num(h_i)
            ));
            out.push_str(&format!(
                "{pad}(oc-svg-button {} '({}))",
                lisp_str(id),
                alist.join(" ")
            ));
        }
    }
}

pub fn generate_lisp(
    source_name: &str,
    dialogs: &[TranslatedDialog],
    diagnostics: &[Diagnostic],
    opts: &TranslateOptions,
) -> String {
    let mut out = String::new();
    let mode_label = match opts.target {
        TranslateTarget::Dialog => "Modal Dialog (oc-dialog)",
        TranslateTarget::Panel => "Dockable Side Panel (oc-panel-register)",
    };

    out.push_str(";; ============================================================================\n");
    out.push_str(&format!(";; Translated from: {}\n", one_line(source_name)));
    out.push_str(&format!(";; Target mode: {mode_label}\n"));
    let names: Vec<&str> = dialogs.iter().map(|d| d.dcl_name.as_str()).collect();
    out.push_str(&format!(";; Dialog(s): {}\n", one_line(&names.join(", "))));
    if !diagnostics.is_empty() {
        out.push_str(";; Migration Notes:\n");
        for diag in diagnostics {
            let tag = match diag.severity {
                DiagnosticSeverity::Info => "INFO",
                DiagnosticSeverity::Adapted => "ADAPTED",
                DiagnosticSeverity::Unsupported => "UNSUPPORTED",
            };
            out.push_str(&format!(";;   [{tag}] {}\n", one_line(&diag.message)));
        }
    }
    out.push_str(";; ============================================================================\n\n");

    for dlg in dialogs {
        match opts.target {
            TranslateTarget::Dialog => emit_modal_dialog(&mut out, dlg),
            TranslateTarget::Panel => emit_dock_panel(&mut out, dlg, opts.emit_panel_style),
        }
        out.push('\n');
    }

    out
}

fn emit_radio_key_maps(out: &mut String, fn_slug: &str, dlg: &TranslatedDialog) {
    for info in &dlg.interactive_keys {
        if !info.radio_keys.is_empty() {
            let var_name = format!("*{fn_slug}-{}-keys*", lisp_ident(&info.id));
            let pairs: Vec<String> = info
                .radio_keys
                .iter()
                .map(|(lbl, key)| format!("({} . {})", lisp_str(lbl), lisp_str(key)))
                .collect();
            out.push_str(&format!(
                ";; Maps oc-radio label back to original DCL radio_button key\n(setq {var_name} '({}))\n\n",
                pairs.join(" ")
            ));
        }
    }
}

fn emit_modal_dialog(out: &mut String, dlg: &TranslatedDialog) {
    let slug = lisp_ident(&dlg.dcl_name);
    let cb_name = format!("{slug}-on-action");

    emit_radio_key_maps(out, &slug, dlg);

    // 1. Reactive callback skeleton
    out.push_str(&format!("(defun {cb_name} (ctrl-id action values)\n"));
    out.push_str("  (cond\n");

    if dlg.validate_on_submit {
        out.push_str("    ((and (= ctrl-id \"accept\") (= action \"submit\"))\n");
        if let Some(ref legacy) = dlg.accept_legacy_action {
            emit_commented_block(out, 6, "Legacy DCL accept action: ", legacy);
        }
        out.push_str("      ;; Return 'SUBMIT to accept and close, or an update alist to keep dialog open:\n");
        if dlg.has_error_label {
            out.push_str("      ;; e.g. (list (cons \"error\" \"Please fix highlighted values\"))\n");
        }
        out.push_str("      'SUBMIT)\n");
    }

    for info in &dlg.interactive_keys {
        let should_emit = info.kind == "button"
            || info.kind == "image_button"
            || info.kind == "listbox"
            || info.legacy_action.is_some()
            || info.mode_tile_used;
        if !should_emit {
            continue;
        }
        out.push_str(&format!("    ((= ctrl-id {})\n", lisp_str(&info.id)));
        if let Some(ref legacy) = info.legacy_action {
            emit_commented_block(out, 6, "Legacy DCL action_tile: ", legacy);
        }
        if info.id.eq_ignore_ascii_case("help") {
            let help_msg = format!("Help: {}", dlg.title);
            if dlg.has_error_label {
                out.push_str(&format!(
                    "      (list (cons \"error\" {})))\n",
                    lisp_str(&help_msg)
                ));
            } else {
                out.push_str(&format!(
                    "      (princ {})\n      nil)\n",
                    lisp_str(&format!("\n{help_msg}"))
                ));
            }
        } else if info.kind == "listbox" {
            out.push_str("      ;; `action` is \"change\" on click or \"double_click\" on double-click\n");
            out.push_str("      (if (= action \"double_click\") 'SUBMIT nil))\n");
        } else if info.mode_tile_used {
            out.push_str("      ;; Update sibling controls using property alists, e.g.:\n");
            out.push_str("      ;; (list (cons \"other_id\" '((enabled . nil) (visible . T))))\n");
            out.push_str("      nil)\n");
        } else {
            out.push_str("      ;; TODO(dcl): handle event\n      nil)\n");
        }
    }

    out.push_str("    (T nil)))\n\n");

    // 2. Command launcher
    out.push_str(&format!("(defun c:{slug} (/ dlg res"));
    if dlg.has_hide_loop {
        out.push_str(" done-flag");
    }
    out.push_str(")\n");

    let mut dlg_opts = vec![
        format!("(submit . {})", lisp_str(&dlg.submit_label)),
        format!("(cancel . {})", lisp_str(&dlg.cancel_label)),
    ];
    if dlg.validate_on_submit {
        dlg_opts.push("(validate . T)".to_string());
    }

    out.push_str(&format!(
        "  (setq dlg\n    (oc-dialog {}\n      '({})",
        lisp_str(&dlg.title),
        dlg_opts.join(" ")
    ));
    for ctrl in &dlg.controls {
        out.push('\n');
        emit_control(out, 6, ctrl, None);
    }
    out.push_str("))\n");

    if dlg.has_hide_loop {
        out.push_str("  ;; Legacy DCL used (done_dialog N) for hide-dialog-to-pick loops.\n");
        out.push_str("  ;; Set a flag inside the callback before returning 'SUBMIT, pick on canvas, then loop.\n");
    }

    out.push_str(&format!("  (setq res (oc-dialog-show dlg '{cb_name}))\n"));
    out.push_str("  (if res\n    (progn\n");
    for (key, kind) in &dlg.value_keys {
        let getter = match *kind {
            "real" => "oc-get-real",
            "bool" => "oc-get-bool",
            "list" => "oc-get",
            _ => "oc-get-str",
        };
        out.push_str(&format!(
            "      ;; ({getter} {} res)\n",
            lisp_str(key)
        ));
    }
    out.push_str("      (princ \"\\nDialog submitted.\")))\n");
    out.push_str("  (princ))\n");
}

fn emit_dock_panel(out: &mut String, dlg: &TranslatedDialog, panel_style: &str) {
    let slug = lisp_ident(&dlg.dcl_name);
    let panel_id = dlg.dcl_name.to_ascii_lowercase();
    let cmd_upper = dlg.dcl_name.to_ascii_uppercase();

    emit_radio_key_maps(out, &slug, dlg);

    // 1. Apply handler reading live panel values
    out.push_str(&format!("(defun c:{slug}-apply ()\n"));
    for (key, kind) in &dlg.value_keys {
        let getter = match *kind {
            "real" => "oc-panel-get-real",
            "bool" => "oc-panel-get-bool",
            "list" => "oc-panel-get",
            _ => "oc-panel-get-str",
        };
        out.push_str(&format!(
            "  ;; ({getter} {} {})\n",
            lisp_str(&panel_id),
            lisp_str(key)
        ));
    }
    out.push_str("  ;; Update panel controls with pure property alists, e.g.:\n");
    out.push_str(&format!(
        "  ;; (oc-panel-update {} (list (cons \"ctrl_id\" '((enabled . T) (value . \"ok\")))))\n",
        lisp_str(&panel_id)
    ));
    out.push_str("  (princ \"\\nPanel values applied.\")\n  (princ))\n\n");

    // Stub commands for custom buttons
    for info in &dlg.interactive_keys {
        if info.kind == "button" || info.kind == "image_button" {
            let btn_cmd = format!("c:{slug}-{}", lisp_ident(&info.id));
            out.push_str(&format!("(defun {btn_cmd} ()\n"));
            if let Some(ref legacy) = info.legacy_action {
                emit_commented_block(out, 2, "Legacy DCL action_tile: ", legacy);
            }
            if info.id.eq_ignore_ascii_case("help") {
                out.push_str(&format!(
                    "  (oc-msgbox {} \"Help\")\n",
                    lisp_str(&format!("Help for {}", dlg.title))
                ));
            } else {
                out.push_str("  ;; TODO(dcl): implement button action\n");
            }
            out.push_str("  (princ))\n\n");
        }
    }

    // 2. Panel registration + toggle command
    out.push_str(&format!("(defun c:{slug} ()\n"));
    out.push_str(&format!(
        "  (oc-panel-register {} {}\n    '((command . {}) (style . {}))",
        lisp_str(&panel_id),
        lisp_str(&dlg.title),
        lisp_str(&cmd_upper),
        lisp_str(panel_style)
    ));
    for ctrl in &dlg.controls {
        out.push('\n');
        emit_control(out, 4, ctrl, Some(&slug));
    }
    out.push_str(&format!(
        "\n    (oc-button \"btn_apply\" {} '((action . {}))))\n",
        lisp_str(&dlg.submit_label),
        lisp_str(&format!("(c:{slug}-apply)"))
    ));
    out.push_str(&format!("  (oc-panel-toggle {} T)\n", lisp_str(&panel_id)));
    out.push_str("  (princ))\n");
}
