use super::super::super::*;
use super::all_output;

fn fixture_dir(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join(format!("ocs_m070_{tag}"));
    std::fs::create_dir_all(&path).expect("the temporary directory");
    (dir, path)
}

fn write_source(dir: &std::path::Path) {
    let mut source = document::Document::new();
    source
        .layers
        .add(document::tables::Layer::new("WALLS"))
        .unwrap();
    source
        .layers
        .add(document::tables::Layer::new("HIDDEN"))
        .unwrap();
    source
        .text_styles
        .add(document::tables::TextStyle::new("NOTE"))
        .unwrap();
    let mut title = document::tables::BlockRecord::new("TITLE");
    title.handle = source.allocate_handle();
    let title_handle = title.handle;
    source.block_records.add(title).unwrap();
    let mut line = document::entities::Line::new();
    line.common.layer = "WALLS".to_string();
    line.common.owner_handle = title_handle;
    source.add_entity(document::EntityType::Line(line)).unwrap();
    let mut text = document::entities::Text::new();
    text.style = "NOTE".to_string();
    text.common.owner_handle = title_handle;
    source.add_entity(document::EntityType::Text(Box::new(text))).unwrap();
    let bytes = crate::io::save_to_bytes(&source, "dwg", source.version).unwrap();
    std::fs::write(dir.join("plan.dwg"), bytes).unwrap();
}

fn attach(app: &mut OpenCADStudio, dir: &std::path::Path) -> u64 {
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.join("host.dwg"));
    let mut record = document::tables::BlockRecord::new("PLAN");
    record.flags.is_xref = true;
    record.xref_path = "plan.dwg".to_string();
    record.handle = app.tabs[i].scene.session.document.allocate_handle();
    let key = record.handle.value();
    app.tabs[i]
        .scene
        .session.document
        .block_records
        .add(record)
        .unwrap();
    key
}

#[test]
fn a_layer_and_a_block_can_be_bound_from_the_command_line() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let (_dir_guard, dir) = fixture_dir("cmd");
    write_source(&dir);
    let _ = attach(&mut app, &dir);
    let i = app.active_tab;

    let _ = app.run_command_line("XBIND PLAN LAYER WALLS");
    let output = all_output(&app);
    assert!(output.contains("layer WALLS -> PLAN$0$WALLS"), "{output}");
    assert!(app.tabs[i]
        .scene
        .session.document
        .layers
        .get("PLAN$0$WALLS")
        .is_some());
    assert!(app.tabs[i]
        .scene
        .session.document
        .layers
        .get("PLAN$0$HIDDEN")
        .is_none());
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap()
            .flags
            .is_xref
    );

    let _ = app.run_command_line("XBIND PLAN BLOCK TITLE");
    let output = all_output(&app);
    assert!(output.contains("block TITLE -> PLAN$0$TITLE"), "{output}");
    let block = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("PLAN$0$TITLE")
        .expect("bound block")
        .clone();
    let owned = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|entity| entity.common().owner_handle == block.handle)
        .count();
    assert_eq!(owned, 2, "{output}");
    assert!(app.tabs[i]
        .scene
        .session.document
        .text_styles
        .get("PLAN$0$NOTE")
        .is_some());

    let _ = app.run_command_line("XBIND PLAN");
    let output = all_output(&app);
    assert!(output.contains("Bindable symbols in \"PLAN\""), "{output}");
    assert!(output.contains("layer WALLS"), "{output}");
    assert!(output.contains("block TITLE"), "{output}");

    let _ = app.run_command_line("XBIND PLAN LAYER NOPE");
    assert!(all_output(&app).contains("no layer matching 'NOPE'"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_unknown_reference_is_refused_and_nothing_is_copied() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let (_dir_guard, dir) = fixture_dir("missingref");
    write_source(&dir);
    let _ = attach(&mut app, &dir);
    let i = app.active_tab;

    let _ = app.run_command_line("XBIND GHOST LAYER WALLS");

    assert!(all_output(&app).contains("no reference matches 'GHOST'"));
    assert!(!app.tabs[i]
        .scene
        .session.document
        .layers
        .names()
        .any(|name| name.contains("$0$")));
    std::fs::remove_dir_all(&dir).ok();
}
