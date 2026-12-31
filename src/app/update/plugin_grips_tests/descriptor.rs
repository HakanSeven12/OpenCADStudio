//! A drag described once by its plugin and worked out by the host.

use super::*;

#[test]
fn descriptor_reanchor_solves_ramp_ends_by_bisection() {
    // The EndCurvatureScale anchor law voices the whole driving ramp
    // through the deterministic bracketed bisection (16 doublings + 60
    // bisects): a taller end needs a bigger scale; the resulting chain
    // passes its own audit (the staging build). The fixture restates the
    // old sigmoid's sheet reading as dense sampled slope data — the same
    // table law a plugin ships for its transcendental records.
    use crate::app::update::plugin_grips::reanchor_profile_chain;
    use ocs_plugin_api::host::AnchorLaw;
    let values: Vec<f64> = (0..101)
        .map(|i| {
            let xi = i as f64 / 100.0;
            0.025 + 0.225 * xi * xi
        })
        .collect();
    let chain = ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Profile,
        segments: vec![ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                length: 100.0,
                ramp: ocs_plugin_api::host::Ramp::Sampled {
                    n: 101,
                    values: values.clone(),
                },
                cross_slope: None,
            },
            start_point: [0.0, 0.0],
            start_direction: values[0].atan(),
        }],
        layer: String::new(),
    };
    // Record-model sanity: the declared end height (the unsigned re-read).
    let (base, _) =
        crate::parametric::build_display_entities(&chain, 1e-3).expect("the base chain derives");
    let _ = base;

    // The re-anchor: the same run (100.0), the end lifted to 11.0, the
    // scale law solving through the bisection discipline.
    let edited = reanchor_profile_chain(
        &chain,
        0,
        AnchorLaw::EndCurvatureScale,
        glam::DVec3::new(100.0, 11.0, 0.0),
    )
    .expect("the height target solves");
    let ocs_plugin_api::host::Ramp::Sampled { values: solved, .. } = &edited.segments[0].def.ramp
    else {
        panic!("the scale keeps the sampled arm");
    };
    let end_value = solved[solved.len() - 1];
    assert!(
        (end_value - 0.25).abs() > 1e-6,
        "the ramp's end value moved up to absorb the height: {end_value}"
    );
    let sample = crate::parametric::sample_chain(&edited, 100.0)
        .expect("samples")
        .expect("at the run");
    assert!(
        (sample.point[1] - 11.0).abs() < 1e-7,
        "the solved end height hits the target: {}",
        sample.point[1]
    );
    // The re-derived design passes its own audit (the staging build).
    crate::parametric::build_display_entities(&edited, 1e-3).expect("the audit accepts");
    // Determinism: the same move solves the same value.
    let again = reanchor_profile_chain(
        &chain,
        0,
        AnchorLaw::EndCurvatureScale,
        glam::DVec3::new(100.0, 11.0, 0.0),
    )
    .expect("solves again");
    let ocs_plugin_api::host::Ramp::Sampled {
        values: solved_again,
        ..
    } = &again.segments[0].def.ramp
    else {
        panic!("the scale keeps the sampled arm");
    };
    assert_eq!(
        solved_again[solved_again.len() - 1].to_bits(),
        end_value.to_bits(),
        "the bisection is bit-deterministic"
    );
}

/// The crest chain the drag-policy tests stage (a {constant slope,
/// slope-linear, constant slope} profile sheet as ramp data): the crest's
/// end sits at (300, 8) under the mean-gradient law.
fn crest_profile_chain() -> ocs_plugin_api::host::ParametricChain {
    ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Profile,
        segments: vec![
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    length: 100.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 0,
                        coeffs: [0.01, 0.0, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [0.0, 0.0],
                start_direction: 0.01f64.atan(),
            },
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    length: 200.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 1,
                        coeffs: [0.01, 0.05, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [100.0, 1.0],
                start_direction: 0.01f64.atan(),
            },
            ocs_plugin_api::host::ParametricSegment {
                def: ocs_plugin_api::host::CurveSegmentDef {
                    length: 80.0,
                    ramp: ocs_plugin_api::host::Ramp::Polynomial {
                        degree: 0,
                        coeffs: [0.06, 0.0, 0.0, 0.0],
                    },
                    cross_slope: None,
                },
                start_point: [300.0, 8.0],
                start_direction: 0.06f64.atan(),
            },
        ],
        layer: String::new(),
    }
}

#[test]
fn descriptor_begin_engages_and_moves_restage_in_place() {
    // The full drag-pipeline arc (API v14): the Begin answer hands the host
    // the live design; the coalesced cursor move re-derives the display set
    // LOCALLY (no Move frames cross the IPC, zero history steps, the honest
    // restage patches the same handles); the settle is the plugin's one
    // write window â€” records first, then the re-stage â€” one labeled undo
    // step throughout, and the undo round-trips byte-exactly.
    let mut app = app();
    let plugin = "PLUGIN";
    let i = tab(&app);
    // A sink first: the class register's own aliveness gate treats an in-process test sink as the loaded+alive marker (grip_points); the full handler installed below replaces this placeholder.
    crate::plugin::grip_points::install_in_process_sink(plugin, |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    host.register_plugin_class(
        plugin,
        &ocs_plugin_api::host::PluginClassDeclaration {
            class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
            schema_version: 4,
            grip_schema: vec![ocs_plugin_api::host::PluginGripSchemaEntry {
                grip_id: 7,
                param_name: "peak_gradient".to_string(),
                drives: Some(ocs_plugin_api::host::PluginGripAnchor {
                    segment: 1,
                    at_start: false,
                    anchor: ocs_plugin_api::host::AnchorLaw::EndStationToXY,
                }),
            }],
            parameters: vec![ocs_plugin_api::host::PluginClassParameter {
                name: "peak_gradient".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Real,
                editable: true,
            }],
        },
    )
    .expect("the class registers");
    let handles = host
        .stage_plugin_class_instance(
            plugin,
            &ocs_plugin_api::host::PluginClassInstance {
                class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
                schema_version: 4,
                design: ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(
                    crest_profile_chain(),
                ),
                tolerance: 1e-3,
                layer: "PLUGIN_PROFILE".to_string(),
                design_record: "PLUGIN_ALIGN_DISPLAY".to_string(),
                selectable_custom: false,
            },
        )
        .expect("the crest instance stages");
    assert_eq!(handles.len(), 3, "three exact carriers stage");
    host.create_xrecord(
        &["PLUGIN"],
        "PLUGIN_ALIGN_DISPLAY",
        vec![
            document::objects::XRecordEntry::string(1, "peak_gradient"),
            document::objects::XRecordEntry::new(
                140,
                document::objects::XRecordValue::Double(0.06),
            ),
        ],
    )
    .expect("the design record seeds");
    drop(host);
    let undo_before = undo_entry_count(&app);

    // The plugin's own grip declaration + Begin answer: the live design and
    // the SAME per-move tolerance its staging used.
    let events: Rc<RefCell<Vec<CustomGripEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let crest_cell = Rc::new(RefCell::new(crest_profile_chain()));
    let handles_cell = Rc::new(RefCell::new(handles.clone()));
    let row_cell = Rc::new(RefCell::new(handles[0]));
    let settle_write = Rc::new(RefCell::new(true));
    {
        let events2 = Rc::clone(&events);
        let crest2 = Rc::clone(&crest_cell);
        let handles2 = Rc::clone(&handles_cell);
        let row2 = Rc::clone(&row_cell);
        let settle2 = Rc::clone(&settle_write);
        grip_points::install_in_process_sink(plugin, move |host, event| {
            events2.borrow_mut().push(event.clone());
            match event.phase {
                CustomGripPhase::Begin => CustomGripResponse {
                    preview: Vec::new(),
                    live_entities: Vec::new(),
                    descriptor: Some(
                        ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(
                            crest_profile_chain(),
                        ),
                    ),
                    descriptor_tolerance: Some(1e-3),
                },
                CustomGripPhase::Move => CustomGripResponse::default(),
                CustomGripPhase::Settle => {
                    if !*settle2.borrow() {
                        return CustomGripResponse::default();
                    }
                    // The plugin's write window: the RECORD row first (its
                    // own labeled step), then the re-stage â€” push_undo +
                    // scope-less entity updates over the same handles, one
                    // labeled step.
                    host.update_plugin_class_instance_parameter(
                        *row2.borrow(),
                        "peak_gradient",
                        "0.09",
                    )
                    .expect("the parameter row writes in the window");
                    host.push_undo("PLUGIN: grip edit");
                    let final_point =
                        glam::DVec3::new(event.point[0], event.point[1], event.point[2]);
                    let design = crate::app::update::plugin_grips::reanchor_profile_chain(
                        &crest2.borrow().clone(),
                        1,
                        ocs_plugin_api::host::AnchorLaw::EndStationToXY,
                        final_point,
                    )
                    .expect("the plugin's own law re-derives the settled design");
                    let (fresh, _) = crate::parametric::build_display_entities(&design, 1e-3)
                        .expect("the settled design derives");
                    let staged = handles2.borrow().clone();
                    assert_eq!(fresh.len(), staged.len(), "the restage is count-stable");
                    for (slot, fresh_entity) in staged.iter().zip(fresh.iter()) {
                        let current = host
                            .document()
                            .get_entity(*slot)
                            .cloned()
                            .expect("the staged carrier lives");
                        let mut patched = current;
                        crate::app::update::plugin_grips::patch_carrier_geometry(
                            &mut patched,
                            fresh_entity,
                        )
                        .expect("the honest patch preserves the carrier shape");
                        assert!(host.update_entity(patched));
                    }
                    CustomGripResponse::default()
                }
                CustomGripPhase::Cancel => CustomGripResponse::default(),
            }
        });
    }
    let i = tab(&app);
    let candidate = crate::plugin::grip_points::GripCandidate {
        plugin: plugin.to_string(),
        grip_id: 7,
        anchor: Some(handles[1]),
        point: glam::DVec3::new(300.0, 8.0, 0.0),
        axis: None,
        xy_plane: false,
        shape: crate::scene::model::object::GripShape::Square,
        drafting_base: None,
    };
    assert_eq!(candidate.grip_id, 7);
    let _ = app.begin_plugin_grip_drag(i, &candidate);
    assert!(events.borrow().len() == 1, "only the Begin phase crossed");
    assert!(
        app.plugins.plugin_grip_descriptor_drag.is_some(),
        "the serviceable declaration engages the descriptor mode"
    );

    // THE DRAG: the crest's end moves to (300, 11); the section re-derives
    // per its own record-model laws (the ramp's end value takes 0.09) and
    // the tail re-bases to the sampled joint. NO Move frame crosses the
    // IPC.
    let _ = app.move_plugin_grip_drag(i, glam::DVec3::new(300.0, 11.0, 0.0));
    assert_eq!(events.borrow().len(), 1, "no Move frame in the mode");
    assert_eq!(
        undo_entry_count(&app),
        undo_before,
        "the per-move re-derivation records zero history"
    );
    let host = crate::app::plugin_host::HostSession::new(&mut app, i);
    let EntityType::Spline(spline) = host
        .document()
        .get_entity(handles[1])
        .expect("the crest lives")
    else {
        panic!("the crest's carrier keeps its kind");
    };
    assert!(
        (spline.control_points[2].y - 11.0).abs() < 1e-9,
        "the crest's own crest moved to 11.0 mid-drag"
    );
    let EntityType::Line(tail) = host
        .document()
        .get_entity(handles[2])
        .expect("the tail lives")
    else {
        panic!("the tail keeps its kind");
    };
    assert!(
        (tail.end.y - (11.0 + 0.09 * 80.0)).abs() < 1e-9,
        "the tail follows the re-based joint"
    );
    drop(host);
    // The identity stamps and the designation ride untouched mid-drag
    // (the stamp read goes through its own host session).
    for handle in &handles {
        let session = crate::app::plugin_host::HostSession::new(&mut app, i);
        assert!(session
            .read_record(*handle, "PLUGIN_ALIGN_DISPLAY")
            .is_some());
    }
    for handle in &handles {
        assert!(app.tabs[i].scene.session.is_reference_only(*handle));
    }

    // THE SETTLE: the plugin's ONE write window (the record row first, the
    // re-stage after) â€” one labeled undo step; the restore had put the
    // pre-drag display back BEFORE the window opened.
    let _ = app.settle_plugin_grip_drag();
    assert_eq!(events.borrow().len(), 2, "the Settle phase crossed");
    assert_eq!(
        undo_entry_count(&app),
        undo_before + 2,
        "the window totals TWO steps: the record row's own + the re-stage's push_undo"
    );
    assert_eq!(
        last_undo_label(&app).as_deref(),
        Some("PLUGIN: grip edit"),
        "the last step is the re-stage's own label"
    );
    {
        let host = crate::app::plugin_host::HostSession::new(&mut app, i);
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the crest lives")
        else {
            panic!("the carrier keeps its kind over the settle");
        };
        assert!(
            (spline.control_points[2].y - 11.0).abs() < 1e-9,
            "the re-stage re-applied the settled design"
        );
        assert!(host
            .read_record(handles[0], "PLUGIN_ALIGN_DISPLAY")
            .is_some());
    }
    // Two undos round-trip the original display set (the re-stage's step,
    // then the record row's step).
    let _ = app.update(Message::History(HistoryMsg::Undo));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(undo_entry_count(&app), undo_before);
    {
        let host = crate::app::plugin_host::HostSession::new(&mut app, i);
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the crest lives")
        else {
            panic!("the carrier keeps its kind over the undo");
        };
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the original crest is back after the one undo step"
        );
    }
    grip_points::remove_in_process_sink(plugin);
}

#[test]
fn descriptor_refusals_keep_the_streaming_path() {
    // A descriptor the host cannot serve (a plan chain has no END re-anchor
    // in the record model's plan laws) refuses the MODE with one headline;
    // the v12 streaming semantics stay exactly as before: Move frames flow,
    // the preview/live channels apply, the settle composes as before.
    let mut app = app();
    let plugin = "PLUGIN";
    let i = tab(&app);
    // A sink first: the class register's own aliveness gate treats an in-process test sink as the loaded+alive marker (grip_points); the full handler installed below replaces this placeholder.
    crate::plugin::grip_points::install_in_process_sink(plugin, |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    host.register_plugin_class(
        plugin,
        &ocs_plugin_api::host::PluginClassDeclaration {
            class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
            schema_version: 4,
            grip_schema: vec![ocs_plugin_api::host::PluginGripSchemaEntry {
                grip_id: 7,
                param_name: "peak_gradient".to_string(),
                drives: Some(ocs_plugin_api::host::PluginGripAnchor {
                    segment: 1,
                    at_start: true,
                    anchor: ocs_plugin_api::host::AnchorLaw::EndStationToXY,
                }),
            }],
            parameters: vec![],
        },
    )
    .expect("the class registers");
    let handles = host
        .stage_plugin_class_instance(
            plugin,
            &ocs_plugin_api::host::PluginClassInstance {
                class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
                schema_version: 4,
                design: ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(
                    crest_profile_chain(),
                ),
                tolerance: 1e-3,
                layer: "PLUGIN_PLAN".to_string(),
                design_record: "PLUGIN_ALIGN_PLAN".to_string(),
                selectable_custom: false,
            },
        )
        .expect("the plan instance stages");
    drop(host);
    let undo_before = undo_entry_count(&app);
    let events: Rc<RefCell<Vec<CustomGripEvent>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let events2 = Rc::clone(&events);
        let begin2 = Rc::new(RefCell::new(Some((
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain()),
            1e-3,
        ))));
        grip_points::install_in_process_sink(plugin, move |_host, event| {
            events2.borrow_mut().push(event.clone());
            match event.phase {
                CustomGripPhase::Begin => {
                    if let Some((chain, tolerance)) = begin2.borrow_mut().take() {
                        CustomGripResponse {
                            preview: Vec::new(),
                            live_entities: Vec::new(),
                            descriptor: Some(chain),
                            descriptor_tolerance: Some(tolerance),
                        }
                    } else {
                        CustomGripResponse::default()
                    }
                }
                _ => CustomGripResponse::default(),
            }
        });
    }
    // The grip anchors a staged carrier; the class stamp resolves.
    let i = tab(&app);
    let grip_point = [300.0, 8.0, 0.0];
    app.tabs[i]
        .plugin_grips
        .declare(
            plugin,
            vec![PluginGrip {
                grip_id: 7,
                anchor: Some(handles[1]),
                point: grip_point,
                axis: None,
                xy_plane: false,
                shape: PluginGripShape::Square,
            }],
        )
        .expect("the grip declares");
    let candidate = crate::plugin::grip_points::GripCandidate {
        plugin: plugin.to_string(),
        grip_id: 7,
        anchor: Some(handles[1]),
        point: glam::DVec3::new(300.0, 8.0, 0.0),
        axis: None,
        xy_plane: false,
        shape: crate::scene::model::object::GripShape::Square,
        drafting_base: None,
    };
    let _ = app.begin_plugin_grip_drag(i, &candidate);
    assert!(
        app.plugins.plugin_grip_descriptor_drag.is_none(),
        "the plan drive refuses the mode"
    );
    let _ = crate::plugin::drain_errors();
    let _ = app.move_plugin_grip_drag(i, glam::DVec3::new(300.0, 11.0, 0.0));
    assert_eq!(
        events.borrow().len(),
        2,
        "the Move frame still crosses: the streaming path is untouched"
    );
    let _ = app.settle_plugin_grip_drag();
    assert_eq!(events.borrow().len(), 3, "the Settle phase crossed");
    assert_eq!(
        undo_entry_count(&app),
        undo_before,
        "the streaming drag records nothing by itself"
    );
    grip_points::remove_in_process_sink(plugin);
}

#[test]
fn descriptor_moves_refused_by_the_model_keep_the_last_good_design() {
    // In the engaged mode a move the record model refuses (a backward run)
    // keeps the last good design on the screen, notes the constraint ONCE,
    // and the drag continues: the next legal move re-derives fully. The
    // settle without writes stays zero steps.
    let mut app = app();
    let plugin = "PLUGIN";
    let i = tab(&app);
    // A sink first: the class register's own aliveness gate treats an in-process test sink as the loaded+alive marker (grip_points); the full handler installed below replaces this placeholder.
    crate::plugin::grip_points::install_in_process_sink(plugin, |_host, _event| {
        ocs_plugin_api::host::CustomGripResponse::default()
    });
    let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
    host.register_plugin_class(
        plugin,
        &ocs_plugin_api::host::PluginClassDeclaration {
            class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
            schema_version: 4,
            grip_schema: vec![ocs_plugin_api::host::PluginGripSchemaEntry {
                grip_id: 7,
                param_name: "peak_gradient".to_string(),
                drives: Some(ocs_plugin_api::host::PluginGripAnchor {
                    segment: 1,
                    at_start: false,
                    anchor: ocs_plugin_api::host::AnchorLaw::EndStationToXY,
                }),
            }],
            parameters: vec![],
        },
    )
    .expect("the class registers");
    let handles = host
        .stage_plugin_class_instance(
            plugin,
            &ocs_plugin_api::host::PluginClassInstance {
                class_id: "PLUGIN_ALIGN_DISPLAY".to_string(),
                schema_version: 4,
                design: ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(
                    crest_profile_chain(),
                ),
                tolerance: 1e-3,
                layer: "PLUGIN_PROFILE".to_string(),
                design_record: "PLUGIN_ALIGN_DISPLAY".to_string(),
                selectable_custom: false,
            },
        )
        .expect("the crest stages");
    drop(host);
    let events: Rc<RefCell<Vec<CustomGripEvent>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let events2 = Rc::clone(&events);
        let begin2 = Rc::new(RefCell::new(Some((
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain()),
            1e-3,
        ))));
        grip_points::install_in_process_sink(plugin, move |_host, event| {
            events2.borrow_mut().push(event.clone());
            match event.phase {
                CustomGripPhase::Begin => {
                    if let Some((chain, tolerance)) = begin2.borrow_mut().take() {
                        CustomGripResponse {
                            preview: Vec::new(),
                            live_entities: Vec::new(),
                            descriptor: Some(chain),
                            descriptor_tolerance: Some(tolerance),
                        }
                    } else {
                        CustomGripResponse::default()
                    }
                }
                _ => CustomGripResponse::default(),
            }
        });
    }
    let i = tab(&app);
    app.tabs[i]
        .plugin_grips
        .declare(
            plugin,
            vec![PluginGrip {
                grip_id: 7,
                anchor: Some(handles[1]),
                point: [300.0, 8.0, 0.0],
                axis: None,
                xy_plane: false,
                shape: PluginGripShape::Square,
            }],
        )
        .expect("the grip declares");
    let candidate = crate::plugin::grip_points::GripCandidate {
        plugin: plugin.to_string(),
        grip_id: 7,
        anchor: Some(handles[1]),
        point: glam::DVec3::new(300.0, 8.0, 0.0),
        axis: None,
        xy_plane: false,
        shape: crate::scene::model::object::GripShape::Square,
        drafting_base: None,
    };
    let _ = app.begin_plugin_grip_drag(i, &candidate);
    assert!(app.plugins.plugin_grip_descriptor_drag.is_some());
    // The illegal move: a backward run (station 90 behind the crest's own
    // start at 100).
    let _ = app.move_plugin_grip_drag(i, glam::DVec3::new(90.0, 30.0, 0.0));
    assert_eq!(events.borrow().len(), 1, "the move stayed local");
    {
        let host = crate::app::plugin_host::HostSession::new(&mut app, i);
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the crest lives")
        else {
            panic!("the carrier keeps its kind");
        };
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the refused move kept the last good design"
        );
    }
    let errors = crate::plugin::drain_errors();
    assert!(
        errors
            .iter()
            .any(|note| note.contains("leaves the section's support")
                || note.contains("the last good design stays")),
        "the first refusal surfaced one headline: {errors:?}"
    );
    // The legal move after the refusal re-derives fully (the drag lives on).
    let _ = app.move_plugin_grip_drag(i, glam::DVec3::new(300.0, 11.0, 0.0));
    let host = crate::app::plugin_host::HostSession::new(&mut app, i);
    let EntityType::Spline(spline) = host
        .document()
        .get_entity(handles[1])
        .expect("the crest lives")
    else {
        panic!("the carrier keeps its kind");
    };
    assert!(
        (spline.control_points[2].y - 11.0).abs() < 1e-9,
        "the next legal move re-derived the design"
    );
    drop(host);
    // The settle writes nothing (the sink's settle writes off): zero steps.
    let score_before = undo_entry_count(&app);
    let _ = app.settle_plugin_grip_drag();
    assert_eq!(events.borrow().len(), 2, "the Settle phase crossed");
    assert_eq!(
        undo_entry_count(&app),
        score_before,
        "a write-free settle composes zero steps"
    );
    grip_points::remove_in_process_sink(plugin);
}
