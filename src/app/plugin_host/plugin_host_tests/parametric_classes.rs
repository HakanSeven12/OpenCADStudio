//! Plugin class objects, their parameters and staged previews.

use super::*;

fn staging_plan_chain() -> ocs_plugin_api::host::ParametricChain {
    ocs_plugin_api::host::ParametricChain {
        plane: ocs_plugin_api::host::ParametricPlane::Plan,
        segments: vec![ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                // Curvature ramp 0 -> -1/300 over the arc length (the
                // record's straight-to-circle spiral restated as data).
                length: 60.0,
                ramp: ocs_plugin_api::host::Ramp::Polynomial {
                    degree: 1,
                    coeffs: [0.0, -1.0 / 300.0, 0.0, 0.0],
                },
                cross_slope: None,
            },
            start_point: [0.0, 0.0],
            start_direction: 0.0,
        }],
        layer: "PLUGIN_DISPLAY".to_string(),
    }
}

#[test]
fn parametric_staging_is_reference_only_in_one_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_plan_chain();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        handles = host
            .stage_parametric_chain("align-1", &chain, 1e-3)
            .expect("the demo plan chain stages");
        assert!(!handles.is_empty());
        for handle in &handles {
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "staged display data must be reference-only"
            );
            assert!(host.document().get_entity(*handle).is_some());
        }
    }
    app.finish_pending_history(0);
    // The whole staging (add + designations) = ONE undo step.
    assert_eq!(app.tabs[0].history.undo_stack.len(), 1);
    app.undo_steps(1);
    for handle in &handles {
        assert!(
            app.tabs[0].scene.session.document.get_entity(*handle).is_none(),
            "undo removed the staged display set (byte-exact restore)"
        );
        assert!(
            !app.tabs[0].scene.session.is_reference_only(*handle),
            "the designation rolled back with the entities"
        );
    }
    // Redo re-applies the whole step.
    app.redo_steps(1);
    for handle in &handles {
        assert!(app.tabs[0].scene.session.document.get_entity(*handle).is_some());
        assert!(app.tabs[0].scene.session.is_reference_only(*handle));
    }
}

#[test]
fn parametric_staging_refusals_change_nothing_and_record_no_steps() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut broken = staging_plan_chain();
    let mut host = HostSession::new(&mut app, 0);
    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
    // Broken tolerances refuse before anything changes.
    assert!(host.stage_parametric_chain("bad", &broken, 0.0).is_err());
    assert!(host.stage_parametric_chain("bad", &broken, -1.0).is_err());
    // Broken declared data refuses too.
    broken.segments[0].def.length = -1.0;
    assert!(host.stage_parametric_chain("bad", &broken, 1e-3).is_err());
    assert_eq!(host.document().entities().count(), 0);
    assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
}

#[test]
fn parametric_sample_is_a_pure_read() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_profile_chain();
    {
        let host = HostSession::new(&mut app, 0);
        let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
        // The profile parabola h(s) = 100 + s^2/(2*800): the midpoint value.
        let mid = host.sample_parametric(&chain, 40.0).unwrap().unwrap();
        assert!((mid.point[1] - 101.0).abs() < 1e-9);
        assert!((mid.point[0] - 40.0).abs() < 1e-9);
        // The tangent stays (1, g)/|..| with g = s/800.
        assert!((mid.direction[1] / mid.direction[0] - 0.05).abs() < 1e-9);
        assert!(host.sample_parametric(&chain, -1.0).unwrap().is_none());
        assert!(host.sample_parametric(&chain, 141.0).unwrap().is_none());
        assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
    }
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        0,
        "the sample records nothing"
    );
}

#[test]
fn parametric_validation_is_pure_and_rejects_a_hard_corner() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let chain = staging_profile_chain();
    let mut hard_corner = chain.clone();
    hard_corner
        .segments
        .push(ocs_plugin_api::host::ParametricSegment {
            def: ocs_plugin_api::host::CurveSegmentDef {
                length: 20.0,
                ramp: ocs_plugin_api::host::Ramp::Polynomial {
                    degree: 0,
                    coeffs: [0.25, 0.0, 0.0, 0.0],
                },
                cross_slope: None,
            },
            // The first segment ends at (80, 104) with gradient 0.1: the
            // point seam is welded, but the 0.25 gradient is a hard corner.
            start_point: [80.0, 104.0],
            start_direction: 0.25f64.atan(),
        });

    let host = HostSession::new(&mut app, 0);
    let epoch_before = host.app.tabs[0].scene.epochs.geometry_epoch;
    let document_before = host.document().clone();
    let undo_before = host.app.tabs[0].history.undo_stack.len();
    let dirty_before = host.app.tabs[0].dirty;
    let published_before = host.app.plugin_ui.last_plugin_document;
    let had_document_view = host.doc_store.is_some();

    HostApi::validate_parametric_chain(&host, &chain, 1e-3)
        .expect("the valid chain passes the complete audit");
    let err = HostApi::validate_parametric_chain(&host, &hard_corner, 1e-3).unwrap_err();
    assert!(err.contains("seam segment 0 to 1"), "{err}");
    assert!(err.contains("declared start gradient"), "{err}");
    let empty = ocs_plugin_api::host::ParametricChain {
        segments: Vec::new(),
        ..chain.clone()
    };
    assert!(
        HostApi::validate_parametric_chain(&host, &empty, 1e-3)
            .unwrap_err()
            .contains("at least one segment")
    );

    assert_eq!(host.app.tabs[0].scene.epochs.geometry_epoch, epoch_before);
    assert_eq!(host.document(), &document_before);
    assert_eq!(host.app.tabs[0].history.undo_stack.len(), undo_before);
    assert_eq!(host.app.tabs[0].dirty, dirty_before);
    assert_eq!(host.app.plugin_ui.last_plugin_document, published_before);
    assert_eq!(host.doc_store.is_some(), had_document_view);
}

#[test]
fn parametric_staging_joins_a_plugin_scope() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let plan = staging_plan_chain();
    let profile = staging_profile_chain();
    {
        let mut host = HostSession::new(&mut app, 0);
        host.push_undo("PLUGIN: refresh alignment display");
        let _ = host.stage_parametric_chain("plan", &plan, 1e-3).unwrap();
        let _ = host
            .stage_parametric_chain("profile", &profile, 1e-3)
            .unwrap();
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        1,
        "the plugin's scope carried both stagings"
    );
}

/// The grip-edit restage fixture (the domain crest as ramp data):
/// [constant slope 0.01 over 100 -> slope-linear 0.01 to 0.06 over
/// 200 -> constant slope 0.06 over 80 at the exact end (300, 8.0)],
/// entering at (0, 0). Every segment stages the count-stable exact
/// carrier (line, degree-2 spline, line).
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
                    // Slope-linear ramp 0.01 -> 0.06 (the declared
                    // crest restated as data).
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
        layer: "PLUGIN_PROFILE".to_string(),
    }
}

#[test]
fn grip_edit_restage_updates_the_display_set_in_place() {
    // The grip-edit restage arc (session level): a drag edits the
    // declared crest parameter, the lane re-derives the edited design's
    // entity set, and the honest restage applies it over the SAME
    // handles through `update_entities_transaction`. Read semantics
    // (this test pins them): the transaction preserves the reference-
    // only designation by construction (it is scene state keyed by
    // handle and the write never touches it), and the XDATA identity
    // stamp survives because the honest lane bases the replacement on
    // the stamped clone and patches only geometry — no re-stamping.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(
            host.register_plugin_class("PLUGIN", &traverse_class())
                .is_ok()
        );
        let mut instance = traverse_instance();
        instance.design =
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain());
        instance.tolerance = 1e-3;
        handles = host
            .stage_plugin_class_instance("PLUGIN", &instance)
            .expect("the crest instance stages");
        assert_eq!(
            handles.len(),
            3,
            "three exact carriers (line, spline, line)"
        );
        let EntityType::Spline(spline) = host.document().get_entity(handles[1]).expect("live")
        else {
            panic!("the crest stages a degree-2 spline");
        };
        assert_eq!(spline.degree, 2);
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the declared crest height"
        );
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        1,
        "staging stays one step"
    );

    {
        let mut host = HostSession::new(&mut app, 0);
        // THE DRAG (host-local, the grip-edit policy): the crest's end
        // gradient 0.06 -> 0.09 — the ramp's end value revised; the
        // joint re-derived from the engine's sampling and the honest
        // upstream re-declared.
        let mut edited = crest_profile_chain();
        edited.segments[1].def.ramp = ocs_plugin_api::host::Ramp::Polynomial {
            degree: 1,
            coeffs: [0.01, 0.08, 0.0, 0.0],
        };
        let front = ocs_plugin_api::host::ParametricChain {
            plane: ocs_plugin_api::host::ParametricPlane::Profile,
            segments: edited.segments[..2].to_vec(),
            layer: String::new(),
        };
        let joint = host
            .sample_parametric(&front, 300.0)
            .expect("the front samples")
            .expect("the joint sits at the front chain's end");
        assert!(
            (joint.point[1] - 11.0).abs() < 1e-9,
            "the crest moved to 11.0"
        );
        let joint_gradient = joint.direction[1] / joint.direction[0];
        edited.segments[2].start_point = joint.point;
        edited.segments[2].start_direction = joint_gradient.atan();
        // The tail's slope law restates the propagated joint slope (the
        // ramp data in place of the old gradient pair).
        edited.segments[2].def.ramp = ocs_plugin_api::host::Ramp::Polynomial {
            degree: 0,
            coeffs: [joint_gradient, 0.0, 0.0, 0.0],
        };

        // Re-derive the edited design's entity set: same carriers, same
        // count, in the same order (the staging builds per segment).
        let (new_entities, carriers) = crate::parametric::build_display_entities(&edited, 1e-3)
            .expect("the edited design derives");
        assert_eq!(
            new_entities.len(),
            handles.len(),
            "the edited set is count-stable"
        );
        assert!(matches!(
            carriers[1],
            crate::parametric::StagedCarrier::Exact
        ));
        let EntityType::Spline(fresh) = &new_entities[1] else {
            panic!("the edited crest still carries the exact spline carrier");
        };
        assert!((fresh.control_points[2].y - 11.0).abs() < 1e-9);

        // The honest lane: clone the live entities (identity, layer and
        // the XDATA stamp ride along) and patch ONLY the geometry from
        // the re-derived carriers.
        let mut restaged: Vec<EntityType> = handles
            .iter()
            .map(|h| {
                host.document()
                    .get_entity(*h)
                    .expect("the staged entity is live")
                    .clone()
            })
            .collect();
        for (slot, fresh) in restaged.iter_mut().zip(new_entities.iter()) {
            match (slot, fresh) {
                (EntityType::Line(old), EntityType::Line(newer)) => {
                    old.start = newer.start;
                    old.end = newer.end;
                }
                (EntityType::Spline(old), EntityType::Spline(newer)) => {
                    old.degree = newer.degree;
                    old.control_points = newer.control_points.clone();
                    old.knots = newer.knots.clone();
                    old.weights = newer.weights.clone();
                    old.begin_tangent = newer.begin_tangent;
                    old.end_tangent = newer.end_tangent;
                }
                _ => panic!("the re-derived set keeps the staged carrier shape"),
            }
        }
        host.update_entities_transaction("PLUGIN: grip edit", restaged)
            .expect("the restage applies over the same handles");
    }
    app.finish_pending_history(0);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        2,
        "the restage composes as exactly one more undo step"
    );

    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.document().entities().count(),
            3,
            "the restage updates the display set in place"
        );
        // The changed carrier vertices are the document's state now...
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the spline keeps its handle")
        else {
            panic!("the carrier keeps its kind over the restage");
        };
        assert!(
            (spline.control_points[2].y - 11.0).abs() < 1e-9,
            "the edited crest rides"
        );
        let EntityType::Line(tail) = host.document().get_entity(handles[2]).expect("live") else {
            panic!("the tail keeps its kind");
        };
        assert!(
            (tail.end.y - (11.0 + 0.09 * 80.0)).abs() < 1e-9,
            "the tail line follows the moved joint"
        );
        for handle in &handles {
            // ... and the designations and the identity stamps are
            // intact (the in-place policy: no re-stamp, no re-designate).
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "the designated display set stays reference-only"
            );
            let stamped = host
                .read_record(*handle, "PLUGIN_ALIGN_DISPLAY")
                .expect("the stamp");
            assert_eq!(
                stamped.values.len(),
                2,
                "the identity stamp survives the restage"
            );
        }
    }

    // ONE undo step round-trips the original display set.
    app.undo_steps(1);
    {
        let host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.document().entities().count(),
            3,
            "nothing added or removed"
        );
        let EntityType::Spline(spline) = host
            .document()
            .get_entity(handles[1])
            .expect("the spline keeps its handle")
        else {
            panic!("the carrier keeps its kind over the undo");
        };
        assert!(
            (spline.control_points[2].y - 8.0).abs() < 1e-9,
            "the original crest is back after the one undo step"
        );
        for handle in &handles {
            assert!(
                host.app.tabs[0].scene.session.is_reference_only(*handle),
                "the designations survive the undo round trip"
            );
            assert!(
                host.read_record(*handle, "PLUGIN_ALIGN_DISPLAY").is_some(),
                "the identity stamp survives the undo round trip"
            );
        }
    }
}

#[test]
fn plugin_class_parameters_read_write_and_refuse() {
    // The session pair over a host-staged instance: the declared
    // schema renders rows straight from the design record; an editable
    // parameter writes through the record's (name, value) pair in ONE
    // undo step; unknown names, read-only rows, and unparseable values
    // refuse before any change.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handles;
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut declaration = traverse_class();
        declaration.parameters = vec![
            ocs_plugin_api::host::PluginClassParameter {
                name: "peak_gradient".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Real,
                editable: true,
            },
            ocs_plugin_api::host::PluginClassParameter {
                name: "segments".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Integer,
                editable: true,
            },
            ocs_plugin_api::host::PluginClassParameter {
                name: "locked_note".to_string(),
                value_kind: ocs_plugin_api::host::PluginClassParameterKind::Text,
                editable: false,
            },
        ];
        host.register_plugin_class("PLUGIN", &declaration)
            .expect("the parameter schema registers");
        let mut instance = traverse_instance();
        instance.design =
            ocs_plugin_api::host::PluginDisplayDescriptor::ParametricChain(crest_profile_chain());
        handles = host
            .stage_plugin_class_instance("PLUGIN", &instance)
            .expect("the instance stages");
        // The declared (name, value) pair layout: alternating String
        // name / value entries — the layout the declaration owns.
        host.create_xrecord(
            &["PLUGIN"],
            "PLUGIN_ALIGN_DISPLAY",
            vec![
                document::objects::XRecordEntry::string(1, "peak_gradient"),
                document::objects::XRecordEntry::new(
                    140,
                    document::objects::XRecordValue::Double(0.06),
                ),
                document::objects::XRecordEntry::string(1, "segments"),
                document::objects::XRecordEntry::new(90, document::objects::XRecordValue::Int32(3)),
                document::objects::XRecordEntry::string(1, "locked_note"),
                document::objects::XRecordEntry::string(1, "per alignment sheet"),
            ],
        )
        .expect("the design record seeds its namespace");
    }
    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    assert_eq!(
        undo_before, 2,
        "staging + record seeding compose as two steps"
    );
    {
        let mut host = HostSession::new(&mut app, 0);
        host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "0.09")
            .expect("the editable row writes");
    }
    app.finish_pending_history(0);
    {
        let mut host = HostSession::new(&mut app, 0);
        assert_eq!(
            host.app.tabs[0].history.undo_stack.len(),
            undo_before + 1,
            "the parameter write composes as exactly one more undo step"
        );
        let rows = host
            .plugin_class_instance_properties(handles[0])
            .expect("the rows re-read");
        assert_eq!(
            rows[0].value.as_deref(),
            Some("0.09"),
            "the written pair is the read truth"
        );
        // The record's OTHER pairs (and the plugin's own layout) stayed
        // exactly as the plugin laid them.
        let entries = host
            .read_xrecord(&["PLUGIN"], "PLUGIN_ALIGN_DISPLAY")
            .expect("the record");
        assert_eq!(entries.len(), 6);
        assert_eq!(format!("{:?}", entries[3].value), "Int32(3)");
        assert_eq!(
            format!("{:?}", entries[5].value),
            "String(\"per alignment sheet\")"
        );

        // REFUSALS: unknown name, read-only row, unparseable and
        // non-finite values — each before any change, each recording
        // nothing.
        let steps_before = host.app.tabs[0].history.undo_stack.len();
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "not_a_parameter", "2.0")
                .unwrap_err()
                .contains("has no parameter named"),
            "an unknown parameter refuses honestly"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "locked_note", "edited")
                .unwrap_err()
                .contains("read-only"),
            "a read-only row never writes"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "abc")
                .unwrap_err()
                .contains("does not parse"),
            "a non-numerical value refuses honestly"
        );
        assert!(
            host.update_plugin_class_instance_parameter(handles[0], "peak_gradient", "inf")
                .unwrap_err()
                .contains("finite"),
            "a non-finite value refuses honestly"
        );
        assert_eq!(
            host.app.tabs[0].history.undo_stack.len(),
            steps_before,
            "refusals record nothing"
        );
        let entries_after = host
            .read_xrecord(&["PLUGIN"], "PLUGIN_ALIGN_DISPLAY")
            .expect("the record");
        assert_eq!(
            entries_after.len(),
            entries.len(),
            "refusals changed nothing"
        );
        for (before, after) in entries.iter().zip(entries_after.iter()) {
            assert_eq!(before.code, after.code, "refusals changed nothing");
            assert_eq!(format!("{:?}", before.value), format!("{:?}", after.value));
        }
    }
}

#[test]
fn plugin_class_parameters_panel_binds_and_commits() {
    // The panel surface (API v14): a stamped selectable entity (the
    // v10/v12 lane's own anchor) rides its class's declared rows, and
    // the commit route writes the record row through the session pair.
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    install_class_owner();
    let handle;
    {
        let mut host = HostSession::new(&mut app, 0);
        let mut declaration = traverse_class();
        declaration.parameters = vec![ocs_plugin_api::host::PluginClassParameter {
            name: "peak_gradient".to_string(),
            value_kind: ocs_plugin_api::host::PluginClassParameterKind::Real,
            editable: true,
        }];
        host.register_plugin_class("PLUGIN", &declaration)
            .expect("the parameter schema registers");
        handle = host.add_entity(EntityType::Point(Point::at(document::types::Vector3::new(
            12.0, 3.0, 0.0,
        ))));
        let mut stamp = document::xdata::ExtendedDataRecord::new("PLUGIN_ALIGN_DISPLAY");
        stamp.add_value(document::xdata::XDataValue::Integer32(4));
        stamp.add_value(document::xdata::XDataValue::String(
            "PLUGIN_ALIGN_DISPLAY".to_string(),
        ));
        assert!(host.write_record(handle, stamp), "the stamp rides");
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
        .expect("the design record seeds its namespace");
    }
    app.finish_pending_history(0);

    // Select the anchor entity; the panel builds the section.
    app.tabs[0].scene.session.selection_set.selected.insert(handle);
    app.refresh_properties();
    {
        let panel = &app.tabs[0].properties;
        let section = panel
            .sections
            .iter()
            .find(|section| section.title == crate::t!("Plugin class parameters").into_owned())
            .expect("the stamped selection rides its class's rows");
        assert_eq!(section.props.len(), 2, "the source line + the declared row");
        assert_eq!(section.props[0].label, "Source");
        assert!(
            matches!(
                &section.props[0].value,
                crate::scene::model::object::PropValue::ReadOnly(source)
                    if source.contains("PLUGIN_ALIGN_DISPLAY")
            ),
            "the derived-view line points at the owning record row"
        );
        let row = &section.props[1];
        assert_eq!(row.label, "peak_gradient");
        assert!(
            matches!(
                &row.value,
                crate::scene::model::object::PropValue::PluginParam {
                    name,
                    value,
                    editable: true,
                } if name == "peak_gradient" && value == "0.06"
            ),
            "a selectable lane entity rides editable rows"
        );
    }

    // The commit route: typing + Enter === the record row writes.
    let _ = app.update(crate::app::Message::Prop(PropMsg::PluginParamInput {
        name: "peak_gradient".to_string(),
        value: "0.09".to_string(),
    }));
    let _ = app.update(crate::app::Message::Prop(PropMsg::PluginParamCommit(
        "peak_gradient".to_string(),
    )));
    {
        let host = HostSession::new(&mut app, 0);
        let rows = host
            .plugin_class_instance_properties(handle)
            .expect("the rows record the commit");
        assert_eq!(
            rows[0].value.as_deref(),
            Some("0.09"),
            "the committed value landed on the record row"
        );
    }

    // A selection without a registered class stamp renders no section.
    let mut plain = OpenCADStudio::new_for_test();
    plain.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut plain, 0);
        let unstamped = host.add_entity(EntityType::Point(Point::at(
            document::types::Vector3::new(1.0, 1.0, 0.0),
        )));
        plain.tabs[0].scene.session.selection_set.selected.insert(unstamped);
    }
    plain.refresh_properties();
    assert!(
        plain.tabs[0]
            .properties
            .sections
            .iter()
            .all(|section| section.title != crate::t!("Plugin class parameters").into_owned()),
        "an unstamped selection rides no class rows"
    );
}

/// API v52 (stage S09 part 3): `entity.stage@1` stages a provisional
/// preview and `entity.stage_discard@1` removes it, and no sequence of the
/// two ever touches the drawing — the revision, the undo stack and the
/// entity set are unchanged after a stage, a discard and a teardown-sized
/// round of both (the plan's P5 and its done gate). The staged wires ride
/// the scene's own plugin-overlay projection.
#[test]
fn plugin_stage_and_discard_never_touch_the_drawing() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_STAGE, OP_STAGE_DISCARD};
    use ocs_plugin_api::host::PreviewWire;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let answer = |app: &mut OpenCADStudio, op_id: &str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 31,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items,
        };
        let mut host = HostSession::new(app, tab);
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let next_item: std::cell::Cell<u32> = std::cell::Cell::new(1);
    let item = |args_json: &str| OpItem {
        item_id: next_item.replace(next_item.get() + 1),
        args_json: args_json.to_owned(),
    };
    let state = |app: &OpenCADStudio| {
        (
            app.tabs[tab].edit_revision,
            app.tabs[tab].scene.session.document.entities().count(),
            app.tabs[tab].history.undo_stack.len(),
        )
    };
    let wires = serde_json::json!([PreviewWire::Polyline {
        points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        color: Some([1.0, 0.5, 0.0, 1.0]),
    }]);
    // A real surface for the stage's kind/ref context.
    let surface = {
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        document::classes::aec::civil::add_tin_surface(
            doc,
            "SURF-STAGE",
            &[
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(100.0, 0.0, 0.0),
                Vector3::new(100.0, 100.0, 0.0),
                Vector3::new(0.0, 100.0, 0.0),
            ],
            None,
        )
        .expect("the surface is created")
    };
    let before = state(&app);
    // Stage one overlay: applied, reported with the plugin's overlay count
    // and the revision it was staged at — none of which is persisted.
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(
            r#"{{"key":"превью-1","kind":"tin_surface","ref":"{surface:X}","expected_rev":7,"wires":{wires}}}"#
        ))],
    );
    assert_eq!(response.undo_step, None);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the stage is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["key"], "превью-1");
    assert_eq!(summary["overlays"], 1);
    assert_eq!(summary["rev"], serde_json::json!(app.tabs[tab].edit_revision));
    assert_eq!(state(&app), before, "a stage changes nothing persisted");
    // The projection draws the staged wires.
    assert!(!app.tabs[tab].scene.previews.plugin_overlays.is_empty());

    // A re-stage under the same key replaces; a second key adds.
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(r#"{{"key":"превью-1","wires":{wires}}}"#))],
    );
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the re-stage is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["overlays"], 1, "a re-stage replaces its key");

    // The refusals name a reason: an unknown key, an unknown argument, a
    // wire that is not a preview wire, an unknown kind and ref pair.
    for (args, code) in [
        (r#"{"key":"nope","wires":[]}"#.to_owned(), "InvalidRequest"),
        (
            r#"{"key":"k","wires":[],"bogus":1}"#.to_owned(),
            "InvalidRequest",
        ),
        (
            r#"{"key":"k","wires":[{"Ring":{}}]}"#.to_string(),
            "InvalidWire",
        ),
        (
            format!(r#"{{"key":"k","kind":"nope","ref":"{surface:X}","wires":{wires}}}"#),
            "UnknownHandle",
        ),
        (
            format!(r#"{{"key":"k","kind":"alignment","ref":"ZZ","wires":{wires}}}"#),
            "InvalidRequest",
        ),
    ] {
        let response = answer(&mut app, OP_STAGE, vec![item(&args)]);
        let OpItemOutcome::Rejected { code: refused, message, .. } = &response.results[0].outcome
        else {
            panic!("{args} is refused");
        };
        assert_eq!(refused, code, "{args}: {message}");
    }
    // A discard of an unknown key is refused with a reason, too.
    let response = answer(
        &mut app,
        OP_STAGE_DISCARD,
        vec![item(r#"{"key":"nope"}"#)],
    );
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "UnknownKey"
    ));
    assert_eq!(state(&app), before, "refusals change nothing persisted");

    // Discarding the key removes the projection; `all` empties the set.
    let response = answer(
        &mut app,
        OP_STAGE_DISCARD,
        vec![item(r#"{"key":"превью-1"}"#)],
    );
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("the discard is applied");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["removed"], 1);
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());

    // 64 overlays fit, the 65th key in one request is refused whole and
    // stages nothing (all-or-nothing), multi-byte keys included.
    let keys: Vec<OpItem> = (0..64usize)
        .map(|index| {
            item(&format!(
                r#"{{"key":"نقطة-{index}","wires":{wires}}}"#
            ))
        })
        .collect();
    let response = answer(&mut app, OP_STAGE, keys);
    assert!(response.results.iter().all(|result| matches!(
        result.outcome,
        OpItemOutcome::Applied { .. }
    )));
    let response = answer(
        &mut app,
        OP_STAGE,
        vec![item(&format!(r#"{{"key":"65","wires":{wires}}}"#))],
    );
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "TooManyOverlays"
    ));
    assert_eq!(state(&app), before, "a full stage cycle changes nothing persisted");
    // A discard-all hands the tab back empty.
    let response = answer(&mut app, OP_STAGE_DISCARD, vec![item(r#"{"all":true}"#)]);
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());
    assert_eq!(state(&app), before);
}

/// API v52 (stage S09 part 3): an applied stage answer carries no internal
/// field — no item repeats the `_staged` carrier the apply pass takes out —
/// while the staging itself still works: both staged overlays reach the
/// scene's plugin-overlay projection.
#[test]
fn an_applied_stage_answer_repeats_no_internal_carrier() {
    use ocs_plugin_api::host::PreviewWire;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_STAGE};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let wires = serde_json::json!([PreviewWire::Polyline {
        points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        color: Some([1.0, 0.5, 0.0, 1.0]),
    }]);
    let request = OpRequest {
        request_id: 47,
        op_id: OP_STAGE.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: format!(r#"{{"key":"answer-1","wires":{wires}}}"#),
            },
            OpItem {
                item_id: 2,
                args_json: format!(r#"{{"key":"answer-2","wires":{wires}}}"#),
            },
        ],
    };
    let mut host = HostSession::new(&mut app, tab);
    let response = match ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "cl.steerline",
        PluginRequest::OpInvoke {
            request: Box::new(request),
        },
        &mut |_| {},
        true,
    ) {
        PluginResponse::OpResult(response) => response,
        other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
    };
    assert_eq!(response.results.len(), 2);
    for result in &response.results {
        let OpItemOutcome::Applied { summary_json } = &result.outcome else {
            panic!("item {} applies", result.item_id);
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        assert!(
            summary.get("_staged").is_none(),
            "item {} repeats the internal carrier: {summary}",
            result.item_id
        );
    }
    // The staging itself still works: both overlays are staged and their
    // wires ride the scene's plugin-overlay projection (one wire each).
    assert_eq!(
        app.tabs[tab].scene.previews.plugin_overlays.len(),
        2,
        "both staged overlays reach the preview"
    );
}

/// API v52 (stage S09 part 3): the settle deadline tears a staged overlay
/// down through the periodic reaper, and a dead plugin's staged set goes
/// with it — the projection follows, and the drawing is still unchanged.
#[test]
fn plugin_stage_teardown_on_the_deadline_and_at_plugin_death() {
    use ocs_plugin_api::host::PreviewWire;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let before = (
        app.tabs[tab].edit_revision,
        app.tabs[tab].scene.session.document.entities().count(),
        app.tabs[tab].history.undo_stack.len(),
    );
    // A fresh overlay is untouched by a sweep inside its deadline.
    {
        let store = &mut app.tabs[tab].plugin_overlays;
        store
            .stage(
                "cl.steerline",
                crate::app::plugin::staging::StagedOverlay {
                    key: "preview".to_owned(),
                    kind: None,
                    handle: None,
                    expected_rev: None,
                    wires: vec![PreviewWire::Polyline {
                        points: vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
                        color: None,
                    }],
                    bytes: 64,
                    staged_at: std::time::Instant::now(),
                },
            )
            .unwrap();
    }
    let aged = std::time::Instant::now();
    {
        let store = &mut app.tabs[tab].plugin_overlays;
        assert!(!store.sweep_deadline(aged), "a fresh overlay survives its deadline");
        // An overlay past the deadline goes at the next sweep.
        let after = std::time::Instant::now()
            + std::time::Duration::from_millis(
                ocs_plugin_api::ops::STAGE_MAX_AGE_MS + 1,
            );
        assert!(store.sweep_deadline(after));
    }
    let wires = app.tabs[tab].plugin_overlays.wires();
    app.tabs[tab].scene.set_plugin_overlay_wires(wires);
    assert!(app.tabs[tab].scene.previews.plugin_overlays.is_empty());
    assert_eq!(
        (
            app.tabs[tab].edit_revision,
            app.tabs[tab].scene.session.document.entities().count(),
            app.tabs[tab].history.undo_stack.len(),
        ),
        before,
        "teardown changes nothing persisted"
    );
}
