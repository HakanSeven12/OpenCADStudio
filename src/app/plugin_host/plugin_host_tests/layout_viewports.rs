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

/// Going to a sheet inside a group is no edit, whether the group comes back or
/// ends there: it leaves no step, and the redo chain works on (#5964). What is
/// changed on the sheet is a step.
#[test]
fn a_group_that_only_visits_a_sheet_leaves_no_step() {
    use ocs_plugin_api::host::TableOperation as Op;
    let point = || EntityType::Point(document::entities::Point::new());
    let go = |host: &mut HostSession, name: &str| {
        host.layout_operation(Op::LayoutSetCurrent { name: name.into() }).unwrap();
    };
    for (saved, back) in [(false, true), (true, true), (true, false)] {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        // The sheet is there and was open before.
        let mut host = HostSession::new(&mut app, 0);
        go(&mut host, "Layout1");
        go(&mut host, "Model");
        app.finish_pending_history(0);
        let count = |app: &OpenCADStudio| app.tabs[0].scene.session.document.entities().count();
        let steps = |app: &OpenCADStudio| {
            (app.tabs[0].history.undo_stack.len(), app.tabs[0].history.redo_stack.len())
        };
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("WITNESS");
        let witness = host.add_entity(point());
        host.end_undo_group();
        let (full, (done, _)) = (count(&app), steps(&app));
        app.undo_steps_reported(1, false);
        app.tabs[0].dirty = !saved;
        assert_eq!(steps(&app), (done - 1, 1));

        for temporary in [0, 0, 3] {
            let mut host = HostSession::new(&mut app, 0);
            host.begin_undo_group("SHEETS");
            go(&mut host, "Layout1");
            let made = host.add_entities((0..temporary).map(|_| viewport(80.0)).collect());
            assert!(host.remove_entities(made).into_iter().all(|gone| gone));
            if back {
                go(&mut host, "Model");
            }
            host.end_undo_group();
            assert_eq!(steps(&app), (done - 1, 1), "saved {saved}, back {back}, {temporary}");
            let open = &app.tabs[0].scene.session.current_layout;
            assert_eq!(open, if back { "Model" } else { "Layout1" });
        }
        app.redo_steps(1);
        assert_eq!((count(&app), steps(&app)), (full, (done, 0)), "saved {saved}, back {back}");
        assert!(app.tabs[0].scene.session.document.get_entity(witness).is_some());

        // Each of these is an edit made on the way.
        let limits = |app: &mut OpenCADStudio| {
            app.tabs[0].scene.session.document.header.paper_space_limits_max.x += 5.0;
        };
        let line = |app: &mut OpenCADStudio| {
            HostSession::new(app, 0).add_entity(EntityType::Point(document::entities::Point::new()));
        };
        let edits: [&dyn Fn(&mut OpenCADStudio); 2] = [&limits, &line];
        for (number, edit) in edits.into_iter().enumerate() {
            let before = steps(&app).0;
            let mut host = HostSession::new(&mut app, 0);
            host.begin_undo_group("EDIT");
            go(&mut host, "Layout1");
            edit(&mut app);
            let mut host = HostSession::new(&mut app, 0);
            if back {
                go(&mut host, "Model");
            }
            host.end_undo_group();
            assert_eq!(steps(&app).0, before + 1, "edit {number}, back {back}");
        }
    }
}
