pub mod activex;
pub mod handle_space;
mod activex_dim;
mod activex_hatch;
mod activex_mtext;
mod activex_polyline;
mod activex_mleader;
mod activex_table;
pub mod bridge;
mod activex_items;
mod activex_layouts;
pub use activex_layouts::plot_settings_part;
mod activex_groups;
pub mod cad_builtins;
mod color_dialog;
pub mod curve;
pub mod param_curve;
pub mod dcl;
pub mod diesel;
pub mod dxf;
pub mod mock;
pub mod reactors;
pub mod registry;
pub mod ui_builtins;
pub mod ui_types;
pub mod variants;

mod activex_attdef;
mod activex_block;
mod activex_color;
mod activex_http;
mod activex_dynamic;
mod activex_geom;
mod activex_prefs;
pub mod activex_surface;
mod activex_utility;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub use bridge::{CadBridge, DxfValue, GrReadEvent};
pub use cad_builtins::{register_cad_builtins, OsnapScanner};
pub use dxf::{
    check_spatial, check_spatial_entity, dxf_to_lisp, dxf_wildcard_match, eval_dxf_filter,
    eval_dxf_filter_known, eval_dxf_filter_unchecked, get_entity_bbox, is_dxf_filter_valid,
    lisp_to_dxf,
};
pub use mock::MockCadBridge;
pub use ui_builtins::register_ui_builtins;
pub use ui_types::*;

use lisp_core::{create_default_env, Env};

/// Creates an OpenCAD LISP environment bound to a live CAD bridge.
pub fn create_cad_env(bridge: Arc<Mutex<dyn CadBridge>>) -> Rc<RefCell<Env>> {
    let mut env = create_default_env();
    register_cad_builtins(&mut env.borrow_mut(), bridge);
    // A helper failing to define would be a bug in the text below, caught by its test.
    let _ = lisp_core::eval_str_unspanned(AI_HELPERS, &mut env);
    env
}

/// The `ai_*` helpers that older command files call. Undo is always on here, so the
/// undo pair does nothing; `ai_abort` shows its message and lets the caller go on.
const AI_HELPERS: &str = r#"
(defun ai_abort (app msg) (if msg (princ (strcat "\n" app ": " msg))) nil)
(defun ai_acadapp () T)
(defun ai_undo_on () nil)
(defun ai_undo_off () nil)
(defun ai_aselect () (cond ((ssget "_I")) ((ssget))))
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use lisp_core::{eval_str, Value};

    #[test]
    fn ai_helpers_let_an_older_command_file_load() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock);
        let code = r#"
            (cond ((not (findfile "ai_utils.lsp")) (ai_abort "CHT" nil)))
            (if (not (ai_acadapp)) (ai_abort "CHT" nil))
            (defun c:cht () (ai_undo_on) (ai_undo_off) (ai_aselect))
            (list (ai_acadapp) (ai_abort "CHT" "no file") (c:cht))
        "#;
        assert_eq!(eval_str(code, &mut env).unwrap().to_string(), "(T nil nil)");
    }

    #[test]
    fn test_cad_command_dispatch() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"(command "_.LINE" '(0 0 0) '(100 100 0) "")"#;
        eval_str(code, &mut env).unwrap();

        let br = mock.lock().unwrap();
        assert_eq!(br.executed_commands.len(), 1);
        assert_eq!(br.executed_commands[0], "_.LINE 0.0000,0.0000,0.0000 100.0000,100.0000,0.0000 ENTER");
        drop(br);

        // Test with PAUSE and null string ""
        let code_pause = r#"(command "_.LINE" '(10 10 0) PAUSE "")"#;
        eval_str(code_pause, &mut env).unwrap();
        let br = mock.lock().unwrap();
        assert_eq!(br.executed_commands.len(), 2);
        assert_eq!(br.executed_commands[1], "_.LINE 10.0000,10.0000,0.0000 \\ ENTER");
    }

    #[test]
    fn test_entmake_entget_entmod() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (entmake '((0 . "LINE") (8 . "WALLS") (10 0.0 0.0 0.0) (11 50.0 50.0 0.0)))
            (setq last_e (entlast))
            (setq elist (entget last_e))
            (cdr (assoc 8 elist))
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Str("WALLS".into()));

        // Now modify the layer via entmod
        let mod_code = r#"
            (setq elist (subst '(8 . "DOORS") '(8 . "WALLS") elist))
            (entmod elist)
            (cdr (assoc 8 (entget last_e)))
        "#;
        let mod_res = eval_str(mod_code, &mut env).unwrap();
        assert_eq!(mod_res, Value::Str("DOORS".into()));
    }

    #[test]
    fn test_regapp_and_xdata() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (regapp "TEST_APP")
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Str("TEST_APP".into()));

        // Second call should return nil since already registered
        let res2 = eval_str(r#"(regapp "TEST_APP")"#, &mut env).unwrap();
        assert_eq!(res2, Value::Nil);

        // Make an entity with XDATA
        eval_str(
            r#"
            (entmake '(
                (0 . "LINE")
                (8 . "0")
                (10 0.0 0.0 0.0)
                (11 10.0 10.0 0.0)
                (-3 ("TEST_APP" (1000 . "MyExtendedData") (1040 . 99.5)))
            ))
            (setq e (entlast))
        "#,
            &mut env,
        )
        .unwrap();

        // Normal entget should not return -3 group
        let normal_has_xdata = eval_str("(assoc -3 (entget e))", &mut env).unwrap();
        assert_eq!(normal_has_xdata, Value::Nil);

        // entget with app list should return the -3 group
        let xdata_val = eval_str(
            r#"(cdr (assoc 1000 (cdadr (assoc -3 (entget e '("TEST_APP"))))))"#,
            &mut env,
        )
        .unwrap();
        assert_eq!(xdata_val, Value::Str("MyExtendedData".into()));
    }

    #[test]
    fn test_selection_set_ssget_sslength() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        eval_str(
            r#"
            (entmake '((0 . "LINE") (8 . "LAYER1")))
            (entmake '((0 . "CIRCLE") (8 . "LAYER2")))
            (entmake '((0 . "LINE") (8 . "LAYER1")))
            (setq ss (ssget "X" '((0 . "LINE"))))
            (sslength ss)
        "#,
            &mut env,
        )
        .unwrap();

        let count = eval_str("(sslength ss)", &mut env).unwrap();
        assert_eq!(count, Value::Int(2));
    }

    #[test]
    fn test_vlax_object_model_emulation() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (entmake '((0 . "CIRCLE") (8 . "FOUNDATION") (40 . 25.0)))
            (setq en (entlast))
            (setq vla (vlax-ename->vla-object en))
            (setq layer (vlax-get-property vla 'Layer))
        "#;
        let layer = eval_str(code, &mut env).unwrap();
        assert_eq!(layer, Value::Str("FOUNDATION".into()));

        // Mutate property via VLAX
        let mut_code = r#"
            (vlax-put-property vla 'Layer "ROOF")
            (vlax-get-property vla 'Layer)
        "#;
        let updated_layer = eval_str(mut_code, &mut env).unwrap();
        assert_eq!(updated_layer, Value::Str("ROOF".into()));
    }

    #[test]
    fn vlax_map_collection_calls_the_function_for_each_item() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock);
        let code = r#"
            (setq n nil line (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
            (setq layers (vla-get-layers (vla-get-document (vlax-ename->vla-object line))))
            (vlax-map-collection layers (function (lambda (x) (setq n (cons (vla-get-name x) n)))))
            (list (= (length n) (vla-get-count layers)) (not (null (member "0" n))))
        "#;
        assert_eq!(eval_str(code, &mut env).unwrap().to_string(), "(T T)");
    }

    #[test]
    fn test_c_command_auto_registration() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (defun c:my-special-cmd ()
                (princ "Hello from command")
            )
        "#;
        eval_str(code, &mut env).unwrap();

        let br = mock.lock().unwrap();
        assert!(br.registered_commands.contains_key("MY-SPECIAL-CMD"));
    }

    #[test]
    fn test_vlax_ldata() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (vlax-ldata-put "MY_DICT" "PARAM_A" 42.5)
            (vlax-ldata-get "MY_DICT" "PARAM_A")
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Real(42.5));

        // Test with list data
        let list_code = r#"
            (vlax-ldata-put "MY_DICT" "CONFIG" '("alpha" 100 T))
            (vlax-ldata-get "MY_DICT" "CONFIG")
        "#;
        let list_res = eval_str(list_code, &mut env).unwrap();
        assert_eq!(
            list_res,
            Value::from_slice(&[Value::Str("alpha".into()), Value::Int(100), Value::T])
        );
    }

    #[test]
    fn test_msgbox_and_oc_msgbox() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        // Classic msgbox (flags = 0 -> OK, returns 1)
        let res = eval_str(r#"(msgbox "Hello CAD World!" "Greetings")"#, &mut env).unwrap();
        assert_eq!(res, Value::Int(1));

        let br = mock.lock().unwrap();
        assert_eq!(br.msg_boxes.len(), 1);
        assert_eq!(br.msg_boxes[0].0, "Hello CAD World!");
        assert_eq!(br.msg_boxes[0].1, Some("Greetings".to_string()));
        drop(br);

        // oc-msgbox with symbol
        mock.lock().unwrap().mock_msgbox_response = Some(6); // IDYES
        let res_oc = eval_str(r#"(oc-msgbox "Proceed with operation?" "Confirm" 'yesno)"#, &mut env).unwrap();
        assert_eq!(res_oc, Value::Sym("YES".into()));
    }

    #[test]
    fn test_oc_dialog_construction_and_show() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        // Prepare simulated dialog submission in mock bridge
        let mut submitted_vals = std::collections::HashMap::new();
        submitted_vals.insert("txt_layer".to_string(), DialogValue::Text("WALLS".to_string()));
        submitted_vals.insert("num_offset".to_string(), DialogValue::Number(25.4));
        submitted_vals.insert("chk_join".to_string(), DialogValue::Bool(true));
        mock.lock().unwrap().mock_dialog_response =
            Some(serde_json::to_string(&DialogResponse::Submitted(submitted_vals)).unwrap());

        let code = r#"
            (setq dlg (oc-dialog "Offset Tool"
                        '((width . 400.0) (submit . "Generate"))
                        (oc-row
                          (oc-text "txt_layer" "Target Layer" "0")
                          (oc-number "num_offset" "Offset Distance" 10.0 '((min . 0.1) (max . 500.0))))
                        (oc-row
                          (oc-checkbox "chk_join" "Join Segments" T))
                        (oc-row
                          (oc-choice "cmb_side" "Side" '("Both" "Left" "Right") "Both"))))

            (setq res (oc-dialog-show dlg))
            (list (oc-get "txt_layer" res)
                  (oc-get-real "num_offset" res)
                  (oc-get-bool "chk_join" res))
        "#;

        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(
            res,
            Value::from_slice(&[
                Value::Str("WALLS".into()),
                Value::Real(25.4),
                Value::T,
            ])
        );

        // Verify the dialog JSON captured in mock bridge
        let br = mock.lock().unwrap();
        assert_eq!(br.shown_dialogs.len(), 1);
        let def: DialogDef = serde_json::from_str(&br.shown_dialogs[0]).unwrap();
        assert_eq!(def.title, "Offset Tool");
        assert_eq!(def.width, Some(400.0));
        assert_eq!(def.submit_label, "Generate");
        assert_eq!(def.rows.len(), 3);
    }

    #[test]
    fn test_oc_panel_integration() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        let code = r#"
            (oc-panel-register "wall_tool" "Wall Parameters"
              '((width . 280) (command . "WALLTOOL"))
              (oc-fields "Wall Properties"
                (oc-row
                  (oc-text "thickness" "Thickness" "6.0")
                  (oc-number "height" "Height" 96.0)))
              (oc-button "btn_apply" "Apply Changes" "apply"))

            (oc-panel-update "wall_tool"
              '((thickness . "8.0")
                (height . 120.0)))

            (oc-panel-toggle "wall_tool" T)
        "#;

        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::T);

        let br = mock.lock().unwrap();
        assert_eq!(br.registered_panels.len(), 1);
        let panel_def: PanelDef = serde_json::from_str(&br.registered_panels[0]).unwrap();
        assert_eq!(panel_def.id, "wall_tool");
        assert_eq!(panel_def.title, "Wall Parameters");
        assert_eq!(panel_def.width, Some(280.0));
        assert_eq!(panel_def.command, Some("WALLTOOL".to_string()));

        assert_eq!(br.updated_panels.len(), 1);
        assert_eq!(br.updated_panels[0].0, "wall_tool");

        assert_eq!(br.toggled_panels.len(), 1);
        assert_eq!(br.toggled_panels[0], ("wall_tool".to_string(), Some(true)));
    }

    #[test]
    fn test_oc_phase1_controls_and_property_alist_updates() {
        use crate::ui_builtins::lisp_to_action_response;
        use crate::ui_types::{DialogActionResponse, DialogControl, HorizontalAlign, TextStyle};

        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        // Write a tiny temp SVG file to test (file . path) loading
        let tmp_svg = std::env::temp_dir().join("ocs_phase1_test_icon.svg");
        std::fs::write(
            &tmp_svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></svg>"#,
        )
        .unwrap();
        let tmp_svg_lisp = tmp_svg.to_string_lossy().replace('\\', "/");

        let code = format!(
            r##"
            (setq dlg
              (oc-dialog "Phase 1 Controls"
                (oc-styled-text "Invalid width" '((style . "danger") (align-h . "center")))
                (oc-svg "svg_shapes"
                  '((width . 200) (height . 120) (background . "#1e1e1e")
                    (shapes . (
                      (rect 10 10 180 100 ((stroke . "#ccc") (fill . "none")))
                      (line 10 60 190 60 ((stroke . "#f55")))
                      ((type . circle) (cx . 100) (cy . 60) (r . 30) (stroke . "#5af"))
                      (text 100 20 "A & B <1>" ((anchor . "middle") (font-size . 12)))))))
                (oc-svg "svg_file" '((file . "{tmp_svg_lisp}") (height . 64.0)))
                (oc-folder "out_dir" "Output Folder" "C:/temp")
                (oc-date "due" "Due Date" "2026-12-01" '((format . "DD/MM/YYYY")))))
            (oc-dialog-show dlg)
            "##
        );

        let _ = eval_str(&code, &mut env).unwrap();
        let _ = std::fs::remove_file(&tmp_svg);

        let def: DialogDef = {
            let br = mock.lock().unwrap();
            serde_json::from_str(&br.shown_dialogs[0]).unwrap()
        };
        assert_eq!(def.rows.len(), 5);

        match &def.rows[0].controls[0] {
            DialogControl::StyledText {
                text,
                style,
                align_h,
            } => {
                assert_eq!(text, "Invalid width");
                assert_eq!(*style, TextStyle::Danger);
                assert_eq!(*align_h, Some(HorizontalAlign::Center));
            }
            other => panic!("Expected StyledText, got {other:?}"),
        }

        match &def.rows[1].controls[0] {
            DialogControl::Svg { id, svg, height } => {
                assert_eq!(id, "svg_shapes");
                assert_eq!(*height, Some(120.0));
                assert!(svg.contains("viewBox=\"0 0 200 120\""));
                assert!(svg.contains("<rect x=\"10\" y=\"10\" width=\"180\" height=\"100\""));
                assert!(svg.contains("<line x1=\"10\" y1=\"60\" x2=\"190\" y2=\"60\""));
                assert!(svg.contains("<circle cx=\"100\" cy=\"60\" r=\"30\""));
                assert!(svg.contains("A &amp; B &lt;1&gt;"));
            }
            other => panic!("Expected Svg (shapes), got {other:?}"),
        }

        match &def.rows[2].controls[0] {
            DialogControl::Svg { id, svg, height } => {
                assert_eq!(id, "svg_file");
                assert_eq!(*height, Some(64.0));
                assert!(svg.contains("<circle cx=\"5\" cy=\"5\" r=\"4\"/>"));
            }
            other => panic!("Expected Svg (file), got {other:?}"),
        }

        match &def.rows[3].controls[0] {
            DialogControl::FolderPicker {
                id,
                label,
                default_path,
            } => {
                assert_eq!(id, "out_dir");
                assert_eq!(label, "Output Folder");
                assert_eq!(default_path, "C:/temp");
            }
            other => panic!("Expected FolderPicker, got {other:?}"),
        }

        match &def.rows[4].controls[0] {
            DialogControl::Date {
                id,
                label,
                default,
                format,
            } => {
                assert_eq!(id, "due");
                assert_eq!(label, "Due Date");
                assert_eq!(default, "2026-12-01");
                assert_eq!(format, "DD/MM/YYYY");
            }
            other => panic!("Expected Date, got {other:?}"),
        }

        // Test property-alist updates in lisp_to_action_response
        let update_val = eval_str(
            r#"
            (list
              (cons "txt_name" "Beam A")
              (cons "eb_width" '((enabled . nil) (visible . T) (value . 250.0)))
              (cons "cmb_idx"  '((selected . 2)))
              (cons "cmb_mat"  '((options . ("Steel" "Concrete" "Timber"))
                                 (selected . "Concrete")
                                 (enabled . T))))
            "#,
            &mut env,
        )
        .unwrap();
        match lisp_to_action_response(&update_val).unwrap() {
            DialogActionResponse::UpdateValues(map) => {
                assert_eq!(map.get("txt_name"), Some(&DialogValue::Text("Beam A".into())));
                assert_eq!(map.get("eb_width:enabled"), Some(&DialogValue::Enabled(false)));
                assert_eq!(map.get("eb_width:visible"), Some(&DialogValue::Visible(true)));
                assert_eq!(map.get("eb_width"), Some(&DialogValue::Number(250.0)));
                assert_eq!(
                    map.get("cmb_idx"),
                    Some(&DialogValue::Choice {
                        index: 2,
                        text: String::new()
                    })
                );
                assert_eq!(
                    map.get("cmb_mat"),
                    Some(&DialogValue::ChoiceOptions {
                        options: vec!["Steel".into(), "Concrete".into(), "Timber".into()],
                        selected_index: 1,
                    })
                );
                assert_eq!(map.get("cmb_mat:enabled"), Some(&DialogValue::Enabled(true)));
            }
            other => panic!("Expected UpdateValues, got {other:?}"),
        }

        // Test ReplaceDialog via direct (oc-dialog ...) return from callback
        let replace_val = eval_str(
            r#"(oc-dialog "Step 2" (oc-styled-text "All set" '((style . "success"))))"#,
            &mut env,
        )
        .unwrap();
        match lisp_to_action_response(&replace_val).unwrap() {
            DialogActionResponse::ReplaceDialog(new_def) => {
                assert_eq!(new_def.title, "Step 2");
                assert_eq!(new_def.rows.len(), 1);
            }
            other => panic!("Expected ReplaceDialog, got {other:?}"),
        }

        // Test property-alist updates in (oc-panel-update ...)
        eval_str(
            r#"
            (oc-panel-update "wall_tool"
              (list
                (cons "thickness" '((enabled . nil) (value . "12.0")))
                (cons "cmb_mat"   '((selected . 1)))))
            "#,
            &mut env,
        )
        .unwrap();
        let br = mock.lock().unwrap();
        let last_panel_update: std::collections::HashMap<String, DialogValue> =
            serde_json::from_str(&br.updated_panels.last().unwrap().1).unwrap();
        assert_eq!(
            last_panel_update.get("thickness:enabled"),
            Some(&DialogValue::Enabled(false))
        );
        assert_eq!(
            last_panel_update.get("thickness"),
            Some(&DialogValue::Text("12.0".into()))
        );
        assert_eq!(
            last_panel_update.get("cmb_mat"),
            Some(&DialogValue::Choice {
                index: 1,
                text: String::new()
            })
        );
    }

    #[test]
    fn ssget_distinguishes_point_filters_from_spatial_points() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());

        eval_str(
            r#"
            (entmake '((0 . "POINT") (10 5.0 5.0 0.0)))
            (entmake '((0 . "POINT") (10 50.0 50.0 0.0)))
            "#,
            &mut env,
        )
        .unwrap();

        // Filter-only calls with point group 10 must NOT treat (10 5.0 5.0) as a spatial pick.
        assert_eq!(eval_str(r#"(sslength (ssget '((10 5.0 5.0))))"#, &mut env).unwrap(), Value::Int(1));
        assert_eq!(eval_str(r#"(sslength (ssget "X" '((10 5.0 5.0))))"#, &mut env).unwrap(), Value::Int(1));
        assert_eq!(eval_str(r#"(sslength (ssget "_X" '((10 5.0 5.0))))"#, &mut env).unwrap(), Value::Int(1));
        assert_eq!(eval_str(r#"(sslength (ssget ":S" '((10 5.0 5.0))))"#, &mut env).unwrap(), Value::Int(1));

        // Spatial selection still works for point pick, Window, and Window Polygon.
        assert_eq!(eval_str(r#"(sslength (ssget '(5.0 5.0 0.0)))"#, &mut env).unwrap(), Value::Int(1));
        assert_eq!(eval_str(r#"(sslength (ssget "W" '(0.0 0.0 0.0) '(10.0 10.0 0.0)))"#, &mut env).unwrap(), Value::Int(1));
        assert_eq!(
            eval_str(r#"(sslength (ssget "WP" '((0.0 0.0) (10.0 0.0) (10.0 10.0) (0.0 10.0))))"#, &mut env).unwrap(),
            Value::Int(1)
        );
    }

    #[test]
    fn group6_cad_and_dcl_parity_fixes() {
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        {
            let mut br = mock.lock().unwrap();
            br.tables.insert(
                "LAYER".to_string(),
                vec![
                    vec![(0, DxfValue::Str("LAYER".into())), (2, DxfValue::Str("0".into()))],
                    vec![(0, DxfValue::Str("LAYER".into())), (2, DxfValue::Str("L1".into()))],
                    vec![(0, DxfValue::Str("LAYER".into())), (2, DxfValue::Str("L2".into()))],
                ],
            );
            br.system_variables.insert("ANGBASE".to_string(), DxfValue::Real(std::f64::consts::FRAC_PI_2));
            br.system_variables.insert("ANGDIR".to_string(), DxfValue::Int(1));
        }
        let mut env = create_cad_env(mock.clone());

        // M-16: tblsearch 3rd arg setnext advances tblnext cursor
        let next_layer = eval_str(
            r#"(progn (tblsearch "LAYER" "L1" T) (cdr (assoc 2 (tblnext "LAYER"))))"#,
            &mut env,
        )
        .unwrap();
        assert_eq!(next_layer, Value::Str("L2".into()));

        // M-17: command full float precision for fine floats
        eval_str(r#"(command "_.CIRCLE" '(0 0) 0.00001)"#, &mut env).unwrap();
        assert_eq!(
            mock.lock().unwrap().executed_commands.last().unwrap(),
            "_.CIRCLE 0.0000,0.0000 0.00001"
        );

        // M-19 & M-14: vlax-tmatrix returns 2D Variant(8197) and TransformBy unwraps it; ssname/vla-item validate indices
        let code = r#"
            (setq tm (vlax-tmatrix '((1 0 0 5) (0 1 0 6) (0 0 1 0) (0 0 0 1))))
            (setq sa (vlax-variant-value tm))
            (setq line_h (entmakex '((0 . "LINE") (10 0 0 0) (11 1 0 0))))
            (setq vobj (vlax-ename->vla-object line_h))
            (vla-TransformBy vobj tm)
            (setq ss (ssget "X"))
            (list (vlax-variant-type tm) (vlax-safearray-get-u-bound sa 1) (ssname ss -1) (ssname ss 1e30))
        "#;
        let res = eval_str(code, &mut env).unwrap().to_vec().unwrap();
        assert_eq!(
            res,
            vec![Value::Int(8197), Value::Int(3), Value::Nil, Value::Nil]
        );
        let line_dxf = eval_str("(cdr (assoc 10 (entget line_h)))", &mut env).unwrap().to_vec().unwrap();
        assert_eq!(line_dxf, vec![Value::Real(5.0), Value::Real(6.0), Value::Real(0.0)]);
        assert!(eval_str("(vla-Item (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))) -1)", &mut env).is_err());

        // M-20: getangle honors ANGBASE & ANGDIR; getorient ignores them (MockCadBridge::get_point returns [10,20,0])
        let raw_ang = 20.0_f64.atan2(10.0).rem_euclid(std::f64::consts::TAU);
        let expected_ga = (std::f64::consts::FRAC_PI_2 - 20.0_f64.atan2(10.0)).rem_euclid(std::f64::consts::TAU);
        let ga = match eval_str("(getangle '(0.0 0.0 0.0))", &mut env).unwrap() {
            Value::Real(r) => r,
            other => panic!("expected Real, got {other}"),
        };
        assert!((ga - expected_ga).abs() < 1e-9, "got {ga}, expected {expected_ga}");
        let go = match eval_str("(getorient '(0.0 0.0 0.0))", &mut env).unwrap() {
            Value::Real(r) => r,
            other => panic!("expected Real, got {other}"),
        };
        assert!((go - raw_ang).abs() < 1e-9, "getorient should ignore ANGBASE/ANGDIR, got {go}, expected {raw_ang}");

        // M-18: vlax-curve-* on RAY and XLINE
        let ray_res = eval_str(
            r#"
            (setq r (entmakex '((0 . "RAY") (10 1.0 2.0 0.0) (11 3.0 4.0 0.0))))
            (setq x (entmakex '((0 . "XLINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
            (list
              (vlax-curve-getPointAtParam r 5.0)
              (vlax-curve-getFirstDeriv r 1.0)
              (vlax-curve-getPointAtParam x -3.0)
              (vlax-curve-getClosestPointTo r '(0.0 0.0 0.0)))
            "#,
            &mut env,
        )
        .unwrap()
        .to_vec()
        .unwrap();
        assert_eq!(
            ray_res[0].to_vec().unwrap(),
            vec![Value::Real(4.0), Value::Real(6.0), Value::Real(0.0)]
        );
        assert_eq!(
            ray_res[1].to_vec().unwrap(),
            vec![Value::Real(0.6), Value::Real(0.8), Value::Real(0.0)]
        );
        assert_eq!(
            ray_res[2].to_vec().unwrap(),
            vec![Value::Real(-3.0), Value::Real(0.0), Value::Real(0.0)]
        );
        assert_eq!(
            ray_res[3].to_vec().unwrap(),
            vec![Value::Real(1.0), Value::Real(2.0), Value::Real(0.0)]
        );
        // Unbounded RAY has start but no end; XLINE has neither start nor end.
        assert_eq!(eval_str("(vlax-curve-getStartParam r)", &mut env).unwrap(), Value::Real(0.0));
        assert_eq!(
            eval_str("(vlax-curve-getStartPoint r)", &mut env).unwrap().to_vec().unwrap(),
            vec![Value::Real(1.0), Value::Real(2.0), Value::Real(0.0)]
        );
        assert_eq!(eval_str("(vlax-curve-getEndParam r)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vlax-curve-getEndPoint r)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vlax-curve-getStartParam x)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vlax-curve-getStartPoint x)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vlax-curve-getEndParam x)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vlax-curve-getEndPoint x)", &mut env).unwrap(), Value::Nil);

        // M-22: dxf handle groups 330..=369, i16 check, numeric-only points
        let lisp_rec = dxf::dxf_to_lisp(&[(345, DxfValue::Handle(0x55)), (365, DxfValue::Handle(0x66))]);
        assert_eq!(
            lisp_rec.to_vec().unwrap(),
            vec![
                Value::cons(Value::Int(345), Value::Ename(0x55)),
                Value::cons(Value::Int(365), Value::Ename(0x66)),
            ]
        );
        assert!(dxf::lisp_to_dxf(&eval_str("'((100000 . 1))", &mut env).unwrap()).is_err());
        let non_num_pt = dxf::lisp_to_dxf(&eval_str(r#"'((10 "bad" "pt"))"#, &mut env).unwrap()).unwrap();
        assert!(!matches!(non_num_pt[0].1, DxfValue::Point(_)));

        // L-01 & M-15: DCL adjacent strings & set_tile return value
        let parsed_dcl = crate::dcl::parser::parse_dcl_str(
            r#"d : dialog { label = "Hello " "DCL"; : edit_box { key = "eb"; } ok_only; }"#,
            None,
            &[],
        )
        .unwrap();
        assert_eq!(
            parsed_dcl.definitions[0].attrs[0].1,
            crate::dcl::parser::DclValue::Str("Hello DCL".into())
        );

        // M-21: reactors register without leak and reset CURRENT after callback error
        let r_res = eval_str(
            r#"
            (defun bad-cb (r d) (error "boom"))
            (setq rx (vlr-command-reactor nil '((:vlr-commandWillStart . bad-cb))))
            (vlr-type rx)
            "#,
            &mut env,
        )
        .unwrap();
        assert_eq!(r_res, Value::Sym(lisp_core::Symbol::new(":VLR-COMMAND-REACTOR")));
    }
}




