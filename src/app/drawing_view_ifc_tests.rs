//! Tests of IFC sections and elevations as drawing views.

use super::*;
use crate::command::StepInput;
use document::objects::{
    AssocDimensionAssociation, AssocDimensionReference, AssociativeData, AssociativeObject,
    ObjectType,
};

/// Two walls 6 m apart, each 0.2 x 4 x 3 m, on Layout1 of a drawing in `units`.
fn sheet(units: i16) -> (OpenCADStudio, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("models")).unwrap();
    std::fs::write(file(&dir), ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    // The views are drawn before a command returns, as for a script.
    app.lifecycle.headless = true;
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].current_path = Some(dir.path().join("host.dwg"));
    app.tabs[i].scene.session.document.header.insertion_units = units;
    let _ = app.on_layout_switch("Layout1".into());
    (app, dir)
}

fn file(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("models").join("house.ifc")
}

fn ask(dir: &tempfile::TempDir, elevation: bool) -> IfcViewRequest {
    let model = Arc::new(ifc_plan::load_model(&std::fs::read(file(dir)).unwrap()).unwrap());
    let vertical = Vertical { angle: 0.0, reversed: false, elevation };
    let [near, far] = vertical.range(&model);
    IfcViewRequest {
        depth: if elevation { far - near + 0.01 } else { 10.0 },
        model,
        path: file(dir),
        vertical,
        offset: 0.0,
        scale: "1:50".into(),
        layers: LayerMode::Object,
        hatch: true,
        at: DVec2::new(100.0, 150.0),
    }
}

fn undo_steps(app: &mut OpenCADStudio) -> usize {
    app.finish_pending_history(app.active_tab);
    app.tabs[app.active_tab].history.undo_stack.len()
}

fn views(app: &OpenCADStudio) -> Vec<PlacedView> {
    app.placed_views(app.active_tab)
}

fn lines(app: &OpenCADStudio, view: &PlacedView) -> Vec<(Handle, DVec2, DVec2)> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    doc.entities_in_block(&view.block)
        .filter(|e| ifc_plan::source::read(e.common()).is_some())
        .filter_map(|e| match e {
            EntityType::Line(l) => Some((
                l.common.handle,
                DVec2::new(l.start.x, l.start.y),
                DVec2::new(l.end.x, l.end.y),
            )),
            _ => None,
        })
        .collect()
}

fn size(lines: &[(Handle, DVec2, DVec2)]) -> DVec2 {
    let ends = || lines.iter().flat_map(|(_, a, b)| [*a, *b]);
    ends().reduce(DVec2::max).unwrap() - ends().reduce(DVec2::min).unwrap()
}

fn move_second_wall(dir: &tempfile::TempDir) {
    let text = std::fs::read_to_string(file(dir)).unwrap();
    let moved = text.replace("(6.,0.,0.)", "(7.,0.,0.)");
    assert_ne!(text, moved);
    std::fs::write(file(dir), moved).unwrap();
}

#[test]
fn an_ifc_elevation_is_placed_projected_and_drawn_again() {
    for (units, unit) in [(4, 1000.0), (6, 1.0)] {
        let (mut app, dir) = sheet(units);
        let i = app.active_tab;
        let undo = undo_steps(&mut app);
        let _ = app.place_ifc_view(i, ask(&dir, true));
        assert_eq!(undo_steps(&mut app), undo + 1);
        let base = views(&app).pop().unwrap();
        let source = base.spec.ifc.clone().unwrap();
        assert_eq!(source.path.replace('\\', "/").trim_start_matches("./"), "models/house.ifc");
        assert_eq!((source.unit, source.depth), (unit, None));
        // 6.2 x 3 m at 1:50, whatever the units of the drawing are.
        assert!(size(&lines(&app, &base)).distance(DVec2::new(124.0, 60.0)) < 1e-3);
        assert_eq!(scale_text(base.spec.ratio()), "1:50");
        assert!((base.spec.scale - 20.0 / unit).abs() < 1e-12);
        assert!(shows_true_lengths(&base.spec));
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc.layers.contains("IFC-WALL"));
        // The definition survives its own storage, and an earlier version sees no view in it.
        let record = base.spec.to_xdata();
        assert_eq!(ViewSpec::from_xdata(&record).as_ref(), Some(&base.spec));
        assert!(record.values.contains(&XDataValue::String("KIND=IFC-BASE".into())));
        assert_eq!(ViewKind::parse("IFC-BASE"), None);
        // On to the projected views: the end wall beside it, the plan from above below it.
        let _ = app.feed_command(StepInput::Point(DVec3::new(300.0, 150.0, 0.0)));
        let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 50.0, 0.0)));
        // Seen from below is refused, and nothing is placed.
        let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 250.0, 0.0)));
        let _ = app.feed_command(StepInput::Text("X".into()));
        let placed = views(&app);
        assert_eq!(placed.len(), 3);
        let side = placed.iter().find(|v| v.at.x > 200.0).unwrap();
        let top = placed.iter().find(|v| v.at.y < 100.0).unwrap();
        assert!(size(&lines(&app, side)).distance(DVec2::new(80.0, 60.0)) < 1e-3);
        assert!(size(&lines(&app, top)).distance(DVec2::new(124.0, 80.0)) < 1e-3);

        // The same file: nothing to do. A changed one: all three follow, in one step.
        assert_eq!(app.update_drawing_views(i, false), Ok(0));
        move_second_wall(&dir);
        let undo = undo_steps(&mut app);
        assert_eq!(app.update_drawing_views(i, false), Ok(3));
        assert_eq!(undo_steps(&mut app), undo + 1);
        let placed = views(&app);
        let base = placed.iter().find(|v| v.handle == base.handle).unwrap();
        assert!(size(&lines(&app, base)).distance(DVec2::new(144.0, 60.0)) < 1e-3);
        assert_eq!(app.update_drawing_views(i, false), Ok(0));

        // Without its file a view stays as it is.
        std::fs::remove_file(file(&dir)).unwrap();
        let undo = undo_steps(&mut app);
        assert!(app.update_drawing_views(i, true).unwrap_err().contains("house.ifc"));
        assert_eq!(undo_steps(&mut app), undo);
        assert!(size(&lines(&app, base)).distance(DVec2::new(144.0, 60.0)) < 1e-3);
    }
}

#[test]
fn ifc_sections_and_details_share_the_view_commands() {
    let (mut app, dir) = sheet(4);
    let i = app.active_tab;
    // A section from the dialog: labelled, filled, on its own.
    let _ = app.place_ifc_view(i, ask(&dir, false));
    assert!(app.tabs[i].active_cmd.is_none());
    let section = views(&app).pop().unwrap();
    assert_eq!((section.spec.kind, section.spec.label.as_str()), (ViewKind::Section, "A"));
    let doc = &app.tabs[i].scene.session.document;
    let members: Vec<_> = doc.entities_in_block(&section.block).collect();
    assert_eq!(members.iter().filter(|e| matches!(e, EntityType::Hatch(_))).count(), 2);
    let texts: Vec<_> = members
        .iter()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t.contains("A-A")) && texts.iter().any(|t| t.contains("1 : 50")));

    // An elevation, cut through its second wall by VIEWSECTION, with its cutting line.
    let mut above = ask(&dir, true);
    above.at = DVec2::new(100.0, 300.0);
    let _ = app.place_ifc_view(i, above);
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app).into_iter().find(|v| v.spec.kind == ViewKind::Base).unwrap();
    let select = |app: &mut OpenCADStudio| {
        app.tabs[i].scene.select_entity(base.handle, true);
    };
    select(&mut app);
    let _ = app.dispatch_command("VIEWSECTION");
    let x = 100.0 + 60.0;
    for p in [(x, 260.0), (x, 340.0), (400.0, 300.0)] {
        let _ = app.feed_command(StepInput::Point(DVec3::new(p.0, p.1, 0.0)));
    }
    let placed = views(&app);
    let cut = placed.iter().find(|v| v.spec.label == "B" && v.spec.kind == ViewKind::Section).unwrap();
    assert!(placed.iter().any(|v| v.spec.kind == ViewKind::Cut));
    assert_eq!(cut.spec.ifc.as_ref().unwrap().depth, None);
    assert!(size(&lines(&app, cut)).distance(DVec2::new(80.0, 60.0)) < 1e-3);

    // A detail of it at a typed 1:10, inside its circle.
    select(&mut app);
    let _ = app.dispatch_command("VIEWDETAIL");
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0 + 62.0, 330.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("4".into()));
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(250.0, 100.0, 0.0)));
    let detail = views(&app).into_iter().find(|v| v.spec.kind == ViewKind::Detail).unwrap();
    assert_eq!(scale_text(detail.spec.ratio()), "1:10");
    let drawn = lines(&app, &detail);
    assert!(!drawn.is_empty());
    assert!(drawn.iter().all(|(_, a, b)| a.length() < 20.0 + 1e-6 && b.length() < 20.0 + 1e-6));
}

#[test]
fn a_dimension_on_an_ifc_view_follows_its_wall() {
    let (mut app, dir) = sheet(4);
    let i = app.active_tab;
    let _ = app.place_ifc_view(i, ask(&dir, true));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app).pop().unwrap();
    // The outer upright edges: 6.2 m apart.
    let edge = |app: &OpenCADStudio, right: bool| {
        lines(app, &base)
            .into_iter()
            .filter(|(_, a, b)| (a.x - b.x).abs() < 1e-6)
            .reduce(|p, q| if (q.1.x > p.1.x) == right { q } else { p })
            .unwrap()
    };
    let (left, right) = (edge(&app, false), edge(&app, true));
    let sheet = |p: DVec2| Vector3::new(p.x + base.at.x, p.y + base.at.y, 0.0);
    let doc = &mut app.tabs[i].scene.session.document;
    let mut dimension = document::entities::DimensionLinear::horizontal(sheet(left.1), sheet(right.1));
    dimension.base.common.owner_handle = base.owner;
    let dimension = doc
        .add_entity(EntityType::Dimension(Box::new(document::entities::Dimension::Linear(dimension))))
        .unwrap();
    let reference = |line: Handle, at: DVec2| {
        vec![AssocDimensionReference {
            class_name: "AcDbOsnapPointRef".into(),
            osnap_type: 1,
            xrefs: vec![base.handle, line],
            main_subent_type: 1,
            osnap_point: sheet(at),
            ..Default::default()
        }]
    };
    let mut object = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
    object.handle = doc.allocate_handle();
    object.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
        dimension,
        associativity: 3,
        references: [reference(left.0, left.1), reference(right.0, right.1), vec![], vec![]],
        ..Default::default()
    });
    doc.objects.insert(object.handle, ObjectType::Associative(object));
    let measured = |app: &OpenCADStudio| {
        let doc = &app.tabs[i].scene.session.document;
        match doc.get_entity(dimension) {
            Some(EntityType::Dimension(d)) => d.measurement(),
            _ => panic!("the dimension is gone"),
        }
    };
    assert!((measured(&app) - 124.0).abs() < 1e-3);
    move_second_wall(&dir);
    assert_eq!(app.update_drawing_views(i, false), Ok(1));
    // Both edges are the same lines as before, one of them a metre further out.
    assert_eq!((edge(&app, false).0, edge(&app, true).0), (left.0, right.0));
    assert!((measured(&app) - 144.0).abs() < 1e-3, "{}", measured(&app));
    app.undo_steps_reported(1, false);
    assert!((measured(&app) - 124.0).abs() < 1e-3, "{}", measured(&app));
    assert!(size(&lines(&app, &base)).distance(DVec2::new(124.0, 60.0)) < 1e-3);
}

#[test]
fn an_ifc_view_survives_dwg_and_dxf() {
    use document::Format;
    let (mut app, dir) = sheet(4);
    let i = app.active_tab;
    let _ = app.place_ifc_view(i, ask(&dir, true));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app).pop().unwrap();
    let doc = &app.tabs[i].scene.session.document;
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, _) = format.write(doc).unwrap();
        let (read, _) = format.read(&bytes).unwrap();
        let spec = read
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(insert) => {
                    ViewSpec::from_xdata(insert.common.extended_data.get_record(APP)?)
                }
                _ => None,
            })
            .expect("the view is read back");
        assert_eq!(spec, base.spec);
    }
}

#[test]
fn the_import_dialog_places_a_drawing_view_on_a_layout_only() {
    use crate::ui::window::ifc_plan::preview::{Change, Event};
    use crate::ui::window::ifc_plan::{IfcPlanMsg, Location, Output};
    let _lock = crate::headless_ui_lock();
    let (mut app, dir) = sheet(4);
    // As at the window: the view is drawn in the background.
    app.lifecycle.headless = false;
    let i = app.active_tab;
    let import = |app: &mut OpenCADStudio, message| {
        let message = crate::ui::window::import_dialogs::ImportDialogMsg::IfcPlan(message);
        let task = app.update(Message::ImportDialog(message));
        app.drive_headless_task(task).unwrap();
    };
    let task = app.dispatch_command(&format!("IFC2PLAN {}", file(&dir).display()));
    app.drive_headless_task(task).unwrap();
    assert!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().on_layout);
    let vertical = Vertical { angle: 0.0, reversed: false, elevation: true };
    import(&mut app, IfcPlanMsg::Preview(Event::Direction(Some(vertical))));
    let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
    state.options.output = Output::View;
    state.options.location = Location::Coordinates;
    (state.options.x, state.options.y) = ("120".into(), "140".into());
    import(&mut app, IfcPlanMsg::Preview(Event::Refresh(Change::Release)));
    // A scale that is none is not taken for "automatic".
    let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
    state.options.scale = "1:x".into();
    import(&mut app, IfcPlanMsg::Import);
    assert!(views(&app).is_empty());
    let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
    assert!(state.error.is_some());
    state.options.scale = "1:20".into();
    import(&mut app, IfcPlanMsg::Import);
    let placed = views(&app);
    assert_eq!(placed.len(), 1);
    assert!(placed[0].at.distance(DVec2::new(120.0, 140.0)) < 1e-9);
    assert_eq!(scale_text(placed[0].spec.ratio()), "1:20");
    assert!(app.dialogs.import_dialogs.ifc_plan.is_none());
    // Opened again in model space it offers the block instead.
    let _ = app.feed_command(StepInput::Text("X".into()));
    let _ = app.on_layout_switch("Model".into());
    let task = app.dispatch_command("IFC2PLAN");
    app.drive_headless_task(task).unwrap();
    let state = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
    assert!(!state.on_layout && state.options.output == Output::Block);
    assert_eq!(app.placed_views(i).len(), 1);
}
