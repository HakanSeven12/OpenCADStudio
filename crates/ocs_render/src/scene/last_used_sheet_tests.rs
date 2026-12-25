//! The sheet used last goes with the drawing: a save gives it the block
//! `*Paper_Space`, which is where other programs open the drawing.

use crate::scene::Scene;
use document::objects::ObjectType;

/// The sheet `*Paper_Space` draws in the scene's drawing, saved in `format`
/// and opened again.
fn sheet_used_last(scene: &Scene, format: &str) -> String {
    let document = &scene.session.document;
    let bytes = crate::io::save_to_bytes(document, format, document.version).expect("save");
    let path = std::path::PathBuf::from(format!("saved.{format}"));
    let saved = crate::io::load_bytes_finalized(&path, bytes).expect("open");
    let block = saved.block_records.get("*Paper_Space").expect("a *Paper_Space").handle;
    let sheet = saved.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.block_record == block => Some(layout.name.clone()),
        _ => None,
    });
    sheet.expect("*Paper_Space draws a sheet")
}

#[test]
fn a_save_gives_paper_space_to_the_sheet_used_last() {
    let mut scene = Scene::new();
    for name in ["A", "B"] {
        scene.add_layout(name).unwrap();
    }
    for (open, last) in [("A", "A"), ("B", "B"), ("Model", "B")] {
        scene.set_current_layout(open.to_string());
        for format in ["dwg", "dxf"] {
            assert_eq!(sheet_used_last(&scene, format), last, "{open} open, {format}");
        }
    }
    // Renamed, it is still the one the drawing is left on.
    scene.set_current_layout("B".to_string());
    scene.rename_layout("B", "C");
    let left_on = crate::entities::drawing_vars::saved_active_layout(&scene.session.document);
    assert_eq!(left_on.as_deref(), Some("C"));
    scene.set_current_layout("Model".to_string());
    // Deleted, it leaves the block to the first of the others.
    assert!(scene.delete_layout("C"));
    for format in ["dwg", "dxf"] {
        assert_eq!(sheet_used_last(&scene, format), "Layout1", "{format}");
    }
}

/// Without a sheet, the saved drawing does not open in other programs.
#[test]
fn an_empty_sheet_takes_the_place_of_the_last_one() {
    let mut scene = Scene::new();
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    let line = document::EntityType::Line(line);
    scene.session.document.add_entity_to_layout(line, "Layout1").unwrap();
    scene.set_current_layout("Layout1".to_string());
    assert!(scene.delete_layout("Layout1"));
    assert_eq!(scene.layout_names(), ["Model", "Layout2"]);
    assert_eq!(scene.session.current_layout, "Model");
    let lines = scene.session.document.entities();
    assert!(!lines.into_iter().any(|entity| matches!(entity, document::EntityType::Line(_))));
    for format in ["dwg", "dxf"] {
        assert_eq!(sheet_used_last(&scene, format), "Layout2", "{format}");
    }
}
