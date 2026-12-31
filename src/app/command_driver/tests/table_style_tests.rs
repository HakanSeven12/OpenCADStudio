use crate::app::OpenCADStudio;
use document::objects::ObjectType;

fn style(app: &OpenCADStudio, name: &str) -> document::objects::TableStyle {
    *(app.tabs[app.active_tab]
        .scene
        .session.document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::TableStyle(style) if style.name.eq_ignore_ascii_case(name) => {
                Some(style.clone())
            }
            _ => None,
        })
        .expect("the style exists"))
}

/// A style read from a DXF file keeps the groups it was read with, and
/// the writer repeats them for as long as the style holds them.
#[test]
fn tablestyle_set_on_a_style_read_from_dxf_survives_a_dxf_save() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = |name: &str| dir.path().join(name).to_string_lossy().to_string();
    let save = |app: &mut OpenCADStudio, path: &str| {
        let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
        assert_eq!(saved["ok"], true, "the save reported success: {saved}");
    };
    let open = |path: &str| {
        let mut app = OpenCADStudio::new_for_test();
        let opened = app.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
        assert_eq!(opened["ok"], true, "the open reported success: {opened}");
        app
    };
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    save(&mut app, &file("first.dxf"));

    let mut app = open(&file("first.dxf"));
    let _ = app.run_command_line("TABLESTYLE SET Standard HMARGIN 0.25");
    assert_eq!(style(&app, "Standard").horizontal_margin, 0.25);
    save(&mut app, &file("second.dxf"));

    assert_eq!(style(&open(&file("second.dxf")), "Standard").horizontal_margin, 0.25);
}

/// TABLESTYLE could create a style and make it current but every style it
/// created kept the standard margins and text height: SET took the name and
/// ignored the rest, so a style could not be authored from the command
/// line at all.
#[test]
fn tablestyle_set_authors_the_style_properties() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let _ = app.run_command_line("TABLESTYLE NEW LEDGER");
    let _ = app.run_command_line("TABLESTYLE SET LEDGER HMARGIN 0.25");
    assert_eq!(style(&app, "LEDGER").horizontal_margin, 0.25);

    let _ = app.run_command_line("TABLESTYLE SET LEDGER TEXTHEIGHT 3.5");
    let ledger = style(&app, "LEDGER");
    assert_eq!(ledger.data_row_style.text_height, 3.5);
    assert_eq!(ledger.header_row_style.text_height, 3.5);
    assert_eq!(ledger.title_row_style.text_height, 3.5);

    let _ = app.run_command_line("TABLESTYLE SET LEDGER ANNOTATIVE YES");
    assert!(style(&app, "LEDGER").annotative);

    // Without a property, SET still picks the style new tables take.
    let _ = app.run_command_line("TABLESTYLE SET LEDGER");
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_table_style_name,
        "LEDGER"
    );
}
