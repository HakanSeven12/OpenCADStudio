//! The saved snapshots and the staging of IFC references on the document alone.
//! Host reload and history tests are in ocs_io and the application.

use bim_drawing::{compare::*, input::*, output::*};
use ocs_ifc::xref::{
    continuity::{anchors, bootstrap, reconcile, staging, storage, transaction, wire},
    ensure_app, legacy, reload_policy, view_requests, View,
};
use document::{objects::ObjectType, tables::BlockRecord, Document, Format, Handle};
use std::collections::BTreeSet;

fn id(scheme: &str, value: &str) -> PersistentId {
    PersistentId {
        scheme: scheme.into(),
        value: value.into(),
    }
}
fn stamp(value: &str) -> PolicyStamp {
    PolicyStamp {
        identity: id("ocs.test", value),
        revision: "1".into(),
        configuration: "qualified".into(),
    }
}
fn packet(token: &str) -> wire::SavedIfcXrefSnapshotV1 {
    let source = id("ocs.ifc.xref.source", token);
    let key = ObjectKey {
        source: source.clone(),
        identity: Identity::Persistent(id("ifc.global-id", "wall-A")),
    };
    let view = ComparisonView {
        snapshot_contract_version: 1,
        result_id: id("test.result", "one"),
        context: ComparisonContext {
            coordinate_system: id("ocs.ifc.xref.frame", token),
            view: OrthographicView {
                frame: ViewFrame {
                    origin_metres: [0., 0., 1.2],
                    right: [1., 0., 0.],
                    up: [0., 1., 0.],
                    forward: [0., 0., -1.],
                },
                depth_metres: 1.5,
                crop: None,
            },
            preparation: stamp("prepare"),
            selection: stamp("selection"),
            materialization: stamp("CAD"),
            recipe: stamp("generation"),
            projection_configuration: "snap=0.0001".into(),
            generation: GeneratorStamp {
                implementation: RevisionedId {
                    identity: id("crate", "bim-drawing"),
                    revision: "test".into(),
                },
                semantics: RevisionedId {
                    identity: id("bim-drawing", "downward-plan"),
                    revision: "2".into(),
                },
                output_contract_version: 1,
            },
            scene_revision: "scene-1".into(),
            preparation_revision: "prepared-1".into(),
        },
        sources: vec![SourceSnapshot {
            identity: source,
            revision: "raw-input".into(),
        }],
        objects: vec![ComparisonObject {
            key: key.clone(),
            eligibility: LineEligibility::Eligible,
            cut: WorkStatus::Complete,
            projection: WorkStatus::Complete,
            occlusion: WorkStatus::Complete,
        }],
        lines: vec![ComparisonLine {
            ends_metres: [[0., 0.], [5., 0.]],
            role: ProjectionRole::Projected,
            contributors: vec![ComparisonContributor {
                object: key,
                part: None,
                material: None,
                kind: DerivationKind::BoundaryEdge,
                presentation: Presentation {
                    tone: Tone::Normal,
                    style: Some("Wand – één / 柱".repeat(60)),
                },
            }],
            presentation: Presentation {
                tone: Tone::Normal,
                style: Some("IFC-PROJECTION".into()),
            },
            eligibility: LineEligibility::Eligible,
        }],
        completion: Completion::Complete,
        preparation: PreparationQualification::Qualified,
    };
    let handle = (1u64 << 51) + 1;
    wire::SavedIfcXrefSnapshotV1 {
        diagnostics: None,
        features: None,
        schema: 1,
        token: token.into(),
        view,
        source_handles: vec![Handle::new(handle)],
        issued_handles: BTreeSet::from([handle, handle + 1]),
        source_digest: "ab".repeat(32),
        policy: ComparisonPolicy::unchanged_visible_v1().identity,
    }
}
fn host() -> (Document, Handle, Handle) {
    let mut doc = Document::new();
    let mut handles = vec![];
    for name in ["IFC-A", "IFC-B"] {
        let mut b = BlockRecord::new(name);
        b.handle = doc.allocate_handle();
        b.flags.is_xref = true;
        b.xref_path = "house.ifc".into();
        let h = b.handle;
        doc.block_records.add(b).unwrap();
        handles.push(h);
        for _ in 0..2 {
            doc.add_entity(document::EntityType::Insert(
                Box::new(document::entities::Insert::new(name, document::types::Vector3::ZERO)),
            ))
            .unwrap();
        }
    }
    (doc, handles[0], handles[1])
}

#[test]
fn packet_wire_preserves_context_contributors_and_reserved_handles() {
    let p = packet("scope-A");
    let bytes = wire::encode_packet(&p).unwrap();
    let decoded = wire::decode_packet(&bytes).unwrap();
    assert_eq!(decoded.source_handles, p.source_handles);
    assert_eq!(decoded.issued_handles, p.issued_handles);
    assert_eq!(
        decoded.view.lines[0].contributors,
        p.view.lines[0].contributors
    );
    assert_eq!(decoded.view.context.preparation, p.view.context.preparation);
    assert_eq!(
        decoded.view.lines[0].ends_metres,
        p.view.lines[0].ends_metres
    );
    assert_eq!(decoded.source_digest, p.source_digest);
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    json["schema"] = 999.into();
    assert!(wire::decode_packet(&serde_json::to_vec(&json).unwrap()).is_err());
    let mut p = p.clone();
    p.source_handles.clear();
    assert!(wire::encode_packet(&p).is_err());
    let mut p = packet("scope-A");
    p.issued_handles.clear();
    assert!(wire::encode_packet(&p).is_err());
    let mut p = packet("scope-A");
    p.view.lines[0].ends_metres[0][0] = f64::NAN;
    assert!(wire::encode_packet(&p).is_err());
}

#[test]
fn snapshots_survive_fresh_dwg_dxf_sessions_and_remain_block_scoped() {
    let (mut doc, a, b) = host();
    storage::write_snapshot(&mut doc, a, &packet("scope-A")).unwrap();
    storage::write_snapshot(&mut doc, b, &packet("scope-B")).unwrap();
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty());
        let (fresh, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty());
        for (name, token) in [("IFC-A", "scope-A"), ("IFC-B", "scope-B")] {
            let block = fresh.block_records.get(name).unwrap().handle;
            let p = storage::read_snapshot(&fresh, block).unwrap().unwrap();
            assert_eq!(p.token, token);
            assert_eq!(p.issued_handles, packet(token).issued_handles);
            assert_eq!(
                p.view.lines[0].contributors,
                packet(token).view.lines[0].contributors
            );
        }
    }
    let previous = doc.clone();
    assert!(storage::write_snapshot(&mut doc, b, &packet("scope-A")).is_err());
    assert_eq!(doc, previous);
    let mut invalid = packet("scope-A");
    invalid.view.sources[0].identity.value = "wrong".into();
    assert!(storage::write_snapshot(&mut doc, a, &invalid).is_err());
    assert_eq!(doc, previous);
}

#[test]
fn corrupt_truncated_reordered_or_unknown_snapshot_data_is_not_a_new_baseline() {
    let (mut doc, a, _) = host();
    assert!(storage::read_snapshot(&doc, a).unwrap().is_none());
    storage::write_snapshot(&mut doc, a, &packet("scope-A")).unwrap();
    let record = doc
        .objects
        .iter()
        .find_map(|(h, o)| match o {
            ObjectType::XRecord(r)
                if r.entries
                    .first()
                    .is_some_and(|e| e.code == 90 && e.value.as_i32() == Some(1)) =>
            {
                Some(*h)
            }
            _ => None,
        })
        .unwrap();
    for case in 0..6 {
        let mut changed = doc.clone();
        let Some(ObjectType::XRecord(r)) = changed.objects.get_mut(&record) else {
            panic!("record")
        };
        match case {
            0 => {
                r.entries.pop();
            }
            1 => {
                r.entries.swap(6, 7);
            }
            2 => {
                r.entries[3] = document::objects::XRecordEntry::int32(91, 65 * 1024 * 1024);
            }
            3 => {
                r.entries[0] = document::objects::XRecordEntry::int32(90, 999);
            }
            4 => {
                r.entries[5] = document::objects::XRecordEntry::string(1, "00".repeat(32));
            }
            _ => {
                r.entries.push(r.entries.last().unwrap().clone());
            }
        }
        assert!(storage::read_snapshot(&changed, a).is_err(), "case {case}");
    }
}

#[test]
fn optional_or_unqualified_data_roundtrips_without_becoming_qualified() {
    for kind in [
        DerivationKind::CutIntersection,
        DerivationKind::BoundaryEdge,
        DerivationKind::CreaseEdge,
        DerivationKind::LegacyFeatureEdge,
    ] {
        let mut p = packet("scope-A");
        p.view.completion = Completion::Partial;
        p.view.preparation = PreparationQualification::UnlocalizedFailure;
        p.view.objects[0].cut = WorkStatus::NotRequested;
        p.view.objects[0].projection = WorkStatus::Incomplete;
        p.view.lines[0].contributors[0].part = Some(Identity::SnapshotLocal("part:1".into()));
        p.view.lines[0].contributors[0].material = Some(ScopedIdentity {
            source: p.view.sources[0].identity.clone(),
            identity: Identity::Persistent(id("material", "concrete")),
        });
        p.view.lines[0].contributors[0].kind = kind;
        p.view.lines[0].contributors[0].presentation.tone = Tone::Faint;
        p.view.lines[0].eligibility =
            LineEligibility::Ineligible(IneligibilityReason::UncertainSupport);
        p.issued_handles.insert((2u64 << 52) + 42);
        let bytes = wire::encode_packet(&p).unwrap();
        let decoded = wire::decode_packet(&bytes).unwrap();
        assert_eq!(decoded.view.completion, Completion::Partial);
        assert_eq!(
            decoded.view.preparation,
            PreparationQualification::UnlocalizedFailure
        );
        assert_eq!(decoded.view.objects[0].projection, WorkStatus::Incomplete);
        assert_eq!(
            decoded.view.lines[0].contributors,
            p.view.lines[0].contributors
        );
        assert_eq!(
            decoded.view.lines[0].eligibility,
            p.view.lines[0].eligibility
        );
        assert_eq!(wire::encode_packet(&decoded).unwrap(), bytes);
        let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        json["view"]["lines"][0]["contributors"][0]["kind"] = "future-kind".into();
        assert!(wire::decode_packet(&serde_json::to_vec(&json).unwrap()).is_err());
    }
}

#[test]
fn removing_one_views_snapshot_preserves_other_blocks() {
    let (mut doc, a, b) = host();
    storage::write_snapshot(&mut doc, a, &packet("scope-A")).unwrap();
    storage::write_snapshot(&mut doc, b, &packet("scope-B")).unwrap();
    storage::remove_snapshot(&mut doc, a).unwrap();
    assert!(storage::read_snapshot(&doc, a).unwrap().is_none());
    assert_eq!(
        storage::read_snapshot(&doc, b).unwrap().unwrap().token,
        "scope-B"
    );
}

fn three_line_view() -> ComparisonView {
    let mut view = packet("scope-A").view;
    view.lines[0].contributors[0].presentation.style = None;
    view.lines[0].presentation.style = None;
    for y in [2., 4.] {
        let mut line = view.lines[0].clone();
        line.ends_metres = [[0., y], [5., y]];
        view.lines.push(line);
    }
    view
}

#[test]
fn unchanged_lines_keep_handles_and_original_endpoint_order_after_insertion() {
    let mut old = packet("scope-A");
    old.view = three_line_view();
    old.view.lines.pop();
    old.source_handles = vec![Handle::new((1 << 51) + 10), Handle::new((1 << 51) + 11)];
    old.issued_handles = old
        .source_handles
        .iter()
        .map(|h| h.value())
        .chain([(1 << 51) + 12])
        .collect();
    let mut new = three_line_view();
    new.context.generation.semantics.revision = "3".into();
    new.lines[1].ends_metres.swap(0, 1);
    new.lines.rotate_right(1);
    let occupied = BTreeSet::from([(1 << 51) + 13]);
    let staged = reconcile::stage_lines(&old, new, &"cd".repeat(32), &occupied).unwrap();
    assert_eq!(staged.packet.source_handles[1..], old.source_handles);
    assert_eq!(staged.packet.source_handles[0].value(), (1 << 51) + 14);
    assert_eq!(
        staged.packet.view.lines[2].ends_metres,
        old.view.lines[1].ends_metres
    );
    assert_eq!(staged.reverse_current, BTreeSet::from([2]));
    assert_eq!(staged.report.matches.len(), 2);
    assert!(staged
        .packet
        .issued_handles
        .is_superset(&old.issued_handles));
    assert_eq!(staged.packet.source_digest, "cd".repeat(32));
}

#[test]
fn retired_handles_do_not_resurrect_on_geometry_return_or_contributor_change() {
    let old = packet("scope-A");
    let old_handle = old.source_handles[0];
    let mut moved = old.view.clone();
    moved.lines[0].ends_metres[0][1] = 1.;
    let staged = reconcile::stage_lines(&old, moved, &"cd".repeat(32), &BTreeSet::new()).unwrap();
    assert_ne!(staged.packet.source_handles[0], old_handle);
    let returned = reconcile::stage_lines(
        &staged.packet,
        old.view.clone(),
        &"ef".repeat(32),
        &BTreeSet::new(),
    )
    .unwrap();
    assert_ne!(returned.packet.source_handles[0], old_handle);
    assert_ne!(
        returned.packet.source_handles[0],
        staged.packet.source_handles[0]
    );
    assert!(returned.packet.issued_handles.contains(&old_handle.value()));
    let mut different = old.view.clone();
    different.lines[0].contributors[0].kind = DerivationKind::CreaseEdge;
    let changed =
        reconcile::stage_lines(&old, different, &"cd".repeat(32), &BTreeSet::new()).unwrap();
    assert_ne!(changed.packet.source_handles[0], old_handle);
}

#[test]
fn staging_rejects_corruption_collisions_and_partial_projection() {
    let old = packet("scope-A");
    let bytes = wire::encode_packet(&old).unwrap();
    let mut invalid = old.clone();
    invalid.source_handles.clear();
    assert!(reconcile::stage_lines(
        &invalid,
        old.view.clone(),
        &"cd".repeat(32),
        &BTreeSet::new()
    )
    .is_err());
    assert!(reconcile::stage_lines(
        &old,
        old.view.clone(),
        &"cd".repeat(32),
        &BTreeSet::from([old.source_handles[0].value()])
    )
    .is_err());
    let mut exhausted = old.clone();
    exhausted.issued_handles.insert((1 << 52) - 1);
    let mut next = old.view.clone();
    next.lines[0].ends_metres[0][0] = 1.;
    assert!(reconcile::stage_lines(&exhausted, next, &"cd".repeat(32), &BTreeSet::new()).is_err());
    assert_eq!(wire::encode_packet(&old).unwrap(), bytes);
}

#[test]
fn endpoint_and_midpoint_relink_to_new_host_copies_but_other_anchors_stay_unresolved() {
    use document::objects::AssocDimensionReference;
    use std::collections::{HashMap, HashSet};
    let insert = Handle::new(100);
    let source = Handle::new((1 << 51) + 1);
    let copy = Handle::new(200);
    let reference = AssocDimensionReference {
        class_name: "AcDbOsnapPointRef".into(),
        osnap_type: 1,
        xrefs: vec![insert],
        xref_paths: vec![format!("{:X}", source.value())],
        main_subent_type: 1,
        main_gs_marker: 1,
        osnap_distance: 0.,
        osnap_point: document::types::Vector3::new(5000., 0., 0.),
        ..Default::default()
    };
    let inserts = HashSet::from([insert]);
    let copies = HashMap::from([(source, copy)]);
    for (mode, subentity, marker, parameter) in [
        (1, 1, 0, 0.),
        (1, 1, 1, 0.),
        (1, 2, 1, 0.),
        (1, 2, 1, 1.),
        (2, 1, 0, 0.5),
    ] {
        let mut r = reference.clone();
        r.osnap_type = mode;
        r.main_subent_type = subentity;
        r.main_gs_marker = marker;
        r.osnap_distance = parameter;
        assert!(anchors::link_supported_reference(&mut r, &inserts, &copies));
        assert_eq!(r.xrefs, vec![insert, copy]);
        assert!(r.xref_paths.is_empty());
        assert_eq!(r.osnap_point, reference.osnap_point);
        assert_eq!(r.main_gs_marker, marker);
    }
    for mode in [0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 255] {
        let mut r = reference.clone();
        r.osnap_type = mode;
        let before = r.clone();
        assert!(!anchors::link_supported_reference(
            &mut r, &inserts, &copies
        ));
        assert_eq!(r, before);
    }
    for mut r in [
        reference.clone(),
        reference.clone(),
        reference.clone(),
        reference.clone(),
        reference.clone(),
    ]
    .into_iter()
    .enumerate()
    {
        match r.0 {
            0 => r.1.intersection_objects.push(insert),
            1 => r.1.has_last_point_reference = true,
            2 => r.1.xref_paths.push("AB".into()),
            3 => r.1.main_gs_marker = 7,
            _ => r.1.osnap_distance = f64::INFINITY,
        }
        let before = r.1.clone();
        assert!(!anchors::link_supported_reference(
            &mut r.1, &inserts, &copies
        ));
        assert_eq!(r.1, before);
    }
    let mut missing = reference.clone();
    assert!(!anchors::link_supported_reference(
        &mut missing,
        &inserts,
        &HashMap::new()
    ));
    assert_eq!(missing, reference);
    assert!(!anchors::link_supported_reference(
        &mut missing,
        &HashSet::from([copy]),
        &copies
    ));
    assert_eq!(missing, reference);
}

#[test]
fn staged_actual_ifc_cad_uses_saved_handles_and_endpoint_order() {
    use ocs_ifc::comparison::{capture_view, project_cad_slice};
    let model = ocs_ifc::load_model(include_bytes!(
        "../../../tests/fixtures/ifc-xref/two-walls.ifc"
    ))
    .unwrap();
    let first = project_cad_slice(
        &model,
        "house.ifc",
        1.2,
        1.5,
        ProjectionProfile::SharedV2,
        "scope-A",
    )
    .unwrap();
    let mut previous = packet("scope-A");
    previous.view = capture_view(&first).unwrap();
    previous.source_handles = (0..previous.view.lines.len())
        .map(|i| Handle::new((1 << 51) + i as u64))
        .collect();
    previous.issued_handles = previous.source_handles.iter().map(|h| h.value()).collect();
    // Historical orientation can differ from a fresh projection. Its saved
    // order, not the current renderer's enumeration, defines the old end.
    for line in &mut previous.view.lines {
        line.ends_metres.swap(0, 1);
    }
    let next = project_cad_slice(
        &model,
        "relocated.ifc",
        1.2,
        1.5,
        ProjectionProfile::Current,
        "scope-A",
    )
    .unwrap();
    let staged =
        reconcile::stage_reload(&previous, &next, &"cd".repeat(32), &BTreeSet::new()).unwrap();
    assert_eq!(staged.report.matches.len(), previous.view.lines.len());
    for matched in &staged.report.matches {
        let i = matched.current.0;
        let j = matched.previous.0;
        let document::EntityType::Line(line) = &staged.cad.entities[i] else {
            panic!("line expected")
        };
        assert_eq!(line.common.handle, previous.source_handles[j]);
        assert_eq!(staged.packet.source_handles[i], previous.source_handles[j]);
        assert_eq!(
            [line.start.x / 1000., line.start.y / 1000.],
            previous.view.lines[j].ends_metres[0]
        );
        assert_eq!(
            [line.end.x / 1000., line.end.y / 1000.],
            previous.view.lines[j].ends_metres[1]
        );
        let record = line
            .common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .unwrap();
        assert_eq!(record.values.iter().filter(|v|matches!(v,document::xdata::XDataValue::String(s) if s.starts_with("xref-key="))).count(),1);
    }
    let mut tampered = next.clone();
    let document::EntityType::Line(line) = &mut tampered.cad.entities[0] else {
        panic!()
    };
    line.start.x += 1.;
    assert!(
        reconcile::stage_reload(&previous, &tampered, &"cd".repeat(32), &BTreeSet::new()).is_err()
    );
}

#[test]
fn host_commit_keeps_unrelated_edits_and_rejects_stale_or_failed_reloads() {
    let (mut doc, a, b) = host();
    storage::write_snapshot(&mut doc, a, &packet("scope-A")).unwrap();
    storage::write_snapshot(&mut doc, b, &packet("scope-B")).unwrap();
    let guard = transaction::ReloadGuard::capture(&doc, a).unwrap();
    let line = document::EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::ZERO,
        document::types::Vector3::new(1., 2., 0.),
    ));
    let manual = doc.add_entity(line).unwrap();
    let before = doc.clone();
    let mut next = packet("scope-A");
    next.source_digest = "cd".repeat(32);
    assert!(
        transaction::commit_reload(&mut doc, a, &guard, &next, |candidate| {
            candidate.remove_entity(manual);
            Err::<(), _>("Injected replacement failure".into())
        })
        .is_err()
    );
    assert_eq!(doc, before);
    let mut invalid = next.clone();
    invalid.source_handles.clear();
    assert!(
        transaction::commit_reload(&mut doc, a, &guard, &invalid, |candidate| {
            candidate.remove_entity(manual);
            Ok(())
        })
        .is_err()
    );
    assert_eq!(doc, before);
    transaction::commit_reload(&mut doc, a, &guard, &next, |candidate| {
        let line = document::EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(3., 4., 0.),
        ));
        let h = candidate.add_entity(line).map_err(|e| e.to_string())?;
        candidate
            .get_entity_mut(h)
            .unwrap()
            .common_mut()
            .owner_handle = a;
        Ok(())
    })
    .unwrap();
    assert!(doc.get_entity(manual).is_some());
    assert_eq!(
        storage::read_snapshot(&doc, a)
            .unwrap()
            .unwrap()
            .source_digest,
        next.source_digest
    );
    assert_eq!(
        storage::read_snapshot(&doc, b).unwrap().unwrap().token,
        "scope-B"
    );
    let accepted = doc.clone();
    assert!(transaction::commit_reload(&mut doc, a, &guard, &next, |_| Ok(())).is_err());
    assert_eq!(doc, accepted);
    // The host history must restore the whole document candidate, not an
    // out-of-band map. This test makes no claim to qualify the app undo hook.
    doc = before.clone();
    assert_eq!(
        wire::encode_packet(&storage::read_snapshot(&doc, a).unwrap().unwrap()).unwrap(),
        wire::encode_packet(&packet("scope-A")).unwrap()
    );
}

#[test]
fn equal_block_handles_in_other_documents_cannot_share_reload_guards() {
    let (mut first, a, _) = host();
    let (mut second, b, _) = host();
    assert_eq!(a, b);
    storage::write_snapshot(&mut first, a, &packet("scope-A")).unwrap();
    storage::write_snapshot(&mut second, b, &packet("scope-B")).unwrap();
    let guard = transaction::ReloadGuard::capture(&first, a).unwrap();
    let before = second.clone();
    assert!(
        transaction::commit_reload(&mut second, b, &guard, &packet("scope-A"), |_| Ok(())).is_err()
    );
    assert_eq!(second, before);
}

#[test]
fn extracted_legacy_generation_keeps_original_geometry_xdata_and_source_handles() {
    let bytes = include_bytes!("../../../tests/fixtures/ifc-xref/two-walls.ifc");
    let model = ocs_ifc::load_model(bytes).unwrap();
    let level = model.storeys.first();
    let recipe = legacy::LegacyRecipe {
        project: model.project_global_id.clone().unwrap(),
        storey: level.and_then(|s| s.global_id.clone()).unwrap_or_default(),
        cut: 1.2,
        absolute_cut: level.map_or(1.2, |s| s.elevation + 1.2),
        depth: 1.5,
        profile: ProjectionProfile::OcsLegacyV1,
    };
    let outcome = legacy::generate(&model, std::path::Path::new("building.ifc"), &recipe).unwrap();
    let mut lines:Vec<_>=outcome.document.entities().map(|entity| {
        let document::EntityType::Line(line)=entity else {panic!("line expected")};
        let bits=|p:document::types::Vector3|[p.x,p.y,p.z].map(|v|format!("{:016x}",v.to_bits()));
        serde_json::json!({"handle":format!("{:X}",line.common.handle.value()),"layer":line.common.layer,"start_bits":bits(line.start),"end_bits":bits(line.end),"source_xdata":line.common.extended_data.get_record(ocs_ifc::source::APPLICATION).unwrap().values.iter().map(|value| match value {document::xdata::XDataValue::String(value)=>value.clone(),_=>panic!("string expected")}).collect::<Vec<_>>()})
    }).collect();
    lines.sort_by_key(|l| l["handle"].as_str().unwrap().to_owned());
    let golden: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/ifc-xref/legacy-ocs-v1.json"
    ))
    .unwrap();
    assert_eq!(serde_json::json!(lines), golden["cases"]["two-walls"]);
    let mut invalid = recipe;
    invalid.profile = ProjectionProfile::Current;
    assert!(legacy::generate(&model, std::path::Path::new("building.ifc"), &invalid).is_err());
}

fn v2_recipe(model: &ocs_ifc::PlanModel) -> legacy::LegacyRecipe {
    let level = model.storeys.first();
    legacy::LegacyRecipe {
        project: model.project_global_id.clone().unwrap(),
        storey: level.and_then(|s| s.global_id.clone()).unwrap_or_default(),
        cut: 1.2,
        absolute_cut: level.map_or(1.2, |s| s.elevation + 1.2),
        depth: 1.5,
        profile: ProjectionProfile::SharedV2,
    }
}

#[test]
fn v2_bootstrap_uses_one_frozen_input_and_followup_reloads_use_the_saved_current_snapshot() {
    let bytes = std::sync::Arc::new(
        include_bytes!("../../../tests/fixtures/ifc-xref/two-walls.ifc").to_vec(),
    );
    let frozen = bootstrap::FrozenIfcReloadInput::prepare(bytes.clone(), "house.ifc").unwrap();
    assert_eq!(frozen.bytes(), bytes.as_slice());
    let recipe = v2_recipe(frozen.model());
    let upgraded = bootstrap::stage_v2_upgrade(
        &frozen,
        std::path::Path::new("house.ifc"),
        &recipe,
        "scope-A",
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(
        upgraded.baseline.view.context.generation.semantics.revision,
        "2"
    );
    assert_eq!(
        upgraded
            .next
            .packet
            .view
            .context
            .generation
            .semantics
            .revision,
        "4"
    );
    assert_eq!(
        upgraded.next.report.matches.len(),
        upgraded.baseline.view.lines.len()
    );
    assert!(upgraded
        .baseline
        .source_handles
        .iter()
        .all(|h| h.value() >> 52 == 1));
    let saved = wire::decode_packet(&wire::encode_packet(&upgraded.next.packet).unwrap()).unwrap();
    let next = ocs_ifc::comparison::project_cad_slice(
        frozen.model(),
        "relocated.ifc",
        recipe.absolute_cut,
        recipe.depth,
        ProjectionProfile::Current,
        "scope-A",
    )
    .unwrap();
    let reloaded =
        reconcile::stage_reload(&saved, &next, frozen.digest(), &BTreeSet::new()).unwrap();
    assert_eq!(reloaded.report.matches.len(), saved.source_handles.len());
    assert_eq!(reloaded.packet.source_handles, saved.source_handles);
    let mut invalid = upgraded.baseline.view.clone();
    invalid
        .context
        .preparation
        .configuration
        .push_str(";new-f64-backend");
    assert!(bootstrap::validate_v2_recipe(&invalid).is_err());
    let mut invalid_recipe = recipe.clone();
    invalid_recipe.absolute_cut += 1.;
    assert!(bootstrap::stage_v2_upgrade(
        &frozen,
        std::path::Path::new("house.ifc"),
        &invalid_recipe,
        "scope-A",
        &BTreeSet::new()
    )
    .is_err());
}

#[test]
fn bootstrap_never_promotes_local_fallback_handles_or_recovers_absent_old_keys_by_nearness() {
    let text = std::str::from_utf8(include_bytes!(
        "../../../tests/fixtures/ifc-xref/two-walls.ifc"
    ))
    .unwrap();
    let prepare = |s: &str| {
        bootstrap::FrozenIfcReloadInput::prepare(
            std::sync::Arc::new(s.as_bytes().to_vec()),
            "house.ifc",
        )
        .unwrap()
    };
    let original = prepare(text);
    let first = bootstrap::stage_v2_upgrade(
        &original,
        std::path::Path::new("house.ifc"),
        &v2_recipe(original.model()),
        "scope-A",
        &BTreeSet::new(),
    )
    .unwrap();
    let changed = prepare(&text.replace("'0000000000000000000006'", "'0000000000000000000008'"));
    let later = bootstrap::stage_v2_upgrade(
        &changed,
        std::path::Path::new("house.ifc"),
        &v2_recipe(changed.model()),
        "scope-A",
        &BTreeSet::new(),
    )
    .unwrap();
    let old: BTreeSet<_> = first
        .baseline
        .source_handles
        .iter()
        .map(|h| h.value())
        .collect();
    let current: BTreeSet<_> = later
        .baseline
        .source_handles
        .iter()
        .map(|h| h.value())
        .collect();
    assert!(!old.difference(&current).collect::<Vec<_>>().is_empty());
    assert_ne!(first.baseline.source_digest, later.baseline.source_digest);
    let ambiguous = prepare(&text.replace("'0000000000000000000007'", "'0000000000000000000006'"));
    let result = bootstrap::stage_v2_upgrade(
        &ambiguous,
        std::path::Path::new("house.ifc"),
        &v2_recipe(ambiguous.model()),
        "scope-A",
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(result
        .baseline
        .source_handles
        .iter()
        .all(|h| h.value() >> 52 == 2));
    assert!(result.next.report.matches.is_empty());
    assert!(result
        .next
        .packet
        .source_handles
        .iter()
        .all(|h| h.value() < 1 << 52));
}

#[test]
fn tracked_view_tags_keep_generation_separate_from_storage_and_require_a_valid_token() {
    let model = ocs_ifc::load_model(include_bytes!(
        "../../../tests/fixtures/ifc-xref/two-walls.ifc"
    ))
    .unwrap();
    let original = View::new(&model, 0, 1.2, 1.5).unwrap();
    assert_eq!(
        original.elevation(&model).unwrap(),
        v2_recipe(&model).absolute_cut
    );
    let mut insert = document::entities::Insert::new("IFC", document::types::Vector3::ZERO);
    original.set_on_insert(&mut insert);
    assert_eq!(View::from_insert(&insert), Some(original.clone()));
    let old_record = insert
        .common
        .extended_data
        .get_record("OPENAEC_IFC_XREF")
        .unwrap()
        .clone();
    assert_eq!(old_record.values.len(), 6);
    for profile in [ProjectionProfile::SharedV2, ProjectionProfile::Current] {
        let tracked = original.tracked(profile, "scope-A").unwrap();
        tracked.set_on_insert(&mut insert);
        let record = insert
            .common
            .extended_data
            .get_record("OPENAEC_IFC_XREF")
            .unwrap()
            .clone();
        assert_eq!(record.values.len(), 7);
        assert_eq!(
            record.values[0],
            document::xdata::XDataValue::String("tracked-v1".into())
        );
        assert_eq!(View::from_insert(&insert), Some(tracked));
        let mut damaged = record.clone();
        damaged.values.pop();
        insert.common.extended_data.upsert_record(damaged);
        assert!(View::from_insert(&insert).is_none());
        let mut damaged = record.clone();
        damaged.values[6] = document::xdata::XDataValue::String("bad/token".into());
        insert.common.extended_data.upsert_record(damaged);
        assert!(View::from_insert(&insert).is_none());
        let mut damaged = record.clone();
        damaged.values[5] =
            document::xdata::XDataValue::String("bim-drawing.downward-plan/999".into());
        insert.common.extended_data.upsert_record(damaged);
        assert!(View::from_insert(&insert).is_none());
    }
    assert!(original
        .tracked(ProjectionProfile::OcsLegacyV1, "scope-A")
        .is_err());
    assert!(original.tracked(ProjectionProfile::Current, "").is_err());
    insert.common.extended_data.upsert_record(old_record);
    assert_eq!(View::from_insert(&insert), Some(original));
}

#[test]
fn new_tracked_views_get_fresh_keys_and_keep_warning_qualification() {
    let model = ocs_ifc::load_model(include_bytes!(
        "../../../tests/fixtures/ifc-xref/two-walls.ifc"
    ))
    .unwrap();
    let slice = ocs_ifc::comparison::project_cad_slice(
        &model,
        "house.ifc",
        1.2,
        1.5,
        ProjectionProfile::Current,
        "scope-A",
    )
    .unwrap();
    let first = reconcile::stage_initial(
        &slice,
        &"ab".repeat(32),
        "scope-A",
        &BTreeSet::from([1 << 51]),
    )
    .unwrap();
    assert_eq!(first.packet.source_handles[0].value(), (1 << 51) + 1);
    assert_eq!(first.packet.source_handles.len(), first.cad.entities.len());
    let reloaded =
        reconcile::stage_reload(&first.packet, &slice, &"ab".repeat(32), &BTreeSet::new()).unwrap();
    assert_eq!(
        reloaded.report.matches.len(),
        first.packet.source_handles.len()
    );
    assert_eq!(reloaded.packet.source_handles, first.packet.source_handles);
    let mut unqualified = first.packet.view.clone();
    unqualified.completion = Completion::Partial;
    unqualified.preparation = PreparationQualification::UnlocalizedFailure;
    let recorded =
        reconcile::initial_packet(unqualified, &"ab".repeat(32), "scope-A", &BTreeSet::new())
            .unwrap();
    assert_eq!(recorded.view.completion, Completion::Partial);
    assert_eq!(
        recorded.view.preparation,
        PreparationQualification::UnlocalizedFailure
    );
    let fresh =
        reconcile::stage_reload(&recorded, &slice, &"ab".repeat(32), &BTreeSet::new()).unwrap();
    assert!(fresh.report.matches.is_empty());
    assert!(fresh
        .packet
        .source_handles
        .iter()
        .all(|h| !recorded.source_handles.contains(h)));
    assert_eq!(
        recorded.view.preparation,
        PreparationQualification::UnlocalizedFailure
    );
}

#[test]
fn pending_upgrade_guard_detects_insert_moves_and_new_target_dimensions() {
    use document::objects::{
        AssocDimensionAssociation, AssocDimensionReference, AssociativeData, AssociativeObject,
    };
    let (mut doc, a, _) = host();
    storage::write_snapshot(&mut doc, a, &packet("scope-A")).unwrap();
    let guard = transaction::ReloadGuard::capture(&doc, a).unwrap();
    let insert = doc
        .entities()
        .find_map(|e| match e {
            document::EntityType::Insert(i) if i.block_name == "IFC-A" => Some(i.common.handle),
            _ => None,
        })
        .unwrap();
    let document::EntityType::Insert(i) = doc.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    i.insert_point.x += 100.;
    let before = doc.clone();
    assert!(
        transaction::commit_reload(&mut doc, a, &guard, &packet("scope-A"), |_| Ok(())).is_err()
    );
    assert_eq!(doc, before);
    let guard = transaction::ReloadGuard::capture(&doc, a).unwrap();
    let h = doc.allocate_handle();
    let mut assoc = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
    assoc.handle = h;
    assoc.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
        references: [
            vec![AssocDimensionReference {
                xrefs: vec![insert],
                xref_paths: vec!["123".into()],
                ..Default::default()
            }],
            vec![],
            vec![],
            vec![],
        ],
        ..Default::default()
    });
    doc.objects.insert(h, ObjectType::Associative(assoc));
    let before = doc.clone();
    assert!(
        transaction::commit_reload(&mut doc, a, &guard, &packet("scope-A"), |_| Ok(())).is_err()
    );
    assert_eq!(doc, before);
}

#[test]
fn complete_empty_v2_projection_can_bootstrap_to_current_open_boundaries() {
    let text=std::str::from_utf8(include_bytes!("../../../tests/fixtures/ifc-xref/two-walls.ifc")).unwrap().replace("(6.,0.,0.)","(0.,0.,0.)")
        .replace("#24=IFCSHAPEREPRESENTATION(#7,'Body','SweptSolid',(#23));", "#50=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(2.,0.,0.),(2.,2.,0.),(0.,2.,0.)));\n#51=IFCTRIANGULATEDFACESET(#50,$,.F.,((1,2,3),(1,3,4)),$);\n#24=IFCSHAPEREPRESENTATION(#7,'Body','Tessellation',(#51));");
    let input = bootstrap::FrozenIfcReloadInput::prepare(
        std::sync::Arc::new(text.into_bytes()),
        "house.ifc",
    )
    .unwrap();
    let upgrade = bootstrap::stage_v2_upgrade(
        &input,
        std::path::Path::new("house.ifc"),
        &v2_recipe(input.model()),
        "scope-A",
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(upgrade.baseline.view.lines.is_empty());
    assert_eq!(upgrade.baseline.view.completion, Completion::Complete);
    assert_eq!(upgrade.next.packet.view.lines.len(), 4);
    assert!(upgrade.next.report.matches.is_empty());
    assert!(upgrade
        .next
        .packet
        .source_handles
        .iter()
        .all(|h| h.value() < 1 << 52));
}

#[test]
fn tracked_ifc_translation_and_extension_retain_feature_handles_after_codec_roundtrip() {
    use ocs_ifc::comparison::{capture_view, project_cad_slice};
    let bytes = include_bytes!("../../../tests/fixtures/ifc-xref/two-walls.ifc").as_slice();
    let model = ocs_ifc::load_model(bytes).unwrap();
    let old = project_cad_slice(
        &model,
        "house.ifc",
        1.2,
        1.5,
        ProjectionProfile::Current,
        "scope-A",
    )
    .unwrap();
    let first =
        reconcile::stage_initial(&old, &"ab".repeat(32), "scope-A", &BTreeSet::new()).unwrap();
    assert!(first.packet.features.is_some());
    let encoded = wire::encode_packet(&first.packet).unwrap();
    let saved = wire::decode_packet(&encoded).unwrap();
    for (needle, replacement) in [
        ("(6.,0.,0.)", "(7.,0.,0.)"),
        ("#21,0.2,4.)", "#21,0.2,4.5)"),
    ] {
        let changed = std::str::from_utf8(bytes)
            .unwrap()
            .replace(needle, replacement);
        assert_ne!(changed.as_bytes(), bytes);
        let model = ocs_ifc::load_model(changed.as_bytes()).unwrap();
        let current = project_cad_slice(
            &model,
            "house.ifc",
            1.2,
            1.5,
            ProjectionProfile::Current,
            "scope-A",
        )
        .unwrap();
        let view = capture_view(&current).unwrap();
        let staged =
            reconcile::stage_reload(&saved, &current, &"cd".repeat(32), &BTreeSet::new()).unwrap();
        assert_eq!(staged.report.matches.len(), saved.view.lines.len());
        assert_eq!(
            staged.packet.source_handles.iter().collect::<BTreeSet<_>>(),
            saved.source_handles.iter().collect::<BTreeSet<_>>()
        );
        assert!(staged
            .report
            .matches
            .iter()
            .any(|m| m.kind != FeatureMatchKind::Unchanged));
        assert_eq!(view.lines.len(), staged.packet.view.lines.len());
    }
}

#[test]
fn usable_preparation_warning_retires_old_keys_without_forging_a_qualified_baseline() {
    let previous = packet("scope-A");
    let mut current = previous.view.clone();
    current.result_id.value = "warning-result".into();
    current.preparation = PreparationQualification::UnlocalizedFailure;
    let staged =
        reconcile::stage_lines(&previous, current, &"cd".repeat(32), &BTreeSet::new()).unwrap();
    assert!(staged.report.matches.is_empty());
    assert_ne!(staged.packet.source_handles, previous.source_handles);
    assert_eq!(
        staged.packet.view.preparation,
        PreparationQualification::UnlocalizedFailure
    );
    let reopened = wire::decode_packet(&wire::encode_packet(&staged.packet).unwrap()).unwrap();
    assert_eq!(
        reopened.view.preparation,
        PreparationQualification::UnlocalizedFailure
    );
    assert!(reopened
        .issued_handles
        .contains(&previous.source_handles[0].value()));
}

#[test]
fn reload_choice_is_logical_reference_scoped_and_survives_dwg_dxf() {
    use reload_policy::{choice, set_choice, Choice};
    let (mut doc, a, b) = host();
    assert_eq!(choice(&doc, a).unwrap(), None);
    set_choice(&mut doc, a, Choice::Legacy).unwrap();
    assert_eq!(choice(&doc, a).unwrap(), Some(Choice::Legacy));
    assert_eq!(choice(&doc, b).unwrap(), None);
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty());
        let (mut reopened, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty());
        let a = reopened.block_records.get("IFC-A").unwrap().handle;
        let b = reopened.block_records.get("IFC-B").unwrap().handle;
        assert_eq!(choice(&reopened, a).unwrap(), Some(Choice::Legacy));
        assert_eq!(choice(&reopened, b).unwrap(), None);
        set_choice(&mut reopened, a, Choice::Current).unwrap();
        assert_eq!(choice(&reopened, a).unwrap(), Some(Choice::Current));
        assert_eq!(choice(&reopened, b).unwrap(), None);
    }
    let before = doc.clone();
    assert!(set_choice(&mut doc, Handle::new(u64::MAX), Choice::Current).is_err());
    assert_eq!(doc, before);
}

#[test]
fn conflicting_method_choices_do_not_silently_pick_one_instance() {
    use reload_policy::{choice, set_choice, Choice, APPLICATION};
    let (mut doc, a, _) = host();
    set_choice(&mut doc, a, Choice::Legacy).unwrap();
    let insert = doc
        .entities()
        .find_map(|e| match e {
            document::EntityType::Insert(i) if i.block_name == "IFC-A" => Some(i.common.handle),
            _ => None,
        })
        .unwrap();
    let document::EntityType::Insert(i) = doc.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    let mut record = document::xdata::ExtendedDataRecord::new(APPLICATION);
    record.add_value(document::xdata::XDataValue::String("invalid-policy".into()));
    i.common.extended_data.upsert_record(record);
    assert!(choice(&doc, a).is_err());
    let before = doc.clone();
    assert!(set_choice(&mut doc, a, Choice::Current).is_err());
    assert_eq!(doc, before);
}

fn v4_packet(token: &str) -> wire::SavedIfcXrefSnapshotV1 {
    let mut p = packet(token);
    p.schema = 4;
    p.view.snapshot_contract_version = 2;
    p.view.context.generation.output_contract_version = 2;
    p.view.context.generation.semantics.revision = "4".into();
    p
}
#[test]
fn v4_packet_roundtrip_and_old_schema_readers() {
    let p = v4_packet("scope-A");
    let decoded = wire::decode_packet(&wire::encode_packet(&p).unwrap()).unwrap();
    assert_eq!(decoded.schema, 4);
    assert_eq!(decoded.view.snapshot_contract_version, 2);
    for schema in [1, 2, 3] {
        for generation in ["2", "3"] {
            let mut old = packet("scope-A");
            old.schema = schema;
            old.view.context.generation.semantics.revision = generation.into();
            let decoded = wire::decode_packet(&wire::encode_packet(&old).unwrap()).unwrap();
            assert_eq!(decoded.schema, schema);
            assert_eq!(
                decoded.view.context.generation.semantics.revision,
                generation
            );
        }
    }
}
#[test]
fn v4_snapshot_survives_actual_dwg_and_dxf() {
    let (mut doc, block, _) = host();
    let p = v4_packet("scope-A");
    storage::write_snapshot(&mut doc, block, &p).unwrap();
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty());
        let (read, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty());
        let block = read.block_records.get("IFC-A").unwrap().handle;
        let saved = storage::read_snapshot(&read, block).unwrap().unwrap();
        assert_eq!(saved.schema, 4);
        assert_eq!(saved.source_handles, p.source_handles);
    }
}
#[test]
fn v4_explicit_reload_may_stage_a_usable_partial_projection() {
    let old = packet("scope-A");
    let mut current = old.view.clone();
    current.result_id.value = "new".into();
    current.completion = Completion::Partial;
    let result = reconcile::stage_lines(&old, current, &"cd".repeat(32), &BTreeSet::new());
    assert!(result.is_ok(), "{:?}", result.err());
}
#[test]
fn v4_mixed_schema_generation_contract_is_rejected() {
    for schema in [1, 2, 3, 5] {
        let mut p = v4_packet("scope-A");
        p.schema = schema;
        assert!(wire::encode_packet(&p).is_err());
    }
}

#[test]
fn v4_generation_pairs_keep_proven_lines_and_allocate_fresh_split_or_reclassified_keys() {
    for generation in ["2", "3", "4"] {
        let old = if generation == "4" {
            v4_packet("scope-A")
        } else {
            let mut p = packet("scope-A");
            p.view.context.generation.semantics.revision = generation.into();
            p
        };
        let mut current = v4_packet("scope-A").view;
        current.lines[0].ends_metres.swap(0, 1);
        let same =
            reconcile::stage_lines(&old, current.clone(), &"cd".repeat(32), &BTreeSet::new())
                .unwrap();
        assert_eq!(same.packet.source_handles, old.source_handles);
        assert_eq!(same.reverse_current, BTreeSet::from([0]));
        current.lines[0].contributors[0].kind = DerivationKind::SilhouetteEdge;
        let changed =
            reconcile::stage_lines(&old, current, &"cd".repeat(32), &BTreeSet::new()).unwrap();
        assert_ne!(changed.packet.source_handles, old.source_handles);
        let encoded = wire::encode_packet(&changed.packet).unwrap();
        assert_eq!(
            wire::decode_packet(&encoded).unwrap().view.lines[0].contributors[0].kind,
            DerivationKind::SilhouetteEdge
        );
        let mut split = v4_packet("scope-A").view;
        let [a, b] = split.lines[0].ends_metres;
        let mid = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        let mut other = split.lines[0].clone();
        split.lines[0].ends_metres = [a, mid];
        other.ends_metres = [mid, b];
        split.lines.push(other);
        let split =
            reconcile::stage_lines(&old, split, &"cd".repeat(32), &BTreeSet::new()).unwrap();
        assert!(split
            .packet
            .source_handles
            .iter()
            .all(|h| !old.source_handles.contains(h)));
        assert!(split.packet.issued_handles.is_superset(&old.issued_handles));
    }
}
#[test]
fn v4_view_reader_preserves_actual_saved_v3_tag_until_successful_generation() {
    let model = ocs_ifc::load_model(include_bytes!(
        "../../../tests/fixtures/ifc-xref/two-walls.ifc"
    ))
    .unwrap();
    let current = View::new(&model, 0, 1.2, 1.5)
        .unwrap()
        .tracked(ProjectionProfile::Current, "scope-A")
        .unwrap();
    let mut insert = document::entities::Insert::new("IFC", document::types::Vector3::ZERO);
    current.set_on_insert(&mut insert);
    let mut data = insert
        .common
        .extended_data
        .get_record("OPENAEC_IFC_XREF")
        .unwrap()
        .clone();
    assert_eq!(
        data.values[5],
        document::xdata::XDataValue::String("bim-drawing.downward-plan/4".into())
    );
    data.values[5] = document::xdata::XDataValue::String("bim-drawing.downward-plan/3".into());
    insert.common.extended_data.upsert_record(data.clone());
    let saved = View::from_insert(&insert).unwrap();
    assert_eq!(saved.profile, ProjectionProfile::Current);
    assert_eq!(saved.accepted_generation, Some(3));
    saved.set_on_insert(&mut insert);
    assert_eq!(
        insert.common.extended_data.get_record("OPENAEC_IFC_XREF"),
        Some(&data)
    );
}

#[test]
fn a_reference_saved_and_opened_again_stages_its_reload_on_the_document_alone() {
    let bytes = include_bytes!("../../../tests/fixtures/ifc-xref/two-walls.ifc").as_slice();
    let path = std::path::Path::new("house.ifc");
    let model = ocs_ifc::load_model(bytes).unwrap();
    let view = View::new(&model, 0, 1.2, 1.5)
        .unwrap()
        .tracked(ProjectionProfile::Current, "scope-A")
        .unwrap();
    let (_, first) = staging::initial(&model, path, &view).unwrap();
    let (mut doc, block, _) = host();
    let guard = transaction::ReloadGuard::capture(&doc, block).unwrap();
    transaction::commit_reload(&mut doc, block, &guard, &first.packet, |doc| {
        ensure_app(doc);
        for entity in doc.entities_mut() {
            if let document::EntityType::Insert(insert) = entity {
                if insert.block_name == "IFC-A" {
                    first.view.set_on_insert(insert);
                }
            }
        }
        Ok(())
    })
    .unwrap();

    let moved = std::str::from_utf8(bytes)
        .unwrap()
        .replace("(6.,0.,0.)", "(7.,0.,0.)");
    let input = bootstrap::FrozenIfcReloadInput::prepare(
        std::sync::Arc::new(moved.into_bytes()),
        "house.ifc",
    )
    .unwrap();
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (saved, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty());
        let (mut fresh, _) = format.read(&saved).unwrap();
        let block = fresh.block_records.get("IFC-A").unwrap().handle;
        let view = view_requests(&fresh).remove(&block).unwrap().unwrap();
        assert_eq!(view, first.view);
        let (source, next) = staging::prepare(&input, path, &view, &fresh, block).unwrap();
        assert_eq!(
            source.document.entities().count(),
            next.packet.view.lines.len()
        );
        assert_ne!(next.packet.source_digest, first.packet.source_digest);
        assert_eq!(
            next.packet.source_handles.iter().collect::<BTreeSet<_>>(),
            first.packet.source_handles.iter().collect::<BTreeSet<_>>()
        );
        let guard = next.guard.as_ref().unwrap();
        transaction::commit_reload(&mut fresh, block, guard, &next.packet, |_| Ok(())).unwrap();
        assert_eq!(
            storage::read_snapshot(&fresh, block).unwrap().unwrap().source_digest,
            next.packet.source_digest
        );
        // The guard describes the state before this reload: it is used once.
        assert!(
            transaction::commit_reload(&mut fresh, block, guard, &next.packet, |_| Ok(())).is_err()
        );
    }
}
