use super::super::*;
use document::types::Vector3;

fn sweep_source_presence(value: i16, mode: crate::command::ExtrudeMode) -> (bool, bool) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut circle = document::Circle::new();
    circle.radius = 2.0;
    let profile = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Circle(circle));
    let path =
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(document::Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(0.0, 0.0, 5.0),
            )));
    app.prefs.delete_objects = value;

    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::SweepEntities {
        handles: vec![profile],
        path_handle: path,
        mode,
        options: crate::command::SweepOptions::default(),
        color: [1.0; 4],
        expressions: [None, None],
    }));

    let created = app.tabs[i]
        .scene
        .session.document
        .entities()
        .any(|entity| match mode {
            crate::command::ExtrudeMode::Solid => {
                matches!(entity, document::EntityType::Solid3D(_))
            }
            crate::command::ExtrudeMode::Surface => {
                matches!(entity, document::EntityType::Surface(_))
            }
        });
    assert!(created, "SWEEP must produce the requested result");
    (
        app.tabs[i].scene.session.document.get_entity(profile).is_some(),
        app.tabs[i].scene.session.document.get_entity(path).is_some(),
    )
}

#[test]
fn extruding_a_region_keeps_edge_dependencies_on_file_reopen() {
    use document::objects::{AssociativeData, ObjectType};
    use document::{Document, DxfVersion, EntityType};
    fn check(doc: &Document, stage: &str) {
        assert!(doc.entities().any(|e| matches!(e, EntityType::Surface(_))));
        let mut ids = Vec::new();
        let mut managers = 0;
        for object in doc.objects.values() {
            let ObjectType::Associative(object) = object else {
                continue;
            };
            match &object.data {
                AssociativeData::PersSubentManager(manager) => {
                    managers += 1;
                    assert_eq!(manager.last_id, 6);
                    assert_eq!(manager.steps.len(), 4);
                    assert_eq!(
                        manager.steps.iter().map(|s| s.ids[0]).collect::<Vec<_>>(),
                        [3, 4, 5, 6]
                    );
                    assert_eq!(manager.values, [6, 1, 2, 3, 4, 5, 6, 0, 0]);
                }
                AssociativeData::GeomDependency(dep)
                    if dep.persistent_subent.class_name
                        == "AcDbAssocAsmBasedEntityPersSubentId" =>
                {
                    assert!(matches!(
                        doc.get_entity(dep.dependency.dependent_on),
                        Some(EntityType::Region(_))
                    ));
                    let fields = &dep.persistent_subent.values;
                    assert_eq!(fields.len(), 3, "{stage}: edge id {fields:?}");
                    assert_eq!(&fields[..2], &[0, 2]);
                    assert!(!dep.persistent_subent.dependent_on_compound_object);
                    ids.push(fields[2]);
                }
                _ => {}
            }
        }
        assert_eq!(managers, 1);
        ids.sort_unstable();
        assert_eq!(ids, [3, 4, 5, 6]);
    }

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.prefs.surface_associativity = true;
    for line in ["RECTANG 10,0 30,20", "REGION ALL \"\""] {
        app.tabs[i].scene.session.deselect_all();
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
        assert!(app.tabs[i].active_cmd.is_none());
    }
    let profile = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|e| matches!(e, EntityType::Region(_)))
        .unwrap()
        .common()
        .handle;
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::ExtrudeEntities {
        handles: vec![profile],
        extent: crate::command::ExtrudeExtent::Height(7.0),
        mode: crate::command::ExtrudeMode::Surface,
        taper_angle: 0.0,
        color: [1.0; 4],
    }));
    app.drive_headless_task(task).unwrap();
    app.tabs[i].scene.sync_native_parametric_graph();
    let doc = &app.tabs[i].scene.session.document;
    check(doc, "before saving");
    for ext in ["dxf", "dwg"] {
        let bytes = crate::io::save_to_bytes(doc, ext, DxfVersion::AC1032).unwrap();
        let back = crate::io::load_bytes(&format!("extrusion.{ext}"), bytes).unwrap();
        check(&back, ext);
    }
}

#[test]
fn sweep_applies_all_four_source_deletion_modes() {
    let solid_expectations = [(true, true), (false, true), (false, false), (false, false)];
    for (value, expected) in solid_expectations.into_iter().enumerate() {
        assert_eq!(
            sweep_source_presence(value as i16, crate::command::ExtrudeMode::Solid),
            expected,
        );
    }
    // A swept surface is associative by default (SURFACEASSOCIATIVITY 1)
    // and keeps the profile and path it follows, whatever DELOBJ says;
    // DELOBJ reaches surfaces only with associativity off.
    assert!(OpenCADStudio::new_for_test().prefs.surface_associativity);
    for value in [2, 3] {
        assert_eq!(
            sweep_source_presence(value, crate::command::ExtrudeMode::Surface),
            (true, true),
        );
    }
}
