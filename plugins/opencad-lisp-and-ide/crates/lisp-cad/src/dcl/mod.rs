//! One-time DCL (Dialog Control Language) → OpenCAD LISP (`oc-dialog` / `oc-panel-register`)
//! translator, and the DCL dialog functions at run time ([`runtime`]).

pub mod codegen;
pub mod lexer;
pub mod lower;
pub mod lsp_hints;
pub mod parser;
pub mod runtime;
pub mod stdlib;

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslateTarget {
    Dialog,
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Info,
    Adapted,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct TranslateOptions {
    pub target: TranslateTarget,
    /// Optional specific dialog name to translate; `None` translates all dialogs in the file.
    pub dialog_name: Option<String>,
    /// Additional search directories for `@include` directives.
    pub include_dirs: Vec<PathBuf>,
    /// Optional companion `.lsp` source text for extracting defaults, list items, and action hints.
    pub companion_lsp: Option<String>,
    /// Panel style when `target == TranslateTarget::Panel` (`"form"` or `"palette"`).
    pub emit_panel_style: &'static str,
}

impl Default for TranslateOptions {
    fn default() -> Self {
        Self {
            target: TranslateTarget::Dialog,
            dialog_name: None,
            include_dirs: Vec::new(),
            companion_lsp: None,
            emit_panel_style: "form",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TranslateResult {
    pub lisp_code: String,
    pub dialogs: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn translate_dcl_str(
    src: &str,
    source_name: &str,
    base_dir: Option<&Path>,
    opts: &TranslateOptions,
) -> Result<TranslateResult, String> {
    let parsed = parser::parse_dcl_str(src, base_dir, &opts.include_dirs)?;
    let hints = opts
        .companion_lsp
        .as_deref()
        .map(lsp_hints::scan_companion_lsp)
        .unwrap_or_default();
    let (dialogs, diagnostics) = lower::lower_dcl(&parsed, opts.dialog_name.as_deref(), &hints)?;
    let dialog_names: Vec<String> = dialogs.iter().map(|d| d.dcl_name.clone()).collect();
    let lisp_code = codegen::generate_lisp(source_name, &dialogs, &diagnostics, opts);
    Ok(TranslateResult {
        lisp_code,
        dialogs: dialog_names,
        diagnostics,
    })
}

pub fn translate_dcl_file(path: &Path, opts: &TranslateOptions) -> Result<TranslateResult, String> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read DCL file '{}': {e}", path.display()))?;
    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("input.dcl");
    let mut effective_opts = opts.clone();
    // Auto-discover sibling `<stem>.lsp` when no explicit companion LSP was supplied.
    if effective_opts.companion_lsp.is_none() {
        let sibling_lsp = path.with_extension("lsp");
        if sibling_lsp.is_file() {
            if let Ok(lsp_src) = std::fs::read_to_string(&sibling_lsp) {
                effective_opts.companion_lsp = Some(lsp_src);
            }
        }
    }
    translate_dcl_str(&src, source_name, path.parent(), &effective_opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_types::{DialogControl, DialogDef, PanelDef};
    use crate::{MockCadBridge, create_cad_env};
    use lisp_core::eval_str;
    use std::sync::{Arc, Mutex};

    const SAMPLE_DCL: &str = r#"
// Sample CAD beam dialog with custom prototype and all standard DCL tiles
my_edit : edit_box {
  edit_width = 12;
}

beam_dlg : dialog {
  label = "Beam &Generator";
  : boxed_column {
    label = "Dimensions";
    : row {
      : my_edit { key = "eb_w"; label = "&Width:"; value = "200"; }
      : my_edit { key = "eb_h"; label = "&Height:"; value = "400"; }
    }
    : slider { key = "sl_fade"; label = "Opacity"; min_value = 0; max_value = 100; small_increment = 5; value = "50"; }
    : boxed_radio_row {
      key = "rb_mat";
      label = "Material";
      : radio_button { key = "r_steel"; label = "Steel"; value = "1"; }
      : radio_button { key = "r_conc";  label = "Concrete"; }
      : radio_button { key = "r_timb";  label = "Timber"; }
    }
    : list_box { key = "lb_layers"; label = "Layers"; multiple_select = true; height = 6; }
    : popup_list { key = "cmb_grade"; label = "Grade"; list = "A36\nA992\nA572"; value = "1"; }
    : edit_box { key = "eb_key"; label = "License"; password_char = "*"; }
    : toggle { key = "chk_reinf"; label = "Reinforced"; value = "1"; }
    : image_button { key = "img_pick"; label = "Pick"; width = 8; height = 2; }
  }
  ok_cancel_help_errtile;
}
"#;

    const SAMPLE_COMPANION_LSP: &str = r#"
(defun run-beam ()
  (start_list "lb_layers")
  (mapcar 'add_list '("0" "BEAMS" "COLUMNS"))
  (end_list)
  (set_tile "eb_w" "250")
  (action_tile "accept" "(if (<= (atof (get_tile \"eb_w\")) 0) (set_tile \"error\" \"Bad width\") (done_dialog 1))")
  (mode_tile "eb_h" 1)
)
"#;

    #[test]
    fn translate_dcl_to_modal_dialog_and_execute_generated_lisp() {
        let opts = TranslateOptions {
            target: TranslateTarget::Dialog,
            companion_lsp: Some(SAMPLE_COMPANION_LSP.to_string()),
            ..Default::default()
        };
        let res = translate_dcl_str(SAMPLE_DCL, "beam_dlg.dcl", None, &opts).unwrap();
        assert_eq!(res.dialogs, vec!["beam_dlg"]);
        assert!(res.lisp_code.contains("(oc-dialog \"Beam Generator\""));
        assert!(res.lisp_code.contains("(validate . T)"));
        assert!(res.lisp_code.contains("(oc-number \"eb_w\" \"Width:\" 200.0)"));
        assert!(res.lisp_code.contains("(oc-slider \"sl_fade\" \"Opacity\""));
        assert!(res.lisp_code.contains("(oc-radio \"rb_mat\" \"\""));
        assert!(res.lisp_code.contains("(orientation . \"horizontal\")"));
        assert!(res.lisp_code.contains("(oc-listbox \"lb_layers\" \"Layers\" '(\"0\" \"BEAMS\" \"COLUMNS\")"));
        assert!(res.lisp_code.contains("(multi-select . T)"));
        assert!(res.lisp_code.contains("(oc-password \"eb_key\" \"License\")"));
        assert!(res.lisp_code.contains("(oc-svg-button \"img_pick\""));

        // Round-trip: evaluate the generated LISP and invoke (c:beam-dlg) in MockCadBridge!
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        eval_str(&res.lisp_code, &mut env).expect("generated dialog LISP parses and defines cleanly");
        eval_str("(c:beam-dlg)", &mut env).expect("generated (c:beam-dlg) executes cleanly");

        let br = mock.lock().unwrap();
        assert_eq!(br.shown_dialogs.len(), 1);
        let def: DialogDef = serde_json::from_str(&br.shown_dialogs[0]).unwrap();
        assert_eq!(def.title, "Beam Generator");
        assert!(def.validate_on_submit);
        assert_eq!(def.submit_label, "OK");
        assert_eq!(def.cancel_label, "Cancel");
    }

    #[test]
    fn translate_dcl_to_dock_panel_and_execute_generated_lisp() {
        let opts = TranslateOptions {
            target: TranslateTarget::Panel,
            companion_lsp: Some(SAMPLE_COMPANION_LSP.to_string()),
            ..Default::default()
        };
        let res = translate_dcl_str(SAMPLE_DCL, "beam_dlg.dcl", None, &opts).unwrap();
        assert!(res.lisp_code.contains("(oc-panel-register \"beam_dlg\" \"Beam Generator\""));
        assert!(res.lisp_code.contains("(oc-panel-toggle \"beam_dlg\" T)"));

        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        eval_str(&res.lisp_code, &mut env).expect("generated panel LISP defines cleanly");
        eval_str("(c:beam-dlg)", &mut env).expect("generated panel launcher executes cleanly");

        let br = mock.lock().unwrap();
        assert_eq!(br.registered_panels.len(), 1);
        let panel: PanelDef = serde_json::from_str(&br.registered_panels[0]).unwrap();
        assert_eq!(panel.id, "beam_dlg");
        assert_eq!(panel.title, "Beam Generator");
        assert!(panel.controls.iter().any(|c| matches!(c, DialogControl::Fields { .. })));
    }

    #[test]
    fn translate_ok_only_hides_cancel_button() {
        let src = r#"
info_dlg : dialog {
  label = "Notice";
  : text { label = "All operations complete."; }
  ok_only;
}
"#;
        let res = translate_dcl_str(src, "info.dcl", None, &TranslateOptions::default()).unwrap();
        assert!(res.lisp_code.contains("(cancel . \"\")"));

        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        eval_str(&res.lisp_code, &mut env).unwrap();
        eval_str("(c:info-dlg)", &mut env).unwrap();
        let br = mock.lock().unwrap();
        let def: DialogDef = serde_json::from_str(&br.shown_dialogs[0]).unwrap();
        assert_eq!(def.cancel_label, "");
    }

    #[test]
    fn translate_bare_listbox_and_empty_alist_options_execute_cleanly() {
        let src = r#"
bare_dlg : dialog {
  label = "Bare List";
  : list_box { key = "lb_items"; label = "Items"; list = "Alpha\nBeta"; value = ""; }
  ok_cancel;
}
"#;
        let res = translate_dcl_str(src, "bare.dcl", None, &TranslateOptions::default()).unwrap();
        assert!(res.lisp_code.contains("(oc-listbox \"lb_items\" \"Items\" '(\"Alpha\" \"Beta\"))"));

        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        eval_str(&res.lisp_code, &mut env).unwrap();
        eval_str("(c:bare-dlg)", &mut env).unwrap();

        // Also verify empty '() options alists are accepted by all new oc-* builders
        eval_str(
            r#"
            (oc-dialog "Empty Opts"
              (oc-styled-text "Hello" '())
              (oc-date "dt" "Date" "2026-12-01" '())
              (oc-slider "sl" "Opacity" '())
              (oc-radio "rb" "Mat" '("A" "B") '())
              (oc-listbox "lb" "Items" '("A" "B") '()))
            "#,
            &mut env,
        )
        .expect("empty options alists should be accepted cleanly");
    }

    #[test]
    fn sample_scripts_dcl_import_and_new_controls_run_cleanly() {
        let scripts_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");

        // 1. Translate scripts/test_dcl_import.dcl (auto-discovers test_dcl_import.lsp)
        //    and verify the generated LISP (including multiline legacy action_tile comments)
        //    parses and executes cleanly in both dialog and panel modes.
        let dcl_path = scripts_dir.join("test_dcl_import.dcl");
        for target in [TranslateTarget::Dialog, TranslateTarget::Panel] {
            let res = translate_dcl_file(
                &dcl_path,
                &TranslateOptions {
                    target,
                    ..TranslateOptions::default()
                },
            )
            .expect("translate test_dcl_import.dcl");
            let mock = Arc::new(Mutex::new(MockCadBridge::new()));
            let mut env = create_cad_env(mock.clone());
            eval_str(&res.lisp_code, &mut env).expect("generated LISP from test_dcl_import.dcl parses cleanly");
            eval_str("(c:beam-builder)", &mut env).expect("c:beam-builder executes cleanly");
        }

        // 2. Load and execute scripts/test_new_controls.lsp (TESTCONTROLS + TESTPANEL)
        let lsp_src = std::fs::read_to_string(scripts_dir.join("test_new_controls.lsp"))
            .expect("read test_new_controls.lsp");
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        eval_str(&lsp_src, &mut env).expect("test_new_controls.lsp loads cleanly");
        eval_str("(c:testcontrols)", &mut env).expect("c:testcontrols runs cleanly");
        eval_str("(c:testpanel)", &mut env).expect("c:testpanel runs cleanly");
        eval_str("(c:testpanel-toggle-pin)", &mut env).expect("c:testpanel-toggle-pin runs cleanly");
        eval_str("(c:testpanel-apply)", &mut env).expect("c:testpanel-apply runs cleanly");

        let br = mock.lock().unwrap();
        assert_eq!(br.shown_dialogs.len(), 1);
        assert_eq!(br.registered_panels.len(), 1);
        let dlg: DialogDef = serde_json::from_str(&br.shown_dialogs[0]).unwrap();
        assert!(dlg.validate_on_submit);
        let panel: PanelDef = serde_json::from_str(&br.registered_panels[0]).unwrap();
        assert_eq!(panel.id, "test_controls_panel");
    }
}
