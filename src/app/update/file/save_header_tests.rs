use super::*;

use crate::app::OpenCADStudio;

/// USERR1 is a user variable: a save stores the annotation scale in
/// CANNOSCALE, not in USERR1, and keeps the value the user gave it.
#[test]
fn save_keeps_userr1() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].scene.session.document.header.user_real1 = 7.5;
    app.tabs[0].scene.display_settings.annotation_scale = 0.02;
    app.prepare_snapshot_save(0);
    assert_eq!(app.tabs[0].scene.session.document.header.user_real1, 7.5);
}

/// A metre drawing at the scale `name`, holding the scales `own` (paper and
/// drawing units), saved as DWG and opened again. Gives the scale's name
/// after the save, and the name and the annotation multiplier after opening.
fn saved_and_opened(name: &str, own: &[(&str, f64, f64)]) -> (String, String, f32) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    assert!(!scene.session.has_own_scales());
    let document = &mut scene.session.document;
    document.header.insertion_units = 6;
    document.header.current_annotation_scale = name.to_string();
    document.header.annotation_scale_value = 1.0;
    for &(name, paper, drawing) in own {
        assert!(scene.add_scale(name, paper, drawing));
    }
    scene.sync_annotation_scale_from_header();
    assert_eq!(scene.display_settings.annotation_scale, 1.0);

    let folder = tempfile::tempdir().expect("a temporary directory");
    let path = folder.path().join("metres.dwg");
    let mut run = |op: &str| {
        let request = serde_json::json!({ "op": op, "path": path });
        let answer = app.automation_op(&request.to_string());
        assert_eq!(answer["ok"], true, "{op}: {answer}");
        let scene = &app.tabs[app.active_tab].scene;
        (scene.displayed_annotation_scale_name(), scene.display_settings.annotation_scale)
    };
    let (saved, _) = run("save");
    let (opened, multiplier) = run("open");
    (saved, opened, multiplier)
}

/// A drawing in metres without a scale list keeps its scale 1:1 on a save,
/// and its annotations their size.
#[test]
fn a_save_keeps_the_scale_of_a_metre_drawing_without_a_scale_list() {
    let kept = saved_and_opened("1:1", &[]);
    assert_eq!(kept, ("1:1".to_string(), "1:1".to_string(), 1.0));
}

/// The same for one that holds the standard scales as other programs store
/// them, not converted to metres.
#[test]
fn a_save_keeps_the_scale_of_a_metre_drawing_with_the_standard_scales() {
    let own = [("1:1", 1.0, 1.0), ("1:100", 1.0, 100.0), ("1:1000", 1.0, 1000.0)];
    let kept = saved_and_opened("1:1", &own);
    assert_eq!(kept, ("1:1".to_string(), "1:1".to_string(), 1.0));
}
