//! A layout lists the viewports it has and no others, after an erase, an undo
//! and a save (#5991).

use super::*;
use document::entities::Viewport;
use document::objects::ObjectType;

fn listed(document: &document::Document, name: &str) -> Vec<Handle> {
    document
        .objects
        .values()
        .find_map(|object| match object {
            ObjectType::Layout(layout) if layout.name == name => Some(layout.viewports.clone()),
            _ => None,
        })
        .expect("the layout")
}

fn viewport(x: f64) -> EntityType {
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.center = document::types::Vector3::new(x, 50.0, 0.0);
    (viewport.width, viewport.height) = (40.0, 30.0);
    EntityType::Viewport(Box::new(viewport))
}

#[test]
fn erased_viewports_leave_the_layouts_list() {
    use ocs_plugin_api::host::TableOperation as Op;
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    host.layout_operation(Op::LayoutSetCurrent { name: "Layout1".into() }).unwrap();
    let kept = host.add_entity(viewport(50.0));
    drop(host);
    let lists = |app: &OpenCADStudio| listed(&app.tabs[0].scene.session.document, "Layout1");
    let resolve = |app: &OpenCADStudio| {
        let document = &app.tabs[0].scene.session.document;
        lists(app).iter().all(|handle| matches!(document.get_entity(*handle), Some(EntityType::Viewport(_))))
    };
    let before = lists(&app);
    assert!(resolve(&app));

    for _ in 0..2 {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("VIEWS");
        let added = host.add_entities(vec![viewport(100.0), viewport(150.0)]);
        assert_eq!(host.remove_entities(added), [true, true]);
        host.end_undo_group();
        assert_eq!(lists(&app), before);
    }

    // An ordinary erase, its undo and its redo.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("ERASE");
    assert!(host.remove_entity(kept));
    host.end_undo_group();
    assert!(!lists(&app).contains(&kept) && resolve(&app));
    app.undo_active_tab();
    assert!(lists(&app).contains(&kept) && resolve(&app));
    assert_eq!(lists(&app).iter().filter(|handle| **handle == kept).count(), 1);
    app.redo_active_tab();
    assert!(!lists(&app).contains(&kept) && resolve(&app));

    // A list a file brought along with lost entries is cleaned on saving.
    let scene = &mut app.tabs[0].scene;
    for object in scene.session.document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            layout.viewports.push(Handle::new(0xFFFF0));
        }
    }
    let dir = std::env::temp_dir().join(format!("ocs-5991-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("views.dwg");
    let saved = app.automation_op(&serde_json::json!({"op": "save", "path": path}).to_string());
    assert_eq!(saved["ok"], true, "{saved}");
    let saved = crate::io::load_file(&path).expect("the file opens");
    std::fs::remove_dir_all(&dir).ok();
    let left = listed(&saved, "Layout1");
    assert!(left.iter().all(|handle| saved.get_entity(*handle).is_some()), "{left:?}");
}
