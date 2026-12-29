use super::*;
use document::xdata::XDataValue;
use ocs_ifc::xref::VIEW_APP;

fn fixture_cases() -> Vec<(&'static str, Vec<u8>)> {
    let walls = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let fixture = |name| {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/ifc-xref")
                .join(name),
        )
        .unwrap()
    };
    vec![
        ("two-walls", walls.as_bytes().to_vec()),
        (
            "coincident-walls",
            walls.replace("(6.,0.,0.)", "(0.,0.,0.)").into_bytes(),
        ),
        ("wall-moved", fixture("wall-moved.ifc")),
        ("millimetre-walls", fixture("millimetre-walls.ifc")),
        ("placed-walls", fixture("placed-walls.ifc")),
        (
            "missing-globalid-bom",
            [
                vec![0xef, 0xbb, 0xbf],
                walls.replace("'0000000000000000000006'", "$").into_bytes(),
            ]
            .concat(),
        ),
        ("wall-with-opening", fixture("wall-with-opening.ifc")),
        (
            "missing-globalid",
            walls.replace("'0000000000000000000006'", "$").into_bytes(),
        ),
        (
            "duplicate-globalid",
            walls
                .replace("'0000000000000000000007'", "'0000000000000000000006'")
                .into_bytes(),
        ),
        (
            "bom",
            [vec![0xef, 0xbb, 0xbf], walls.as_bytes().to_vec()].concat(),
        ),
    ]
}
fn snapshot(doc: &Document) -> serde_json::Value {
    let mut lines: Vec<_> = doc.entities().map(|e| {
        let EntityType::Line(l) = e else { panic!("expected line") };
        let bits = |p: Vector3| [p.x,p.y,p.z].map(|v| format!("{:016x}", v.to_bits()));
        serde_json::json!({"handle":format!("{:X}",l.common.handle.value()), "layer":l.common.layer, "start_bits":bits(l.start),"end_bits":bits(l.end), "source_xdata": l.common.extended_data.get_record(ifc_plan::source::APPLICATION).unwrap().values.iter().map(|value| match value { XDataValue::String(value) => value.clone(), _ => panic!("expected string source XDATA") }).collect::<Vec<_>>()})
    }).collect();
    lines.sort_by_key(|l| l["handle"].as_str().unwrap().to_owned());
    serde_json::json!(lines)
}
fn legacy_view(model: &PlanModel) -> View {
    let mut view = View::new(model, 0, 1.2, 1.5).unwrap();
    view.profile = ProjectionProfile::OcsLegacyV1;
    view
}
#[test]
fn stored_versions_select_exact_profiles_and_unknown_versions_fail() {
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    for profile in [ProjectionProfile::OcsLegacyV1, ProjectionProfile::SharedV2] {
        let mut view = View::new(&model, 0, 1.2, 1.5).unwrap();
        view.profile = profile;
        let mut insert = document::entities::Insert::new("IFC", Vector3::ZERO);
        view.set_on_insert(&mut insert);
        let record = insert.common.extended_data.get_record(VIEW_APP).unwrap();
        assert_eq!(
            record.values.len(),
            if profile == ProjectionProfile::OcsLegacyV1 {
                5
            } else {
                6
            }
        );
        assert_eq!(View::from_insert(&insert), Some(view));
        let mut record = record.clone();
        if profile == ProjectionProfile::SharedV2 {
            record.values[5] = XDataValue::String("bim-drawing.downward-plan/999".into());
        } else {
            record.values[0] = XDataValue::String("v999".into());
        }
        insert.common.extended_data.upsert_record(record);
        assert_eq!(View::from_insert(&insert), None);
    }
}
#[test]
fn legacy_geometry_and_all_xref_handles_match_original_ocs() {
    let golden: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/legacy-ocs-v1.json"
    )))
    .unwrap();
    assert_eq!(
        golden["source_commit"],
        "e766db75c4fe24d0e2e6505e24b0f0ac8a488a3d"
    );
    for (name, bytes) in fixture_cases() {
        let model = ifc_plan::load_model(&bytes).unwrap();
        let view = legacy_view(&model);
        let report = generate(&model, Path::new("building.ifc"), &view).unwrap();
        assert_eq!(
            snapshot(&report.document),
            golden["cases"][name],
            "legacy geometry/handles: {name}"
        );
    }
}
#[test]
fn xref_read_surfaces_retained_model_warnings() {
    let bytes = fixture_cases()
        .into_iter()
        .find(|(name, _)| *name == "duplicate-globalid")
        .unwrap()
        .1;
    let model = ifc_plan::load_model(&bytes).unwrap();
    assert!(model
        .preparation_warnings
        .iter()
        .any(|w| w.contains("ifc.ambiguous_identity")));
    let view = View::new(&model, 0, 1.2, 1.5).unwrap();
    let read = from_model(&model, Path::new("building.ifc"), &view).unwrap();
    let outcome = read.outcome.unwrap().unwrap();
    assert!(
        outcome
            .document
            .notifications
            .iter()
            .any(|n| n.to_string().contains("ifc.ambiguous_identity")),
        "successful XREF read must carry warnings to the host diagnostics"
    );
}

#[test]
fn hidden_duplicate_globalid_is_not_a_persistent_shared_xref_key() {
    let text = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
        .unwrap()
        .replace("'0000000000000000000007'", "'0000000000000000000006'")
        .replace("(6.,0.,0.)", "(6.,0.,100.)");
    let model = ifc_plan::load_model(text.as_bytes()).unwrap();
    let view = View::new(&model, 0, 1.2, 1.5).unwrap();
    let outcome = generate(&model, Path::new("building.ifc"), &view).unwrap();
    let lines: Vec<_> = outcome.document.entities().collect();
    assert!(!lines.is_empty());
    assert!(
        lines.iter().all(|l| l.common().handle.value() >> 52 == 2),
        "ambiguity is a model property even if the second object is outside this view"
    );
}

fn host_with_view(views: &[View]) -> (Document, Handle) {
    let mut doc = Document::new();
    let mut block = document::tables::BlockRecord::new("IFC");
    block.handle = doc.allocate_handle();
    let handle = block.handle;
    block.flags.is_xref = true;
    block.xref_path = "building.ifc".into();
    doc.block_records.add(block).unwrap();
    for view in views {
        let mut insert = document::entities::Insert::new("IFC", Vector3::ZERO);
        view.set_on_insert(&mut insert);
        doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
    }
    (doc, handle)
}
#[test]
fn conflicting_insert_profiles_never_select_a_last_writer() {
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let new = View::new(&model, 0, 1.2, 1.5).unwrap();
    let old = legacy_view(&model);
    for views_in_order in [[new.clone(), old.clone()], [old.clone(), new.clone()]] {
        let (doc, block) = host_with_view(&views_in_order);
        assert!(
            !views(&doc).contains_key(&block),
            "conflicting persisted profiles must be rejected, never depend on insertion order"
        );
    }
}
#[test]
fn unsupported_profile_cannot_load_a_renamed_dxf_as_an_ifc_slice() {
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let mut view = View::new(&model, 0, 1.2, 1.5).unwrap();
    view.profile = ProjectionProfile::SharedV2;
    let (mut doc, block) = host_with_view(&[view]);
    let insert = doc
        .entities()
        .find_map(|e| {
            if matches!(e, EntityType::Insert(_)) {
                Some(e.common().handle)
            } else {
                None
            }
        })
        .unwrap();
    let EntityType::Insert(insert) = doc.get_entity_mut(insert).unwrap() else {
        unreachable!()
    };
    let mut record = insert
        .common
        .extended_data
        .get_record(VIEW_APP)
        .unwrap()
        .clone();
    record.values[5] = XDataValue::String("bim-drawing.downward-plan/999".into());
    insert.common.extended_data.upsert_record(record);
    let dir = tempfile::tempdir().unwrap();
    let mut drawing = Document::new();
    drawing
        .add_entity(EntityType::Line(document::entities::Line::from_points(
            Vector3::ZERO,
            Vector3::new(1., 1., 0.),
        )))
        .unwrap();
    std::fs::write(
        dir.path().join("building.ifc"),
        crate::io::save_to_bytes(&drawing, "dxf", drawing.version).unwrap(),
    )
    .unwrap();
    let result =
        super::super::resolve_xrefs_for_keys(&mut doc, dir.path(), &[block].into_iter().collect());
    assert_eq!(result.len(), 1);
    assert_eq!(
        result[0].status,
        XrefStatus::Failed,
        "unknown IFC profile must not fall through to a permissive CAD reader"
    );
    assert!(result[0]
        .diagnostics
        .iter()
        .any(|d| d.contains("profile") || d.contains("metadata")));
}
#[test]
fn xref_read_surfaces_projection_identity_warnings() {
    let bytes = fixture_cases()
        .into_iter()
        .find(|(name, _)| *name == "missing-globalid")
        .unwrap()
        .1;
    let model = ifc_plan::load_model(&bytes).unwrap();
    let view = View::new(&model, 0, 1.2, 1.5).unwrap();
    let read = from_model(&model, Path::new("building.ifc"), &view).unwrap();
    assert!(
        read.outcome
            .unwrap()
            .unwrap()
            .document
            .notifications
            .iter()
            .any(|n| n.to_string().contains("identity.snapshot_local")),
        "projection warnings must reach XREF diagnostics"
    );
}

#[test]
fn xref_handles_do_not_transfer_between_source_wide_duplicate_objects() {
    let a = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
        .unwrap()
        .replace("'0000000000000000000007'", "'0000000000000000000006'")
        .replace("#33,#25", "#33,$");
    let b = a.replace("#30,#25", "#30,$").replace("#33,$", "#33,#25");
    for profile in [ProjectionProfile::SharedV2, ProjectionProfile::OcsLegacyV1] {
        let keys: Vec<std::collections::BTreeSet<_>> = [&a, &b]
            .iter()
            .map(|text| {
                let model = ifc_plan::load_model(text.as_bytes()).unwrap();
                let mut view = View::new(&model, 0, 1.2, 1.5).unwrap();
                view.profile = profile;
                let report = generate(&model, Path::new("building.ifc"), &view).unwrap();
                report
                    .document
                    .entities()
                    .map(|e| e.common().handle.value())
                    .collect()
            })
            .collect();
        assert!(!keys[0].is_empty());
        assert!(!keys[1].is_empty());
        assert!(keys[0].is_disjoint(&keys[1]),"invalid source IDs cannot silently transfer a dimension from wall40 to wall41: {profile:?}");
    }
}

#[test]
fn nested_ifc_is_rejected_explicitly_instead_of_read_as_disguised_cad() {
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let view = View::new(&model, 0, 1.2, 1.5).unwrap();
    let (parent, _) = host_with_view(&[view]);
    let dir = tempfile::tempdir().unwrap();
    let mut drawing = Document::new();
    drawing
        .add_entity(EntityType::Line(document::entities::Line::from_points(
            Vector3::ZERO,
            Vector3::new(1., 1., 0.),
        )))
        .unwrap();
    std::fs::write(
        dir.path().join("building.ifc"),
        crate::io::save_to_bytes(&drawing, "dxf", drawing.version).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("parent.dxf"),
        crate::io::save_to_bytes(&parent, "dxf", parent.version).unwrap(),
    )
    .unwrap();
    let mut host = Document::new();
    let mut block = document::tables::BlockRecord::new("PARENT");
    block.handle = host.allocate_handle();
    let handle = block.handle;
    block.flags.is_xref = true;
    block.xref_path = "parent.dxf".into();
    host.block_records.add(block).unwrap();
    host.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "PARENT",
        Vector3::ZERO,
    ))))
    .unwrap();
    let result = super::super::resolve_xrefs_for_keys(
        &mut host,
        dir.path(),
        &[handle].into_iter().collect(),
    );
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].status, XrefStatus::Failed);
    assert!(
        result[0]
            .diagnostics
            .iter()
            .any(|d| d.contains("Nested IFC")),
        "unsupported nested views must never reach the ordinary CAD parser: {:?}",
        result[0].diagnostics
    );
}
