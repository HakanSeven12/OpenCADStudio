#[cfg(test)]
#[path = "trim_hatch_tests.rs"]
mod trim_hatch_tests;

#[cfg(test)]
#[path = "unsuitable_pick_tests.rs"]
mod unsuitable_pick_tests;

use super::*;
use crate::ui::window::block_definition::BlockDefMsg;

/// All command-line history text joined by newlines. Kept at module scope so
/// the behaviour suites below do not each carry a copy.
fn all_output(app: &OpenCADStudio) -> String {
    app.command_line
        .history
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}


#[cfg(test)]
mod command_replacement_tests {
    use super::super::*;
    use document::entities::{Circle, Line};
    use document::types::Vector3;

    #[test]
    fn one_to_one_edits_keep_identity_but_type_changes_do_not() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let handle = app.tabs[tab]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            )));
        let owner = app.tabs[tab]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .owner_handle;

        let kept = app.replace_command_entity(
            tab,
            handle,
            vec![document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(3.0, 0.0, 0.0),
            ))],
        );
        assert_eq!(kept, vec![handle]);
        let edited = app.tabs[tab].scene.session.document.get_entity(handle).unwrap();
        assert_eq!(edited.common().owner_handle, owner);
        assert!(matches!(edited, document::EntityType::Line(line) if line.end.x == 3.0));

        let allocated = app.replace_command_entity(
            tab,
            handle,
            vec![document::EntityType::Circle(Circle::from_coords(
                0.0, 0.0, 0.0, 2.0,
            ))],
        );
        assert_eq!(allocated.len(), 1);
        assert_ne!(allocated[0], handle);
        assert!(app.tabs[tab].scene.session.document.get_entity(handle).is_none());
    }

    #[test]
    fn live_geometry_updates_keep_document_identity_and_display_properties() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let handle = app.tabs[tab]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            )));
        let expected = {
            let entity = app.tabs[tab].scene.session.document.get_entity_mut(handle).unwrap();
            entity.common_mut().layer = "LIVE".to_string();
            entity.common_mut().invisible = true;
            entity.common_mut().linetype_scale = 2.5;
            entity.common().clone()
        };

        let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::UpdateLiveEntity {
            handle,
            entity: document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(4.0, 0.0, 0.0),
            )),
            finish: false,
        }));

        let updated = app.tabs[tab].scene.session.document.get_entity(handle).unwrap();
        assert_eq!(updated.common().handle, expected.handle);
        assert_eq!(updated.common().owner_handle, expected.owner_handle);
        assert_eq!(updated.common().layer, expected.layer);
        assert_eq!(updated.common().invisible, expected.invisible);
        assert_eq!(updated.common().linetype_scale, expected.linetype_scale);
        assert!(matches!(updated, document::EntityType::Line(line) if line.end.x == 4.0));
    }
}

#[cfg(test)]
mod trim_extend_history_tests;

#[cfg(test)]
mod parametric_constraint_undo_tests;

#[cfg(test)]
mod offset_appearance_tests;

#[cfg(test)]
mod last_object_tests;

#[cfg(test)]
mod block_field_travel_tests;

#[cfg(test)]
mod paste_block_undo_tests;

mod hatch_ucs_tests;

#[cfg(test)]
#[path = "tests/hatch_height_tests.rs"]
mod hatch_height_tests;
#[path = "tests/hatch_rounding_tests.rs"]
mod hatch_rounding_tests;
#[cfg(test)]
mod centre_mark_ucs_tests;

#[cfg(test)]
mod paste_ucs_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod delobj_tests {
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
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod thicken_tests;

#[cfg(test)]
mod dispatched_command_task_tests;

/// BEDIT behavior characterization tests.
#[cfg(test)]
mod bedit_characterization_tests;

#[cfg(test)]
mod block_base_point_tests;

#[cfg(test)]
mod annotative_insert_tests;

#[cfg(test)]
mod sweep_path_end_tests;

#[cfg(test)]
mod copytolayer_tests;

#[cfg(test)]
mod gather_until_enter_tests;

#[cfg(test)]
mod selection_history_tests {
    use crate::app::OpenCADStudio;
    use crate::command::StepInput;
    use document::entities::Line;
    use document::types::Vector3;

    fn three_lines() -> (OpenCADStudio, Vec<document::Handle>) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handles = (0..3)
            .map(|n| {
                app.tabs[i]
                    .scene
                    .add_entity(document::EntityType::Line(Line::from_points(
                        Vector3::new(n as f64 * 10.0, 0.0, 0.0),
                        Vector3::new(n as f64 * 10.0 + 5.0, 0.0, 0.0),
                    )))
            })
            .collect();
        (app, handles)
    }

    fn selected(app: &OpenCADStudio) -> Vec<document::Handle> {
        app.tabs[app.active_tab]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect()
    }

    fn pick(app: &mut OpenCADStudio, handle: document::Handle) {
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(handle, false);
        let current = selected(app);
        let _ = app.feed_command(StepInput::SelectionComplete(current));
    }

    #[test]
    fn select_command_commits_the_picked_set() {
        let (mut app, h) = three_lines();
        let _ = app.run_command_line("SELECT");
        let i = app.active_tab;
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|c| c.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())),
            "SELECT must gather objects"
        );
        pick(&mut app, h[1]);
        let _ = app.feed_command(StepInput::Enter);

        assert_eq!(selected(&app), vec![h[1]]);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    }

    #[test]
    fn select_previous_restores_the_set_before_select() {
        let (mut app, h) = three_lines();
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(h[0], false);

        // Objects already selected are taken at once.
        let _ = app.run_command_line("SELECT");
        assert!(app.tabs[i].active_cmd.is_none());
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(h[1], false);
        assert_eq!(selected(&app), vec![h[1]]);

        let _ = app.run_command_line("SELECTPREVIOUS");
        assert_eq!(selected(&app), vec![h[0]]);
    }

    #[test]
    fn select_previous_without_a_previous_set_keeps_the_selection() {
        let (mut app, h) = three_lines();
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(h[2], false);
        let _ = app.run_command_line("SELECTPREVIOUS");
        assert_eq!(selected(&app), vec![h[2]]);
    }
}

#[cfg(test)]
mod dash_layer_properties_tests {
    use crate::app::OpenCADStudio;

    fn app_with_layer() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("-LAYER NEW WALLS");
        app
    }

    fn layer(app: &OpenCADStudio) -> &document::tables::Layer {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get("WALLS")
            .expect("WALLS layer")
    }

    /// A quoted name or description keeps its spaces, as in AutoCAD.
    #[test]
    fn dash_layer_takes_quoted_names_with_spaces() {
        let mut app = app_with_layer();
        let _ = app.run_command_line(r#"-LAYER NEW "Power Cables""#);
        let _ = app.run_command_line(r#"-LAYER D "outer walls" WALLS"#);
        let _ = app.run_command_line(r#"-LAYER R WALLS "Main Walls""#);
        let layers = &app.tabs[app.active_tab].scene.session.document.layers;
        assert!(layers.get("Power Cables").is_some());
        assert!(layers.get("WALLS").is_none());
        assert_eq!(layers.get("Main Walls").expect("renamed").description, "outer walls");
    }

    #[test]
    fn dash_layer_sets_transparency_and_description() {
        let mut app = app_with_layer();
        let _ = app.run_command_line("-LAYER TR 50 WALLS");
        let _ = app.run_command_line("-LAYER D walls WALLS");

        assert_eq!(
            layer(&app).transparency,
            document::types::Transparency::from_percent(0.5)
        );
        assert_eq!(layer(&app).description, "walls");
    }

    #[test]
    fn dash_layer_plot_flag_is_visible_in_the_layer_list() {
        let mut app = app_with_layer();
        let _ = app.run_command_line("-LAYER PLOT NOPLOT WALLS");
        assert!(!layer(&app).is_plottable);

        let listed = app.automation_op(r#"{"op":"layers"}"#);
        let walls = listed["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "WALLS")
            .expect("WALLS listed");
        assert_eq!(walls["plottable"], false);
        assert_eq!(walls["transparency"], 0);
        assert_eq!(walls["description"], "");
    }
}

#[cfg(test)]
mod attedit_dash_tests;

#[cfg(test)]
mod layer_filter_tests;

#[cfg(test)]
mod dim_update_regen_tests;

#[cfg(test)]
mod mleader_align_tests;

mod mission_suites;

#[cfg(test)]
mod mission_m100_tests {
    use super::super::*;
    use super::all_output;

    fn add_mleader(app: &mut OpenCADStudio) -> document::Handle {
        let i = app.active_tab;
        let mut leader = document::entities::MultiLeader::with_text(
            "office note",
            document::types::Vector3::new(20.0, 0.0, 0.0),
            vec![
                document::types::Vector3::ZERO,
                document::types::Vector3::new(5.0, 5.0, 0.0),
            ],
        );
        leader.text_height = 0.18;
        leader.context.text_height = 0.18;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::MultiLeader(Box::new(leader)))
    }

    fn style(app: &OpenCADStudio, name: &str) -> document::objects::MultiLeaderStyle {
        *(app.tabs[app.active_tab]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::MultiLeaderStyle(style)
                    if style.name.eq_ignore_ascii_case(name) =>
                {
                    Some(style.clone())
                }
                _ => None,
            })
            .expect("style"))
    }

    fn leader(app: &OpenCADStudio, handle: document::Handle) -> document::entities::MultiLeader {
        match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
            Some(document::EntityType::MultiLeader(leader)) => (**leader).clone(),
            _ => panic!("multileader missing"),
        }
    }

    #[test]
    fn a_style_with_a_closed_arrow_and_its_text_height_can_be_applied() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);

        let _ = app.run_command_line("MLEADERSTYLE NEW NOTE-2.5 TEXT 2.5 ARROW CLOSED");
        let output = all_output(&app);
        assert!(output.contains("'NOTE-2.5' created with"), "{output}");
        let created = style(&app, "NOTE-2.5");
        assert_eq!(created.text_height, 2.5);
        let arrow = created.arrowhead_handle.expect("closed arrow block");
        let arrow_name = app.tabs[app.active_tab]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == arrow)
            .map(|record| record.name.clone());
        assert_eq!(arrow_name.as_deref(), Some("_Closed"));

        let handle = add_mleader(&mut app);
        let _ = app.run_command_line("MLEADERSTYLE APPLY NOTE-2.5 ALL");
        let output = all_output(&app);
        assert!(
            output.contains("applied 'NOTE-2.5' to 1 multileader(s)"),
            "{output}"
        );

        let styled = leader(&app, handle);
        assert_eq!(styled.style_handle, Some(created.handle));
        assert_eq!(styled.text_height, 2.5);
        assert_eq!(styled.context.text_height, 2.5);
        assert_eq!(styled.arrowhead_handle, Some(arrow));

        let _ = app.run_command_line("MLEADERSTYLE INFO ALL");
        let output = all_output(&app);
        assert!(output.contains("NOTE-2.5"), "{output}");
        assert!(
            output.contains(&format!("MLEADER {:x}", handle.value())),
            "{output}"
        );
    }

    #[test]
    fn changing_landing_distance_updates_existing_geometry() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        let _ = app.run_command_line("MLEADERSTYLE NEW NOTE-2.5 TEXT 2.5");
        let handle = add_mleader(&mut app);
        let _ = app.run_command_line("MLEADERSTYLE APPLY NOTE-2.5 ALL");
        let before = leader(&app, handle)
            .context
            .leader_roots
            .first()
            .map(|root| root.landing_distance)
            .unwrap_or_default();

        let _ = app.run_command_line("MLEADERSTYLE SET NOTE-2.5 LANDING 5");
        let output = all_output(&app);
        assert!(
            output.contains("'NOTE-2.5'.LANDING = 5 (1 multileader(s) updated)"),
            "{output}"
        );

        assert_eq!(style(&app, "NOTE-2.5").landing_distance, 5.0);
        let after = leader(&app, handle);
        assert_eq!(after.dogleg_length, 5.0);
        let root = after.context.leader_roots.first().expect("leader root");
        assert_eq!(root.landing_distance, 5.0);
        assert_ne!(root.landing_distance, before);

        let _ = app.run_command_line("MLEADERSTYLE LIST");
        let output = all_output(&app);
        assert!(output.contains("landing:5.00 used:1"), "{output}");
    }

    #[test]
    fn an_unknown_property_or_style_is_reported() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{ "op": "new" }"#);
        let _ = app.run_command_line("MLEADERSTYLE NEW NOTE-2.5 TEXT 2.5");

        let _ = app.run_command_line("MLEADERSTYLE SET NOTE-2.5 WIDTH 4");
        assert!(
            all_output(&app).contains("unknown property 'width'"),
            "{}",
            all_output(&app)
        );

        let _ = app.run_command_line("MLEADERSTYLE APPLY GHOST ALL");
        assert!(
            all_output(&app).contains("'GHOST' not found"),
            "{}",
            all_output(&app)
        );
    }
}

/// #2588: POLYGON takes the inscribed/circumscribed option after the centre
/// and a typed radius, as the reference does.
#[cfg(test)]
mod polygon_flow_tests {
    use crate::app::OpenCADStudio;

    fn polygon(app: &OpenCADStudio) -> Vec<(f64, f64)> {
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::LwPolyline(polyline) => Some(
                    polyline
                        .vertices
                        .iter()
                        .map(|v| (v.location.x, v.location.y))
                        .collect(),
                ),
                _ => None,
            })
            .expect("a polygon was drawn")
    }

    fn drawn(line: &str) -> Vec<(f64, f64)> {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line(line);
        polygon(&app)
    }

    #[test]
    fn a_typed_radius_draws_an_inscribed_polygon_with_its_bottom_edge_level() {
        let vertices = drawn("POLYGON 6 0,0 I 10");
        assert_eq!(vertices.len(), 6);
        for (x, y) in &vertices {
            assert!((x.hypot(*y) - 10.0).abs() < 1e-9, "vertex on the circle");
        }
        let lowest: Vec<_> = vertices
            .iter()
            .filter(|(_, y)| {
                (*y - vertices.iter().map(|v| v.1).fold(f64::MAX, f64::min)).abs() < 1e-9
            })
            .collect();
        assert_eq!(lowest.len(), 2, "bottom edge level: {vertices:?}");
    }

    #[test]
    fn circumscribed_takes_the_radius_to_the_edge_midpoints() {
        let vertices = drawn("POLYGON 4 0,0 C 10");
        assert_eq!(vertices.len(), 4);
        for (x, y) in &vertices {
            assert!(
                (x.abs() - 10.0).abs() < 1e-9 && (y.abs() - 10.0).abs() < 1e-9,
                "{vertices:?}"
            );
        }
    }

    #[test]
    fn enter_at_the_option_keeps_the_default_and_a_picked_point_finishes() {
        let vertices = drawn("POLYGON 5 0,0  0,8");
        assert_eq!(vertices.len(), 5);
        assert!(
            vertices
                .iter()
                .any(|(x, y)| x.abs() < 1e-9 && (y - 8.0).abs() < 1e-9),
            "{vertices:?}"
        );
    }
}

/// #2593: MEASUREGEOM Quick names the edges its lines reach and measures
/// the closed area a click lands in.
#[cfg(test)]
mod measuregeom_quick_tests {
    use crate::app::OpenCADStudio;
    use crate::command::{CadCommand, CmdResult};
    use glam::DVec3;

    #[test]
    fn quick_reads_the_edges_it_reaches_and_a_click_measures_the_area() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("RECTANG 0,0 10,4");
        let scene = &app.tabs[app.active_tab].scene;
        let mut command = crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand::new();
        let _ = command.on_text_input("Q");
        let cursor = DVec3::new(3.0, 1.0, 0.0);
        let wires = command.object_point_pick().map_or(vec![], |c| c.object_pick_hover_previews(scene, cursor));
        let plain = |s: String| s.replace(['\u{2068}', '\u{2069}'], "");
        assert_eq!(
            command
                .live_readout()
                .and_then(|c| c.measurement_readout(cursor)),
            None,
            "the values sit beside their lines, not in a box"
        );
        assert!(wires.len() >= 4);
        let CmdResult::ReportMeasurement(area) = command.on_point(cursor) else {
            panic!("expected the area");
        };
        let area = plain(area);
        assert!(
            area.contains("Area = 40") && area.contains("Perimeter = 28"),
            "{area}"
        );
    }

    use crate::command::{MeasurementAngle, MeasurementLabel};
    use crate::entities::common::{unit_context, with_unit_context, UnitContext};
    use crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand;
    use crate::scene::model::wire_model::WireModel;
    use document::entities::{Arc, Circle, Ellipse, Line, LwPolyline, LwVertex, Spline};
    use document::types::{Vector2, Vector3};
    use document::EntityType;

    fn decimal() -> UnitContext {
        UnitContext {
            lunits: 2,
            luprec: 4,
            dimzin: 0,
            ..unit_context()
        }
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.0),
            Vector3::new(b.0, b.1, 0.0),
        ))
    }

    fn polyline(points: &[(f64, f64, f64)]) -> EntityType {
        let mut polyline = LwPolyline::new();
        polyline.is_closed = true;
        polyline.vertices = points
            .iter()
            .map(|&(x, y, bulge)| {
                let mut vertex = LwVertex::new(Vector2::new(x, y));
                vertex.bulge = bulge;
                vertex
            })
            .collect();
        EntityType::LwPolyline(polyline)
    }

    fn rectangle(x: f64, y: f64, w: f64, h: f64) -> EntityType {
        polyline(&[
            (x, y, 0.0),
            (x + w, y, 0.0),
            (x + w, y + h, 0.0),
            (x, y + h, 0.0),
        ])
    }

    /// Quick after the cursor moved to `cursor` over `entities`.
    fn hover(
        entities: Vec<EntityType>,
        units: UnitContext,
        cursor: DVec3,
    ) -> (MeasureGeomCommand, Vec<WireModel>) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for entity in entities {
            app.tabs[i].scene.add_entity(entity);
        }
        let mut command = MeasureGeomCommand::new();
        let _ = command.on_text_input("Q");
        let wires = with_unit_context(units, || {
            command
                .object_point_pick()
                .unwrap()
                .object_pick_hover_previews(&app.tabs[i].scene, cursor)
        });
        (command, wires)
    }

    fn labels(command: &MeasureGeomCommand) -> Vec<MeasurementLabel> {
        command.live_readout().unwrap().measurement_labels()
    }

    fn texts(command: &MeasureGeomCommand) -> Vec<String> {
        labels(command)
            .into_iter()
            .map(|label| label.text)
            .collect()
    }

    fn assert_line(label: &MeasurementLabel, a: (f64, f64), b: (f64, f64)) {
        let (a, b) = (DVec3::new(a.0, a.1, 0.0), DVec3::new(b.0, b.1, 0.0));
        let near = |p: DVec3, q: DVec3| p.distance(q) < 1e-6;
        let [p, q] = label.line;
        assert!(
            near(p, a) && near(q, b) || near(p, b) && near(q, a),
            "{label:?} is not on {a}-{b}"
        );
    }

    fn angles(command: &MeasureGeomCommand) -> Vec<MeasurementAngle> {
        command.live_readout().unwrap().measurement_angles()
    }

    /// Where straight edges of `entities` end.
    fn edge_ends(entities: &[EntityType]) -> Vec<DVec3> {
        entities
            .iter()
            .flat_map(|entity| match entity {
                EntityType::Line(line) => vec![line.start, line.end],
                EntityType::LwPolyline(polyline) => polyline
                    .vertices
                    .iter()
                    .map(|v| Vector3::new(v.location.x, v.location.y, 0.0))
                    .collect(),
                _ => vec![],
            })
            .map(|p| DVec3::new(p.x, p.y, p.z))
            .collect()
    }

    /// The angles at the corners of the drawing at `cursor`, with their texts,
    /// in order of x, then y. A right angle reads "square".
    fn corners(
        entities: Vec<EntityType>,
        units: UnitContext,
        cursor: (f64, f64),
    ) -> Vec<(f64, f64, String)> {
        let ends = edge_ends(&entities);
        let (command, _) = hover(entities, units, DVec3::new(cursor.0, cursor.1, 0.0));
        let round = |v: f64| (v * 1e4).round() / 1e4;
        let mut corners: Vec<_> = angles(&command)
            .into_iter()
            .filter(|angle| ends.iter().any(|end| end.distance(angle.corner) < 1e-3))
            .map(|angle| {
                let text = angle.text.unwrap_or_else(|| "square".into());
                (round(angle.corner.x), round(angle.corner.y), text)
            })
            .collect();
        corners.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        corners
    }

    fn at(x: f64, y: f64, text: &str) -> (f64, f64, String) {
        (x, y, text.into())
    }

    #[test]
    fn quick_marks_each_right_angle_once() {
        for (x, y) in [(0.0, 0.0), (500_000.0, 4_500_000.0)] {
            let shown = corners(
                vec![rectangle(x, y, 10.0, 4.0)],
                decimal(),
                (x + 3.0, y + 1.0),
            );
            assert_eq!(
                shown,
                [(x, y), (x, y + 4.0), (x + 10.0, y), (x + 10.0, y + 4.0)]
                    .map(|(x, y)| at(x, y, "square"))
            );
        }
    }

    #[test]
    fn quick_shows_the_angles_of_slanted_edges() {
        // Both slanted sides rise at 45 degrees.
        let shape = [(0.0, 0.0), (10.0, 0.0), (14.0, 4.0), (4.0, 4.0)];
        let expected = [
            at(0.0, 0.0, "45°"),
            at(4.0, 4.0, "135°"),
            at(10.0, 0.0, "135°"),
            at(14.0, 4.0, "45°"),
        ];
        let units = || UnitContext {
            aunits: 0,
            auprec: 0,
            ..decimal()
        };
        let joined = polyline(&shape.map(|(x, y)| (x, y, 0.0)));
        assert_eq!(corners(vec![joined], units(), (7.0, 2.0)), expected);
        let apart = (0..4).map(|i| line(shape[i], shape[(i + 1) % 4])).collect();
        assert_eq!(corners(apart, units(), (7.0, 2.0)), expected);
    }

    #[test]
    fn quick_angles_use_the_angle_units_of_the_drawing() {
        for (aunits, auprec, expected) in [
            (0, 2, "45.00°"),
            (1, 2, "45d0'"),
            (2, 1, "50.0g"),
            (3, 3, "0.785r"),
            // A bearing is the direction of one line, not an angle between two.
            (4, 2, "45d0'"),
        ] {
            let units = UnitContext {
                aunits,
                auprec,
                ..decimal()
            };
            let corner = vec![
                line((0.0, 0.0), (10.0, 0.0)),
                line((0.0, 0.0), (10.0, 10.0)),
            ];
            let (mut command, _) = hover(corner, units, DVec3::new(6.0, 2.0, 0.0));
            assert_eq!(
                angles(&command)[0].text.as_deref(),
                Some(expected),
                "AUNITS {aunits}"
            );
            let CmdResult::ReportMessage(printed) = command.on_point(DVec3::new(6.0, 2.0, 0.0))
            else {
                panic!("expected the values");
            };
            let printed = printed.replace(['\u{2068}', '\u{2069}'], "");
            assert!(
                printed
                    .lines()
                    .any(|line| line == format!("Angle = {expected}")),
                "AUNITS {aunits}: {printed}"
            );
        }
    }

    #[test]
    fn quick_shows_the_angle_on_the_side_of_the_cursor() {
        // The base ends in the middle of a slanted line.
        let entities = || {
            vec![
                line((0.0, 0.0), (10.0, 0.0)),
                line((-3.0, -3.0), (3.0, 3.0)),
            ]
        };
        assert_eq!(
            corners(entities(), decimal(), (5.0, 1.0)),
            [at(0.0, 0.0, "45°")]
        );
        assert_eq!(
            corners(entities(), decimal(), (5.0, -1.0)),
            [at(0.0, 0.0, "135°")]
        );
    }

    #[test]
    fn quick_shows_the_nearest_of_several_edges_at_a_corner() {
        let entities = vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((0.0, 0.0), (0.0, 0.5)),
            line((0.0, 0.0), (0.5, 0.5)),
            line((0.0, 0.0), (0.5, -0.1)),
        ];
        assert_eq!(
            corners(entities, decimal(), (5.0, 1.0)),
            [at(0.0, 0.0, "45°")]
        );
    }

    #[test]
    fn quick_shows_no_angle_where_an_edge_goes_straight_on() {
        let straight = vec![
            line((0.0, 0.0), (5.0, 0.0)),
            line((5.0, 0.0), (10.0, 0.0)),
            // The same line again, and one that only comes near.
            line((0.0, 0.0), (5.0, 0.0)),
            line((0.0, 0.01), (0.0, 5.0)),
        ];
        assert_eq!(corners(straight, decimal(), (2.0, 1.0)), []);
    }

    #[test]
    fn quick_shows_no_angle_with_a_curve_or_an_edge_that_leaves_the_plane() {
        let rising = Line::from_points(Vector3::ZERO, Vector3::new(0.0, 5.0, 5.0));
        let half_disc = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0)]);
        assert_eq!(corners(vec![half_disc], decimal(), (2.0, 1.0)), []);
        let entities = vec![line((0.0, 0.0), (10.0, 0.0)), EntityType::Line(rising)];
        assert_eq!(corners(entities, decimal(), (5.0, 1.0)), []);
    }

    #[test]
    fn quick_shows_no_angle_between_an_edge_and_the_chord_of_an_arc() {
        // The side from (4,0) to (4,4) is an arc.
        let shape = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0), (4.0, 4.0, 0.0)]);
        let units = UnitContext {
            aunits: 0,
            auprec: 0,
            ..decimal()
        };
        assert_eq!(
            corners(vec![shape], units, (3.0, 1.0)),
            [at(0.0, 0.0, "45°")]
        );
    }

    #[test]
    fn quick_angles_ignore_a_gap_too_small_to_see() {
        // From the corner to the near end of the second line is straight up.
        let entities = vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((0.0, 1e-6), (-5.0, 5.0)),
        ];
        let units = UnitContext {
            aunits: 0,
            auprec: 0,
            ..decimal()
        };
        assert_eq!(corners(entities, units, (5.0, 1.0)), [at(0.0, 0.0, "135°")]);
    }

    /// Checks the squares where a measuring line meets an edge: each its place,
    /// a point along the measuring line and one along the edge.
    fn assert_feet(
        name: &str,
        entities: Vec<EntityType>,
        cursor: (f64, f64),
        expected: &[[(f64, f64); 3]],
    ) {
        let ends = edge_ends(&entities);
        let (command, _) = hover(entities, decimal(), DVec3::new(cursor.0, cursor.1, 0.0));
        let feet: Vec<_> = angles(&command)
            .into_iter()
            .filter(|angle| ends.iter().all(|end| end.distance(angle.corner) > 1e-3))
            .collect();
        assert_eq!(feet.len(), expected.len(), "{name}: {feet:?}");
        for points in expected {
            let [foot, line, edge] = points.map(|(x, y)| DVec3::new(x, y, 0.0));
            assert!(
                feet.iter().any(|angle| angle.text.is_none()
                    && angle.corner.distance(foot) < 1e-9
                    && angle.ends[0].distance(line) < 1e-9
                    && angle.ends[1].distance(edge) < 1e-9),
                "{name}: no square at {foot} in {feet:?}"
            );
        }
    }

    #[test]
    fn quick_marks_where_a_measuring_line_is_square_to_an_edge() {
        // On the longer side of the edge, where there is room.
        assert_feet(
            "rectangle",
            vec![rectangle(0.0, 0.0, 10.0, 4.0)],
            (3.0, 1.0),
            &[
                [(0.0, 1.0), (10.0, 1.0), (0.0, 4.0)],
                [(10.0, 1.0), (0.0, 1.0), (10.0, 4.0)],
                [(3.0, 0.0), (3.0, 4.0), (10.0, 0.0)],
                [(3.0, 4.0), (3.0, 0.0), (10.0, 4.0)],
            ],
        );
        assert_feet(
            "one line",
            vec![line((0.0, 0.0), (10.0, 0.0))],
            (6.0, 2.0),
            &[[(6.0, 0.0), (6.0, 2.0), (0.0, 0.0)]],
        );
    }

    #[test]
    fn quick_marks_both_ends_of_the_distance_across_parallel_edges() {
        let slanted = vec![
            line((0.0, 0.0), (10.0, 10.0)),
            line((4.0, 0.0), (14.0, 10.0)),
        ];
        assert_feet(
            "slanted",
            slanted,
            (5.0, 3.0),
            &[
                [(4.0, 4.0), (6.0, 2.0), (10.0, 10.0)],
                [(6.0, 2.0), (4.0, 4.0), (14.0, 10.0)],
            ],
        );
        // The distance across is measured beyond the ends of both edges.
        let short = vec![line((0.0, 0.0), (4.0, 4.0)), line((10.0, 0.0), (14.0, 4.0))];
        assert_feet("beyond the ends", short, (7.0, 2.0), &[]);
    }

    #[test]
    fn quick_does_not_mark_a_curve_and_prints_no_marks() {
        let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 5.0));
        assert_feet("circle", vec![circle], (0.0, 0.0), &[]);
        let open = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (8.0, 5.0))];
        let cursor = DVec3::new(3.0, 1.0, 0.0);
        let (mut command, _) = hover(open, decimal(), cursor);
        assert_eq!(angles(&command).len(), 2);
        let CmdResult::ReportMessage(text) = command.on_point(cursor) else {
            panic!("expected the values");
        };
        assert!(!text.contains("Angle"), "{text}");
    }

    #[test]
    fn quick_angles_go_when_the_cursor_leaves_the_geometry() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.add_entity(rectangle(0.0, 0.0, 10.0, 4.0));
        let mut command = MeasureGeomCommand::new();
        let _ = command.on_text_input("Q");
        let move_to = |x: f64, y: f64| {
            let _ = command
                .object_point_pick()
                .unwrap()
                .object_pick_hover_previews(&app.tabs[i].scene, DVec3::new(x, y, 0.0));
            angles(&command).len()
        };
        assert_eq!(move_to(3.0, 1.0), 8);
        assert_eq!(move_to(30.0, 30.0), 0);
    }

    fn assert_rectangle_labels(x: f64, y: f64) {
        let cursor = DVec3::new(x + 3.0, y + 1.0, 0.0);
        let (command, _) = hover(vec![rectangle(x, y, 10.0, 4.0)], decimal(), cursor);
        let labels = labels(&command);
        assert_eq!(texts(&command), ["10.0000", "4.0000", "10.0000", "4.0000"]);
        assert_line(&labels[0], (x + 3.0, y + 1.0), (x + 10.0, y + 1.0));
        assert_line(&labels[1], (x + 3.0, y + 1.0), (x + 3.0, y + 4.0));
        assert_line(&labels[2], (x, y), (x + 10.0, y));
        assert_line(&labels[3], (x, y), (x, y + 4.0));
        assert_eq!([labels[0].away_from, labels[1].away_from], [None; 2]);
        assert_eq!(
            [labels[2].away_from, labels[3].away_from],
            [Some(cursor); 2]
        );
    }

    #[test]
    fn quick_labels_each_value_on_its_line() {
        assert_rectangle_labels(0.0, 0.0);
    }

    #[test]
    fn quick_labels_are_exact_at_survey_coordinates() {
        assert_rectangle_labels(500_000.0, 4_500_000.0);
    }

    #[test]
    fn quick_labels_a_parallel_distance_once() {
        let slanted = vec![
            line((0.0, 0.0), (10.0, 10.0)),
            line((4.0, 0.0), (14.0, 10.0)),
        ];
        let (command, _) = hover(slanted, decimal(), DVec3::new(5.0, 3.0, 0.0));
        assert_eq!(texts(&command), ["4.0000", "4.0000", "2.8284", "14.1421"]);
        assert_line(&labels(&command)[2], (4.0, 4.0), (6.0, 2.0));
    }

    #[test]
    fn quick_labels_a_radius_with_r() {
        let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 5.0));
        let (command, _) = hover(vec![circle], decimal(), DVec3::new(1.0, 2.0, 0.0));
        let radii: Vec<_> = labels(&command)
            .into_iter()
            .filter(|label| label.text.starts_with('R'))
            .collect();
        assert_eq!(radii.len(), 1, "{radii:?}");
        assert_eq!(radii[0].text, "R5.0000");
        assert_eq!(radii[0].line[0], DVec3::ZERO);
        assert!((radii[0].line[1].length() - 5.0).abs() < 1e-9, "{radii:?}");
    }

    #[test]
    fn quick_labels_a_polyline_arc_with_a_radius_line() {
        // The flat side (0,0)-(4,0), then a half circle over it.
        let half_disc = polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 1.0)]);
        let (command, wires) = hover(vec![half_disc], decimal(), DVec3::new(2.0, 1.0, 0.0));
        let labels = labels(&command);
        let radius = labels
            .iter()
            .find(|label| label.text == "R2.0000")
            .unwrap_or_else(|| panic!("{labels:?}"));
        assert!(radius.line[0].distance(DVec3::new(2.0, 0.0, 0.0)) < 1e-9);
        assert!((radius.line[0].distance(radius.line[1]) - 2.0).abs() < 1e-9);
        assert!(labels
            .iter()
            .any(|label| label.text == "4.0000" && label.away_from.is_some()));
        assert!(wires.iter().any(|wire| wire.points.len() == 2
            && wire.point_world(0, 0.0).distance(radius.line[0]) < 1e-6
            && wire.point_world(1, 0.0).distance(radius.line[1]) < 1e-6));
    }

    #[test]
    fn quick_labels_a_polyline_arc_from_its_own_centre() {
        // From (0,0) to (4,0), radius 2.5: below, above, and more than a half
        // circle below.
        for (bulge, y) in [(0.5, 1.5), (-0.5, -1.5), (2.0, -1.5)] {
            let shape = polyline(&[
                (0.0, 0.0, bulge),
                (4.0, 0.0, 0.0),
                (4.0, 10.0, 0.0),
                (0.0, 10.0, 0.0),
            ]);
            let (command, _) = hover(vec![shape], decimal(), DVec3::new(2.0, 5.0, 0.0));
            let labels = labels(&command);
            let radius = labels
                .iter()
                .find(|label| label.text == "R2.5000")
                .unwrap_or_else(|| panic!("bulge {bulge}: {labels:?}"));
            assert!(
                radius.line[0].distance(DVec3::new(2.0, y, 0.0)) < 1e-9,
                "bulge {bulge}: {radius:?}"
            );
        }
    }

    /// Checks the horizontal and vertical distances Quick shows at `cursor`.
    fn assert_distances(name: &str, entity: EntityType, cursor: (f64, f64), expected: [&str; 2]) {
        let (command, _) = hover(vec![entity], decimal(), DVec3::new(cursor.0, cursor.1, 0.0));
        let texts = texts(&command);
        assert!(
            texts.starts_with(&expected.map(String::from)),
            "{name}: {texts:?}"
        );
    }

    #[test]
    fn quick_measures_to_the_true_curve_not_its_drawn_segments() {
        let circle = |x, y, z| EntityType::Circle(Circle::from_coords(x, y, z, 25.0));
        let chords = ["45.8258", "48.9898"];
        assert_distances("circle", circle(0.0, 0.0, 0.0), (-5.0, 10.0), chords);
        assert_distances(
            "raised circle",
            circle(0.0, 0.0, 100.0),
            (-5.0, 10.0),
            chords,
        );
        let (x, y) = (500_000.0, 4_500_000.0);
        assert_distances("far circle", circle(x, y, 0.0), (x - 5.0, y + 10.0), chords);

        // Three quarters of the circle, without its lower right.
        let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
        assert_distances("arc", EntityType::Arc(arc), (-5.0, 10.0), chords);

        // The same arc mirrored: its plane faces down.
        let mut arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
        arc.normal = Vector3::new(0.0, 0.0, -1.0);
        assert_distances("mirrored arc", EntityType::Arc(arc), (5.0, 10.0), chords);

        let half_disc = polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
        assert_distances(
            "polyline arc",
            half_disc,
            (15.0, 10.0),
            ["34.6410", "19.3649"],
        );

        let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
        assert_distances(
            "ellipse",
            EntityType::Ellipse(Box::new(ellipse)),
            (6.0, 3.0),
            ["16.0000", "8.0000"],
        );

        // y = x(10 - x) / 5
        let parabola = Spline::from_control_points(
            2,
            [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)]
                .map(|(x, y)| Vector3::new(x, y, 0.0))
                .to_vec(),
        );
        assert_distances(
            "spline",
            EntityType::Spline(Box::new(parabola)),
            (3.0, 3.2),
            ["6.0000", "1.0000"],
        );
    }

    #[test]
    fn quick_measures_from_between_a_curve_and_its_drawn_segment() {
        let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 25.0));
        // Inside the circle, outside the 48 segments that draw it.
        let angle = (360.0_f64 / 96.0).to_radians();
        let cursor = (24.97 * angle.cos(), 24.97 * angle.sin());
        assert_distances("sliver", circle, cursor, ["49.8932", "4.0822"]);
    }

    #[test]
    fn quick_measures_to_the_nearest_of_several_splines() {
        // y = x(10 - x) / 5, raised by each of these.
        let raised = |by: f64| {
            let points = [(0.0, by), (5.0, 10.0 + by), (10.0, by)];
            EntityType::Spline(Box::new(Spline::from_control_points(
                2,
                points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
            )))
        };
        let splines = [3.0, 0.0, -1.0, 1.0, -4.0].map(raised).to_vec();
        // At x = 3 they pass y = 7.2, 4.2, 3.2, 5.2 and 0.2.
        let (command, _) = hover(splines, decimal(), DVec3::new(3.0, 4.0, 0.0));
        assert_eq!(texts(&command)[1], "1.0000", "from y = 3.2 to y = 4.2");
    }

    #[test]
    fn quick_measures_to_the_nearest_object_on_each_side() {
        // y = x(10 - x) / 5, which passes y = 4.2 at x = 3.
        let spline = || {
            let points = [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)];
            EntityType::Spline(Box::new(Spline::from_control_points(
                2,
                points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
            )))
        };
        let level = |y: f64| line((-20.0, y), (30.0, y));
        let near_and_far = [
            vec![level(8.0), level(9.0), level(-1.0), level(-2.0)],
            vec![level(9.0), level(8.0), level(-2.0), level(-1.0)],
        ];
        for entities in near_and_far {
            let (command, _) = hover(entities, decimal(), DVec3::new(3.0, 1.0, 0.0));
            assert_eq!(texts(&command)[0], "9.0000", "from y = -1 to y = 8");
        }
        for entities in [vec![level(8.0), spline()], vec![spline(), level(8.0)]] {
            let (command, _) = hover(entities, decimal(), DVec3::new(3.0, 1.0, 0.0));
            let texts = texts(&command);
            assert!(texts.contains(&"3.2000".into()), "up to y = 4.2: {texts:?}");
        }
    }

    #[test]
    fn quick_measures_to_polylines_of_arcs_only() {
        let points = [(0.0, 0.0), (40.0, 0.0)];
        let expected = ["34.6410", "38.7298"];
        let circle = polyline(&points.map(|(x, y)| (x, y, 1.0)));
        assert_distances("polyline", circle, (15.0, 10.0), expected);

        let mut old = document::entities::Polyline2D::new();
        for (x, y) in points {
            let mut vertex = document::entities::Vertex2D::new(Vector3::new(x, y, 0.0));
            vertex.bulge = 1.0;
            old.add_vertex(vertex);
        }
        old.close();
        let old = EntityType::Polyline2D(Box::new(old));
        assert_distances("2D polyline", old, (15.0, 10.0), expected);
    }

    #[test]
    fn quick_reaches_the_top_of_an_arc_above_its_drawn_segments() {
        let (from, to) = (88.0_f64.to_radians(), 178.0_f64.to_radians());
        let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, from, to);
        let cursor = DVec3::new(-100.0, 24.9999, 0.0);
        let (command, _) = hover(vec![EntityType::Arc(arc)], decimal(), cursor);
        assert_eq!(texts(&command)[0], "99.9293");
    }

    #[test]
    fn quick_measures_to_a_circle_seen_from_the_side() {
        let mut circle = Circle::from_coords(0.0, 0.0, 0.0, 5.0);
        circle.normal = Vector3::new(0.0, 1.0, 0.0);
        let (command, _) = hover(
            vec![EntityType::Circle(circle)],
            decimal(),
            DVec3::new(1.0, -3.0, 0.0),
        );
        assert_eq!(texts(&command), ["3.0000"]);
    }

    #[test]
    fn quick_does_not_measure_to_the_missing_part_of_an_arc() {
        let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, 0.0, 1.5 * std::f64::consts::PI);
        let (command, _) = hover(
            vec![EntityType::Arc(arc)],
            decimal(),
            DVec3::new(5.0, -10.0, 0.0),
        );
        // Left and up only: the arc has nothing right of or below the cursor.
        assert_eq!(texts(&command), ["27.9129", "34.4949", "R25.0000"]);
    }

    #[test]
    fn quick_knows_a_shallow_polyline_arc_from_the_edges_around_it() {
        let shape = || {
            polyline(&[
                (0.0, 0.0, 0.02),
                (30.0, 3.0, 0.0),
                (29.6, 7.0, 0.0),
                (-0.4, 4.0, 0.0),
            ])
        };
        // Only the line down from the cursor reaches the arc.
        for step in 0..60 {
            let x = 2.03 + 0.43 * f64::from(step);
            let (command, _) = hover(vec![shape()], decimal(), DVec3::new(x, 3.5, 0.0));
            let texts = texts(&command);
            assert!(
                texts.iter().any(|t| t.starts_with("R377.0")),
                "x {x}: {texts:?}"
            );
        }
    }

    #[test]
    fn quick_draws_the_full_radius_of_an_object_at_another_elevation() {
        let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 100.0, 5.0));
        let (command, _) = hover(vec![circle], decimal(), DVec3::new(1.0, 2.0, 0.0));
        let radius = labels(&command)
            .into_iter()
            .find(|label| label.text == "R5.0000")
            .expect("the radius");
        let run = radius.line[1] - radius.line[0];
        assert!(
            (run.x.hypot(run.y) - 5.0).abs() < 1e-9 && run.z == 0.0,
            "{radius:?}"
        );
    }

    #[test]
    fn quick_labels_follow_the_drawing_units() {
        let units = UnitContext {
            lunits: 4,
            ..decimal()
        };
        let (command, _) = hover(
            vec![rectangle(0.0, 0.0, 12.0, 6.0)],
            units,
            DVec3::new(3.0, 1.0, 0.0),
        );
        assert_eq!(texts(&command), ["1'-0\"", "6\"", "1'-0\"", "6\""]);
        let circle = EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 6.0));
        let (command, _) = hover(vec![circle], units, DVec3::new(1.0, 2.0, 0.0));
        assert!(texts(&command).contains(&"R6\"".to_string()));
    }

    #[test]
    fn a_quick_click_on_no_area_prints_every_place_and_shows_no_box() {
        let open = vec![line((0.0, 0.0), (10.0, 0.0)), line((0.0, 5.0), (8.0, 5.0))];
        let units = UnitContext {
            dimzin: 8,
            ..decimal()
        };
        let (mut command, _) = hover(open, units, DVec3::new(3.0, 1.0, 0.0));
        assert_eq!(texts(&command), ["5.0000", "10.0000", "8.0000"]);
        let CmdResult::ReportMessage(text) = command.on_point(DVec3::new(3.0, 1.0, 0.0)) else {
            panic!("a click on no area prints without a box");
        };
        let text = text.replace(['\u{2068}', '\u{2069}'], "");
        assert!(text.contains("Length = 10.0000"), "{text}");
    }

    #[test]
    fn quick_labels_go_after_an_area_click_and_when_the_option_changes() {
        let cursor = DVec3::new(3.0, 1.0, 0.0);
        let square = || vec![rectangle(0.0, 0.0, 10.0, 4.0)];
        let (mut command, _) = hover(square(), decimal(), cursor);
        assert_eq!((labels(&command).len(), angles(&command).len()), (4, 8));
        let _ = command.on_text_input("D");
        assert_eq!(labels(&command), []);
        assert_eq!(angles(&command), []);
        let (mut command, _) = hover(square(), decimal(), cursor);
        assert!(matches!(
            command.on_point(cursor),
            CmdResult::ReportMeasurement(_)
        ));
        assert_eq!(labels(&command), [], "the click clears their lines");
        assert_eq!(angles(&command), []);
    }

    const HALF_TURN: f64 = std::f64::consts::PI;

    fn circle(x: f64, y: f64, radius: f64) -> EntityType {
        EntityType::Circle(Circle::from_coords(x, y, 0.0, radius))
    }

    /// y = x(10 - x) / 5, from (0,0) to (10,0).
    fn parabola() -> EntityType {
        let points = [(0.0, 0.0), (5.0, 10.0), (10.0, 0.0)];
        EntityType::Spline(Box::new(Spline::from_control_points(
            2,
            points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
        )))
    }

    /// A drawing with each block of `blocks`, and `entities` in it.
    fn drawing(blocks: Vec<(&str, Vec<EntityType>)>, entities: Vec<EntityType>) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for (name, members) in blocks {
            app.tabs[i]
                .scene
                .define_block_raw(name, Vector3::ZERO, members);
        }
        for entity in entities {
            app.tabs[i].scene.add_entity(entity);
        }
        app
    }

    /// `block` placed at (`x`, `y`), scaled and turned.
    fn insert(block: &str, x: f64, y: f64, scale: (f64, f64), turn: f64) -> EntityType {
        let mut insert = document::entities::Insert::new(block, Vector3::new(x, y, 0.0));
        insert.set_x_scale(scale.0);
        insert.set_y_scale(scale.1);
        insert.rotation = turn;
        EntityType::Insert(Box::new(insert))
    }

    fn hover_in(app: &OpenCADStudio, cursor: DVec3) -> MeasureGeomCommand {
        let mut command = MeasureGeomCommand::new();
        let _ = command.on_text_input("Q");
        with_unit_context(decimal(), || {
            command
                .object_point_pick()
                .unwrap()
                .object_pick_hover_previews(&app.tabs[app.active_tab].scene, cursor)
        });
        command
    }

    /// Checks the area and perimeter a Quick click at `at` reports.
    fn assert_area(name: &str, app: &OpenCADStudio, at: (f64, f64), area: &str, perimeter: &str) {
        let cursor = DVec3::new(at.0, at.1, 0.0);
        let mut command = hover_in(app, cursor);
        let CmdResult::ReportMeasurement(text) =
            with_unit_context(decimal(), || command.on_point(cursor))
        else {
            panic!("{name}: expected the area");
        };
        let text = text.replace(['\u{2068}', '\u{2069}'], "");
        assert!(
            text.contains(&format!("Area = {area}"))
                && text.contains(&format!("Perimeter = {perimeter}")),
            "{name}: {text}"
        );
    }

    /// What a Quick click at (`x`, `y`) reports, with or without Shift: the
    /// area and perimeter, and how many areas are shown then.
    fn click(command: &mut MeasureGeomCommand, x: f64, y: f64, shift: bool) -> (String, usize) {
        command.modifier_keys_mut().unwrap().set_shift(shift);
        let result = with_unit_context(decimal(), || command.on_point(DVec3::new(x, y, 0.0)));
        let text = match result {
            CmdResult::ReportMeasurement(text) => text.replace(['\u{2068}', '\u{2069}'], ""),
            CmdResult::ReportMessage(_) => "values".into(),
            CmdResult::NeedPoint => String::new(),
            _ => panic!("an unexpected result"),
        };
        let shown = command.host_display().unwrap().area_preview_regions();
        (text, shown.unwrap().len())
    }

    fn total(area: &str, perimeter: &str) -> String {
        format!("Area = {area}, Perimeter = {perimeter}")
    }

    /// 10 x 4 and 2 x 3, and a 20 x 20 with a 5 x 5 island.
    fn rooms() -> OpenCADStudio {
        let entities = vec![
            rectangle(0.0, 0.0, 10.0, 4.0),
            rectangle(20.0, 0.0, 2.0, 3.0),
            rectangle(100.0, 0.0, 20.0, 20.0),
            rectangle(105.0, 5.0, 5.0, 5.0),
        ];
        drawing(vec![], entities)
    }

    #[test]
    fn shift_click_adds_areas_and_takes_a_shown_one_away() {
        let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
        let first = (total("40.0000", "28.0000"), 1);
        assert_eq!(click(&mut command, 3.0, 1.0, false), first);
        let both = (total("46.0000", "38.0000"), 2);
        assert_eq!(click(&mut command, 21.0, 1.0, true), both);
        assert_eq!(click(&mut command, 50.0, 1.0, true), both, "open space");
        assert_eq!(click(&mut command, 21.5, 2.0, true), first);
        assert_eq!(click(&mut command, 9.0, 3.0, true), (String::new(), 0));
        // With nothing shown, Shift is a plain click.
        assert_eq!(click(&mut command, 9.0, 3.0, true), first);
        let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
        assert_eq!(click(&mut command, 50.0, 1.0, true), ("values".into(), 0));
    }

    #[test]
    fn a_click_without_shift_starts_again() {
        let mut command = hover_in(&rooms(), DVec3::new(3.0, 1.0, 0.0));
        click(&mut command, 3.0, 1.0, false);
        click(&mut command, 21.0, 1.0, true);
        let second = (total("6.0000", "10.0000"), 1);
        assert_eq!(click(&mut command, 21.0, 1.0, false), second);
        assert_eq!(click(&mut command, 21.0, 1.0, false), second);
        assert_eq!(click(&mut command, 50.0, 1.0, false).1, 0, "open space");
    }

    #[test]
    fn an_island_is_an_area_of_its_own() {
        let mut command = hover_in(&rooms(), DVec3::new(101.0, 1.0, 0.0));
        let room = (total("375.0000", "100.0000"), 1);
        assert_eq!(click(&mut command, 101.0, 1.0, false), room);
        let all = (total("400.0000", "120.0000"), 2);
        assert_eq!(click(&mut command, 107.0, 7.0, true), all);
        assert_eq!(click(&mut command, 107.0, 7.0, true), room);
    }

    #[test]
    fn nothing_is_measured_beside_the_areas_shown() {
        let app = rooms();
        let cursor = DVec3::new(3.0, 1.0, 0.0);
        let mut command = hover_in(&app, cursor);
        click(&mut command, 3.0, 1.0, false);
        let move_to = |command: &MeasureGeomCommand, at: DVec3| {
            command
                .object_point_pick()
                .unwrap()
                .object_pick_hover_previews(&app.tabs[app.active_tab].scene, at)
                .len()
        };
        let aside = DVec3::new(30.0, 1.0, 0.0);
        assert_eq!((move_to(&command, aside), labels(&command)), (0, vec![]));
        // The values of the place the cursor left are not printed either.
        assert_eq!(click(&mut command, 30.0, 1.0, false), (String::new(), 0));
        assert!(move_to(&command, cursor) > 0);
        click(&mut command, 3.0, 1.0, false);
        assert!(command.live_readout().unwrap().drop_shown_areas());
        assert!(!command.live_readout().unwrap().drop_shown_areas());
        assert!(move_to(&command, cursor) > 0);
        click(&mut command, 3.0, 1.0, false);
        let _ = command.on_text_input("D");
        let shown = command.host_display().unwrap().area_preview_regions();
        assert_eq!(shown.unwrap().len(), 0, "another option");

        let mut command = hover_in(&app, cursor);
        click(&mut command, 3.0, 1.0, false);
        let raised = crate::command::WorkingPlane {
            origin: DVec3::Z,
            ..Default::default()
        };
        command.set_working_plane(raised);
        let shown = command.host_display().unwrap().area_preview_regions();
        assert_eq!(shown.unwrap().len(), 0, "another plane");
    }

    #[test]
    fn a_quick_click_measures_the_area_inside_the_true_curves() {
        let area = |name: &str, entities, at, area: &str, perimeter: &str| {
            assert_area(name, &drawing(vec![], entities), at, area, perimeter);
        };
        let whole = ("1963.4954", "157.0796");
        area(
            "circle",
            vec![circle(0.0, 0.0, 25.0)],
            (3.0, 4.0),
            whole.0,
            whole.1,
        );
        let (x, y) = (500_000.0, 4_500_000.0);
        area(
            "far circle",
            vec![circle(x, y, 25.0)],
            (x + 3.0, y + 4.0),
            whole.0,
            whole.1,
        );

        let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
        area(
            "ellipse",
            vec![EntityType::Ellipse(Box::new(ellipse))],
            (1.0, 1.0),
            "157.0796",
            "48.4422",
        );

        // A half disc, as one polyline and as an arc closed by a line.
        let half = ("628.3185", "102.8319");
        let polyline_half = polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
        area(
            "polyline arc",
            vec![polyline_half],
            (15.0, 10.0),
            half.0,
            half.1,
        );
        let arc = Arc::from_coords(20.0, 0.0, 0.0, 20.0, 0.0, HALF_TURN);
        let closed = vec![EntityType::Arc(arc), line((0.0, 0.0), (40.0, 0.0))];
        area("arc and line", closed, (15.0, 10.0), half.0, half.1);

        let hill = vec![parabola(), line((0.0, 0.0), (10.0, 0.0))];
        area("spline and line", hill, (5.0, 1.0), "33.3333", "24.7894");
    }

    #[test]
    fn a_quick_click_measures_between_crossing_curves() {
        let circles = drawing(
            vec![],
            vec![circle(0.0, 0.0, 25.0), circle(25.0, 0.0, 25.0)],
        );
        // The part both circles cover, and the part only the left one covers,
        // whose edge runs along the right circle clockwise.
        assert_area("lens", &circles, (12.5, 0.0), "767.7311", "104.7198");
        assert_area("crescent", &circles, (-10.0, 0.0), "1195.7643", "157.0796");
    }

    #[test]
    fn a_quick_click_takes_the_true_holes_out() {
        let ring = drawing(vec![], vec![circle(0.0, 0.0, 25.0), circle(5.0, 0.0, 10.0)]);
        // 625 pi - 100 pi, and both circumferences.
        assert_area("ring", &ring, (-15.0, 0.0), "1649.3361", "219.9115");
    }

    #[test]
    fn quick_measures_to_the_true_curves_in_a_block() {
        let half_disc = || polyline(&[(0.0, 0.0, 0.0), (40.0, 0.0, 1.0)]);
        let blocks = || {
            vec![
                ("ROUND", vec![circle(0.0, 0.0, 25.0)]),
                ("SMALL", vec![circle(0.0, 0.0, 10.0)]),
                ("HALF", vec![half_disc()]),
                ("HILL", vec![parabola()]),
                ("OUTER", vec![insert("ROUND", 7.0, 0.0, (1.0, 1.0), 0.0)]),
            ]
        };
        let check = |name: &str, placed, cursor: (f64, f64), expected: [&str; 2]| {
            let app = drawing(blocks(), vec![placed]);
            let texts = texts(&hover_in(&app, DVec3::new(cursor.0, cursor.1, 0.0)));
            assert!(
                texts.starts_with(&expected.map(String::from)),
                "{name}: {texts:?}"
            );
        };
        let chords = ["45.8258", "48.9898"];
        let one = (1.0, 1.0);
        check(
            "circle",
            insert("ROUND", 100.0, 50.0, one, 0.0),
            (95.0, 60.0),
            chords,
        );
        check(
            "nested",
            insert("OUTER", 100.0, 50.0, one, 0.0),
            (102.0, 60.0),
            chords,
        );
        let (x, y) = (500_000.0, 4_500_000.0);
        check(
            "far",
            insert("ROUND", x, y, one, 0.0),
            (x - 5.0, y + 10.0),
            chords,
        );
        check(
            "scaled",
            insert("SMALL", 0.0, 0.0, (2.5, 2.5), 0.0),
            (-5.0, 10.0),
            chords,
        );
        // Scaled in X only, a circle is an ellipse of 20 by 10.
        let stretched = insert("SMALL", 0.0, 0.0, (2.0, 1.0), 0.0);
        check("stretched", stretched, (12.0, 3.0), ["38.1576", "16.0000"]);

        let disc = ["34.6410", "19.3649"];
        check(
            "polyline arc",
            insert("HALF", 0.0, 0.0, one, 0.0),
            (15.0, 10.0),
            disc,
        );
        check(
            "mirrored",
            insert("HALF", 0.0, 0.0, (-1.0, 1.0), 0.0),
            (-15.0, 10.0),
            disc,
        );
        check(
            "turned",
            insert("HALF", 0.0, 0.0, one, HALF_TURN),
            (-15.0, -10.0),
            disc,
        );

        let hill = ["6.0000", "1.0000"];
        check(
            "spline",
            insert("HILL", 0.0, 0.0, one, 0.0),
            (3.0, 3.2),
            hill,
        );
    }

    #[test]
    fn a_quick_click_measures_the_area_inside_the_true_curves_of_a_block() {
        let blocks = || {
            vec![
                ("ROUND", vec![circle(0.0, 0.0, 25.0)]),
                ("SMALL", vec![circle(0.0, 0.0, 10.0)]),
                // A chord of the circle, between two points of its drawing.
                (
                    "CUT",
                    vec![circle(0.0, 0.0, 25.0), line((-25.0, 0.0), (25.0, 0.0))],
                ),
                ("HILL", vec![parabola(), line((0.0, 0.0), (10.0, 0.0))]),
            ]
        };
        let area = |name: &str, placed, at, area: &str, perimeter: &str| {
            assert_area(name, &drawing(blocks(), vec![placed]), at, area, perimeter);
        };
        let one = (1.0, 1.0);
        let round = insert("ROUND", 100.0, 50.0, one, 0.3);
        area("circle", round, (97.0, 54.0), "1963.4954", "157.0796");
        let stretched = insert("SMALL", 0.0, 0.0, (2.0, 1.0), 0.0);
        area("stretched", stretched, (1.0, 1.0), "628.3185", "96.8845");
        area(
            "cut",
            insert("CUT", 0.0, 0.0, one, 0.0),
            (0.0, 5.0),
            "981.7477",
            "128.5398",
        );
        area(
            "spline",
            insert("HILL", 0.0, 0.0, one, 0.0),
            (5.0, 1.0),
            "33.3333",
            "24.7894",
        );
    }

    #[test]
    fn a_quick_click_tells_a_straight_edge_from_the_arc_between_the_same_points() {
        // The arc comes first, and the line joins its two ends.
        let half = || polyline(&[(0.0, 0.0, 1.0), (40.0, 0.0, 0.0)]);
        let at = (20.0, -10.0);
        let app = drawing(vec![], vec![half()]);
        assert_area("polyline", &app, at, "628.3185", "102.8319");
        let placed = insert("HALF", 0.0, 0.0, (1.0, 1.0), 0.0);
        let app = drawing(vec![("HALF", vec![half()])], vec![placed]);
        assert_area("block", &app, at, "628.3185", "102.8319");
    }

    #[test]
    fn a_quick_click_measures_beside_a_line_through_an_ellipse() {
        // Cut so that one side runs over the point where the ellipse closes.
        let ellipse = Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
        let around = |x| line((x, -20.0), (x, 20.0));
        let app = drawing(vec![], vec![EntityType::Ellipse(Box::new(ellipse)), around(5.0)]);
        assert_area("small side", &app, (7.0, 0.0), "30.7092", "22.7595");
        assert_area("large side", &app, (0.0, 0.0), "126.3704", "43.0032");
    }

    #[test]
    fn quick_measures_in_every_cell_of_a_block_array() {
        let EntityType::Insert(mut cells) = insert("ROUND", 0.0, 0.0, (1.0, 1.0), 0.0) else {
            unreachable!()
        };
        cells.column_count = 3;
        cells.column_spacing = 100.0;
        let blocks = vec![("ROUND", vec![circle(0.0, 0.0, 25.0)])];
        let app = drawing(blocks, vec![EntityType::Insert(cells)]);
        let texts = texts(&hover_in(&app, DVec3::new(195.0, 10.0, 0.0)));
        assert_eq!(texts, ["45.8258", "48.9898"]);
        assert_area("last cell", &app, (195.0, 10.0), "1963.4954", "157.0796");
    }

    #[test]
    fn a_quick_click_measures_beside_an_elliptical_arc_from_any_start() {
        // Half an ellipse, whatever the angle it starts at.
        for degrees in (0..180).step_by(10) {
            let start = f64::from(degrees).to_radians();
            let mut arc =
                Ellipse::from_center_axes(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0), 0.5);
            arc.start_parameter = start;
            arc.end_parameter = start + HALF_TURN;
            let (x, y) = (10.0 * start.cos(), 5.0 * start.sin());
            let app = drawing(
                vec![],
                vec![EntityType::Ellipse(Box::new(arc)), line((x, y), (-x, -y))],
            );
            let inside = (-5.0 * start.sin(), 2.5 * start.cos());
            let perimeter = format!("{:.4}", 24.221_120_55 + 2.0 * x.hypot(y));
            assert_area(
                &format!("{degrees} degrees"),
                &app,
                inside,
                "78.5398",
                &perimeter,
            );
        }
    }

    #[test]
    fn a_quick_click_measures_the_loop_of_a_spline_that_crosses_itself() {
        let points = [(0.0, 0.0), (30.0, 20.0), (-20.0, 20.0), (10.0, 0.0)];
        let points = points.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec();
        let spline = Spline::from_control_points(3, points);
        let app = drawing(vec![], vec![EntityType::Spline(Box::new(spline))]);
        assert_area("loop", &app, (5.0, 10.0), "77.94", "32.45");
    }

    #[test]
    fn a_quick_click_near_a_line_that_stops_short_of_the_circle_stays_beside_it() {
        // The line ends between the circle and the segment that draws it.
        let entities = vec![
            circle(0.0, 0.0, 25.0),
            line((-30.0, 1.6316), (24.92, 1.6316)),
        ];
        let app = drawing(vec![], entities);
        // To one decimal: the gap at the end of the line has no true corner.
        assert_area("cap", &app, (0.0, 10.0), "900.2", "125.");
    }

    #[test]
    fn quick_measures_straight_edges_between_points_of_a_circle_as_straight() {
        // A square of an object that has no curves to tell, in a circle.
        let corners = [(25.0, 0.0), (0.0, 25.0), (-25.0, 0.0), (0.0, -25.0)];
        let mut square = document::entities::Polyline3D::from_points(
            corners.map(|(x, y)| Vector3::new(x, y, 0.0)).to_vec(),
        );
        square.close();
        let members = vec![circle(0.0, 0.0, 25.0), EntityType::Polyline3D(Box::new(square))];
        let placed = insert("SQUARE", 0.0, 0.0, (1.0, 1.0), 0.0);
        let app = drawing(vec![("SQUARE", members)], vec![placed]);
        assert_area("block", &app, (1.0, 2.0), "1250.0000", "141.4214");
        let texts = texts(&hover_in(&app, DVec3::new(1.0, 2.0, 0.0)));
        // On the slanted sides, 24 left and right of (1, 2) in all 46.
        assert_eq!(texts[..2], ["46.0000", "48.0000"]);
    }

    #[test]
    fn a_quick_click_measures_a_strongly_stretched_circle_of_a_block() {
        let blocks = vec![("SMALL", vec![circle(0.0, 0.0, 10.0)])];
        let app = drawing(blocks, vec![insert("SMALL", 0.0, 0.0, (10.0, 1.0), 0.0)]);
        assert_area("ellipse", &app, (1.0, 1.0), "3141.5927", "406.3974");
    }

    #[test]
    fn quick_reaches_the_top_of_an_arc_of_a_block_above_its_drawn_segments() {
        let (from, to) = (88.0_f64.to_radians(), 178.0_f64.to_radians());
        let arc = Arc::from_coords(0.0, 0.0, 0.0, 25.0, from, to);
        let placed = insert("TOP", 0.0, 0.0, (1.0, 1.0), 0.0);
        let app = drawing(vec![("TOP", vec![EntityType::Arc(arc)])], vec![placed]);
        let command = hover_in(&app, DVec3::new(-100.0, 24.9999, 0.0));
        assert_eq!(texts(&command)[0], "99.9293");
    }

    #[test]
    fn quick_does_not_measure_to_what_is_clipped_off_a_block() {
        let placed = insert("ROUND", 0.0, 0.0, (1.0, 1.0), 0.0);
        let mut app = drawing(vec![("ROUND", vec![circle(0.0, 0.0, 25.0)])], vec![]);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let handle = scene.add_entity(placed);
        // Only the left half shows.
        let half = [[-30.0, -30.0], [0.0, 30.0]];
        assert!(crate::scene::pick::xclip::set_insert_clip(
            &mut scene.session.document,
            handle,
            &half,
            false,
            ([-25.0; 2], [25.0; 2]),
        ));
        let command = hover_in(&app, DVec3::new(5.0, 10.0, 0.0));
        // Only to the frame at x = 0: the right half of the circle is gone.
        assert_eq!(texts(&command), ["5.0000"]);
    }

    #[test]
    fn quick_follows_a_change_of_the_working_plane() {
        let placed = insert("HILL", 0.0, 0.0, (1.0, 1.0), 0.0);
        let app = drawing(vec![("HILL", vec![parabola()])], vec![placed]);
        let scene = &app.tabs[app.active_tab].scene;
        let cursor = DVec3::new(3.0, 3.2, 0.0);
        let mut command = hover_in(&app, cursor);
        assert_eq!(texts(&command), ["6.0000", "1.0000"]);
        // A quarter turn: what was level is upright.
        command.set_working_plane(crate::command::WorkingPlane {
            x: DVec3::Y,
            y: DVec3::NEG_X,
            ..Default::default()
        });
        with_unit_context(decimal(), || {
            let pick = command.object_point_pick().unwrap();
            pick.object_pick_hover_previews(scene, cursor)
        });
        assert_eq!(texts(&command), ["1.0000", "6.0000"]);
    }

    #[test]
    fn quick_does_not_measure_to_what_a_block_hides() {
        let mut hidden = Circle::from_coords(0.0, 0.0, 0.0, 10.0);
        hidden.common.invisible = true;
        let members = vec![EntityType::Circle(hidden), circle(0.0, 0.0, 25.0)];
        let placed = insert("BOTH", 0.0, 0.0, (1.0, 1.0), 0.0);
        let app = drawing(vec![("BOTH", members)], vec![placed]);
        let texts = texts(&hover_in(&app, DVec3::new(-5.0, 0.0, 0.0)));
        assert_eq!(texts, ["50.0000", "48.9898"]);
        assert_area("block", &app, (-5.0, 0.0), "1963.4954", "157.0796");
    }
}

/// #1912: with Dynamic Input on, Down lists the step's options at the
/// cursor; Enter picks the highlighted one. Ctrl+9 hides the command line.
#[cfg(test)]
mod dynamic_options_tests {
    use crate::ui::window::shortcuts::ShortcutMsg;
    use crate::app::{ArrowKey, Message, OpenCADStudio};

    fn down() -> Message {
        Message::ArrowKeyPressed {
            direction: ArrowKey::Down,
            shortcut: "DOWN".into(),
            extend_selection: false,
        }
    }

    #[test]
    fn down_lists_the_options_and_enter_picks_one() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = true;
        let _ = app.run_command_line("CIRCLE");
        let _ = app.update(down());
        assert!(app.context_menu_open(), "Down opens the options");
        // CIRCLE's first option is 3P; Enter picks it.
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Finalize));
        assert!(!app.context_menu_open());
        let prompt = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt();
        assert!(prompt.to_uppercase().contains("FIRST POINT"), "{prompt}");
    }

    #[test]
    fn down_without_dynamic_input_or_options_does_nothing() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = false;
        let _ = app.run_command_line("CIRCLE");
        let _ = app.update(down());
        assert!(!app.context_menu_open());
    }

    #[test]
    fn ctrl_9_hides_and_shows_the_command_line() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let key = if cfg!(target_os = "macos") {
            "CMD+9"
        } else {
            "CTRL+9"
        }
        .to_string();
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key.clone())));
        assert!(app.prefs.command_line_hidden);
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(key)));
        assert!(!app.prefs.command_line_hidden);
    }
}

/// #2195: undo and redo bring back the view each step was made in.
#[cfg(test)]
mod undo_view_tests {
    use crate::app::{Message, OpenCADStudio};

    #[test]
    fn undo_returns_to_where_the_change_was_made() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let made_at = app.tabs[i].scene.view_state.camera.borrow().target;
        let _ = app.run_command_line("LINE 0,0 10,0 ");
        // Look somewhere far away.
        app.tabs[i].scene.view_state.camera.borrow_mut().target = glam::DVec3::new(1.0e6, 1.0e6, 0.0);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert!(app.tabs[i].scene.view_state.camera.borrow().target.distance(made_at) < 1e-9);
        app.tabs[i].scene.view_state.camera.borrow_mut().target = glam::DVec3::new(-5.0e5, 0.0, 0.0);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Redo));
        assert!(app.tabs[i].scene.view_state.camera.borrow().target.distance(made_at) < 1e-9);
    }
}

/// #2033: Alt+letter opens a menu-bar menu as a keyboard-driven menu, and
/// every row of the idle shortcut menu has a letter.
#[cfg(test)]
mod menu_keyboard_tests {
    use crate::ui::window::shortcuts::ShortcutMsg;
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::popup::context_menu::MenuRow;

    #[test]
    fn alt_letter_opens_the_menu_bar_menu() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.show_menu_bar = true;
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+F".into())));
        let file = app.ribbon.menu_set.menus().iter().position(|menu| {
            crate::ui::menu_bar::shown_title(&menu.title) == "File"
        });
        assert_eq!(app.menus.menu_bar_open, Some((file.expect("File"), 1)));
        // The next ask is a new one, also for the same menu.
        let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ALT+F".into())));
        assert_eq!(app.menus.menu_bar_open.map(|(_, seq)| seq), Some(2));
    }

    #[test]
    fn the_idle_shortcut_menu_has_letters() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let menu = app.current_context_menu();
        let items = menu.rows.iter().filter_map(|row| match row {
            MenuRow::Item(item) => Some(item),
            _ => None,
        });
        for item in items {
            assert!(item.mnemonic.is_some(), "{}", item.label);
        }
    }
}

/// Copy, scale and viewport command coverage.
#[cfg(test)]
mod copy_and_viewport_commands;

#[cfg(test)]
mod polar_array_height_tests;

#[cfg(test)]
mod drawn_height_tests;

#[cfg(test)]
mod array_zoom_extents_tests {
    use crate::app::OpenCADStudio;
    use crate::scene::assoc_array::AssocArraySpec;

    /// Zoom extents (ZOOM E, a double click of the middle button) frames
    /// every item of an associative array of a rectangle, not only the first:
    /// the items after the first render as stubs of one prototype, and those
    /// must count like the wires they stand for.
    #[test]
    fn zoom_extents_frames_every_item_of_a_rectangle_array() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let reply = app.automation_op(r#"{"op":"run","cmd":"RECTANG 0,0 10,5"}"#);
        assert_eq!(reply["status"], "completed", "{reply}");
        let i = app.active_tab;
        let rectangle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .last()
            .map(|entity| entity.common().handle)
            .unwrap();
        app.handle_assoc_array(
            vec![rectangle],
            AssocArraySpec::Rectangular {
                levels: 1,
                level_spacing: 1.0,
                columns: 4,
                rows: 4,
                column_spacing: 20.0,
                row_spacing: 30.0,
            },
            None,
        );

        app.tabs[i].scene.fit_all();
        let (min, max) = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .fitted_model_bounds()
            .expect("zoom extents fitted the drawing");
        assert!(min.abs_diff_eq(glam::DVec3::ZERO, 1e-9), "min {min:?}");
        assert!(
            max.abs_diff_eq(glam::DVec3::new(70.0, 95.0, 0.0), 1e-9),
            "max {max:?}, want the last item's far corner (70, 95)"
        );
    }
}

#[cfg(test)]
mod array_and_viewport_options;
#[cfg(test)]
mod insert_and_dimstyle_commands;
/// Per-viewport layer overrides and style commands.
#[cfg(test)]
mod layer_and_style_commands;

/// XREF and sheet-set command coverage.
#[cfg(test)]
mod xref_and_sheet_set_tests;

#[cfg(test)]
mod selection_and_attribute_sync_tests;
mod spline_fit_profile_tests;

#[cfg(test)]
mod block_link_tests;

#[cfg(test)]
mod text_mask_tests {
    use crate::app::OpenCADStudio;

    /// A mask is a wipeout around the text, so it must turn with the text.
    /// The old bounds were the axis-aligned box of the rotated glyph wires,
    /// and the rectangle built from it covered far more than the text did —
    /// on a 45-degree label it hid a large square of the drawing around it.
    #[test]
    fn a_rotated_text_gets_a_mask_that_turns_with_it() {
        use document::entities::Text;
        use document::types::Vector3;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut text = Text::with_value("MASK", Vector3::new(20.0, 20.0, 0.0));
        text.height = 2.0;
        text.rotation = std::f64::consts::FRAC_PI_4;
        let handle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Text(Box::new(text)));
        app.tabs[i].scene.select_entities(&[handle]);

        let _ = app.run_command_line("TEXTMASK");
        let _ = app.feed_active_cmd("");

        let wipeout = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Wipeout(wipeout) => Some(wipeout.clone()),
                _ => None,
            })
            .expect("the text is masked");
        assert_ne!(
            wipeout.clip_type,
            document::entities::WipeoutClipType::Rectangular,
            "a rotated text needs a turned polygon, not an axis-aligned box"
        );
        let corners = wipeout.world_boundary_vertices();
        assert_eq!(corners.len(), 4);
        // The first edge follows the text's 45-degree rotation.
        let (dx, dy) = (corners[1].x - corners[0].x, corners[1].y - corners[0].y);
        assert!(
            dx.abs() > 0.2 && dy.abs() > 0.2,
            "the mask edge must not stay on an axis: {dx}, {dy}"
        );
        assert!(
            (dx.abs() - dy.abs()).abs() < 1e-6,
            "the mask edge turns 45 degrees: {dx}, {dy}"
        );
    }
}

#[cfg(test)]
mod change_properties_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::{Color, Vector3};

    fn color_of(app: &OpenCADStudio, handle: document::Handle) -> Color {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(handle)
            .expect("the object stays")
            .common()
            .color
    }

    /// CHPROP's prompt offers "name / 1-255 / ByLayer", but its parser read
    /// the value as a bare index, so every named colour and ByLayer itself was
    /// rejected as invalid. The objects kept their old colour.
    #[test]
    fn chprop_color_accepts_the_names_and_bylayer_its_prompt_offers() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)),
        ));
        app.tabs[i].scene.select_entities(&[line]);

        let _ = app.run_command_line("CHPROP COLOR GREEN");
        assert_eq!(color_of(&app, line), Color::Index(3), "a named colour");

        let _ = app.run_command_line("CHPROP COLOR BYLAYER");
        assert_eq!(color_of(&app, line), Color::ByLayer, "ByLayer itself");

        let _ = app.run_command_line("CHPROP COLOR CHARTREUSE");
        assert_eq!(
            color_of(&app, line),
            Color::ByLayer,
            "an unknown colour leaves the object alone"
        );
    }
}

#[cfg(test)]
mod table_style_tests {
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
}

#[cfg(test)]
mod layer_command_tests {
    use crate::app::OpenCADStudio;
    use document::types::Color;

    fn layer_color(app: &OpenCADStudio, name: &str) -> Color {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get(name)
            .map(|layer| layer.color)
            .expect("the layer exists")
    }

    /// The layer manager's colour prompt accepts a name as readily as an ACI
    /// index, and the layer may come before or after the colour. The plain
    /// LAYER command used to take a number only, in name-first order, so
    /// `LAYER COLOR WALLS RED` and `LAYER COLOR 3 WALLS` both failed.
    #[test]
    fn layer_color_takes_the_names_and_either_order() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("LAYER NEW WALLS");

        let _ = app.run_command_line("LAYER COLOR WALLS RED");
        assert_eq!(layer_color(&app, "WALLS"), Color::Index(1));

        let _ = app.run_command_line("LAYER COLOR 3 WALLS");
        assert_eq!(layer_color(&app, "WALLS"), Color::Index(3));

        let _ = app.run_command_line("LAYER COLOR WALLS CHARTREUSE");
        assert_eq!(
            layer_color(&app, "WALLS"),
            Color::Index(3),
            "an unknown colour leaves the layer alone"
        );
    }
}

#[cfg(test)]
mod layer_tool_tests {
    use crate::app::OpenCADStudio;
    use crate::command::StepInput;
    use document::entities::Line;
    use document::types::Vector3;

    fn draw_on(app: &mut OpenCADStudio, layer: &str, x: f64) -> document::Handle {
        let mut line = Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x, 10.0, 0.0),
        );
        line.common.layer = layer.to_string();
        app.tabs[app.active_tab]
            .scene
            .add_entity(document::EntityType::Line(line))
    }

    fn layer(app: &OpenCADStudio, name: &str) -> document::tables::Layer {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .layers
            .get(name)
            .cloned()
            .expect("the layer exists")
    }

    #[test]
    fn layoff_instant_closes_each_layer_and_keeps_picking() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("-LAYER NEW WALLS");
        let _ = app.run_command_line("-LAYER NEW DIMS");
        let walls = draw_on(&mut app, "WALLS", 0.0);
        let dims = draw_on(&mut app, "DIMS", 5.0);
        let i = app.active_tab;

        let _ = app.run_command_line("LAYOFF");
        assert!(!app.prefs.layoff_instant);
        let _ = app.feed_command(StepInput::Text("MODE".to_string()));
        let _ = app.feed_command(StepInput::Text("INSTANT".to_string()));
        assert!(app.prefs.layoff_instant);
        assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());

        let _ = app.feed_command(StepInput::EntityPick(walls, glam::DVec3::ZERO));
        assert!(layer(&app, "WALLS").flags.off);
        assert!(!layer(&app, "DIMS").flags.off);
        let _ = app.feed_command(StepInput::EntityPick(walls, glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::EntityPick(dims, glam::DVec3::ZERO));
        assert!(layer(&app, "DIMS").flags.off);
        assert!(app.tabs[i].active_cmd.is_some());

        let _ = app.feed_command(StepInput::Text("U".to_string()));
        assert!(layer(&app, "WALLS").flags.off);
        assert!(!layer(&app, "DIMS").flags.off);
        let _ = app.feed_command(StepInput::EntityPick(dims, glam::DVec3::ZERO));
        assert!(layer(&app, "DIMS").flags.off);
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].active_cmd.is_none());

        let _ = app.run_command_line("LAYOFF");
        assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());
        let _ = app.feed_command(StepInput::Text("MODE".to_string()));
        let _ = app.feed_command(StepInput::Text("BATCH".to_string()));
        assert!(!app.prefs.layoff_instant);
        assert!(app.tabs[i].active_cmd.as_ref().unwrap().selection_gathering().is_some());
        let _ = app.feed_command(StepInput::Escape);
        let _ = app.run_command_line("-LAYER ON WALLS");
        let _ = app.run_command_line("-LAYER ON DIMS");
        let _ = app.run_command_line("LAYOFF");
        let _ = app.feed_command(StepInput::SelectionComplete(vec![walls, dims]));
        assert!(!layer(&app, "WALLS").flags.off);
        assert!(!layer(&app, "DIMS").flags.off);
        let _ = app.feed_command(StepInput::Enter);
        assert!(layer(&app, "WALLS").flags.off);
        assert!(layer(&app, "DIMS").flags.off);
    }

    /// The M the Mode button marks opens the mode question at both pick
    /// prompts, typed on the command line or fed as a token.
    #[test]
    fn layoff_m_opens_the_mode_question() {
        use crate::ui::command_line::CommandLineMsg;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for instant in [false, true] {
            app.prefs.layoff_instant = instant;
            for word in ["M", "m", "_M", "MODE"] {
                for typed in [true, false] {
                    let _ = app.run_command_line("LAYOFF");
                    if typed {
                        app.command_line.input = word.to_string();
                        let _ =
                            app.update(crate::app::Message::CommandLine(CommandLineMsg::Submit));
                    } else {
                        let _ = app.feed_active_cmd(word);
                    }
                    assert_eq!(
                        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
                        Some("LAYOFF MODE"),
                        "{word}, instant {instant}, typed {typed}"
                    );
                    let _ = app.feed_command(StepInput::Escape);
                }
            }
        }
    }

    /// With the listing drawn as buttons the prompt still asks a question and
    /// names the current mode, which Enter keeps.
    #[test]
    fn layoff_mode_prompt_asks_and_names_the_current_mode() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for (instant, shown) in [
            (false, "LAYOFF Choose when layers turn off, or a setting <Batch>:"),
            (true, "LAYOFF Choose when layers turn off, or a setting <Instant>:"),
        ] {
            app.prefs.layoff_instant = instant;
            let _ = app.run_command_line("LAYOFF");
            let _ = app.feed_command(StepInput::Text("MODE".to_string()));
            let command = app.tabs[i].active_cmd.as_ref().unwrap();
            assert_eq!(
                crate::ui::command_line::strip_option_listing(
                    &command.prompt(),
                    &command.options()
                ),
                shown
            );
            let _ = app.feed_command(StepInput::Enter);
            assert_eq!(app.prefs.layoff_instant, instant);
            let _ = app.feed_command(StepInput::Escape);
        }
    }

    /// LAYOFF and LAYFRZ pick the layers of the selection. The current layer
    /// cannot be frozen, as `-LAYER FREEZE` refuses it; it can be turned off,
    /// as `-LAYER OFF` and the layer manager allow, with a warning.
    #[test]
    fn layer_tools_freeze_spares_the_current_layer_off_does_not() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("-LAYER NEW WALLS");
        let _ = app.run_command_line("-LAYER NEW DIMS");
        let _ = app.run_command_line("-LAYER SET WALLS");
        let current = draw_on(&mut app, "WALLS", 0.0);
        let other = draw_on(&mut app, "DIMS", 5.0);
        let i = app.active_tab;

        app.tabs[i].scene.select_entities(&[current, other]);
        let _ = app.run_command_line("LAYFRZ");
        assert!(
            !layer(&app, "WALLS").flags.frozen,
            "the current layer must stay thawed"
        );
        assert!(
            layer(&app, "DIMS").flags.frozen,
            "the picked layer still freezes"
        );

        let _ = app.run_command_line("-LAYER THAW DIMS");
        app.tabs[i].scene.select_entities(&[current, other]);
        let _ = app.run_command_line("LAYOFF");
        assert!(
            layer(&app, "WALLS").flags.off,
            "the current layer turns off too"
        );
        assert!(layer(&app, "DIMS").flags.off, "the picked layer still turns off");

        // The one-at-a-time pick path turns it off the same way.
        let _ = app.run_command_line("-LAYER ON WALLS");
        app.set_layer_on_from_command(i, "WALLS", false);
        assert!(
            layer(&app, "WALLS").flags.off,
            "a pick on the current layer turns it off"
        );
    }
}

#[cfg(test)]
mod attedit_one_at_a_time_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;

    fn two_typed_references() -> (OpenCADStudio, document::Handle, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut make = |name: &str, value: &str| {
            let mut insert = Insert::new(name, Vector3::ZERO);
            insert
                .attributes
                .push(AttributeEntity::new("NUMBER".into(), value.into()));
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Insert(Box::new(insert)))
        };
        let alpha = make("ALPHA", "111");
        let beta = make("BETA", "222");
        (app, alpha, beta)
    }

    /// The one-at-a-time branch still asks for the block, tag and value
    /// specifications, so it must edit the reference those specs name —
    /// not fall back to a bare `ATTEDIT` that re-asks for a pick despite
    /// the selection and the specs.
    #[test]
    fn attedit_one_at_a_time_opens_the_editor_on_the_specified_reference() {
        let (mut app, alpha, beta) = two_typed_references();
        let i = app.active_tab;
        app.tabs[i].scene.select_entities(&[alpha, beta]);

        let _ = app.run_command_line("-ATTEDIT");
        let _ = app.feed_script_line("Y");
        let _ = app.feed_script_line("BETA");
        let _ = app.feed_script_line("");
        let _ = app.feed_script_line("");

        assert_eq!(
            app.attribute_editor.attr_editor_handle,
            Some(beta),
            "the editor must open on the reference the block name specification names"
        );
        assert_eq!(app.attribute_editor.attr_editor_rows.len(), 1);
    }
}

#[cfg(test)]
mod viewport_annotation_sync_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Viewport;
    use document::EntityType;

    /// The status pill's sync action re-links the viewport it describes to
    /// its annotation scale, from the headless dispatch path. A clean round
    /// trip: the viewport has the scale stored, the stored link is cleared,
    /// and the sync message re-establishes it.
    #[test]
    fn the_sync_action_relinks_a_viewport_to_its_scale() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let handle = {
            let i = app.active_tab;
            let scene = &mut app.tabs[i].scene;
            scene.add_layout("P1").unwrap();
            scene.session.current_layout = "P1".to_string();
            let mut viewport = Viewport::new();
            viewport.width = 200.0;
            viewport.height = 100.0;
            let handle = scene
                .session.document
                .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "P1")
                .unwrap();
            assert!(scene.add_scale("1:100", 1.0, 100.0));
            assert!(scene.set_viewport_scale_named_for(handle, "1:100").is_some());
            // Clear the link the render paths see, as a drawing from an
            // older file or a bad reference would carry.
            scene
                .session.document
                .set_viewport_annotation_scale(handle, document::Handle::NULL);
            assert_eq!(
                scene.session.document.viewport_annotation_scale(handle),
                Some(document::Handle::NULL)
            );
            handle
        };

        let _ = app.update(crate::app::Message::Viewport(crate::ui::messages::ViewportMsg::SyncViewportAnnotationScale));

        let scene = &mut app.tabs[app.active_tab].scene;
        let stored = scene.session.document.viewport_annotation_scale(handle);
        let named = scene
            .scale_handle_ensuring("1:100")
            .expect("the 1:100 scale exists");
        assert_eq!(
            stored,
            Some(named),
            "the sync action links the viewport the pill describes"
        );
    }
}



#[cfg(test)]
mod data_extraction_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    /// `-DATAEXTRACTION <settings> <point>` runs a saved extraction end to
    /// end: the external file the wizard offers is written with the rows,
    /// and the extraction table lands at the point. This pins the whole
    /// path an automated run needs — no point of it stops at a prompt
    /// nobody can answer headlessly.
    #[test]
    fn a_saved_extraction_writes_the_file_and_places_the_table() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("-LAYER NEW WALLS");
        let mut line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        line.common.layer = "WALLS".to_string();
        app.tabs[i].scene.add_entity(document::EntityType::Line(line));

        let dir = tempfile::tempdir().expect("a temporary extraction directory");
        let folder = dir.path().to_path_buf();
        let ext = folder.join("lines.csv");
        let settings_path = folder.join("lines.dxex");
        let settings = serde_json::json!({
            "version": 1,
            "source": "currentDrawing",
            "includeCurrent": true,
            "includeSubfolders": false,
            "objectTypes": ["Line"],
            "properties": ["Layer"],
            "combineIdentical": false,
            "showCount": true,
            "showName": true,
            "outputTable": true,
            "outputFile": true,
            "outputPath": ext.display().to_string(),
            "tableTitle": "LINES",
            "propertyHeaders": true,
            "inUseOnly": false,
            "blocksOnly": false,
            "attributedBlocksOnly": false,
            "displayAllTypes": true,
            "hiddenCategories": [],
        });
        std::fs::write(&settings_path, settings.to_string()).expect("the settings file");

        let settings_text = settings_path.display().to_string().replace('\\', "/");
        let line = format!("-DATAEXTRACTION {settings_text} 0,0");
        let _ = app.run_command_line(&line);

        let written = std::fs::read_to_string(&ext).expect("the extraction file was written");
        assert!(
            written.to_uppercase().contains("WALLS"),
            "the file names the layer: {written}"
        );
        let tables: Vec<document::entities::Table> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Table(table) => Some((**table).clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 1, "one extraction table was placed");
        assert_eq!(
            tables[0].cell_text(0, 0).map(|text| text.to_string()).as_deref(),
            Some("LINES"),
        );
    }
}

#[cfg(test)]
mod attsync_order_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};
    use document::EntityType;
    use document::types::Vector3;

    fn redefine(app: &mut OpenCADStudio, name: &str, attributes: &[(&str, &str)]) {
        let definition = |tag: &str, index: usize| {
            EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, 2.0 + index as f64 * 3.0, 0.0),
                height: 1.0,
                ..AttributeDefinition::new(tag.into(), format!("{tag} prompt"), String::new())
            }))
        };
        app.tabs[app.active_tab].scene.define_block_raw(
            name,
            Vector3::ZERO,
            attributes
                .iter()
                .enumerate()
                .map(|(index, (tag, _))| definition(tag, index))
                .collect(),
        );
    }

    fn placed(app: &mut OpenCADStudio, name: &str, values: &[(&str, &str)]) -> document::Handle {
        let mut insert = Insert::new(name, Vector3::new(100.0, 100.0, 0.0));
        for (tag, value) in values {
            insert
                .attributes
                .push(AttributeEntity::new(tag.to_string(), value.to_string()));
        }
        app.tabs[app.active_tab]
            .scene
            .add_entity(EntityType::Insert(Box::new(insert)))
    }

    #[test]
    fn attsync_reorders_the_reference_to_follow_the_definition() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        redefine(&mut app, "PANEL", &[("ALPHA", "a"), ("BRAVO", "b")]);
        let reference = placed(&mut app, "PANEL", &[("ALPHA", "first"), ("BRAVO", "second")]);
        app.tabs[i]
            .scene
            .redefine_block_raw(
                "PANEL",
                Vector3::ZERO,
                vec![
                    EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                        insertion_point: Vector3::new(2.0, 5.0, 0.0),
                        height: 1.0,
                        ..AttributeDefinition::new("BRAVO".into(), "b".into(), String::new())
                    })),
                    EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                        insertion_point: Vector3::new(2.0, 2.0, 0.0),
                        height: 1.0,
                        ..AttributeDefinition::new("ALPHA".into(), "a".into(), String::new())
                    })),
                ],
            )
            .expect("the definition takes the reordered tags");

        let _ = app.run_command_line("ATTSYNC PANEL");

        let document = &app.tabs[i].scene.session.document;
        let EntityType::Insert(insert) = document.get_entity(reference).expect("reference")
        else {
            panic!("not an insert");
        };
        let pairs: Vec<(String, String)> = insert
            .attributes
            .iter()
            .map(|attribute| (attribute.tag.clone(), attribute.get_value().to_string()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("BRAVO".into(), "second".into()),
                ("ALPHA".into(), "first".into())
            ],
            "the reference follows the definition's order, by tag"
        );
    }
}

#[cfg(test)]
mod battman_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};
    use document::EntityType;
    use document::types::Vector3;

    /// BATTMAN asks the picked reference's block for its definitions and
    /// writes the edited list back to the block, tag-for-tag, values kept.
    /// The reference an editing session renames keeps the value it held.
    #[test]
    fn battman_applies_the_edited_definition_to_its_references() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, 2.0, 0.0),
                height: 1.0,
                ..AttributeDefinition::new("TAGGED".into(), "Tag".into(), String::new())
            }))],
        );
        let mut insert = Insert::new("PANEL", Vector3::new(100.0, 100.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TAGGED".into(), "kept".into()));
        let reference = app.tabs[i]
            .scene
            .add_entity(EntityType::Insert(Box::new(insert)));

        app.tabs[i].scene.select_entities(&[reference]);
        let _ = app.dispatch_command("BATTMAN");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::AttMan),
            "BATTMAN opens on the picked reference's block"
        );

        let _ = app.update(crate::app::Message::AttMan(
            crate::ui::window::attman_dialog::AttManMsg::Tag("RENAMED".to_string()),
        ));
        let _ = app.update(crate::app::Message::AttMan(
            crate::ui::window::attman_dialog::AttManMsg::Apply,
        ));

        let document = &app.tabs[i].scene.session.document;
        let EntityType::Insert(insert) = document.get_entity(reference).expect("reference")
        else {
            panic!("not an insert");
        };
        let tags: Vec<String> = insert.attributes.iter().map(|a| a.tag.clone()).collect();
        assert_eq!(tags, vec!["RENAMED".to_string()]);
        let values: Vec<String> = insert
            .attributes
            .iter()
            .map(|a| a.get_value().to_string())
            .collect();
        assert_eq!(values, vec!["kept".to_string()]);
    }
}



#[cfg(test)]
mod hatch_panel_edit_tests {
    use crate::app::OpenCADStudio;
    use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
    use document::entities::{BoundaryEdge, Hatch, PolylineEdge};
    use document::types::{Color, Vector2};

    fn app_base_settings(fill: HatchFill) -> HatchSettings {
        HatchSettings {
            fill,
            angle_deg: 0.0,
            scale: 1.0,
            origin: [0.0, 0.0],
            method: 0,
            islands: document::entities::HatchStyleType::Normal,
            associative: true,
            separate: false,
            keep_boundaries: false,
            gap_tolerance: 0.0,
            color: None,
            background: None,
            layer: None,
            transparency: None,
            gradient_colors: [Color::Index(5), Color::Index(1)],
            draw_order: 0,
            annotative: false,
        }
    }

    /// The Hatch panel is one of the paths that writes onto the entity. The
    /// prebuilt fill model has to follow, like every other editing path; a
    /// stale cache would keep showing the old pattern after OK.
    #[test]
    fn the_panel_edit_rebuilds_the_cached_fill_model() {
        use document::entities::BoundaryPath as BoundaryPathType;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        let mut path = BoundaryPathType::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
                .into_iter()
                .map(|p| Vector2::new(p[0], p[1]))
                .collect(),
            true,
        )));
        hatch.paths.push(path);
        let handle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Hatch(Box::new(hatch)));
        app.tabs[i].scene.refresh_fill_model(handle);
        assert_eq!(
            app.tabs[i].scene.models.hatches.get(&handle).map(|m| m.name.clone()),
            Some("SOLID".to_string())
        );

        let before = app_base_settings(HatchFill::Solid);
        let after = app_base_settings(HatchFill::Pattern("ANSI31".to_string()));
        app.apply_hatch_panel_edit(handle, &before, &after);

        let model = app.tabs[i]
            .scene
            .models.hatches
            .get(&handle)
            .expect("the fill model was rebuilt");
        assert_eq!(model.name, "ANSI31");
    }
}

#[cfg(test)]
mod group_roundtrip_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn scratch_path(tag: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("ocs-groups-{tag}.dwg"));
        (dir, path)
    }

    /// Groups are document objects with real records: they must survive the
    /// round trip through the file, with their membership, the same as every
    /// other object. The mission this pins claimed they were missing.
    #[test]
    fn a_group_survives_a_save_and_reload() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let a = app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            )),
        );
        let b = app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(0.0, 5.0, 0.0),
                Vector3::new(10.0, 5.0, 0.0),
            )),
        );
        let i = app.active_tab;
        app.tabs[i].scene.create_group("FRAME".to_string(), vec![a, b]);
        let (_scratch_dir, path) = scratch_path("roundtrip");
        let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{}"}}"#, path.display().to_string().replace('\\', "/")));
        assert_eq!(saved["ok"], true, "the save reported success: {saved}");
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{}"}}"#, path.display().to_string().replace('\\', "/")));
        assert_eq!(opened["ok"], true, "the open reported success: {opened}");

        let groups: Vec<String> = app.tabs[app.active_tab]
            .scene
            .session.groups()
            .map(|group| group.name.clone())
            .collect();
        assert_eq!(groups, vec!["FRAME".to_string()]);
        let _ = std::fs::remove_file(&path);
    }
}



#[cfg(test)]
mod copy_draw_order_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn sort_entries(app: &OpenCADStudio) -> std::collections::HashMap<u64, u64> {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .objects
            .values()
            .filter_map(|obj| match obj {
                document::objects::ObjectType::SortEntitiesTable(t) => Some(t),
                _ => None,
            })
            .flat_map(|t| t.entries().map(|e| (e.entity_handle.value(), e.sort_handle.value())))
            .collect()
    }

    fn fresh_line(app: &mut OpenCADStudio, x: f64) -> document::Handle {
        app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(x, 0.0, 0.0),
                Vector3::new(x, 10.0, 0.0),
            )),
        )
    }

    /// When several overlapping objects are copied, the copies must keep
    /// the original objects' drawing order: whatever was behind stays
    /// behind, whatever was in front stays in front.
    #[test]
    fn copying_multiple_overlapping_objects_preserves_their_order() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let a = fresh_line(&mut app, 0.0);
        let b = fresh_line(&mut app, 5.0);
        let c = fresh_line(&mut app, 10.0);
        let i = app.active_tab;

        // Reverse the automatic handle order: send B behind A, keep C where it is.
        app.tabs[i].scene.select_entities(&[b]);
        let _ = app.run_command_line("DRAWORDER BACK");

        eprintln!("before copy table: {:?}", sort_entries(&app));

        app.tabs[i].scene.select_entities(&[a, b, c]);
        let _ = app.run_command_line("COPY");
        let _ = app.feed_script_line("0,0");
        let _ = app.feed_script_line("100,0");
        let _ = app.feed_script_line("");

        let entries = sort_entries(&app);
        eprintln!("after copy table:  {:?}", entries);
        let eff = |h: document::Handle| {
            entries
                .get(&h.value())
                .copied()
                .unwrap_or(h.value())
        };
        let line_starts: Vec<(document::Handle, f64)> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Line(l) => Some((e.common().handle, l.start.x)),
                _ => None,
            })
            .collect();
        let by_x = |x: f64| {
            line_starts
                .iter()
                .find(|(_, start)| (start - x).abs() < 1e-9)
                .map(|(h, _)| *h)
                .expect("a line at that offset")
        };
        // The right-most copies correspond to the five source positions.
        let copy_of = |source: document::Handle| {
            let x = line_starts.iter().find(|(h, _)| *h == source).map(|(_, x)| *x).unwrap();
            by_x(x + 100.0)
        };
        let cp_a = copy_of(a);
        let cp_b = copy_of(b);
        let cp_c = copy_of(c);
        eprintln!(
            "source effs: a={} b={} c={}  copies: a={} b={} c={}",
            eff(a), eff(b), eff(c), eff(cp_a), eff(cp_b), eff(cp_c)
        );
        // The source order itself: B behind A behind C.
        assert!(eff(b) < eff(a), "B stays behind A");
        assert!(eff(a) < eff(c), "A stays behind C");
        // And the copies replicate it.
        assert!(eff(cp_b) < eff(cp_a), "the copy of B must stay behind the copy of A");
        assert!(eff(cp_a) < eff(cp_c), "the copy of A must stay behind the copy of C");
    }
}

#[cfg(test)]
mod dimension_query_tests {
    use crate::app::OpenCADStudio;

    /// The automation query answers for a dimension like it does for the
    /// other entity families: the measured value and the style it was
    /// drawn with, so a caller can read a drawing's dimensions without
    /// opening each entity record.
    #[test]
    fn a_dimension_query_reports_its_measurement_and_style() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");

        let r = app.automation_op(
            r#"{"op":"query","type":"DIMENSION","detail":"full","fields":["measurement","style"]}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        let entity = &r["entities"][0];
        let measurement = entity["measurement"]
            .as_f64()
            .expect("measurement is numeric");
        assert!((measurement - 10.0).abs() < 1e-6, "measurement: {measurement}");
        assert_eq!(entity["style"], "ISO-25", "the drawing's current style");
    }
}

#[cfg(test)]
mod dim_baseline_chain_tests {
    use crate::app::OpenCADStudio;

    /// DIMBASELINE takes the last dimension as its base and grows the
    /// series from the first extension line origin: a typed origin
    /// produces one more dimension of the same style, measured from the
    /// base's first origin, spaced by DIMDLI.
    #[test]
    fn dimbaseline_continues_the_series_from_the_last_dimension() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let _ = app.run_command_line("DIMBASELINE");
        let _ = app.feed_script_line("15,3");
        let _ = app.feed_script_line("");

        let dims: Vec<_> = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => Some(dimension.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 2, "one base dimension and one baseline dimension");
        let measured: Vec<f64> = dims.iter().map(|d| d.measurement()).collect();
        assert!(
            measured
                .iter()
                .any(|m| (*m - 10.0).abs() < 1e-6),
            "the base measures 10: {measured:?}"
        );
        assert!(
            measured
                .iter()
                .any(|m| (*m - 15.0).abs() < 1e-6),
            "the baseline dimension measures from the shared first origin to the typed one: {measured:?}"
        );
    }
}

#[cfg(test)]
mod dim_continue_chain_tests {
    use crate::app::OpenCADStudio;

    /// DIMCONTINUE chains from the last dimension: each typed origin
    /// starts where the previous dimension ended, so a series of
    /// endpoints measures as a running chain.
    #[test]
    fn dimcontinue_chains_from_the_last_dimension_end() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let _ = app.run_command_line("DIMCONTINUE");
        let _ = app.feed_script_line("18,0");
        let _ = app.feed_script_line("");

        let dims: Vec<_> = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => Some(dimension.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 2, "one base dimension and one continued dimension");
        let measured: Vec<f64> = dims.iter().map(|d| d.measurement()).collect();
        assert!(
            measured
                .iter()
                .any(|m| (*m - 10.0).abs() < 1e-6),
            "the base measures 10: {measured:?}"
        );
        assert!(
            measured
                .iter()
                .any(|m| (*m - 8.0).abs() < 1e-6),
            "the continued dimension runs from the base's end to the typed origin: {measured:?}"
        );
    }
}

#[cfg(test)]
mod dim_inspect_window_tests {
    use crate::app::OpenCADStudio;
    use crate::ui::window::dim_inspect_dialog::DimInspectMsg;
    use crate::app::Message;

    /// The inspection window stamps the dimensions it opened on: the
    /// shape, label and rate ride the dimension's extension data, in one
    /// undo step, and the same read answers the window when it opens
    /// again on an already inspected dimension.
    #[test]
    fn the_inspection_window_stamps_the_selected_dimension() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("DIMLINEAR 0,0 10,0 5,2");
        let i = app.active_tab;
        let dim = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Dimension(_) => Some(entity.common().handle),
                _ => None,
            })
            .expect("the dimension was placed");
        app.tabs[i].scene.select_entities(&[dim]);

        let _ = app.run_command_line("DIMINSPECT");

        assert!(
            app.dialogs.dim_inspect_dialog.is_some(),
            "the window opened on the selected dimension"
        );

        let _ = app.update(Message::DimInspect(DimInspectMsg::LabelOn(true)));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Label("QCS".into())));
        let _ = app.update(Message::DimInspect(DimInspectMsg::RateOn(true)));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Rate("100%".into())));
        let _ = app.update(Message::DimInspect(DimInspectMsg::Ok));

        let entity = app.tabs[i]
            .scene
            .session.document
            .get_entity(dim)
            .expect("the dimension survived");
        let inspection = crate::entities::dim_inspect::read(&entity.common().extended_data)
            .expect("the inspection was written");
        assert_eq!(inspection.label.as_deref(), Some("QCS"));
        assert_eq!(inspection.rate.as_deref(), Some("100%"));
        assert!(app.dialogs.dim_inspect_dialog.is_none(), "the window closed on Ok");

        // The window reads its current values back from the dimension.
        app.tabs[i].scene.select_entities(&[dim]);
        let _ = app.run_command_line("DIMINSPECT");
        let state = app
            .dialogs.dim_inspect_dialog
            .as_ref()
            .expect("the window reopened");
        assert_eq!(state.label, "QCS", "the stored label is shown");
        assert!(state.any_inspected, "the dimension reports as inspected");
    }
}

#[cfg(test)]
mod join_command_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn fresh_line(app: &mut OpenCADStudio, x1: f64, x2: f64) -> document::Handle {
        app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(x1, 0.0, 0.0),
                Vector3::new(x2, 0.0, 0.0),
            )),
        )
    }

    /// Pickfirst JOIN: two collinear lines selected together merge into
    /// the one line that spans both, and the consumed piece is erased.
    #[test]
    fn join_merges_collinear_lines_selected_together() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = fresh_line(&mut app, 0.0, 10.0);
        let second = fresh_line(&mut app, 10.0, 18.0);
        app.tabs[i].scene.select_entities(&[first, second]);

        let _ = app.run_command_line("JOIN");

        let lines: Vec<_> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "two collinear lines joined into one: {lines:?}");
        let line = &lines[0];
        let xs = [line.start.x, line.end.x];
        assert_eq!(xs.iter().cloned().reduce(f64::min), Some(0.0), "{line:?}");
        assert_eq!(xs.iter().cloned().reduce(f64::max), Some(18.0), "{line:?}");
    }
}

#[cfg(test)]
mod array_surface_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn out(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    /// ARRAYRECT on the pickfirst selection runs to its associative
    /// array from the command line: typed row and column counts and
    /// spacings produce the array entity, and the source geometry is
    /// consumed by it.
    #[test]
    fn arrayrect_builds_the_associative_array_from_the_preselection() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
        );
        app.tabs[i].scene.select_entities(&[line]);

        let _ = app.run_command_line("ARRAYRECT");
        let _ = app.feed_script_line("3");
        let _ = app.feed_script_line("2");
        let _ = app.feed_script_line("10");
        let _ = app.feed_script_line("5");

        assert!(
            out(&app).contains("associative array created"),
            "the command reports the array: {}",
            out(&app)
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(line).is_none(),
            "the source line is consumed by the array"
        );
        let inserts = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
            .count();
        assert!(inserts >= 1, "the array item entity exists");
    }
}

#[cfg(test)]
mod scale_rotate_copy_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Line;
    use document::types::Vector3;

    fn fresh_line(app: &mut OpenCADStudio, x: f64) -> document::Handle {
        app.tabs[app.active_tab].scene.add_entity(
            document::EntityType::Line(Line::from_points(
                Vector3::new(x, 0.0, 0.0),
                Vector3::new(x + 10.0, 0.0, 0.0),
            )),
        )
    }

    /// SCALE's Copy option scales a duplicate about the base point and
    /// leaves the source untouched; the factor prompt stays on offer so
    /// the value follows the keyword.
    #[test]
    fn scale_copy_keeps_the_source_and_places_the_scaled_duplicate() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let source = fresh_line(&mut app, 0.0);
        app.tabs[i].scene.select_entities(&[source]);

        let _ = app.run_command_line("SCALE");
        let _ = app.feed_script_line("0,0");
        let _ = app.feed_script_line("C");
        let _ = app.feed_script_line("2");

        let lengths: Vec<f64> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => {
                    Some((line.end - line.start).length())
                }
                _ => None,
            })
            .collect();
        assert_eq!(lengths.len(), 2, "the source and its copy: {lengths:?}");
        assert!(
            lengths.iter().any(|l| (*l - 10.0).abs() < 1e-9),
            "the source keeps its length: {lengths:?}"
        );
        assert!(
            lengths.iter().any(|l| (*l - 20.0).abs() < 1e-9),
            "the copy is scaled: {lengths:?}"
        );
    }

    /// ROTATE's Copy option rotates a duplicate about the base point and
    /// leaves the source at its original angle.
    #[test]
    fn rotate_copy_keeps_the_source_and_places_the_rotated_duplicate() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let source = fresh_line(&mut app, 0.0);
        app.tabs[i].scene.select_entities(&[source]);

        let _ = app.run_command_line("ROTATE");
        let _ = app.feed_script_line("0,0");
        let _ = app.feed_script_line("C");
        let _ = app.feed_script_line("90");

        let horizontal = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.clone()),
                _ => None,
            })
            .filter(|line| (line.end.y - line.start.y).abs() < 1e-9)
            .count();
        let vertical = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => Some(line.clone()),
                _ => None,
            })
            .filter(|line| (line.end.x - line.start.x).abs() < 1e-9)
            .count();
        assert_eq!(horizontal, 1, "the source keeps its angle");
        assert_eq!(vertical, 1, "the duplicate is rotated 90 degrees");
    }
}

#[cfg(test)]
mod attedit_editor_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{AttributeEntity, Insert};
    use document::types::Vector3;

    fn attributed_insert() -> (OpenCADStudio, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut insert = Insert::new("TITLEBLOCK", Vector3::new(0.0, 0.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TITLE".into(), "old".into()));
        let handle = app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert)));
        (app, handle)
    }

    /// Bare EATTEDIT opens the interactive attribute editor on the
    /// selected reference instead of ending silently: the editor's rows
    /// list the reference's attributes with their current values.
    #[test]
    fn eattedit_opens_the_editor_on_the_selected_reference() {
        let (mut app, handle) = attributed_insert();
        let i = app.active_tab;
        app.tabs[i].scene.select_entities(&[handle]);

        let _ = app.run_command_line("EATTEDIT");

        assert_eq!(
            app.attribute_editor.attr_editor_rows.len(),
            1,
            "the editor opened on the reference's one attribute"
        );
        assert_eq!(
            app.attribute_editor.attr_editor_rows[0].value,
            "old",
            "the row shows the attribute's current value"
        );
    }
}

#[cfg(test)]
mod count_mode_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Insert;
    use document::types::Vector3;

    fn out(app: &OpenCADStudio) -> String {
        app.command_line.history_plain_text().trim().to_string()
    }

    /// COUNT C (Count Selection) takes the preselection as its target:
    /// the count is announced, count mode is on with the picked blocks
    /// as its target, and the number answers COUNTNUMBER afterwards.
    #[test]
    fn count_selection_counts_the_preselected_inserts() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![document::EntityType::Circle(document::entities::Circle::new())],
        );
        let mut handles = Vec::new();
        for n in 0..3 {
            let insert = Insert::new("VALVE", Vector3::new(n as f64 * 30.0, 0.0, 0.0));
            handles.push(app.tabs[i].scene.add_entity(document::EntityType::Insert(Box::new(insert))));
        }
        app.tabs[i].scene.select_entities(&handles);

        let _ = app.run_command_line("COUNT C");

        assert!(out(&app).contains("3 found"), "the count announced: {}", out(&app));
        let mode = app.tabs[i].count.as_ref().expect("count mode is on");
        assert_eq!(mode.count(&app.tabs[i].scene.session.document), 3, "the mode counts the picked blocks");
    }
}

#[cfg(test)]
mod select_by_handle_tests {
    use crate::app::OpenCADStudio;
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    /// Selecting by explicit handles (hex, as `query` returns them) takes
    /// what was named: a line and a block reference named together both end
    /// up selected, and the selection survives the op, so a following
    /// command acts on both.
    #[test]
    fn select_by_handles_selects_every_named_entity() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)),
        ));
        let insert = app.tabs[i].scene.add_entity(document::EntityType::Insert(
            Box::new(Insert::new("VALVE", Vector3::new(30.0, 0.0, 0.0))),
        ));

        let r = app.automation_op(&format!(
            r#"{{"op":"select","handles":["{:X}","{:X}"]}}"#,
            line.value(),
            insert.value()
        ));

        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["selected"], 2, "both named entities are selected: {r}");
        let selected: Vec<document::Handle> = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        assert!(selected.contains(&line) && selected.contains(&insert), "{selected:?}");
    }
}


// The Block Definition dialog's whole flow is message-driven: BLOCK opens the
// band over the current selection, the typed fields update its state, and
// applying commits through the same CreateBlockWithOptions result as -BLOCK.
mod block_definition_dialog_tests {
    use crate::ui::window::block_definition::BlockDefMsg;
    use super::super::*;
    use crate::app::Message;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn block_def_apply_defines_the_block_and_consumes_the_preselected_objects() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0)),
        ));
        app.tabs[i].scene.select_entity(line, true);

        let _ = app.run_command_line("BLOCK");

        let state = app
            .block_dialogs.block_definition
            .as_ref()
            .expect("BLOCK opens the definition dialog");
        assert_eq!(
            state.selected_handles,
            vec![line],
            "the current selection carries into the dialog"
        );
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockDefinition)
        );

        let _ = app.update(Message::BlockDef(BlockDefMsg::Name("PANEL".into())));
        let _ = app.update(Message::BlockDef(BlockDefMsg::BaseX("2".into())));
        let _ = app.update(Message::BlockDef(BlockDefMsg::BaseY("3".into())));

        let _ = app.update(Message::BlockDef(BlockDefMsg::Apply));

        assert!(
            app.block_dialogs.block_definition.is_none(),
            "applying closes the dialog"
        );
        assert_eq!(app.active_modal, None);

        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PANEL")
            .expect("applying defines the named block");
        assert!(
            !record.entity_handles.is_empty(),
            "the definition holds the converted objects"
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(line).is_none(),
            "convert mode consumes the source objects"
        );

        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "PANEL" => Some(ins.clone()),
                _ => None,
            })
            .expect("convert mode leaves a reference where the objects were");
        assert_eq!(
            insert.insert_point,
            Vector3::new(2.0, 3.0, 0.0),
            "the reference sits at the picked base point"
        );
        assert!(
            app.tabs[i].scene.session.selection_set.selected.contains(&insert.common.handle),
            "the new reference is selected"
        );
    }
}


// -BLOCK from the command line: the name and base point steps run through
// the active command, and a preselection stands in for the select-objects
// step, so the block is defined in one pass.
mod dash_block_command_line_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::Line;
    use document::types::Vector3;
    use glam::DVec3;

    #[test]
    fn dash_block_defines_the_block_from_a_preselection_and_a_typed_base() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(document::EntityType::Line(
            Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0)),
        ));
        app.tabs[i].scene.select_entity(line, true);

        let _ = app.run_command_line("-BLOCK");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("-BLOCK stays active to ask its prompts");
        assert_eq!(command.name(), "-BLOCK");
        assert_eq!(command.prompt(), "Enter block name or [?]:");

        let _ = app.feed_command(StepInput::Text("GEAR".into()));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("the base point step follows the name")
                .prompt(),
            "Specify insertion base point or [Annotative/mOde]:"
        );
        let _ = app.feed_command(StepInput::Point(DVec3::new(2.0, 3.0, 0.0)));

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "the preselection completes the command"
        );
        assert!(app.command_line.last_error.is_none());

        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("GEAR")
            .expect("the command line defines the named block");
        assert!(
            !record.entity_handles.is_empty(),
            "the definition holds the preselected objects"
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(line).is_none(),
            "convert mode consumes the preselected objects"
        );
        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "GEAR" => Some(ins.clone()),
                _ => None,
            })
            .expect("convert mode leaves a reference where the objects were");
        assert_eq!(
            insert.insert_point,
            Vector3::new(2.0, 3.0, 0.0),
            "the reference sits at the typed base point"
        );
    }
}


// -INSERT takes its name and insertion point on one command line and places
// a reference of the named definition at that point.
mod dash_insert_placement_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{EntityType, Line};
    use document::types::Vector3;

    #[test]
    fn dash_insert_places_the_named_block_at_the_typed_point() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "GEAR",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );

        let _ = app.run_command_line("-INSERT GEAR 5,5");
        // Classic -INSERT keeps asking after the point: the line's trailing
        // Enter accepted the X scale <1> default, Y scale follows.
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("classic -INSERT asks the scale factors next")
                .prompt(),
            "Enter Y scale factor <use X scale factor>:"
        );
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.feed_command(StepInput::Enter);

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "name and point complete the placement: prompt={:?} out={:?}",
            app.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| (c.name(), c.prompt())),
            app.command_line.history_plain_text()
        );
        assert!(app.command_line.last_error.is_none());
        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "GEAR" => Some(ins.clone()),
                _ => None,
            })
            .expect("-INSERT places a reference of the named definition");
        assert_eq!(
            insert.insert_point,
            Vector3::new(5.0, 5.0, 0.0),
            "the reference lands on the typed point"
        );
        assert_eq!(
            app.tabs[i].insname, "GEAR",
            "the placed name is remembered for the next INSERT"
        );
    }
}


// The Scale option presets the factor before the insertion point, so the
// placement completes with that scale instead of asking the classic scale
// prompts.
mod dash_insert_scale_option_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{EntityType, Line};
    use document::types::Vector3;
    use glam::DVec3;

    #[test]
    fn dash_insert_scale_option_places_the_block_at_the_preset_scale() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "GEAR",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );

        let _ = app.run_command_line("-INSERT");
        let _ = app.feed_command(StepInput::Text("GEAR".into()));
        let _ = app.feed_command(StepInput::Text("S".into()));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("the Scale option asks for the factor")
                .prompt(),
            "Specify scale factor for XYZ axes <1>:"
        );
        let _ = app.feed_command(StepInput::Text("2".into()));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("the preset scale returns to the insertion point")
                .prompt(),
            "Specify insertion point or [Basepoint/Scale/X/Y/Z/Rotate/Explode/REpeat]:"
        );
        let _ = app.feed_command(StepInput::Point(DVec3::new(5.0, 5.0, 0.0)));
        let _ = app.feed_command(StepInput::Enter);

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "the preset scale places the block without the scale prompts: prompt={:?} err={:?}",
            app.tabs[i].active_cmd.as_ref().map(|c| (c.name(), c.prompt())),
            app.command_line.last_error
        );
        assert!(app.command_line.last_error.is_none());
        let insert = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Insert(ins) if ins.block_name == "GEAR" => Some(ins.clone()),
                _ => None,
            })
            .expect("the option sequence places a reference");
        let base = crate::scene::render_graph::block_base_point(
            &app.tabs[i].scene.session.document,
            "GEAR",
        );
        let xform =
            crate::scene::render_graph::insert_transform_with_base(&insert, base);
        let end = xform.apply(Vector3::new(10.0, 0.0, 0.0));
        assert_eq!(
            (end.x, end.y),
            (25.0, 5.0),
            "the 10-unit member is drawn twice as long from the typed point: {end:?}"
        );
    }
}


// BEDIT entered from the command line with a single reference preselected
// jumps straight into that block's editor; BSAVE saves and stays, and BCLOSE
// leaves.
mod bedit_command_line_entry_tests {
    use super::super::*;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn a_preselected_reference_enters_the_editor_and_bsave_bclose_drive_it() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new(
                "VALVE",
                Vector3::new(20.0, 0.0, 0.0),
            ))))
            .unwrap();
        app.tabs[i].scene.select_entity(reference, true);
        app.tabs[i].dirty = false;

        let _ = app.run_command_line("BEDIT");

        let session = app.tabs[i]
            .active_block_edit_session()
            .expect("a preselected reference enters the editor without the pick prompt");
        assert_eq!(
            session.br_handle,
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("VALVE")
                .unwrap()
                .handle,
            "the editor opens on the referenced definition"
        );
        assert!(app.tabs[i].active_cmd.is_none(), "no pick step is installed");

        let result = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 3,0 2"}"#);
        assert_eq!(result["ok"], true, "{result}");
        app.finish_pending_history(i);
        assert!(app.block_edit_dirty(i), "the drawn circle marks the editor dirty");

        let _ = app.dispatch_command("BSAVE");
        assert!(
            app.tabs[i].active_block_edit_session().is_some(),
            "BSAVE saves and stays in the editor"
        );
        assert!(!app.block_edit_dirty(i), "BSAVE clears the dirty flag");
        let members: Vec<_> = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("VALVE")
            .unwrap()
            .entity_handles
            .clone();
        assert_eq!(members.len(), 2, "the saved circle joins the definition");

        let _ = app.dispatch_command("BCLOSE");
        assert!(
            app.tabs[i].active_block_edit_session().is_none(),
            "BCLOSE leaves the editor"
        );
        assert_eq!(app.active_modal, None);
        let members: Vec<_> = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("VALVE")
            .unwrap()
            .entity_handles
            .clone();
        assert_eq!(
            members.len(),
            2,
            "the saved definition keeps its members after the editor closes"
        );
    }
}


// The whole dynamic-block chain - author a Linear parameter, attach a Move
// action, save, close, then drag the placed reference's parameter grip - is
// driven here through the public command surface rather than scene calls.
mod dynamic_block_command_surface_tests {
    use super::super::*;
    use crate::app::Message;
    use crate::command::StepInput;
    use crate::scene::block_actions as actions;
    use crate::scene::block_grips::runtime;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;
    use glam::DVec3;

    fn authored_lines(app: &OpenCADStudio, insert: document::Handle) -> Vec<(DVec3, DVec3)> {
        let document::EntityType::Insert(reference) = app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(insert)
            .unwrap()
        else {
            panic!("the reference is an INSERT")
        };
        app.tabs[app.active_tab]
            .scene
            .session.document
            .entities_in_block(&reference.block_name)
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => {
                    Some((actions::v(line.start), actions::v(line.end)))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_command_authored_move_action_drives_the_placed_reference_grip() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "SLIDER",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("SLIDER", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].dirty = false;
        app.tabs[i].scene.select_entity(reference, true);

        let _ = app.run_command_line("BEDIT");
        let i = app.active_tab;
        let definition = app.tabs[i]
            .active_block_edit_session()
            .unwrap()
            .br_handle;
        let member = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("SLIDER")
            .unwrap()
            .entity_handles[0];

        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,-2");
        let parameter = actions::parameters(
            &app.tabs[i].scene.session.document,
            definition,
            actions::Kind::Move,
        )[0]
        .clone();

        let _ = app.dispatch_command("BACTION MOVE");
        let _ = app.update(Message::CommandInput(parameter.name.clone()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        let _ = app.feed_command(StepInput::SelectionComplete(vec![member]));
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.update(Message::CommandInput("3,4".into()));
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
        assert!(app.tabs[i].active_cmd.is_none(), "the action was authored");
        assert!(app.command_line.last_error.is_none());
        assert_eq!(
            actions::actions(&app.tabs[i].scene.session.document, definition).len(),
            1,
            "one Move action follows the Linear parameter"
        );

        let _ = app.dispatch_command("BSAVE");
        let _ = app.dispatch_command("BCLOSE");
        let i = app.active_tab;
        let before = authored_lines(&app, reference);

        app.tabs[i].scene.select_entity(reference, true);
        app.tabs[i].selected_handle = Some(reference);
        app.refresh_properties();
        let grip_id = runtime::id(parameter.id, 1).expect("linear end grip");
        let start = app.tabs[i]
            .selected_grips
            .iter()
            .find(|grip| grip.id == grip_id)
            .expect("the placed reference offers the linear end grip")
            .clone();
        let target = start.world + start.dir.expect("linear grip has a direction") * 5.0;
        assert!(app.start_test_action_grip(reference, start.id));

        let _ = app.feed_command(StepInput::Point(target));

        assert!(app.tabs[i].active_cmd.is_none(), "the grip drag completes");
        assert_eq!(app.command_line.last_error, None);
        let after = authored_lines(&app, reference);
        assert_eq!(
            before,
            vec![(DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0))],
            "the saved reference starts at the definition geometry"
        );
        assert_eq!(
            after,
            vec![(DVec3::new(5.0, 0.0, 0.0), target)],
            "the grip delta moves the action target by the same amount"
        );
        let moved = after[0];
        assert!(
            (moved.1.x - target.x).abs() < 1e-6,
            "the moved member follows the grip: {moved:?} target {target:?}"
        );
    }
}


mod placed_reference_property_tests;


// BPARAMETERSET composes an authored parameter with its action editor. An
// unrecognised label must be refused with the advertised message and must
// leave the editor document and its history untouched.
mod unsupported_parameter_set_tests {
    use super::super::*;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn an_unsupported_parameter_set_label_is_refused_without_changing_the_editor() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].dirty = false;
        app.tabs[i].scene.select_entity(reference, true);
        let _ = app.run_command_line("BEDIT");
        let i = app.active_tab;
        assert!(app.tabs[i].active_block_edit_session().is_some());

        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();

        let _ = app.run_command_line("BPARAMETERSET Radar Set");

        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("This Parameter Set is not supported yet."),
            "the unsupported label is refused with the advertised message"
        );
        assert_eq!(app.tabs[i].scene.session.document, before, "nothing was authored");
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            history,
            "the refusal is not an undo step"
        );
        assert!(
            app.tabs[i].pending_parameter_set_follow_up.is_none(),
            "no follow-up action is armed"
        );
        assert!(app.tabs[i].active_cmd.is_none(), "no prompt is installed");

        // A label the palette actually offers still starts its workflow.
        let _ = app.run_command_line("BPARAMETERSET Visibility Set");
        assert!(app.tabs[i].active_cmd.is_some());
    }
}


// Saving or opening another editor while the Test Block window is in front
// is refused with a specific message; closing the Test Block releases the
// guard.
mod test_block_persistence_refusal_tests {
    use super::super::*;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn saving_while_a_test_block_is_open_is_refused_until_it_is_closed() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let source = app.active_tab;
        app.tabs[source].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[source]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[source].dirty = false;
        app.tabs[source].scene.select_entity(reference, true);
        let _ = app.run_command_line("BEDIT");
        assert!(app.tabs[source].active_block_edit_session().is_some());

        let result = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 3,0 2"}"#);
        assert_eq!(result["ok"], true, "{result}");
        app.finish_pending_history(source);
        assert!(app.block_edit_dirty(source));

        let _ = app.dispatch_command("BTESTBLOCK");
        let test = app.active_tab;
        assert_ne!(test, source, "the Test Block window is a separate tab");
        assert!(app.tabs[test].block_test.is_some());
        let before = app.tabs[test].scene.session.document.clone();

        let _ = app.run_command_line("BSAVE");

        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Close Test Block before saving or opening another block editor."),
            "the save is refused while the Test Block window is open"
        );
        assert_eq!(
            app.tabs[test].scene.session.document, before,
            "the refused save changes nothing"
        );
        assert_eq!(app.active_tab, test, "the Test Block window stays in front");

        let _ = app.run_command_line("BEDIT_OPEN:PANEL");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("Close Test Block before saving or opening another block editor."),
            "opening another editor is refused too"
        );

        let _ = app.dispatch_command("BCLOSETESTBLOCK");
        assert!(app.tabs[source].block_test.is_none());
        assert_eq!(app.active_tab, source, "closing returns to the source drawing");
        assert!(app.block_edit_dirty(source), "the edit is still unsaved");

        let _ = app.dispatch_command("BSAVE");
        assert!(!app.block_edit_dirty(source), "saving works again");
        assert!(app.tabs[source].active_block_edit_session().is_some());
    }
}


// The wblock bridge op can shift the exported selection so its bounds minimum
// lands on the origin; that opt-in path had no test.
mod wblock_normalized_export_tests {
    use super::super::*;

    #[test]
    fn a_normalized_wblock_export_moves_the_selection_to_the_origin() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 10,10 20,20"}"#);
        let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
            ["entities"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .unwrap();

        let path = dir.path().join("ocs_wblock_norm.dxf");
        let _ = std::fs::remove_file(&path);
        let escaped = path.to_string_lossy().replace('\\', "\\\\");
        let result = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-norm","document_id":{doc},"path":"{escaped}","handles":["{handle}"],"normalize":true}}"#
        ));
        assert_eq!(result["ok"], true, "{}", result["error"]);

        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{escaped}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        let line = &app.automation_op(r#"{"op":"query","type":"Line"}"#)["entities"][0];
        let start = line["start"].as_array().unwrap();
        let end = line["end"].as_array().unwrap();
        assert_eq!(
            (
                start[0].as_f64().unwrap(),
                start[1].as_f64().unwrap(),
                end[0].as_f64().unwrap(),
                end[1].as_f64().unwrap()
            ),
            (0.0, 0.0, 10.0, 10.0),
            "the exported line's bounds minimum is now the origin: {line}"
        );
        drop(app);
    }
}


// Defining a block under a name that already exists asks for confirmation;
// only confirming replaces the definition's body.
mod block_redefinition_dialog_tests {
    use crate::ui::window::block_definition::BlockDefMsg;
    use super::super::*;
    use crate::app::Message;
    use document::entities::{EntityType, Line};
    use document::types::Vector3;

    #[test]
    fn confirming_a_block_redefinition_replaces_the_definition_body() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let old = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PANEL")
            .unwrap()
            .entity_handles[0];
        let replacement = app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(30.0, 0.0, 0.0),
            Vector3::new(40.0, 0.0, 0.0),
        )));
        app.tabs[i].scene.select_entity(replacement, true);

        let _ = app.run_command_line("BLOCK");
        let _ = app.update(Message::BlockDef(BlockDefMsg::Name("PANEL".into())));
        let _ = app.update(Message::BlockDef(BlockDefMsg::Apply));

        assert_eq!(
            app.block_dialogs.block_definition.as_ref().and_then(|s| s.confirm_redefine.as_deref()),
            Some("PANEL"),
            "the existing name asks for confirmation"
        );
        assert!(app.block_dialogs.block_definition.is_some(), "the dialog stays open");
        assert!(
            app.tabs[i].scene.session.document.get_entity(old).is_some(),
            "the old definition is intact while the dialog waits"
        );

        let _ = app.update(Message::BlockDef(BlockDefMsg::ConfirmRedefine(false)));
        assert_eq!(
            app.block_dialogs.block_definition.as_ref().and_then(|s| s.confirm_redefine.as_deref()),
            None,
            "declining clears the prompt"
        );
        assert!(app.block_dialogs.block_definition.is_some(), "declining keeps the dialog open");
        assert!(app.tabs[i].scene.session.document.get_entity(old).is_some());

        let _ = app.update(Message::BlockDef(BlockDefMsg::Apply));
        let _ = app.update(Message::BlockDef(BlockDefMsg::ConfirmRedefine(true)));

        assert!(app.block_dialogs.block_definition.is_none(), "confirming closes the dialog");
        assert_eq!(app.active_modal, None);
        let doc = &app.tabs[i].scene.session.document;
        assert!(
            doc.get_entity(old).is_none(),
            "the old body entity was removed: old={old:?}"
        );
        let body: Vec<_> = doc.entities_in_block("PANEL").collect();
        assert_eq!(body.len(), 1, "the new body replaces the old one");
        assert!(
            matches!(body[0], EntityType::Line(ref line) if line.start.x == 30.0),
            "the replacement line is in the definition"
        );
        assert!(doc.get_entity(replacement).is_none(), "convert mode consumes the source");
        assert!(
            app.command_line.history_plain_text().contains("Block \"PANEL\" redefined"),
            "the redefinition is reported"
        );
    }
}


// The Attribute Definition dialog is exposed through the `attdef_dialog`
// action, but no test drives its fields and Ok end to end.
mod attdef_dialog_automation_tests {
    use super::super::*;
    use document::EntityType;

    fn field(app: &mut OpenCADStudio, value: &str) -> serde_json::Value {
        let mut req = serde_json::json!({"op":"action","name":"attdef_dialog","value":value});
        apply_control_request(app, &mut req)
    }

    fn apply_control_request(app: &mut OpenCADStudio, req: &mut serde_json::Value) -> serde_json::Value {
        let state = app.control_state();
        req["protocol"] = serde_json::json!(1);
        req["document_id"] = state["document_id"].clone();
        req["revision"] = state["revision"].clone();
        static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        req["request_id"] = serde_json::json!(format!("attdef-dialog-{serial}"));
        let (reply, task) = app.control_request(req.clone());
        app.drive_headless_task(task).unwrap();
        reply
    }

    #[test]
    fn the_attdef_dialog_action_creates_a_positioned_definition() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let opened = app.automation_op(r#"{"op":"run","cmd":"ATTDEF"}"#);
        assert_eq!(opened["ok"], true, "{opened}");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::AttDef),
            "ATTDEF opens the dialog"
        );

        for value in [
            "tag=DRAWING_NO",
            "prompt=Drawing number",
            "default=A-101",
            "height=2.5",
            "rotation=0",
            "x=5",
            "y=7",
            "on_screen=0",
        ] {
            let reply = field(&mut app, value);
            assert_eq!(reply["ok"], true, "{value}: {reply}");
        }
        let state = app.attribute_dialogs.attdef_dialog.as_ref().expect("the dialog state is live");
        assert_eq!(state.tag, "DRAWING_NO");
        assert_eq!(state.prompt, "Drawing number");
        assert_eq!(state.default, "A-101");
        assert_eq!(state.coords[0], "5");
        assert_eq!(state.coords[1], "7");

        let mut ok_req = serde_json::json!({"op":"action","name":"dialog_ok"});
        let applied = apply_control_request(&mut app, &mut ok_req);
        assert_ne!(applied["code"], "no_dialog", "{applied}");
        assert!(app.attribute_dialogs.attdef_dialog.is_none(), "Ok closes the dialog state");
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::AttDef));

        let definition = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                EntityType::AttributeDefinition(def) => Some(def.clone()),
                _ => None,
            })
            .expect("Ok writes an attribute definition");
        assert_eq!(definition.tag, "DRAWING_NO");
        assert_eq!(definition.prompt, "Drawing number");
        assert_eq!(definition.default_value, "A-101");
        assert_eq!(definition.height, 2.5);
        assert_eq!(
            (definition.insertion_point.x, definition.insertion_point.y),
            (5.0, 7.0),
            "the typed coordinates are the placement point"
        );
    }
}


// Bare ATTSYNC offers [?/Name/Select]; the Name path was never driven from
// the prompts - all existing coverage uses the inline `ATTSYNC <block>` form.
mod attsync_prompt_flow_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{AttributeDefinition, AttributeEntity, Insert};
    use document::types::Vector3;
    use document::EntityType;

    #[test]
    fn the_attsync_name_prompt_syncs_the_named_block() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let attdef = |name: &str, default: &str, y: f64| {
            EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                insertion_point: Vector3::new(2.0, y, 0.0),
                height: 1.0,
                ..AttributeDefinition::new(name.into(), name.into(), default.into())
            }))
        };
        app.tabs[i].scene.define_block_raw(
            "SYNCED",
            Vector3::ZERO,
            vec![attdef("TAG1", "one", 2.0)],
        );
        let mut insert = Insert::new("SYNCED", Vector3::new(100.0, 100.0, 0.0));
        insert
            .attributes
            .push(AttributeEntity::new("TAG1".into(), "kept".into()));
        let reference = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
        app.tabs[i]
            .scene
            .redefine_block_raw(
                "SYNCED",
                Vector3::ZERO,
                vec![attdef("TAG1", "one", 2.0), attdef("TAG2", "two", 5.0)],
            )
            .expect("the definition takes the new tag");

        let _ = app.run_command_line("ATTSYNC");
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("the option prompt follows bare ATTSYNC")
                .prompt(),
            "Enter an option [?/Name/Select] <Select>:"
        );
        let _ = app.feed_command(StepInput::Text("N".into()));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("the Name option asks which block")
                .prompt(),
            "Enter name of block to sync or [?]:"
        );
        let _ = app.feed_command(StepInput::Text("SYNCED".into()));

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "naming the block completes the sync"
        );
        assert!(app.command_line.last_error.is_none());
        let document::EntityType::Insert(updated) = app.tabs[i]
            .scene
            .session.document
            .get_entity(reference)
            .unwrap()
        else {
            panic!("the reference remains an INSERT")
        };
        let pairs: Vec<_> = updated
            .attributes
            .iter()
            .map(|attribute| (attribute.tag.clone(), attribute.get_value().to_string()))
            .collect();
        assert_eq!(
            pairs,
            vec![("TAG1".into(), "kept".into()), ("TAG2".into(), "two".into())],
            "the prompts sync the definition's tags onto the reference"
        );
    }
}


// The dash form -OBJECTSCALE runs its own [Add/Delete/?] prompt session; its
// option and scale-listing prompts were not covered.
mod dash_objectscale_prompt_tests {
    use super::super::*;
    use crate::command::StepInput;

    #[test]
    fn dash_objectscale_lists_scales_from_the_option_prompt() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("TEXT 0,0 2 0 hello");
        let _ = app.run_command_line("SELECTALL");
        let handle = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .next()
            .map(|(handle, _)| handle)
            .unwrap();

        let _ = app.run_command_line("-OBJECTSCALE");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the dash command gathers annotated objects first");
        assert_eq!(command.name(), "-OBJECTSCALE");
        assert!(command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()), "{}", command.prompt());
        let _ = app.feed_command(StepInput::SelectionComplete(vec![handle]));
        let _ = app.feed_command(StepInput::Enter);
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the option prompt follows the selection");
        assert!(
            command.prompt().contains("Add") || command.prompt().contains("?"),
            "the option prompt offers the scale list: {:?}",
            command.prompt()
        );
        let _ = app.feed_command(StepInput::Text("?".into()));
        assert!(
            app.command_line.history_plain_text().contains("1:1")
                || app.command_line.history_plain_text().contains("scale"),
            "the listing shows the drawing's scales: {}",
            app.command_line.history_plain_text()
        );
        assert!(
            app.tabs[i].active_cmd.is_some(),
            "the ? listing keeps the option prompt open"
        );
        assert!(app.command_line.last_error.is_none());
    }
}


// A selected annotation object exposes an Annotative Yes/No row in
// Properties; picking Yes drives the per-object annotative toggle.
mod annotative_properties_row_tests {
    use super::super::*;
    use document::entities::MText;
    use document::types::Vector3;
    use document::EntityType;

    fn row(app: &OpenCADStudio) -> crate::scene::model::object::Property {
        app.tabs[app.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "annotative")
            .expect("the Annotative row is in Properties")
            .clone()
    }

    #[test]
    fn the_annotative_properties_choice_toggles_the_object() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = app.tabs[i].scene.add_entity(EntityType::MText(Box::new(
            MText::with_value("hello".to_string(), Vector3::ZERO),
        )));
        app.tabs[i].scene.select_entity(handle, true);
        app.tabs[i].selected_handle = Some(handle);
        app.refresh_properties();

        let before = row(&app);
        assert_eq!(before.label, "Annotative");
        assert!(
            matches!(&before.value, crate::scene::model::object::PropValue::Choice { selected, options } if selected == "No" && options.contains(&"Yes".to_string())),
            "the row offers Yes/No and starts at No: {:?}",
            before.value
        );

        let _ = app
            .set_property_value(before, &serde_json::json!("Yes"))
            .unwrap();
        app.finish_pending_history(i);

        let document::EntityType::MText(text) = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
        else {
            panic!("the entity stays an MTEXT")
        };
        assert!(text.is_annotative, "the Properties choice toggled the object");

        app.refresh_properties();
        assert!(
            matches!(&row(&app).value, crate::scene::model::object::PropValue::Choice { selected, .. } if selected == "Yes"),
            "the row reads back the new state"
        );
    }
}


// The ANNOALLVISIBLE command toggles the scene's per-layout annotation
// visibility; its observable effect on an offscale annotative object had no
// command-line test.
mod annotation_visibility_command_tests {
    use super::super::*;
    use document::entities::Text;
    use document::objects::Scale;
    use document::EntityType;

    #[test]
    fn annoallvisible_hides_and_shows_an_offscale_annotative_object() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let at_50 = crate::scene::annotative::ensure_scale_object(
            &mut app.tabs[i].scene.session.document,
            &Scale::new("1:50".into(), 1.0, 50.0),
        );
        let current = crate::scene::annotative::ensure_scale_object(
            &mut app.tabs[i].scene.session.document,
            &Scale::new("1:1".into(), 1.0, 1.0),
        );
        let handle = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(Text::new())));
        assert!(crate::scene::annotative::create_annotation_context(
            &mut app.tabs[i].scene.session.document,
            handle,
            at_50
        ));

        let offscale = |app: &OpenCADStudio| {
            let doc = &app.tabs[i].scene.session.document;
            let common = doc.get_entity(handle).unwrap().common();
            crate::scene::annotative::annotative_offscale_for(
                doc,
                common,
                Some(current),
                app.tabs[i].scene.annotation_all_visible(),
            )
        };

        assert!(!offscale(&app), "all objects show by default in Model");
        let _ = app.run_command_line("ANNOALLVISIBLE 0");
        assert!(!app.tabs[i].scene.annotation_all_visible());
        assert!(offscale(&app), "the toggle hides the offscale object");
        assert!(app.tabs[i].dirty, "the toggle marks the drawing dirty");

        let _ = app.run_command_line("ANNOALLVISIBLE 1");
        assert!(app.tabs[i].scene.annotation_all_visible());
        assert!(!offscale(&app), "the object shows again");
    }
}


// An annotative block definition carries its flag through the BLOCK dialog
// into the file, and a placed reference reports the same state in Properties.
mod annotative_block_end_to_end_tests {
    use crate::ui::window::block_definition::BlockDefMsg;
    use super::super::*;
    use crate::app::Message;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    #[test]
    fn an_annotative_block_definition_marks_its_reference_annotative() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        )));
        app.tabs[i].scene.select_entity(line, true);

        let _ = app.run_command_line("BLOCK");
        let _ = app.update(Message::BlockDef(BlockDefMsg::Name("ANNOBLOCK".into())));
        let _ = app.update(Message::BlockDef(BlockDefMsg::Annotative(true)));
        let _ = app.update(Message::BlockDef(BlockDefMsg::Apply));

        assert!(app.block_dialogs.block_definition.is_none(), "the dialog applied");
        assert!(
            crate::scene::annotative::block_is_annotative(
                &app.tabs[i].scene.session.document,
                "ANNOBLOCK"
            ),
            "the Annotative checkbox marked the definition"
        );

        let reference = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
            "ANNOBLOCK",
            Vector3::new(5.0, 5.0, 0.0),
        ))));
        app.tabs[i].scene.select_entity(reference, true);
        app.tabs[i].selected_handle = Some(reference);
        app.refresh_properties();

        let row = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "annotative")
            .expect("the reference offers an Annotative row");
        let shown = match &row.value {
            crate::scene::model::object::PropValue::Choice { selected, .. } => selected.clone(),
            crate::scene::model::object::PropValue::ReadOnly(value) => value.clone(),
            other => panic!("unexpected Annotative row: {other:?}"),
        };
        assert_eq!(shown, "Yes", "the reference is annotative through its definition");
    }
}


// The -TABLE command-line form asks for columns, rows and an insertion point
// before placing a native table entity; no test drove that flow.
mod table_command_line_creation_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn dash_table_places_a_native_table_from_its_prompts() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let _ = app.run_command_line("-TABLE");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("-TABLE stays active to ask for columns");
        assert_eq!(command.name(), "-TABLE");
        assert!(command.prompt().contains("number of columns"), "{}", command.prompt());

        let _ = app.feed_command(StepInput::Text("3".into()));
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("rows follow the columns")
                .prompt()
                .contains("number of rows")
        );
        let _ = app.feed_command(StepInput::Text("2".into()));
        let _ = app.feed_command(StepInput::Point(DVec3::new(5.0, 7.0, 0.0)));

        assert!(app.tabs[i].active_cmd.is_none(), "the point places the table");
        assert!(app.command_line.last_error.is_none());
        let table = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Table(table) => Some(table.clone()),
                _ => None,
            })
            .expect("a native table entity was created");
        assert_eq!(table.columns.len(), 3, "the typed column count was used");
        assert_eq!(
            table.rows.len(),
            4,
            "two typed data rows plus the title and header rows"
        );
        assert_eq!(
            (table.insertion_point.x, table.insertion_point.y),
            (5.0, 7.0),
            "the table is placed at the typed point"
        );
    }
}


// The DATALINK command's scriptable form reads a CSV from a typed path and
// places a linked table; that path had no test.
mod datalink_csv_command_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn datalink_reads_a_csv_and_registers_a_linked_table() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;

        let path = dir.path().join("ocs_datalink.csv");
        std::fs::write(&path, "NAME,QTY\nBolt,12\nNut,30\n").unwrap();
        let escaped = path.to_string_lossy().replace('\\', "/");
        let task = app.run_command_line(&format!("DATALINK {escaped}"));
        app.drive_headless_task(task).expect("the read task");
        let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 10.0, 0.0)));

        assert!(app.command_line.last_error.is_none());
        let doc = &app.tabs[i].scene.session.document;
        let links = crate::app::annotation_data::data_link_entries(doc);
        assert_eq!(
            links.len(),
            1,
            "one persistent link was registered: {}",
            app.command_line.history_plain_text()
        );
        let mut table = None;
        for entity in doc.entities() {
            if let EntityType::Table(candidate) = entity {
                if (0..candidate.rows.len()).any(|row| {
                    (0..candidate.columns.len()).any(|column| {
                        candidate
                            .cell(row, column)
                            .is_some_and(|cell| cell.has_linked_data)
                    })
                })
                {
                    table = Some(candidate.clone());
                }
            }
        }
        let table = table.expect("a table linked to the CSV was placed");
        let texts: Vec<_> = (0..table.rows.len())
            .flat_map(|row| (0..table.columns.len()).map(move |column| (row, column)))
            .filter_map(|(row, column)| table.cell_text(row, column))
            .map(str::to_string)
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("Bolt")),
            "the CSV rows reached the table: {texts:?}"
        );
        drop(app);
        let _ = std::fs::remove_file(&path);
    }
}


// A table cell can hold a block; the Table Cell Block window's automation
// fields drive that path, but no test covered the action + Ok round.
mod table_cell_block_dialog_tests {
    use super::super::*;
    use crate::scene::TableCellSelection;
    use document::entities::{Line, Table};
    use document::types::Vector3;
    use document::EntityType;

    fn action(app: &mut OpenCADStudio, value: &str) -> serde_json::Value {
        static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let mut req = serde_json::json!({"op":"action","name":"table_cell_dialog","value":value});
        let state = app.control_state();
        req["protocol"] = serde_json::json!(1);
        req["document_id"] = state["document_id"].clone();
        req["revision"] = state["revision"].clone();
        req["request_id"] = serde_json::json!(format!(
            "tcell-{}",
            SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let (reply, task) = app.control_request(req);
        app.drive_headless_task(task).unwrap();
        reply
    }

    #[test]
    fn the_table_cell_block_dialog_installs_a_block_in_the_cell() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "CELLBLK",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(2.0, 0.0, 0.0),
            ))],
        );
        let block = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("CELLBLK")
            .unwrap()
            .handle;
        let table = app.tabs[i].scene.add_entity(EntityType::Table(Box::new(
            Table::new(Vector3::ZERO, 2, 2),
        )));
        app.tabs[i]
            .scene
            .select_table_cells(TableCellSelection {
                table,
                anchor: (0, 0),
                end: (0, 0),
            });

        let _ = app.run_command_line("_TCELLBLOCK");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::TableCellBlock),
            "the Block tab of the cell dialog opened"
        );
        assert_eq!(action(&mut app, "block=CELLBLK")["ok"], true);
        assert_eq!(action(&mut app, "ok")["ok"], true);
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::TableCellBlock));

        let document::EntityType::Table(table) = app.tabs[i]
            .scene
            .session.document
            .get_entity(table)
            .unwrap()
        else {
            panic!("the table remains a Table entity")
        };
        assert_eq!(
            crate::app::command_driver::clipboard::table_cell_blocks(table).collect::<Vec<_>>(),
            vec![block],
            "the cell now points at the chosen block definition"
        );
        assert_eq!(
            table.rows[0].cells[0].cell_type,
            document::entities::table::CellType::Block,
            "the cell's type follows its content"
        );
    }
}


mod viewport_properties_tests;


// VPCLIP's polygonal boundary flow had no test: pick the viewport, choose
// Polygonal, draw a closed shape and check the viewport is clipped to it.
mod vpclip_polygonal_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::Viewport;
    use document::types::Vector3;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn a_typed_point_on_its_frame_finds_a_viewport() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        for line in ["LAYOUT S Layout1", "ERASE ALL \"\"", "MVIEW 10,10 100,100", "CIRCLE 50,50 20", "ZOOM E"] {
            let _ = app.run_command_line(line);
        }
        let clipped = |app: &OpenCADStudio| {
            let scene = &app.tabs[i].scene;
            scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    // The clipped viewport takes the size of the circle.
                    EntityType::Viewport(v) if (v.center.x - 55.0).abs() < 6.0 => {
                        Some(v.status.non_rectangular_clipping)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(clipped(&app), [false]);
        // Inside the frame there is no viewport to pick.
        let _ = app.run_command_line("VPCLIP 30,85 50,70");
        assert_eq!(clipped(&app), [false]);
        let _ = app.run_command_line("VPCLIP 10,50 50,70");
        assert_eq!(clipped(&app), [true]);
    }

    #[test]
    fn a_typed_point_on_its_frame_finds_an_underlay() {
        use printpdf::{Mm, PdfDocument, PdfPage, PdfSaveOptions};
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        // A page of 10 by 8 inches.
        let mut pdf = PdfDocument::new("typed pick");
        pdf.pages.push(PdfPage::new(Mm(254.0), Mm(203.2), Vec::new()));
        let bytes = pdf.save(&PdfSaveOptions::default(), &mut Vec::new());
        let path = "memory://typed-pick.pdf";
        crate::scene::model::pdf_raster::register_source(path, std::sync::Arc::new(bytes));
        let drawing = &mut app.tabs[i].scene.session.document;
        let definition = drawing.allocate_handle();
        drawing.objects.insert(
            definition,
            document::objects::ObjectType::UnderlayDefinition(
                document::objects::UnderlayDefinition::pdf(path, "1"),
            ),
        );
        let mut underlay = document::entities::Underlay::pdf();
        underlay.definition_handle = definition;
        let handle = app.tabs[i]
            .scene
            .add_entity(EntityType::Underlay(Box::new(underlay)));
        let _ = app.run_command_line("ZOOM W -5,-5 20,20");
        let there = |app: &OpenCADStudio| {
            app.tabs[i].scene.session.document.get_entity(handle).is_some()
        };
        let _ = app.run_command_line("ERASE 5,12 \"\"");
        app.tabs[i].active_cmd = None;
        assert!(there(&app));
        let _ = app.run_command_line("ERASE 0,4 \"\"");
        assert!(!there(&app));
    }

    #[test]
    fn vpclip_clips_a_viewport_to_a_drawn_polygon() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = {
            let scene = &mut app.tabs[i].scene;
            scene.session.document.add_layout("Sheet").unwrap();
            scene.set_current_layout("Sheet".into());
            let mut viewport = Viewport::new();
            viewport.id = 2;
            viewport.center = Vector3::new(50.0, 50.0, 0.0);
            viewport.width = 100.0;
            viewport.height = 100.0;
            viewport.view_height = 1000.0;
            viewport.turn_on();
            scene.add_entity(EntityType::Viewport(Box::new(viewport)))
        };

        let _ = app.run_command_line("VPCLIP");
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("VPCLIP asks for a viewport")
                .prompt(),
            "Select viewport to clip:"
        );
        let _ = app.feed_command(StepInput::EntityPick(handle, DVec3::ZERO));
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("then asks for the clipping object")
                .prompt(),
            "Select clipping object or [Polygonal] <Polygonal>:"
        );
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("Polygonal asks for the start point")
                .prompt(),
            "Specify start point:"
        );
        for point in [(10.0, 10.0), (30.0, 10.0), (30.0, 25.0), (10.0, 25.0)] {
            let _ = app.feed_command(StepInput::Point(DVec3::new(point.0, point.1, 0.0)));
        }
        let _ = app.feed_command(StepInput::Text("C".into()));

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "closing the polygon completes VPCLIP"
        );
        assert!(app.command_line.last_error.is_none());
        let document::EntityType::Viewport(clipped) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the viewport remains a Viewport")
        };
        assert!(
            !clipped.clip_boundary_handle.is_null(),
            "a clip boundary entity was created"
        );
        assert!(
            clipped.status.non_rectangular_clipping,
            "the viewport is marked as non-rectangularly clipped"
        );
        assert!(
            (clipped.width - 20.0).abs() < 1e-6 && (clipped.height - 15.0).abs() < 1e-6,
            "the viewport shrank to the drawn 20x15 boundary: {}x{}",
            clipped.width,
            clipped.height
        );
    }
}


// PLOTSTYLE's STATUS/CLEAR forms expose the loaded plot style table; no
// command-surface test covered them.
mod plotstyle_command_tests {
    use crate::ui::window::plot::PlotMsg;
    use super::super::*;
    use crate::app::Message;
    use crate::io::plot_style::PickedPlotStyle;
    use document::plot_style::{PlotStyleEntry, PlotStyleTable};

    #[test]
    fn plotstyle_status_reports_the_loaded_table_and_clear_removes_it() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let layout = app.tabs[i].scene.session.current_layout.clone();
        let mut table = PlotStyleTable::identity("review.ctb".to_string());
        table.named_entries.insert(
            "Normal".into(),
            PlotStyleEntry {
                name: "Normal".into(),
                color: Some([255, 0, 0]),
                ..Default::default()
            },
        );
        let picked = PickedPlotStyle::from_bytes(
            "review.ctb".into(),
            table.to_bytes().unwrap(),
        )
        .unwrap();
        let _ = app.update(Message::Plot(PlotMsg::StyleLoaded(
            app.tabs[i].id,
            layout.clone(),
            Ok(Some(picked)),
        )));

        let _ = app.run_command_line("PLOTSTYLE STATUS");
        let text = app.command_line.history_plain_text();
        assert!(
            text.contains("Plot style: review.ctb"),
            "STATUS reports the active table: {text}"
        );
        assert!(app.plot_style_panel.active_plot_style.is_some());

        let clear = app.run_command_line("PLOTSTYLE CLEAR");
        app.drive_headless_task(clear).unwrap();
        assert!(app.plot_style_panel.active_plot_style.is_none(), "CLEAR removes the table");
        let _ = app.run_command_line("PLOTSTYLE STATUS");
        assert!(
            app.command_line.history_plain_text().contains("No plot style table loaded."),
            "STATUS now reports no table"
        );
    }
}


// The External References palette's selection + operation path has no test:
// opening the panel, selecting a row and detaching it must change the drawing.
mod xref_palette_op_tests {
    use crate::ui::window::xref_manager::XrefMsg;
    use super::super::*;
    use crate::app::Message;
    use crate::ui::window::xref_manager::{XrefPaletteOp, XrefRowId};
    use document::tables::BlockRecord;

    #[test]
    fn the_xref_palette_detaches_the_selected_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut block = BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plans/plan.dwg".to_string();
        block.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(block).unwrap();

        let _ = app.run_command_line("EXTERNALREFERENCES");
        assert!(app.panels_shown.show_external_references, "the panel opened");
        let row = app
            .xref_ui.xref_manager
            .entries
            .iter()
            .find(|entry| entry.name == "PLAN")
            .expect("the palette lists the xref")
            .clone();
        let id = XrefRowId::of(row.key, &row.saved_path);
        let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(id)));

        let _ = app.update(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Detach)));

        assert!(
            app.tabs[i].scene.session.document.block_records.get("PLAN").is_none(),
            "the palette op detached the reference"
        );
        assert!(
            app.command_line.history_plain_text().contains("DETACH")
                || app.command_line.history_plain_text().contains("detach"),
            "the palette op reported what it did: {}",
            app.command_line.history_plain_text()
        );
    }
}


// The xref path-type conversion is exposed through the control protocol's
// xref_set_path op; that surface had no test.
mod xref_pathtype_control_tests {
    use super::super::*;
    use document::tables::BlockRecord;

    fn set_path(app: &mut OpenCADStudio, id: &str, path_type: &str) -> serde_json::Value {
        static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let mut req = serde_json::json!({
            "op": "xref_set_path",
            "id": id,
            "path_type": path_type
        });
        let state = app.control_state();
        req["protocol"] = serde_json::json!(1);
        req["document_id"] = state["document_id"].clone();
        req["revision"] = state["revision"].clone();
        req["request_id"] = serde_json::json!(format!(
            "xref-path-{}",
            SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let (reply, task) = app.control_request(req);
        app.drive_headless_task(task).unwrap();
        reply
    }

    #[test]
    fn xref_set_path_converts_between_none_and_full_paths() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let host = dir.path().join("ocs_xref_host.dwg");
        assert_eq!(
            app.automation_op(&format!(
                r#"{{"op":"save","path":"{}"}}"#,
                host.to_string_lossy().replace('\\', "\\\\")
            ))["ok"],
            true
        );
        let mut block = BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plans/plan.dwg".to_string();
        block.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(block).unwrap();

        let refs = app.automation_op(r#"{"op":"xrefs"}"#);
        let id = refs["xrefs"][0]["id"].as_str().unwrap().to_string();

        let none = set_path(&mut app, &id, "none");
        assert_eq!(none["ok"], true, "{none}");
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .get("PLAN")
                .unwrap()
                .xref_path,
            "plan.dwg",
            "no-path mode strips the directory"
        );

        let full = set_path(&mut app, &id, "full");
        assert_eq!(full["ok"], true, "{full}");
        let stored = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap()
            .xref_path
            .clone();
        assert!(
            stored.ends_with("plan.dwg")
                && (stored.starts_with("C:") || stored.starts_with('/')),
            "full mode stores an absolute path: {stored}"
        );
    }
}


// XREF's Overlay option changes an existing reference's semantics; that
// success path had no test (only the image-refusal path was covered).
mod xref_overlay_option_tests {
    use super::super::*;
    use document::tables::BlockRecord;

    #[test]
    fn xref_overlay_option_flips_an_attached_reference_to_overlay() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut block = BlockRecord::new("PLAN");
        block.flags.is_xref = true;
        block.xref_path = "plan.dwg".to_string();
        block.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i].scene.session.document.block_records.add(block).unwrap();

        let _ = app.run_command_line("XREF Overlay PLAN");

        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert!(
            record.flags.is_xref_overlay && !record.flags.is_xref,
            "the reference is now an overlay: {:?}",
            record.flags
        );
        assert!(
            app.command_line.history_plain_text().contains("set to Overlay"),
            "the conversion is reported: {}",
            app.command_line.history_plain_text()
        );

        // An overlay stays an overlay when the command is repeated.
        let _ = app.run_command_line("XREF Attach PLAN");
        let record = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PLAN")
            .unwrap();
        assert!(
            !record.flags.is_xref && record.flags.is_xref_overlay,
            "the simple Attach-on-name path does not silently re-attach an overlay"
        );
    }
}


// The CLIP command's boundary workflow on a drawing-space reference had no
// test (XCLIP was only covered inside the block editor).
mod clip_boundary_workflow_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;
    use glam::DVec3;

    #[test]
    fn clip_adds_a_rectangular_boundary_to_a_placed_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let insert = app.tabs[i]
            .scene
            .add_entity(EntityType::Insert(Box::new(Insert::new("VALVE", Vector3::ZERO))));

        let _ = app.run_command_line("CLIP");
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("CLIP asks which object to clip")
                .prompt(),
            "Select Object to clip:"
        );
        let _ = app.feed_command(StepInput::EntityPick(insert, DVec3::ZERO));
        let _ = app.feed_command(StepInput::Text("N".into()));
        let _ = app.feed_command(StepInput::Text("R".into()));
        let _ = app.feed_command(StepInput::Point(DVec3::new(1.0, 1.0, 0.0)));
        let _ = app.feed_command(StepInput::Point(DVec3::new(8.0, 7.0, 0.0)));

        assert!(
            app.tabs[i].active_cmd.is_none(),
            "the boundary completes CLIP"
        );
        assert!(app.command_line.last_error.is_none());
        assert!(
            crate::scene::pick::xclip::filter_handle(
                &app.tabs[i].scene.session.document,
                insert
            )
            .is_some(),
            "the reference now carries a clip filter"
        );
        assert!(
            app.tabs[i].scene.session.document.get_entity(insert).is_some(),
            "the reference itself stays in the drawing"
        );
    }
}


// Bare REFCLOSE (with its Save/Discard option prompt) had no test; the
// internal REFCLOSE_SAVE/REFCLOSE_DISCARD forms were covered.
mod refclose_command_tests {
    use super::super::*;
    use crate::command::StepInput;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    #[test]
    fn refclose_prompt_saves_an_in_place_reference_edit() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].dirty = false;
        app.tabs[i].scene.select_entity(reference, true);

        let _ = app.run_command_line("-REFEDIT");
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("-REFEDIT asks about the nesting level");
        assert!(command.prompt().contains("Select nesting level"), "{}", command.prompt());
        let _ = app.feed_command(StepInput::Text("O".into()));
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.feed_command(StepInput::Enter);
        assert!(
            app.tabs[i].refedit_session.is_some(),
            "REFEDIT checked out the preselected reference"
        );
        let before = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PANEL")
            .unwrap()
            .entity_handles
            .len();

        let result = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 3,0 2"}"#);
        assert_eq!(result["ok"], true, "{result}");
        app.finish_pending_history(i);

        let _ = app.run_command_line("REFCLOSE");
        assert_eq!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .expect("REFCLOSE asks what to do with the changes")
                .prompt(),
            "Enter option [Save/Discard reference changes] <Save>:"
        );
        let _ = app.feed_command(StepInput::Enter);

        assert!(app.tabs[i].refedit_session.is_none(), "the session closed");
        let after = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("PANEL")
            .unwrap()
            .entity_handles
            .len();
        assert_eq!(after, before + 1, "the drawn circle was saved to the definition");
    }

    /// #5389: a COPY of a working-set object goes into the definition on
    /// save and leaves no standalone copy behind in the host space.
    #[test]
    fn refclose_moves_a_copied_working_object_into_the_definition() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("PANEL", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].scene.select_entity(reference, true);
        let _ = app.run_command_line("-REFEDIT");
        let _ = app.feed_command(StepInput::Text("O".into()));
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.feed_command(StepInput::Enter);
        let working = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles.clone();
        assert_eq!(working.len(), 1);

        app.tabs[i].scene.select_entity(working[0], true);
        let result = app.automation_op(r#"{"op":"run","cmd":"COPY 0,0 20,0"}"#);
        assert_eq!(result["ok"], true, "{result}");
        app.finish_pending_history(i);
        let copy = app.tabs[i]
            .scene
            .session.document
            .entities()
            .map(|e| e.common().handle)
            .max_by_key(|h| h.value())
            .unwrap();
        assert_ne!(copy, working[0]);
        assert!(
            !app.tabs[i].scene.is_layer_locked(copy),
            "the copy is in the working set, so it can be edited"
        );
        let _ = app.run_command_line("REFCLOSE");
        let _ = app.feed_command(StepInput::Enter);

        assert!(app.tabs[i].refedit_session.is_none(), "the session closed");
        let document = &app.tabs[i].scene.session.document;
        let in_block = document.block_records.get("PANEL").unwrap().entity_handles.len();
        assert_eq!(in_block, 2, "the copy was saved to the definition");
        let model: Vec<_> = document
            .model_space_entities()
            .map(|e| crate::entities::traits::entity_type_name(e).to_string())
            .collect();
        assert_eq!(model, ["Insert"], "nothing but the reference stays in model space");
    }

    #[test]
    fn refclose_brings_a_new_annotative_objects_scales_into_the_definition() {
        // An annotative object drawn during REFEDIT keeps each scale's copy
        // in world space; REFCLOSE must bring them into the definition with
        // the object, or that scale draws it far from the block (#5414).
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "PANEL",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new(
                "PANEL",
                Vector3::new(1000.0, 500.0, 0.0),
            ))))
            .unwrap();
        app.tabs[i].scene.select_entity(reference, true);
        let _ = app.run_command_line("-REFEDIT");
        let _ = app.feed_command(StepInput::Text("O".into()));
        let _ = app.feed_command(StepInput::Enter);
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].refedit_session.is_some());

        let scales: Vec<_> = ["1:1", "1:2"]
            .iter()
            .map(|name| app.tabs[i].scene.scale_handle_ensuring(name).unwrap())
            .collect();
        let document = &mut app.tabs[i].scene.session.document;
        let text = document
            .add_entity(EntityType::Text(Box::new(document::entities::Text::with_value(
                "A",
                Vector3::new(1005.0, 500.0, 0.0),
            ))))
            .unwrap();
        for scale in &scales {
            assert!(crate::scene::annotative::create_annotation_context(document, text, *scale));
        }
        crate::scene::annotative::set_entity_annotative(document, text, true);

        let _ = app.run_command_line("REFCLOSE");
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].refedit_session.is_none(), "the session closed");

        let document = &app.tabs[i].scene.session.document;
        let saved = document
            .block_records
            .get("PANEL")
            .unwrap()
            .entity_handles
            .iter()
            .filter_map(|h| document.get_entity(*h))
            .find(|e| matches!(e, EntityType::Text(_)))
            .expect("the text was saved to the definition");
        for scale in scales {
            let shown =
                crate::scene::annotative::entity_for_annotation_context(document, saved, Some(scale));
            let EntityType::Text(shown) = shown.as_ref() else {
                panic!("a text stays a text");
            };
            let at = shown.insertion_point;
            assert!(
                (at.x - 5.0).abs() < 1e-6 && at.y.abs() < 1e-6,
                "scale {scale:?} draws the text at {at:?}, not at the block's 5,0"
            );
        }
    }
}


// The UNDERLAY command edits selected PDF/DGN underlays; no test drove
// its property options from the command line.
mod underlay_command_tests {
    use super::super::*;
    use document::entities::{Underlay, UnderlayDisplayFlags, UnderlayType};
    use document::EntityType;

    #[test]
    fn underlay_command_edits_the_selected_underlay() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Underlay(Box::new(Underlay::new(UnderlayType::Pdf))))
            .unwrap();
        app.tabs[i].scene.select_entity(handle, true);

        for command in [
            "UNDERLAY FADE 50",
            "UNDERLAY CONTRAST 70",
            "UNDERLAY MONO ON",
            "UNDERLAY CLIP ON",
            "UNDERLAY OFF",
        ] {
            let _ = app.run_command_line(command);
            assert!(app.command_line.last_error.is_none(), "{command}");
        }

        let document::EntityType::Underlay(underlay) =
            app.tabs[i].scene.session.document.get_entity(handle).unwrap()
        else {
            panic!("the underlay remains an Underlay")
        };
        assert_eq!(underlay.fade, 50, "the fade was set");
        assert_eq!(underlay.contrast, 70, "the contrast was set");
        assert!(
            underlay.flags.contains(UnderlayDisplayFlags::MONOCHROME),
            "monochrome was switched on"
        );
        assert!(
            underlay.flags.contains(UnderlayDisplayFlags::CLIPPING),
            "clipping was switched on"
        );
        assert!(!underlay.is_on(), "the underlay was switched off");
    }
}


// The Properties panel switches its rows to the selected entity's type: a
// Table gets table-only rows that a Line does not.
mod entity_specific_properties_tests {
    use super::super::*;
    use document::entities::Table;
    use document::types::Vector3;
    use document::EntityType;

    fn has_field(app: &OpenCADStudio, field: &str) -> bool {
        app.tabs[app.active_tab]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .any(|property| property.field == field)
    }

    #[test]
    fn a_table_shows_table_rows_that_a_line_does_not() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let table = app.tabs[i]
            .scene
            .session.document
            .add_entity(EntityType::Table(Box::new(Table::new(
                Vector3::ZERO,
                2,
                2,
            ))))
            .unwrap();
        let line = app.tabs[i].scene.add_entity(EntityType::Line(
            document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)),
        ));

        app.tabs[i].scene.select_entity(table, true);
        app.tabs[i].selected_handle = Some(table);
        app.refresh_properties();
        assert!(has_field(&app, "tbl_style_handle"), "a table style row is shown");
        assert!(has_field(&app, "tbl_rows"), "the row count is shown");
        assert!(has_field(&app, "tbl_cols"), "the column count is shown");
        assert!(has_field(&app, "tbl_flow_direction"), "the direction row is shown");

        let direction = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "tbl_flow_direction")
            .unwrap()
            .clone();
        let crate::scene::model::object::PropValue::Choice { ref selected, .. } = direction.value
        else {
            panic!("the direction row is a choice")
        };
        let wanted = if selected == "Up" { "Down" } else { "Up" };
        let _ = app
            .set_property_value(direction, &serde_json::json!(wanted))
            .unwrap();
        app.finish_pending_history(i);
        app.refresh_properties();
        let after = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .find(|property| property.field == "tbl_flow_direction")
            .unwrap();
        assert!(
            matches!(&after.value, crate::scene::model::object::PropValue::Choice { selected, .. } if selected == wanted),
            "the table direction changed the row"
        );

        app.tabs[i].scene.select_entity(line, true);
        app.tabs[i].selected_handle = Some(line);
        app.refresh_properties();
        assert!(
            !has_field(&app, "tbl_style_handle"),
            "a line does not get table rows"
        );
    }
}


// A quoted 'QSELECT can run transparently inside a command that is asking for
// objects; that hand-back path had no test.
mod transparent_qselect_tests {
    use crate::app::update::qselect::QSelectMsg;
    use super::super::*;
    use crate::app::Message;
    use document::EntityType;

    #[test]
    fn transparent_qselect_hands_its_matches_back_to_the_running_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let _ = app.run_command_line("LINE 0,0 10,0");
        let _ = app.run_command_line("CIRCLE 20,20 5");
        let line = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| matches!(entity, EntityType::Line(_)).then(|| entity.common().handle))
            .unwrap();
        let circle = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| matches!(entity, EntityType::Circle(_)).then(|| entity.common().handle))
            .unwrap();

        let _ = app.run_command_line("MOVE");
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())),
            "MOVE is asking for objects"
        );
        let _ = app.run_command_line("'QSELECT");
        assert!(app.dialogs.qselect.is_some(), "Quick Select opened transparently");
        assert!(app.selection_ui.transparent_select.is_some(), "MOVE was parked");

        let _ = app.update(Message::QSelect(QSelectMsg::SetType(Some("Circle".into()))));
        let task = app.update(Message::QSelect(QSelectMsg::Apply));
        app.drive_headless_task(task).unwrap();

        assert!(app.dialogs.qselect.is_none(), "Quick Select closed");
        assert!(app.selection_ui.transparent_select.is_none(), "the parked command resumed");
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())
                    && command.prompt().starts_with("MOVE")),
            "the parent MOVE command is back at its object prompt: {:?}",
            app.tabs[i]
                .active_cmd
                .as_ref()
                .map(|command| (command.name(), command.prompt()))
        );
        let selected: Vec<_> = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        assert!(selected.contains(&circle) && !selected.contains(&line), "only the circle was handed back: {selected:?}");
    }
}


// A converted dimensional constraint exposes Constraint Form and Reference
// rows in Properties; driving them had no test.
mod dimensional_constraint_properties_tests {
    use super::super::*;
    use crate::command::StepInput;
    use crate::scene::parametric_constraints::DYNAMIC_DIMENSION_LAYER;
    use document::EntityType;

    #[test]
    fn a_dimensional_constraints_properties_drive_its_form_and_reference() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
        let i = app.active_tab;
        let line = app.tabs[i]
            .scene
            .session.document
            .entities()
            .find_map(|entity| matches!(entity, EntityType::Line(_)).then(|| entity.common().handle))
            .unwrap();
        let dimension = app.tabs[i].scene.add_entity(
            crate::modules::annotate::linear_dim::linear_dimension_entity(
                glam::DVec3::ZERO,
                glam::DVec3::new(40.0, 0.0, 0.0),
                glam::DVec3::new(20.0, 10.0, 0.0),
                glam::DVec3::X,
                None,
            ),
        );
        app.tabs[i]
            .scene
            .attach_dimension_association(dimension, vec![Some(line), Some(line)]);

        let _ = app.run_command_line("DCCONVERT");
        let _ = app.feed_command(StepInput::SelectionComplete(vec![dimension]));
        let _ = app.feed_command(StepInput::Enter);

        app.tabs[i].scene.select_entity(dimension, true);
        app.tabs[i].selected_handle = Some(dimension);
        app.refresh_properties();
        let rows: Vec<_> = app.tabs[i]
            .properties
            .sections
            .iter()
            .flat_map(|section| &section.props)
            .cloned()
            .collect();
        let form = rows
            .iter()
            .find(|property| property.field == "dyn_constraint_form")
            .expect("the Constraint Form row is shown")
            .clone();
        assert!(
            matches!(&form.value, crate::scene::model::object::PropValue::Choice { selected, .. } if selected == "Dynamic"),
            "a converted dimension starts dynamic: {:?}",
            form.value
        );
        assert!(
            rows.iter().any(|property| property.field == "dyn_constraint_reference"),
            "the Reference row is shown too"
        );
        assert_eq!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(dimension)
                .unwrap()
                .common()
                .layer,
            DYNAMIC_DIMENSION_LAYER
        );

        let _ = app
            .set_property_value(form, &serde_json::json!("Annotational"))
            .unwrap();
        app.finish_pending_history(i);
        assert_ne!(
            app.tabs[i]
                .scene
                .session.document
                .get_entity(dimension)
                .unwrap()
                .common()
                .layer,
            DYNAMIC_DIMENSION_LAYER,
            "the Annotational form moves it off the constraints layer"
        );
    }
}

#[test]
fn plugin_command_text_input_routes_single_token_free_text_and_enter() {
    use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand, InteractiveInputKind};
    use std::sync::{Arc, Mutex};

    struct MockTextCmd {
        step: u8,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl InteractiveCommand for MockTextCmd {
        fn prompt(&self) -> String {
            match self.step {
                0 => "Enter count:".into(),
                _ => "Enter label:".into(),
            }
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
            CommandStep::NeedPoint
        }
        fn input_kind(&self) -> InteractiveInputKind {
            match self.step {
                0 => InteractiveInputKind::SingleToken,
                _ => InteractiveInputKind::FreeText,
            }
        }
        fn on_text_input(&mut self, text: &str) -> CommandStep {
            self.seen.lock().unwrap().push(format!("text:{text}"));
            self.step += 1;
            CommandStep::NeedPoint
        }
        fn on_enter(&mut self) -> CommandStep {
            self.seen.lock().unwrap().push("enter".into());
            CommandStep::Done
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut app = crate::app::OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        host.start_interactive(Box::new(MockTextCmd {
            step: 0,
            seen: Arc::clone(&seen),
        }));
    }
    app.sync_dyn_fields();
    assert!(app.plugins.plugin_dialog_state.is_none());
    assert!(app.tabs[i].dyn_fields.is_empty());

    let _ = app.update(crate::app::Message::CommandInput("42".into()));
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.plugins.plugin_dialog_state.is_none());

    let _ = app.update(crate::app::Message::CommandInput("Hello World".into()));
    assert_eq!(app.command_line.input, "Hello World");
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.plugins.plugin_dialog_state.is_none());

    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["text:42", "text:Hello World", "enter"]
    );
}

// ADDSELECTED on a block reference starts a pre-seeded INSERT of the same
// definition instead of refusing the entity type (issue #239 parity).
mod add_selected_insert_tests {
    use super::super::*;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    #[test]
    fn add_selected_on_a_reference_starts_an_insert_of_the_same_block() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let reference = app.tabs[i]
            .scene.session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("VALVE", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].scene.select_entity(reference, true);
        app.tabs[i].dirty = false;

        let _ = app.run_command_line("ADDSELECTED");

        assert!(app.command_line.last_error.is_none());
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("a new INSERT command was installed");
        assert_eq!(command.name(), "-INSERT");
        assert!(
            command.prompt().contains("Specify insertion point"),
            "the command is already at the placement step: {}",
            command.prompt()
        );
        // The name is pre-seeded: feeding the point completes placement with
        // a reference of the same definition (no name prompt is asked).
        let _ = app.feed_command(crate::command::StepInput::Point(
            glam::DVec3::new(20.0, 0.0, 0.0),
        ));
        let _ = app.feed_command(crate::command::StepInput::Enter);
        let _ = app.feed_command(crate::command::StepInput::Enter);
        let _ = app.feed_command(crate::command::StepInput::Enter);
        assert!(app.command_line.last_error.is_none());
        let placed = app.tabs[i]
            .scene.session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Insert(ins) => Some(ins.block_name.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            placed.iter().filter(|name| name.as_str() == "VALVE").count() == 2,
            "a second VALVE reference was placed: {placed:?}"
        );

        // A reference whose definition is not in the drawing is still refused.
        app.tabs[i].active_cmd = None;
        let orphan = app.tabs[i]
            .scene.session.document
            .add_entity(EntityType::Insert(Box::new(Insert::new("MISSING", Vector3::ZERO))))
            .unwrap();
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(orphan, true);
        let _ = app.run_command_line("ADDSELECTED");
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .unwrap_or_default()
                .contains("not defined"),
            "{}",
            app.command_line.last_error.as_deref().unwrap_or_default()
        );
        assert!(app.tabs[i].active_cmd.is_none());
    }
}


// DRAFTINGSETTINGS is the canonical AutoCAD command name for the drafting
// settings window; it opens the same surface as DSETTINGS.
mod drafting_settings_command_tests {
    use super::super::*;
    use crate::app::Message;

    #[test]
    fn drafting_settings_opens_the_settings_popup() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let task = app.dispatch_command("DRAFTINGSETTINGS");
        app.drive_headless_task(task).unwrap();
        assert!(
            app.command_line.last_error.is_none(),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::DraftingSettings),
            "the drafting settings window opened"
        );
        let task = app.update(Message::CloseModal);
        app.drive_headless_task(task).unwrap();
    }
}


// -HATCH resolves to the same scriptable HATCH command the ribbon uses.
mod dash_hatch_alias_tests {
    use super::super::*;

    /// -MTEXT reads its lines on the command line and saves the text without
    /// opening the editor, as one undo step; MTEXT still opens the editor.
    #[test]
    fn dash_mtext_reads_the_text_on_the_command_line() {
        let texts = |app: &OpenCADStudio| -> Vec<(String, f64)> {
            app.tabs[app.active_tab]
                .scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::MText(text) => {
                        Some((text.value.clone(), text.rectangle_width))
                    },
                    _ => None,
                })
                .collect()
        };
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line(r#"-MTEXT 0,0 20,10 "Hello world" "second line" """#);
        assert_eq!(texts(&app), [("Hello world\\Psecond line".to_string(), 20.0)]);
        assert!(app.mtext_editor.is_none());
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        app.undo_active_tab();
        assert!(texts(&app).is_empty(), "one undo step");

        // No text: nothing is drawn.
        let _ = app.run_command_line(r#"-MTEXT 0,0 W 30 """#);
        assert!(texts(&app).is_empty());
        assert!(app.mtext_editor.is_none());

        let _ = app.run_command_line("MTEXT 0,0 20,10");
        assert!(app.mtext_editor.is_some());
    }

    #[test]
    fn dash_hatch_starts_the_hatch_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let task = app.dispatch_command("-HATCH");
        app.drive_headless_task(task).unwrap();
        assert!(app.command_line.last_error.is_none(), "{:?}", app.command_line.last_error);
        let command = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .expect("HATCH is active");
        assert!(
            command.prompt().contains("HATCH"),
            "{}",
            command.prompt()
        );
    }

    /// Without a closed boundary a script or a headless session gets the
    /// message, not a window nobody is there to close.
    #[test]
    fn a_missed_boundary_opens_no_window_when_nobody_can_close_it() {
        for (headless, script) in [(true, false), (false, true), (false, false)] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            app.lifecycle.headless = headless;
            app.scripts.script_running = script;
            app.hatch_boundary_missed(String::new());
            let window = Some(crate::app::ModalKind::HatchBoundaryWarning);
            let attended = !headless && !script;
            assert_eq!(app.active_modal == window, attended, "{headless} {script}");
            assert_eq!(
                app.command_line
                    .history_plain_text()
                    .contains(&crate::tr!("hatch-cmd", "no-valid-boundary")),
                !attended,
            );
        }
    }

    /// A 100 x 50 room of four lines with a gap of 0.4 in its left wall and
    /// one of 1 in its floor, and HATCH after a pick at `pick`.
    fn hatch_in_an_open_room(warning_off: bool, pick: [f64; 2]) -> OpenCADStudio {
        let walls = [
            [[0.0, 0.0], [99.0, 0.0]],
            [[100.0, 0.0], [100.0, 50.0]],
            [[100.0, 50.0], [0.0, 50.0]],
            [[0.0, 50.0], [0.0, 0.4]],
        ];
        hatch_in(&walls, warning_off, pick)
    }

    fn hatch_in(walls: &[[[f64; 2]; 2]], warning_off: bool, pick: [f64; 2]) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.lifecycle.headless = false;
        app.prefs.hatch_boundary_warning_off = warning_off;
        let i = app.active_tab;
        for &[a, b] in walls {
            let point = |p: [f64; 2]| document::types::Vector3::new(p[0], p[1], 0.0);
            let line = document::entities::Line::from_points(point(a), point(b));
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(line));
        }
        app.tabs[i].scene.zoom_to_window(
            glam::DVec3::new(-10.0, -10.0, 0.0),
            glam::DVec3::new(110.0, 60.0, 0.0),
        );
        let task = app.dispatch_command("HATCH");
        app.drive_headless_task(task).unwrap();
        feed(
            &mut app,
            StepInput::Point(glam::DVec3::new(pick[0], pick[1], 0.0)),
        );
        app
    }

    fn feed(app: &mut OpenCADStudio, input: StepInput) {
        let task = app.feed_command(input);
        app.drive_headless_task(task).unwrap();
    }

    fn marks(app: &OpenCADStudio) -> Vec<([f64; 2], bool)> {
        app.hatch_gap_marks(app.active_tab)
            .into_iter()
            .map(|(at, shown)| ([at.x, at.y], shown))
            .collect()
    }

    fn view_is_at(app: &OpenCADStudio, [x, y]: [f64; 2]) -> bool {
        let target = app.tabs[app.active_tab]
            .scene
            .view_state
            .camera
            .borrow()
            .target;
        (target.x - x).hypot(target.y - y) < 1e-3
    }

    const LEFT: [f64; 2] = [0.0, 0.2];
    const FLOOR: [f64; 2] = [99.5, 0.0];

    fn gaps_marked() -> String {
        crate::tr!(
            "hatch-warning",
            "gaps-marked",
            count = "2",
            size = crate::entities::prompt_values::length(1.0)
        )
    }

    #[test]
    fn the_boundary_warning_marks_the_gaps_and_zooms_to_the_nearest() {
        let mut app = hatch_in_an_open_room(false, [10.0, 10.0]);
        let window = Some(crate::app::ModalKind::HatchBoundaryWarning);
        assert_eq!(app.active_modal, window);
        let state = app.hatch_ui.hatch_boundary_warning.as_ref().unwrap();
        assert_eq!(state.gaps_marked, Some(gaps_marked()));
        assert_eq!(marks(&app), [(LEFT, false), (FLOOR, false)]);

        let zoom = crate::ui::window::hatch_dialogs::HatchDialogMsg::WarningZoom;
        let task = app.update(Message::HatchDialog(zoom));
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.active_modal, None);
        assert!(view_is_at(&app, LEFT));
        assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
        assert!(
            app.tabs[app.active_tab].active_cmd.is_some(),
            "HATCH goes on"
        );
    }

    /// With the window turned off, the message says the same, and the option
    /// goes from gap to gap and round to the first.
    #[test]
    fn the_prompt_zooms_from_gap_to_gap_with_the_warning_off() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        assert_eq!(app.active_modal, None);
        assert!(app
            .command_line
            .history_plain_text()
            .contains(&gaps_marked()));
        let offered = |app: &OpenCADStudio| {
            app.command_line
                .step_options()
                .iter()
                .any(|o| o.keyword == "Z")
        };
        assert!(offered(&app));
        for at in [LEFT, FLOOR, LEFT] {
            feed(&mut app, StepInput::Text("Z".into()));
            assert!(view_is_at(&app, at), "{at:?}");
        }
    }

    /// The marks belong to the last pick: they go with the next one, with a
    /// new gap tolerance, and with the command.
    #[test]
    fn the_gap_marks_go_when_they_no_longer_apply() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        feed(
            &mut app,
            StepInput::Point(glam::DVec3::new(-500.0, 10.0, 0.0)),
        );
        assert_eq!(marks(&app), []);

        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        let i = app.active_tab;
        let panel = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .hatch_panel_mut()
            .unwrap();
        let mut settings = panel.hatch_settings().unwrap();
        panel.set_hatch_settings(settings.clone());
        assert_eq!(panel.hatch_gaps().len(), 2, "no change");
        settings.gap_tolerance = 0.5;
        panel.set_hatch_settings(settings);
        assert_eq!(marks(&app), []);
        feed(
            &mut app,
            StepInput::Point(glam::DVec3::new(10.0, 10.0, 0.0)),
        );
        assert_eq!(
            marks(&app),
            [(FLOOR, false)],
            "the tolerance closes the other"
        );

        feed(&mut app, StepInput::Escape);
        assert_eq!(marks(&app), []);
    }

    /// Objects selected instead of a point.
    #[test]
    fn a_selection_that_closes_no_area_marks_its_gaps() {
        let mut app = hatch_in_an_open_room(true, [-500.0, 10.0]);
        assert_eq!(marks(&app), []);
        let i = app.active_tab;
        let handles = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle)
            .collect();
        feed(&mut app, StepInput::Text("S".into()));
        feed(&mut app, StepInput::SelectionComplete(handles));
        assert_eq!(marks(&app), [(LEFT, false), (FLOOR, false)]);
    }

    /// The start and the end of each line, in the order they were drawn.
    fn walls(app: &OpenCADStudio) -> Vec<[[f64; 2]; 2]> {
        let document = &app.tabs[app.active_tab].scene.session.document;
        document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Line(line) => {
                    Some([[line.start.x, line.start.y], [line.end.x, line.end.y]])
                }
                _ => None,
            })
            .collect()
    }

    fn hatches(app: &OpenCADStudio) -> usize {
        let document = &app.tabs[app.active_tab].scene.session.document;
        document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Hatch(_)))
            .count()
    }

    fn offers_close(app: &OpenCADStudio) -> bool {
        let options = app.command_line.step_options();
        options.iter().any(|option| option.keyword == "CL")
    }

    fn key(app: &mut OpenCADStudio, text: &str) {
        feed(app, StepInput::Text(text.into()));
    }

    const CLOSED: [[[f64; 2]; 2]; 4] = [
        [[0.0, 0.0], [100.0, 0.0]],
        [[100.0, 0.0], [100.0, 50.0]],
        [[100.0, 50.0], [0.0, 50.0]],
        [[0.0, 50.0], [0.0, 0.0]],
    ];

    /// Each repair goes on to the next gap, and the last one fills the area
    /// that was picked. UNDO after the command takes it all back at once.
    #[test]
    fn close_gap_repairs_each_gap_and_then_fills_the_area() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        let open = walls(&app);
        assert!(!offers_close(&app), "no gap is on screen yet");
        key(&mut app, "CL");
        assert_eq!(walls(&app), open);

        key(&mut app, "Z");
        assert!(offers_close(&app));
        key(&mut app, "CL");
        assert_eq!(marks(&app), [(FLOOR, true)]);
        assert!(view_is_at(&app, FLOOR));
        assert_eq!(walls(&app)[3], CLOSED[3]);
        assert_eq!(walls(&app)[0], open[0]);

        key(&mut app, "CL");
        assert_eq!(walls(&app), CLOSED);
        assert_eq!(marks(&app), []);
        assert!(!offers_close(&app));
        assert!(view_is_at(&app, [50.0, 25.0]), "the area is shown");
        let previews = &app.tabs[app.active_tab].scene.previews;
        assert!(!previews.preview_hatches.is_empty(), "and filled");

        feed(&mut app, StepInput::Enter);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        assert_eq!(hatches(&app), 1);
        app.undo_active_tab();
        assert_eq!(hatches(&app), 0);
        assert_eq!(walls(&app), open);
    }

    /// With a gap skipped, a repair goes on to the gap after it, and then
    /// round to the one that was skipped.
    #[test]
    fn close_gap_comes_back_to_a_gap_that_was_skipped() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        key(&mut app, "Z");
        key(&mut app, "Z");
        key(&mut app, "CL");
        assert_eq!(marks(&app), [(LEFT, true)]);
        assert!(view_is_at(&app, LEFT));
    }

    /// Three gaps, the middle one closed first: the next is the third, and
    /// Undo goes back to the one that it opens again.
    #[test]
    fn close_gap_goes_on_from_the_gap_it_closed() {
        let walls = [
            [[0.0, 0.0], [99.0, 0.0]],
            [[100.0, 0.0], [100.0, 49.0]],
            [[100.0, 50.0], [0.0, 50.0]],
            [[0.0, 50.0], [0.0, 0.4]],
        ];
        const RIGHT: [f64; 2] = [100.0, 49.5];
        let mut app = hatch_in(&walls, true, [10.0, 10.0]);
        key(&mut app, "Z");
        key(&mut app, "Z");
        key(&mut app, "CL");
        assert_eq!(marks(&app), [(LEFT, false), (RIGHT, true)]);
        key(&mut app, "Z");
        assert_eq!(marks(&app), [(LEFT, true), (RIGHT, false)]);
        key(&mut app, "U");
        assert_eq!(marks(&app), [(LEFT, false), (FLOOR, true), (RIGHT, false)]);
    }

    /// Undo during the command takes back the area, then one repair at a time,
    /// and HATCH goes on; an area picked after a repair goes first.
    #[test]
    fn undo_in_hatch_opens_the_closed_gaps_again() {
        for typed in [true, false] {
            let undo = |app: &mut OpenCADStudio| {
                if typed {
                    key(app, "U");
                } else {
                    let message = Message::History(crate::ui::messages::HistoryMsg::Undo);
                    let task = app.update(message);
                    app.drive_headless_task(task).unwrap();
                }
                assert!(app.tabs[app.active_tab].active_cmd.is_some());
            };
            let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
            let open = walls(&app);
            key(&mut app, "Z");
            key(&mut app, "CL");
            key(&mut app, "CL");
            undo(&mut app);
            assert_eq!(walls(&app), CLOSED, "the area only");
            undo(&mut app);
            assert_eq!(marks(&app), [(FLOOR, true)]);
            assert!(view_is_at(&app, FLOOR));
            undo(&mut app);
            assert_eq!(walls(&app), open);
            assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
            // And the repair can be made again.
            key(&mut app, "CL");
            key(&mut app, "CL");
            assert_eq!(walls(&app), CLOSED);
            feed(&mut app, StepInput::Enter);
            assert_eq!(hatches(&app), 1);
        }
    }

    /// What Escape leaves is one step for UNDO.
    #[test]
    fn a_closed_gap_stays_when_hatch_is_cancelled() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        let open = walls(&app);
        key(&mut app, "Z");
        key(&mut app, "CL");
        feed(&mut app, StepInput::Escape);
        assert_eq!(walls(&app)[3], CLOSED[3]);
        app.undo_active_tab();
        assert_eq!(walls(&app), open);
    }

    #[test]
    fn close_gap_refuses_a_locked_layer_and_goes_on() {
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        let open = walls(&app);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.layers.get_mut("0").unwrap().lock();
        key(&mut app, "Z");
        key(&mut app, "CL");
        assert_eq!(walls(&app), open);
        assert!(app
            .command_line
            .history_plain_text()
            .contains("locked layer"));
        assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
        assert!(app.tabs[i].active_cmd.is_some());
        assert!(offers_close(&app));
    }

    /// HATCH after a pick at (5, 5) in a 10 x 10 room whose right side is
    /// `side`, which its floor and ceiling stop 0.5 and 0 short of.
    fn hatch_beside(side: document::EntityType) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.lifecycle.headless = false;
        app.prefs.hatch_boundary_warning_off = true;
        let i = app.active_tab;
        let point = |x: f64, y: f64| document::types::Vector3::new(x, y, 0.0);
        for (a, b) in [
            (point(0.0, 0.0), point(9.5, 0.0)),
            (point(0.0, 10.0), point(10.0, 10.0)),
            (point(0.0, 0.0), point(0.0, 10.0)),
        ] {
            let line = document::entities::Line::from_points(a, b);
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(line));
        }
        app.tabs[i].scene.add_entity(side);
        app.tabs[i].scene.zoom_to_window(
            glam::DVec3::new(-5.0, -5.0, 0.0),
            glam::DVec3::new(20.0, 15.0, 0.0),
        );
        let task = app.dispatch_command("HATCH");
        app.drive_headless_task(task).unwrap();
        feed(&mut app, StepInput::Point(glam::DVec3::new(5.0, 5.0, 0.0)));
        app
    }

    /// The floor runs on to an arc that goes past it, and stops on the arc.
    #[test]
    fn close_gap_extends_a_line_to_an_arc() {
        // Through (10, 10) and (10, 0), and on past both.
        let arc = document::entities::Arc::from_center_radius_angles(
            document::types::Vector3::new(5.0, 5.0, 0.0),
            50f64.sqrt(),
            -1.0,
            1.0,
        );
        let mut app = hatch_beside(document::EntityType::Arc(arc));
        assert_eq!(marks(&app).len(), 1, "{:?}", marks(&app));
        key(&mut app, "Z");
        key(&mut app, "CL");
        let [_, [x, y]] = walls(&app)[0];
        assert!((x - 10.0).abs() < 1e-9 && y == 0.0, "{x}, {y}");
        assert_eq!(marks(&app), []);
        feed(&mut app, StepInput::Enter);
        assert_eq!(hatches(&app), 1);
    }

    #[test]
    fn close_gap_refuses_what_it_cannot_move_and_goes_on() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.lifecycle.headless = false;
        app.prefs.hatch_boundary_warning_off = true;
        // Geometry Cleanup, whose repairs these are, does not read a 3D
        // polyline.
        let corners = [
            [1.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
            [0.0, 1.0],
        ];
        let outline = document::entities::Polyline3D::from_points(
            corners
                .map(|[x, y]| document::types::Vector3::new(x, y, 0.0))
                .to_vec(),
        );
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Polyline3D(Box::new(outline)));
        app.tabs[i].scene.zoom_to_window(
            glam::DVec3::new(-5.0, -5.0, 0.0),
            glam::DVec3::new(20.0, 15.0, 0.0),
        );
        let task = app.dispatch_command("HATCH");
        app.drive_headless_task(task).unwrap();
        feed(&mut app, StepInput::Point(glam::DVec3::new(5.0, 5.0, 0.0)));
        assert_eq!(marks(&app).len(), 1);
        let before = app.tabs[i].history.undo_stack.len();
        key(&mut app, "Z");
        key(&mut app, "CL");
        let refusal = crate::tr!("hatch-warning", "gap-not-closed");
        assert!(app.command_line.history_plain_text().contains(&refusal));
        assert_eq!(app.tabs[i].history.undo_stack.len(), before);
        assert!(app.tabs[i].active_cmd.is_some() && offers_close(&app));
    }

    /// The gaps of a selection are closed in the same way.
    #[test]
    fn close_gap_repairs_a_selection() {
        let mut app = hatch_in_an_open_room(true, [-500.0, 10.0]);
        let handles = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .map(|e| e.common().handle)
            .collect();
        key(&mut app, "S");
        feed(&mut app, StepInput::SelectionComplete(handles));
        key(&mut app, "Z");
        key(&mut app, "CL");
        assert_eq!(marks(&app), [(FLOOR, true)]);
        key(&mut app, "U");
        assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
        key(&mut app, "CL");
        key(&mut app, "CL");
        assert_eq!(walls(&app), CLOSED);
        assert!(view_is_at(&app, [50.0, 25.0]));
        feed(&mut app, StepInput::Enter);
        assert_eq!(hatches(&app), 1);
    }
}



// -TEXT resolves to the interactive TEXT command, which accepts command-line
// which already accept corner points and text from the command line.
mod dash_text_alias_tests {
    use super::super::*;

    #[test]
    fn dash_text_starts_the_text_command() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for (cmd, prompt) in [

            ("-TEXT", "TEXT"),
        ] {
            app.tabs[app.active_tab].active_cmd = None;
            let task = app.dispatch_command(cmd);
            app.drive_headless_task(task).unwrap();
            assert!(app.command_line.last_error.is_none(), "{cmd}");
            let active = app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .unwrap_or_else(|| panic!("{cmd} did not start a command"));
            assert!(active.prompt().contains(prompt), "{cmd}: {}", active.prompt());
        }
    }
}

// An edit that splits an object keeps the object: its handle, and with it its
// groups, dimensions and hatches.
mod edits_keep_the_object_tests {
    use super::super::*;
    use document::EntityType;

    fn drawing(lines: &[&str]) -> (OpenCADStudio, Vec<Handle>) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let _ = app.run_command_line(line);
            assert!(app.command_line.last_error.is_none(), "{line}: {:?}", app.command_line.last_error);
        }
        let handles = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .map(|entity| entity.common().handle)
            .collect();
        (app, handles)
    }

    fn entity(app: &OpenCADStudio, handle: Handle) -> &EntityType {
        app.tabs[app.active_tab]
            .scene
            .session.document
            .get_entity(handle)
            .expect("the edited object is still there")
    }

    fn start(app: &mut OpenCADStudio, command: &str) {
        let task = app.dispatch_command(command);
        app.drive_headless_task(task).unwrap();
    }

    fn pick(app: &mut OpenCADStudio, handle: Handle, x: f64, y: f64) {
        let _ = app.feed_command(StepInput::EntityPick(handle, glam::DVec3::new(x, y, 0.0)));
    }

    #[test]
    fn fillet_keeps_both_lines() {
        let (mut app, h) = drawing(&["LINE 0,0 100,0 \"\"", "LINE 0,0 0,100 \"\""]);
        start(&mut app, "FILLET");
        let _ = app.feed_active_cmd("R");
        let _ = app.feed_active_cmd("10");
        pick(&mut app, h[0], 50.0, 0.0);
        pick(&mut app, h[1], 0.0, 50.0);
        for handle in [h[0], h[1]] {
            let EntityType::Line(line) = entity(&app, handle) else {
                panic!("a line stays a line");
            };
            let length = (line.end.x - line.start.x).hypot(line.end.y - line.start.y);
            assert!((length - 90.0).abs() < 1e-6, "{length}");
        }
    }

    #[test]
    fn a_polyline_cut_in_two_stays_as_one_of_the_pieces() {
        let (mut app, h) = drawing(&[
            "PLINE 0,0 100,0 100,50 \"\"",
            "LINE 40,-10 40,10 \"\"",
            "LINE 60,-10 60,10 \"\"",
        ]);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(h[1], false);
        app.tabs[i].scene.select_entity(h[2], false);
        start(&mut app, "TRIM");
        pick(&mut app, h[0], 50.0, 0.0);
        assert!(matches!(entity(&app, h[0]), EntityType::LwPolyline(_)));
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 4);
    }

    #[test]
    fn join_keeps_the_first_object_and_splinefit_its_layer() {
        let (mut app, h) = drawing(&["LINE 0,0 10,0 \"\"", "LINE 10,0 20,0 \"\""]);
        let _ = app.handle_join_entities(vec![h[0], h[1]]);
        assert!(matches!(entity(&app, h[0]), EntityType::Line(line) if line.length() == 20.0));
        let i = app.active_tab;
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 1);
        app.undo_active_tab();
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);

        let (mut app, h) = drawing(&["-LAYER M Walls \"\"", "PLINE 0,0 10,0 20,10 \"\""]);
        let i = app.active_tab;
        app.tabs[i].scene.select_entity(h[0], true);
        start(&mut app, "SPLINEFIT");
        let mut entities = app.tabs[i].scene.session.document.entities();
        let spline = entities.next().expect("the spline");
        assert!(matches!(spline, EntityType::Spline(_)));
        assert_eq!(spline.common().layer, "Walls");
        assert!(entities.next().is_none());
    }
}

#[cfg(test)]
mod impossible_value_tests {
    use super::super::*;

    fn drawing(setup: &[&str]) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        for line in setup {
            let _ = app.run_command_line(line);
        }
        app
    }

    fn count(app: &OpenCADStudio) -> usize {
        app.tabs[app.active_tab].scene.session.document.entities().count()
    }

    /// A size no object can have is refused with a message. The rest of the
    /// line does not run, so the closing Enter draws no default either.
    #[test]
    fn a_refused_value_ends_the_line_and_draws_nothing() {
        for line in [
            "CIRCLE 0,0 0",
            "CIRCLE 0,0 -3",
            "CIRCLE 0,0 abc",
            "CIRCLE 0,0 D 0",
            "POLYGON 2 0,0 I 5",
            "POLYGON 2000 0,0 I 5",
            "POLYGON 6 0,0 I 0",
            "POLYGON 6 0,0 I -5",
            "DONUT -1 5 0,0",
            "PLINE 0,0 W -1",
            "OFFSET 0",
            "OFFSET -3",
            "BOX 0,0 C 0",
            "BOX 0,0 L 0",
            "BOX 0,0 5,5 0",
            "SPHERE 0,0 0",
            "SPHERE 0,0 -3",
            "SPHERE 0,0 D 0",
            "CYLINDER 0,0 0",
            "CYLINDER 0,0 -3",
            "CYLINDER 0,0 3 0",
            "CONE 0,0 0",
            "CONE 0,0 -3",
            "TORUS 0,0 0",
            "TORUS 0,0 5 -1",
            "PYRAMID 0,0 0",
            "PYRAMID S 2",
            "DIMLINEAR 0,0 10,0 R abc",
            "DIMLINEAR 0,0 10,0 A abc",
        ] {
            let mut app = drawing(&[]);
            let before = count(&app);
            let errors = app.command_line.error_revision;
            let _ = app.run_command_line(line);
            assert_ne!(app.command_line.error_revision, errors, "{line} says why");
            assert_eq!(count(&app), before, "{line} draws nothing");
            assert!(
                app.tabs[app.active_tab].active_cmd.is_none(),
                "{line} leaves no command open"
            );
        }
    }

    /// What a line drew before the refused value stays.
    #[test]
    fn a_refused_arc_angle_keeps_the_segments_before_it() {
        let mut app = drawing(&[]);
        let errors = app.command_line.error_revision;
        let _ = app.run_command_line("PLINE 0,0 10,0 A A 0");
        assert_ne!(app.command_line.error_revision, errors);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let drawn: Vec<_> = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::LwPolyline(pline) => Some(pline.vertices.len()),
                _ => None,
            })
            .collect();
        assert_eq!(drawn, [2]);
    }

    /// A radius or chord that joins nothing ends ARC without an arc.
    #[test]
    fn arc_refuses_values_that_give_no_arc() {
        for line in [
            "ARC 0,0 E 10,0 R 1",
            "ARC 0,0 E 10,0 R 0",
            "ARC C 0,0 5,0 L 100",
            "ARC C 0,0 5,0 L 0",
        ] {
            let mut app = drawing(&[]);
            let before = count(&app);
            let _ = app.run_command_line(line);
            assert_eq!(count(&app), before, "{line} draws nothing");
            assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line}");
        }
    }

    /// Typed step by step, the prompt stays and takes a good value next.
    #[test]
    fn the_prompt_stays_after_a_refused_value() {
        let mut app = drawing(&[]);
        let before = count(&app);
        let task = app.dispatch_command("CIRCLE");
        app.drive_headless_task(task).unwrap();
        for word in ["0,0", "-3", "abc", "0"] {
            let _ = app.feed_active_cmd(word);
            assert!(app.tabs[app.active_tab].active_cmd.is_some(), "{word}");
            assert_eq!(count(&app), before, "{word}");
        }
        let _ = app.feed_active_cmd("3");
        assert_eq!(count(&app), before + 1);
    }

    /// The same for commands that work on an object.
    #[test]
    fn divide_and_measure_refuse_impossible_answers() {
        for (command, value) in [("DIVIDE", "1"), ("DIVIDE", "0"), ("MEASURE", "0"), ("MEASURE", "-2")] {
            let mut app = drawing(&["LINE 0,0 10,0"]);
            let line = app.tabs[app.active_tab]
                .scene
                .session
                .document
                .entities()
                .next()
                .unwrap()
                .common()
                .handle;
            let line = &format!("{command} 0x{:X} {value}", line.value());
            let before = count(&app);
            let errors = app.command_line.error_revision;
            let _ = app.run_command_line(line);
            assert_ne!(app.command_line.error_revision, errors, "{line} says why");
            assert_eq!(count(&app), before, "{line} adds nothing");
        }
    }

    /// SCALE by nothing or less leaves the object as it was.
    #[test]
    fn scale_refuses_impossible_factors() {
        for value in ["0", "-3", "R 0", "R -3", "R 2 0"] {
            let mut app = drawing(&["CIRCLE 0,0 2"]);
            let circle = |app: &OpenCADStudio| {
                app.tabs[app.active_tab]
                    .scene
                    .session
                    .document
                    .entities()
                    .find_map(|e| match e {
                        document::EntityType::Circle(c) => Some((c.common.handle, c.radius)),
                        _ => None,
                    })
                    .unwrap()
            };
            let (handle, _) = circle(&app);
            let errors = app.command_line.error_revision;
            let line = format!("SCALE 0x{:X} \"\" 0,0 {value}", handle.value());
            let _ = app.run_command_line(&line);
            assert_ne!(app.command_line.error_revision, errors, "{line} says why");
            assert_eq!(circle(&app).1, 2.0, "{line}");
        }
    }

    /// A point more than the command asks for does not undo the rest.
    #[test]
    fn a_surplus_point_stops_nothing() {
        let mut app = drawing(&[]);
        let before = count(&app);
        let _ = app.run_command_line("CIRCLE 0,0 D 4 9,9");
        assert_eq!(count(&app), before + 1);
    }

    /// Good values still work on one line.
    #[test]
    fn possible_values_still_draw() {
        for line in [
            "CIRCLE 0,0 3",
            "CIRCLE 0,0 D 4",
            "POLYGON 6 0,0 I 5",
            "DONUT 0 5 0,0",
            "PLINE 0,0 W 1 2 10,0",
            "RECTANG 0,0 10,5",
        ] {
            let mut app = drawing(&[]);
            let before = count(&app);
            let _ = app.run_command_line(line);
            assert_eq!(count(&app), before + 1, "{line}: {}", app.command_line.history_plain_text());
        }
    }
}

#[cfg(test)]
mod dialog_verb_line_tests {
    use super::super::*;

    #[test]
    fn bclose_takes_save_or_discard_on_its_line() {
        use document::{types::Vector3, EntityType};

        for (line, left, circles) in [
            ("BCLOSE S", 2, 0),
            ("BC _Save", 2, 0),
            ("BCLOSE D", 1, 0),
            ("BCLOSE S CIRCLE 50,50 3", 2, 1),
        ] {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            app.tabs[i].scene.define_block_raw(
                "VALVE",
                Vector3::ZERO,
                vec![EntityType::Line(document::Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(10.0, 0.0, 0.0),
                ))],
            );
            let _ = app.run_command_line("-BEDIT VALVE");
            assert!(app.tabs[i].active_block_edit_session().is_some());
            let _ = app.run_command_line("CIRCLE 3,0 2");

            let _ = app.run_command_line(line);

            assert!(app.tabs[i].active_block_edit_session().is_none(), "{line}: still open");
            assert_eq!(app.active_modal, None, "{line}");
            assert!(app.tabs[i].active_cmd.is_none(), "{line}: the word started a command");
            let document = &app.tabs[i].scene.session.document;
            let members = document.block_records.get("VALVE").unwrap().entity_handles.len();
            assert_eq!(members, left, "{line}");
            let model = document.block_records.get("*Model_Space").unwrap().handle;
            let drawn = document
                .entities()
                .filter(|e| matches!(e, EntityType::Circle(_)) && e.common().owner_handle == model)
                .count();
            assert_eq!(drawn, circles, "{line}");
        }
    }

    /// BLOCK, INSERT and TABLE open a window or palette by themselves; with
    /// values on the line they are the command line forms.
    #[test]
    fn values_after_a_dialog_verb_go_to_its_command_line_form() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let run = |app: &mut OpenCADStudio, cmd: &str| {
            let reply = app.automation_op(&serde_json::json!({"op":"run","cmd":cmd}).to_string());
            assert!(app.active_modal.is_none(), "{cmd}: {reply:?}");
            let i = app.active_tab;
            assert!(app.tabs[i].active_cmd.is_none(), "{cmd}: {reply:?}");
        };
        run(&mut app, "CIRCLE 0,0 5");
        run(&mut app, "BLOCK Hole 0,0 ALL \"\"");
        run(&mut app, "INSERT Hole 40,20 1 1 0");
        run(&mut app, "_.insert Hole 60,20 1 1 0");
        run(&mut app, "TABLE 3 4 90,-5");
        let i = app.active_tab;
        let document = &app.tabs[i].scene.session.document;
        let at = |x: f64| {
            document.entities().any(|entity| {
                matches!(entity, document::EntityType::Insert(insert)
                    if (insert.insert_point.x - x).abs() < 1e-9 && insert.insert_point.y == 20.0)
            })
        };
        assert!(at(40.0) && at(60.0));
        assert!(document
            .entities()
            .any(|entity| matches!(entity, document::EntityType::Table(_))));
        // Without values the verb still opens its window.
        let _ = app.run_command_line("BLOCK");
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::BlockDefinition));
    }
}

#[cfg(test)]
mod derived_object_appearance_tests {
    use super::*;
    use document::types::{Color, LineWeight};

    /// Run `command` on two red, heavy lines of layer SOURCE while the current
    /// properties are ByLayer on layer OTHER, and check the object it adds.
    fn new_object_looks_like_the_lines(command: &str, options: &[&str]) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in ["-LAYER Make SOURCE \"\"", "LINE 0,0 40,0", "LINE 50,10 50,60"] {
            let _ = app.run_command_line(line);
        }
        let i = app.active_tab;
        let handles: Vec<Handle> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|entity| entity.common().handle)
            .collect();
        assert_eq!(handles.len(), 2);
        for &handle in &handles {
            let entity = app.tabs[i]
                .scene
                .session
                .document
                .get_entity_mut(handle)
                .unwrap();
            entity.common_mut().color = Color::Index(1);
            entity.common_mut().line_weight = LineWeight::from_value(50);
        }
        let _ = app.run_command_line("-LAYER Make OTHER \"\"");

        let task = app.dispatch_command(command);
        app.drive_headless_task(task).unwrap();
        for option in options {
            let _ = app.feed_active_cmd(option);
        }
        for (handle, point) in [
            (handles[0], glam::DVec3::new(35.0, 0.0, 0.0)),
            (handles[1], glam::DVec3::new(50.0, 15.0, 0.0)),
        ] {
            let _ = app.feed_command(crate::command::StepInput::EntityPick(handle, point));
        }

        let added: Vec<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|entity| !handles.contains(&entity.common().handle))
            .map(|entity| {
                let common = entity.common();
                (common.layer.clone(), common.color, common.line_weight)
            })
            .collect();
        assert_eq!(
            added,
            [(
                "SOURCE".to_string(),
                Color::Index(1),
                LineWeight::from_value(50)
            )],
            "{command}"
        );
    }

    #[test]
    fn a_no_trim_fillet_arc_looks_like_its_line() {
        new_object_looks_like_the_lines("FILLET", &["R", "5", "T", "N"]);
    }

    #[test]
    fn a_no_trim_chamfer_line_looks_like_its_line() {
        new_object_looks_like_the_lines("CHAMFER", &["D", "5", "5", "T", "N"]);
    }

    #[test]
    fn a_blend_spline_looks_like_its_first_curve() {
        new_object_looks_like_the_lines("BLEND", &[]);
    }
}

mod gathered_selection_tests {
    use super::super::*;

    fn two_circles() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in ["CIRCLE 0,0 5", "CIRCLE 30,0 5"] {
            let _ = app.run_command_line(line);
        }
        app
    }

    fn selected(app: &OpenCADStudio) -> usize {
        app.tabs[app.active_tab].scene.session.selection_set.selected.len()
    }

    // The set a command asked for is its own: the next command must not find it.
    #[test]
    fn a_command_that_asked_for_its_objects_leaves_none_selected() {
        for line in [
            "LIST L \"\"",
            "CHPROP L \"\" C 1",
            "DRAWORDER L \"\" F",
            "SETBYLAYER L \"\" Y Y",
            "REVERSE L \"\"",
            "FLATTEN L \"\"",
            "COPYCLIP L \"\"",
            "HYPERLINK L \"\" https://example.com",
        ] {
            let mut app = two_circles();
            let _ = app.run_command_line(line);
            assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line}");
            assert_eq!(selected(&app), 0, "{line}");
        }
    }

    #[test]
    fn the_next_command_works_on_the_object_it_is_given() {
        let mut app = two_circles();
        let _ = app.run_command_line("LIST L \"\"");
        let _ = app.run_command_line("ERASE 5,0 \"\"");
        let i = app.active_tab;
        let left: Vec<f64> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Circle(c) => Some(c.center.x),
                _ => None,
            })
            .collect();
        assert_eq!(left, [30.0], "{}", app.command_line.history_plain_text());
        // Previous still brings the last set back.
        let _ = app.run_command_line("LIST ALL \"\"");
        let _ = app.run_command_line("ERASE P \"\"");
        assert_eq!(app.tabs[i].scene.session.document.entities().count(), 0);
    }

    #[test]
    fn select_leaves_its_objects_selected() {
        let mut app = two_circles();
        let _ = app.run_command_line("SELECT ALL \"\"");
        assert_eq!(selected(&app), 2);
        // A set selected before the command stays as it was.
        let _ = app.run_command_line("LIST");
        assert_eq!(selected(&app), 2);
    }
}

#[cfg(test)]
mod box_corner_height_tests {
    use super::super::*;

    fn box_bounds(line: &str) -> Option<[f64; 6]> {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line(line);
        let found = app.automation_op(r#"{"op":"query","detail":"full"}"#);
        let bounds = &found["entities"].as_array().expect("entities").first()?["bounds"];
        let value = |end: &str, k: usize| (bounds[end][k].as_f64().unwrap() * 1000.0).round() / 1000.0;
        Some([
            value("min", 0),
            value("min", 1),
            value("min", 2),
            value("max", 0),
            value("max", 1),
            value("max", 2),
        ])
    }

    #[test]
    fn two_corners_at_different_heights_span_the_box() {
        assert_eq!(box_bounds("BOX 0,0,0 10,8,5"), Some([0.0, 0.0, 0.0, 10.0, 8.0, 5.0]));
        assert_eq!(box_bounds("BOX 0,0,0 10,8,-5"), Some([0.0, 0.0, -5.0, 10.0, 8.0, 0.0]));
    }

    #[test]
    fn corners_at_one_height_still_ask_for_the_height() {
        assert_eq!(box_bounds("BOX 0,0 10,8 5"), Some([0.0, 0.0, 0.0, 10.0, 8.0, 5.0]));
        assert_eq!(box_bounds("BOX 0,0,2 10,8,2 5"), Some([0.0, 0.0, 2.0, 10.0, 8.0, 7.0]));
    }
}

#[cfg(test)]
mod array_base_point_tests {
    use super::super::*;

    #[test]
    fn the_base_point_of_a_rectangular_array_is_asked_for_and_reads_as_a_point() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("CIRCLE 5,5 1");
        let i = app.active_tab;
        let circle = app.tabs[i].scene.session.document.entities().next().unwrap().common().handle;
        app.tabs[i].scene.select_entity(circle, true);
        let task = app.dispatch_command("ARRAYRECT");
        app.drive_headless_task(task).unwrap();
        let prompt = |app: &OpenCADStudio| app.tabs[i].active_cmd.as_ref().expect("still asking").prompt();
        let rows = prompt(&app);

        let _ = app.feed_active_cmd("B");
        assert!(prompt(&app).contains("base point"), "{}", prompt(&app));
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(prompt(&app), rows, "Enter goes back to the row count");

        // A point, not a list of plain numbers: feet and inches are read too.
        let _ = app.feed_active_cmd("B");
        let _ = app.feed_active_cmd("1',2'");
        assert_eq!(prompt(&app), rows);
        for value in ["2", "2", "10", "10"] {
            let _ = app.feed_active_cmd(value);
        }
        assert!(app.tabs[i].active_cmd.is_none(), "{}", app.command_line.history_plain_text());
    }
}

#[cfg(test)]
mod typed_point_picks_drawn_objects_tests {
    use super::super::*;

    fn left_after(lines: &[&str]) -> (usize, String) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let _ = app.run_command_line(line);
        }
        // The lines of a table's picture sit in a block of their own.
        let scene = &app.tabs[app.active_tab].scene;
        let space = scene.model_space_block_handle();
        let left = scene
            .session
            .document
            .entities()
            .filter(|entity| entity.common().owner_handle == space)
            .count();
        (left, app.command_line.history_plain_text())
    }

    #[test]
    fn a_point_on_what_an_object_draws_selects_it() {
        for lines in [
            &["BOX 0,0 10,10 5", "ERASE 5,0 \"\""][..],
            &["CIRCLE 0,0 5", "REGION L \"\"", "ERASE 5,0 \"\""],
            &["SOLID 0,0 10,0 0,10 10,10 \"\"", "ERASE 5,0 \"\""],
            &["3DFACE 0,0 10,0 10,10 0,10 \"\"", "ERASE 5,0 \"\""],
            &["MLINE J Z S 1 0,0 10,0 \"\"", "ERASE 5,0.5 \"\""],
            &["WIPEOUT 0,0 10,0 10,10 \"\"", "ERASE 5,0 \"\""],
            &["TABLE 2 2 0,0", "ERASE 0,0 \"\""],
            &["HELIX 0,0 10 10 T 3 30", "ERASE 10,0 \"\""],
            &["HELIX 0,0 10 10 T 3 30", "ERASE 0,10 \"\""],
            // Splines out of plane.
            &["SPLINE 0,0,0 20,10,5 40,-10,20 60,0,0 \"\" \"\" \"\"", "ERASE 0,0 \"\""],
            &["SPLINE 0,0,0 20,10,5 40,-10,20 60,0,0 \"\" \"\" \"\"", "ERASE 20,10 \"\""],
            // On the band, off the centre line.
            &["PLINE 0,0 W 4 4 50,0 \"\"", "ERASE 25,1.5 \"\""],
            &["DONUT 5 10 0,0 \"\"", "ERASE 4.5,0 \"\""],
            &["-ATTDEF \"\" TAG prompt val 0,0 2 0", "ERASE 1,1 \"\""],
        ] {
            let (left, said) = left_after(lines);
            assert_eq!(left, 0, "{lines:?}: {said}");
        }
    }

    /// A miss would leave the path prompt without a word.
    #[test]
    fn sweep_takes_a_typed_point_on_a_helix() {
        let (volume, said) =
            volume_after(&["CIRCLE 150,0 1", "HELIX 0,0 10 10 T 3 30", "SWEEP 151,0 \"\" 10,0"]);
        // The circle's area times the length of three turns, about 191.
        let length = (3.0 * std::f64::consts::TAU * 10.0_f64).hypot(30.0);
        assert!((volume / (std::f64::consts::PI * length) - 1.0).abs() < 0.02, "{volume}: {said}");
    }

    #[test]
    fn a_point_inside_a_donut_hole_finds_nothing() {
        let (left, _) = left_after(&["DONUT 5 10 0,0 \"\"", "ERASE 0,0 1,1 \"\""]);
        assert_eq!(left, 1);
    }

    #[test]
    fn a_point_beside_them_still_opens_a_window() {
        let (left, _) = left_after(&["BOX 0,0 10,10 5", "ERASE -3,-3 12,12 \"\""]);
        assert_eq!(left, 0, "the window takes the box");
        let (left, _) = left_after(&["BOX 0,0 10,10 5", "ERASE 20,20 30,30 \"\""]);
        assert_eq!(left, 1, "an empty window takes nothing");
    }

    #[test]
    fn a_command_ended_with_enter_is_not_reported_as_cancelled() {
        let said = |lines: &[&str]| {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            for line in lines {
                let task = app.run_command_line(line);
                app.drive_headless_task(task).unwrap();
            }
            assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{lines:?} has ended");
            app.command_line.history_plain_text()
        };
        for lines in [
            &["LINE 0,0 10,0 \"\""][..],
            &["LINE 0,0 10,0 X"],
            &["RAY 0,0 10,0 \"\""],
            &["XLINE 0,0 10,0 \"\""],
            &["LINE 0,0 10,0 \"\"", "LINE 5,-5 5,5 \"\"", "TRIM 9,0 \"\""],
        ] {
            assert!(!said(lines).contains("Command cancelled."), "{lines:?}: {}", said(lines));
        }
        // Nothing was drawn yet: still a cancellation.
        assert!(said(&["LINE 0,0 \"\""]).contains("Command cancelled."));
    }

    #[test]
    fn a_line_over_a_solid_is_still_found_first() {
        let (left, _) = left_after(&["LINE 0,0 10,0 \"\"", "BOX 0,0 10,10 5", "ERASE 5,0 \"\""]);
        assert_eq!(left, 1);
    }
    /// The solids after `lines`: handle, layer, colour and box of each.
    fn solids_after(lines: &[&str]) -> Vec<(document::Handle, String, document::Color, [[f64; 3]; 2])> {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
        }
        let i = app.active_tab;
        let found: Vec<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Solid3D(_)))
            .map(|entity| (entity.common().handle, entity.common().layer.clone(), entity.common().color))
            .collect();
        found
            .into_iter()
            .map(|(handle, layer, color)| {
                app.tabs[i].scene.restore_solid_models(&[handle]);
                let body = &app.tabs[i].scene.models.solid_models[&handle];
                let (low, high) = crate::scene::model::solid_model::extent(body).expect("an extent");
                (handle, layer, color, [low, high])
            })
            .collect()
    }

    #[test]
    fn the_3d_transforms_keep_the_solid_and_its_layer() {
        let drawn = ["-LAYER N Walls S Walls \"\"", "COLOR 1", "BOX 0,0,0 10,20,0 30", "-LAYER S 0 \"\"", "COLOR BYLAYER"];
        let after = |last: &str| solids_after(&[&drawn[..], &["SELECT ALL \"\"", last][..]].concat());
        let near = |got: [[f64; 3]; 2], want: [[f64; 3]; 2]| {
            got.iter().flatten().zip(want.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6)
        };
        let before = solids_after(&drawn);
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].1, "Walls");
        assert_eq!(before[0].2, document::Color::Index(1));

        for (line, extent) in [
            // About X through the middle (5,10,15): Y and Z change places.
            ("3DROTATE X 90", [[0.0, -5.0, 5.0], [10.0, 25.0, 25.0]]),
            ("ROTATE3D 90", [[-5.0, 5.0, 0.0], [15.0, 15.0, 30.0]]),
            // X goes to Y and Y to -X, from the origin to (100,0,0).
            (
                "3DALIGN 0 0 0 1 0 0 0 1 0 100 0 0 100 1 0 99 0 0",
                [[80.0, 0.0, 0.0], [100.0, 10.0, 30.0]],
            ),
            (
                "3DALIGN 0,0,0 1,0,0 0,1,0 100,0,0 100,1,0 99,0,0",
                [[80.0, 0.0, 0.0], [100.0, 10.0, 30.0]],
            ),
        ] {
            let solids = after(line);
            assert_eq!(solids.len(), 1, "{line}");
            assert_eq!(solids[0].0, before[0].0, "{line}: the same object");
            assert_eq!(solids[0].1, "Walls", "{line}");
            assert_eq!(solids[0].2, document::Color::Index(1), "{line}");
            assert!(near(solids[0].3, extent), "{line}: {:?}", solids[0].3);
        }

        for axis in ["X", "Y", "Z"] {
            let solids = after(&format!("3DMIRROR {axis}"));
            assert_eq!(solids.len(), 2, "{axis}");
            for (_, layer, color, extent) in &solids {
                assert_eq!(layer, "Walls", "{axis}");
                assert_eq!(*color, document::Color::Index(1), "{axis}");
                assert!(near(*extent, before[0].3), "{axis}: {extent:?}");
            }
        }
    }

    #[test]
    fn a_3d_mirror_copy_is_reflected() {
        // The low edge of the wedge changes ends across X only.
        let share = |line: &str| {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            for line in ["WEDGE 0,0,0 10,20,0 30", "SELECT ALL \"\"", line, "UNION ALL \"\""] {
                let task = app.run_command_line(line);
                app.drive_headless_task(task).unwrap();
                // The copy stays selected, and UNION would take it alone.
                if line.starts_with("3DMIRROR") {
                    app.tabs[i].scene.session.deselect_all();
                }
            }
            let handle = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .find(|entity| matches!(entity, document::EntityType::Solid3D(_)))
                .map(|entity| entity.common().handle)
                .expect("the union");
            app.tabs[i].scene.restore_solid_models(&[handle]);
            ocs_solid::model::volume(&app.tabs[i].scene.models.solid_models[&handle]).expect("a volume")
        };
        // Half of the box, and with its mirror image three quarters of it.
        assert!((share("3DMIRROR X") - 4500.0).abs() < 1e-3);
        assert!((share("3DMIRROR Z") - 4500.0).abs() < 1e-3);
    }

    #[test]
    fn a_3d_mirror_takes_any_objects_and_any_plane() {
        use document::EntityType;
        // The ends of the lines, sorted, after `last`.
        let ends = |last: &str| {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            for line in ["LINE 1,2,3 4,6,8 \"\"", last] {
                let task = app.run_command_line(line);
                app.drive_headless_task(task).unwrap();
            }
            let i = app.active_tab;
            assert!(app.tabs[i].active_cmd.is_none(), "{last}: finished");
            let mut ends: Vec<[i64; 3]> = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    EntityType::Line(line) => Some([line.start, line.end]),
                    _ => None,
                })
                .flatten()
                .map(|p| [p.x, p.y, p.z].map(|v| (v * 1e6).round() as i64 / 1_000_000))
                .collect();
            ends.sort();
            ends
        };
        let source = [[1, 2, 3], [4, 6, 8]];
        for (line, copy) in [
            ("3DMIRROR ALL \"\" XY 0,0,10 N", [[1, 2, 17], [4, 6, 12]]),
            ("3DMIRROR ALL \"\" YZ 10,0,0 N", [[19, 2, 3], [16, 6, 8]]),
            ("MIRROR3D ALL \"\" ZX 0,0,0 N", [[1, -2, 3], [4, -6, 8]]),
            ("3DMIRROR ALL \"\" ZA 0,0,1 0,0,7 N", [[1, 2, -1], [4, 6, -6]]),
            // The plane z = x.
            ("3DMIRROR ALL \"\" 0,0,0 0,1,0 1,0,1 N", [[3, 2, 1], [8, 6, 4]]),
        ] {
            let mut want = [source, copy].concat();
            want.sort();
            assert_eq!(ends(line), want, "{line}");
            // Yes leaves the mirrored object alone.
            let mut moved = copy.to_vec();
            moved.sort();
            let erased = format!("{}Y", line.strip_suffix('N').unwrap());
            assert_eq!(ends(&erased), moved, "{erased}");
        }
    }

    /// The volume of the only solid, and what the command line said.
    fn volume_after(lines: &[&str]) -> (f64, String) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let _ = app.run_command_line(line);
        }
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|entity| matches!(entity, document::EntityType::Solid3D(_)))
            .map(|entity| entity.common().handle)
            .expect("the solid");
        app.tabs[i].scene.restore_solid_models(&[handle]);
        let volume = ocs_solid::model::volume(&app.tabs[i].scene.models.solid_models[&handle]).expect("a volume");
        (volume, app.command_line.history_plain_text())
    }

    #[test]
    fn chamferedge_takes_two_edges_of_either_face() {
        // Both edges meet at a corner of the solid; what the two bevels take
        // away overlaps by a third there.
        for picks in ["5,0,5 10,5,5", "10,5,5 5,0,5", "5,0,5 0,0,2", "0,0,2 5,0,5", "10,5,5 10,0,2", "10,0,2 10,5,5"] {
            let line = format!("CHAMFEREDGE D 1 1 {picks} \"\" \"\"");
            let (volume, said) = volume_after(&["BOX 0,0 10,10 5", &line]);
            let taken = if picks.contains(",2") { 5.0 * 0.5 + 5.0 } else { 10.0 } - 1.0 / 3.0;
            assert!((volume - (500.0 - taken)).abs() < 1.0e-6, "{picks}: {volume}: {said}");
        }
        // No face has both of these.
        let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "CHAMFEREDGE D 1 1 5,0,5 5,10,0 \"\" \"\""]);
        assert!(said.contains("The edge is not on the same face as the edges already selected."), "{said}");
        assert!((volume - 495.0).abs() < 1.0e-6, "{volume}: {said}");
    }

    #[test]
    fn sweep_says_why_a_path_is_refused() {
        let said = |pick: &str| {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            for line in ["CIRCLE 0,0 2", "POINT 30,30", &format!("SWEEP 2,0 \"\" {pick}")] {
                let task = app.run_command_line(line);
                app.drive_headless_task(task).unwrap();
            }
            app.command_line.history_plain_text()
        };
        for (pick, expected) in [
            ("50,50", "Nothing found at that point."),
            ("30,30", "The selected path curve is not valid."),
            ("2,0", "The selected path curve is not valid."),
        ] {
            assert!(said(pick).contains(expected), "{pick}: {}", said(pick));
        }
    }

    #[test]
    fn a_point_on_a_face_picks_that_face() {
        let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E 5,5,5 \"\" 3"]);
        assert!((volume - 800.0).abs() < 1.0e-6, "{volume}: {said}");
    }

    #[test]
    fn deleting_a_face_closes_the_solid_or_leaves_it_alone() {
        let hole = ["BOX 0,0 10,10 5", "CYLINDER 5,5 2 8", "SUBTRACT 10,10,5 \"\" 7,5,8 \"\""];
        let (volume, said) = volume_after(&hole);
        assert!((volume - (500.0 - 20.0 * std::f64::consts::PI)).abs() < 1.0e-3, "{volume}: {said}");
        let (volume, said) = volume_after(&[&hole[..], &["SOLIDEDIT F D 7,5,2 \"\""]].concat());
        assert!((volume - 500.0).abs() < 1.0e-6, "{volume}: {said}");
        let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F D 5,5,5 \"\""]);
        assert!((volume - 500.0).abs() < 1.0e-6, "{volume}: {said}");
        assert!(said.contains("it was left unchanged"), "{said}");
    }

    #[test]
    fn a_miss_at_a_face_prompt_is_reported() {
        let (volume, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E 5,5,40"]);
        assert!((volume - 500.0).abs() < 1.0e-6);
        assert!(said.contains("Nothing found at that point."), "{said}");
        let (_, said) = volume_after(&["BOX 0,0 10,10 5", "SOLIDEDIT F E ALL"]);
        assert!(said.contains("Select a 3D solid."), "{said}");
    }

    #[test]
    fn setvar_inline_sets_variable_without_two_step_prompts() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let t1 = app.run_script_command_line("SETVAR DIMZIN 0", true, true);
        app.drive_headless_task(t1).unwrap();
        let t2 = app.run_script_command_line("SETVAR LTSCALE 2.5", true, true);
        app.drive_headless_task(t2).unwrap();
        let said = app.command_line.history_plain_text();
        assert!(
            (app.tabs[app.active_tab].scene.session.document.header.linetype_scale - 2.5).abs() < 1e-9,
            "LTSCALE should be updated to 2.5: {said}"
        );
        assert!(
            !said.contains("SETVAR  variable name:") && !said.contains("new value (blank to read)"),
            "inline SETVAR must not print interactive two-step prompts: {said}"
        );
    }

    #[test]
    fn the_words_after_an_inline_setvar_value_are_the_next_command() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let task = app.run_command_line("SETVAR LTSCALE 2.5 SETVAR USERS1 \"<> mm\" CIRCLE 0,0 5");
        app.drive_headless_task(task).unwrap();
        let document = &app.tabs[app.active_tab].scene.session.document;
        assert_eq!(document.header.linetype_scale, 2.5);
        assert_eq!(document.model_space_entities().count(), 1);
        let _ = app.run_command_line("SETVAR USERS1");
        let said = app.command_line.history_plain_text();
        assert!(said.contains("<> mm") && !said.contains("\"<> mm\""), "{said}");
    }
}
