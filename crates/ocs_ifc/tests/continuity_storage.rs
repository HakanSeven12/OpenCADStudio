//! Compile the actual document-only host storage source without ocs_io's UI/solid
//! dependency graph. Full host reload/history tests remain separate gates.
#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/storage.rs"]
mod storage;
#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/wire.rs"]
mod wire;

use bim_drawing::{compare::*, input::*, output::*};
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
                document::entities::Insert::new(name, document::types::Vector3::ZERO),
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

#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/reconcile.rs"]
mod reconcile;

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
fn staging_rejects_bad_snapshot_incomplete_results_and_collisions_without_mutating_previous() {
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
    let mut partial = old.view.clone();
    partial.completion = Completion::Partial;
    assert!(reconcile::stage_lines(&old, partial, &"cd".repeat(32), &BTreeSet::new()).is_err());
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

#[path = "../../ocs_io/src/io/xref/ifc_slice/continuity/anchors.rs"]
mod anchors;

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
        ProjectionProfile::ObjectScopedV3,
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
