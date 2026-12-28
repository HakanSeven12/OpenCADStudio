use super::continuity::storage;
use super::*;
use crate::io::xref as host;
use document::{
    objects::{AssocDimensionAssociation, AssocDimensionReference, AssociativeObject},
    Format,
};

#[test]
#[ignore = "requires local SampleHouse and Beatrix IFC revision fixtures"]
fn ifc_desktop_samplehouse_beatrix() {
    use bim_drawing::output::{Identity, ProjectionRole};
    use serde_json::Value;

    let manifest = std::env::var_os("OCS_IFC_DESKTOP_INPUTS").expect("desktop input manifest");
    let output = std::path::PathBuf::from(
        std::env::var_os("OCS_IFC_DESKTOP_FIXTURES").expect("desktop fixture destination"),
    );
    let inputs: Vec<Value> = serde_json::from_slice(&std::fs::read(manifest).unwrap()).unwrap();
    let coordinates = |v: &Value| {
        Vector3::new(
            v[0].as_f64().unwrap() * 1000.,
            v[1].as_f64().unwrap() * 1000.,
            0.,
        )
    };
    for case in inputs {
        let name = case["name"].as_str().unwrap();
        let initial = std::fs::read(case["original"].as_str().unwrap()).unwrap();
        let working = tempfile::tempdir().unwrap();
        let path = working.path().join("building.ifc");
        std::fs::write(&path, &initial).unwrap();
        let model = ifc_plan::load_model_for_xref(&initial, "building.ifc").unwrap();
        let storey = model
            .storeys
            .iter()
            .position(|s| {
                if let Some(name) = case["storey"].as_str() {
                    name == s.name
                } else {
                    (s.elevation - case["floor"].as_f64().unwrap()).abs() < 0.0001
                }
            })
            .unwrap_or_else(|| panic!("{name}: {:?}", model.storeys));
        let (mut doc, block, insert) = attached_model(&path, &model, storey, true, 0);
        let baseline = storage::read_snapshot(&doc, block).unwrap().unwrap();
        let copies: std::collections::HashMap<_, _> = source_keys(&doc, block)
            .unwrap()
            .into_iter()
            .map(|(copy, source)| (source, copy))
            .collect();
        let choose = |p: &Value| {
            let at = coordinates(&p["before"]);
            let toward = coordinates(&p["other"]) - at;
            let owner = p["object"].as_str().unwrap();
            let role = if p["role"] == "cut" {
                ProjectionRole::Cut
            } else {
                ProjectionRole::Projected
            };
            baseline.view.lines.iter().enumerate().find_map(|(i, line)| {
                if line.role != role || line.eligibility != bim_drawing::compare::LineEligibility::Eligible
                    || !line.contributors.iter().all(|c| {
                        matches!(&c.object.identity, Identity::Persistent(p) if p.value == owner)
                    })
                {
                    return None;
                }
                (0..2).find(|&j| {
                    let [x, y] = line.ends_metres[j];
                    let [ex, ey] = line.ends_metres[1 - j];
                    let (dx, dy) = (ex - x, ey - y);
                    (x * 1000. - at.x).hypot(y * 1000. - at.y) < 0.005
                        && dx*toward.x + dy*toward.y > 0.
                        && (dx*toward.y - dy*toward.x).abs() <= 1e-4 * dx.hypot(dy) * toward.x.hypot(toward.y)
                }).map(|j| {
                    let [x, y] = line.ends_metres[j];
                    (copies[&baseline.source_handles[i]], j as i32, Vector3::new(x*1000., y*1000., 0.))
                })
            })
        };
        let (dimension, first, second) = case["dimensions"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|d| Some((d, choose(&d["points"][0])?, choose(&d["points"][1])?)))
            .unwrap_or_else(|| panic!("{name}: no core-verified pair in the CAD projection"));
        let assoc = association(&mut doc, insert, first.0, first.2);
        let ObjectType::Associative(o) = doc.objects.get_mut(&assoc).unwrap() else {
            panic!()
        };
        let AssociativeData::DimensionAssociation(a) = &mut o.data else {
            panic!()
        };
        let dimension_handle = a.dimension;
        a.references[0][0].main_gs_marker = first.1;
        a.references[1] = vec![AssocDimensionReference {
            xrefs: vec![insert, second.0],
            main_gs_marker: second.1,
            osnap_point: second.2,
            ..a.references[0][0].clone()
        }];
        a.associativity = 3;
        let EntityType::Dimension(dim) = doc.get_entity_mut(dimension_handle).unwrap() else {
            panic!()
        };
        let document::entities::Dimension::Linear(dim) = dim.as_mut() else {
            panic!()
        };
        dim.second_point = second.2;
        dim.definition_point = Vector3::new(first.2.x, first.2.y.max(second.2.y) + 400., 0.);
        if let Some(style) = doc.dim_styles.get_mut("Standard") {
            style.dimtxt = 160.;
            style.dimasz = 100.;
            style.dimexe = 60.;
            style.dimexo = 55.;
            style.dimgap = 45.;
            style.dimscale = 1.;
        }
        host::strip_resolved_xref_content(&mut doc);
        doc.block_records.get_mut("IFC").unwrap().xref_path = "building.ifc".into();
        let (before, _) = document::Dwg.write(&doc).unwrap();
        let (mut doc, _) = document::Dwg.read(&before).unwrap();
        let infos = host::resolve_xrefs(&mut doc, working.path());
        assert_eq!(infos[0].status, XrefStatus::Loaded, "{name}: {infos:?}");
        let block = doc.block_records.get("IFC").unwrap().handle;
        assert!(
            super::unresolved_dimensions(&doc, Some(block)).is_empty(),
            "{name}: reopen"
        );
        std::fs::copy(case["revision"].as_str().unwrap(), &path).unwrap();
        let (infos, upgrades) = reload(&mut doc, &path, block);
        assert!(upgrades.is_empty());
        assert_eq!(infos[0].status, XrefStatus::Loaded, "{name}: {infos:?}");
        let ObjectType::Associative(o) = doc.objects.get(&assoc).unwrap() else {
            panic!()
        };
        let AssociativeData::DimensionAssociation(a) = &o.data else {
            panic!()
        };
        for j in 0..2 {
            let r = &a.references[j][0];
            assert!(
                r.xref_paths.is_empty(),
                "{name}: anchor {j} stayed unresolved"
            );
            let EntityType::Line(line) = doc.get_entity(*r.xrefs.last().unwrap()).unwrap() else {
                panic!()
            };
            let ends = [line.start, line.end].map(|p| [p.x / 1000., p.y / 1000.]);
            let (_, actual) = continuity::anchors::point_query(r, ends).unwrap();
            let expected = coordinates(&dimension["points"][j]["after"]);
            assert!(
                (actual[0] * 1000. - expected.x).hypot(actual[1] * 1000. - expected.y) < 0.01,
                "{name} {}: {actual:?} vs {expected:?}",
                dimension["id"]
            );
        }
        let folder = output.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Start.dwg"), before).unwrap();
        std::fs::write(folder.join("building.ifc"), initial).unwrap();
        std::fs::copy(
            case["revision"].as_str().unwrap(),
            folder.join("revision.ifc"),
        )
        .unwrap();
        std::fs::write(
            folder.join("anchors.json"),
            serde_json::to_vec_pretty(dimension).unwrap(),
        )
        .unwrap();
        println!("{name}: verified {} in DWG and XRELOAD", dimension["id"]);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ifc_unchanged_reload_requires_the_accepted_recipe_source_snapshot_and_copies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, true);
    let mut cache = continuity::reuse::ReloadCache::default();
    let (infos, _) = reload(&mut doc, &path, block);
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert!(infos[0].ifc_receipt.is_some());
    cache.remember(&doc, &infos);
    assert!(cache.unchanged(&doc, dir.path()).contains(&block));

    let mut changed_request = doc.clone();
    let mut view = view_requests(&doc).remove(&block).unwrap().unwrap();
    view.cut += 0.1;
    let EntityType::Insert(entity) = changed_request.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    view.set_on_insert(entity);
    assert!(cache.unchanged(&changed_request, dir.path()).is_empty());

    let mut edited = doc.clone();
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = edited.get_entity_mut(copy).unwrap() else {
        panic!()
    };
    line.end.x += 1.;
    assert!(cache.unchanged(&edited, dir.path()).is_empty());

    let mut missing_copy = doc.clone();
    missing_copy.remove_entity(copy);
    assert!(cache.unchanged(&missing_copy, dir.path()).is_empty());

    let mut unloaded = doc.clone();
    unloaded
        .block_records
        .get_mut("IFC")
        .unwrap()
        .flags
        .is_xref_unloaded = true;
    assert!(cache.unchanged(&unloaded, dir.path()).is_empty());

    let mut no_snapshot = doc.clone();
    storage::remove_snapshot(&mut no_snapshot, block).unwrap();
    assert!(cache.unchanged(&no_snapshot, dir.path()).is_empty());

    std::fs::write(&path, b"changed").unwrap();
    assert!(cache.unchanged(&doc, dir.path()).is_empty());
    std::fs::remove_file(&path).unwrap();
    assert!(cache.unchanged(&doc, dir.path()).is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ifc_restore_only_reuses_the_exact_saved_generation_and_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, true);
    let saved = storage::read_snapshot(&doc, block).unwrap().unwrap();
    let lines = |d: &Document| {
        let mut lines: Vec<_> = d
            .entities()
            .filter_map(|entity| {
                let EntityType::Line(line) = entity else {
                    return None;
                };
                (line.common.owner_handle == block).then(|| {
                    format!(
                        "{:?} {:?} {:?} {:?}",
                        line.start, line.end, line.common.layer, line.common.extended_data
                    )
                })
            })
            .collect();
        lines.sort();
        lines
    };
    let expected = lines(&doc);
    assert!(!expected.is_empty());
    host::strip_resolved_xref_content(&mut doc);
    let (bytes, _) = document::Dwg.write(&doc).unwrap();
    let (mut reopened, _) = document::Dwg.read(&bytes).unwrap();
    let mut view = view_requests(&reopened).remove(&block).unwrap().unwrap();
    let batch = ReadBatch::default();
    assert!(batch.preview(&reopened).is_some());
    let read = batch.read_for_host("building.ifc", dir.path(), &view, &reopened, block, false);
    assert!(read.ifc_reload.as_ref().is_some_and(|p| p.restore_only));
    let restore = continuity::runtime::restore_saved;
    assert!(restore(b"changed", &path, &view, &reopened, block, None).is_none());
    view.cut += 0.1;
    assert!(restore(
        ifc_plan::TWO_WALLS_FIXTURE,
        &path,
        &view,
        &reopened,
        block,
        None
    )
    .is_none());
    host::resolve_xrefs(&mut reopened, dir.path());
    assert_eq!(lines(&reopened), expected);
    let after = storage::read_snapshot(&reopened, block).unwrap().unwrap();
    assert_eq!(after.view.result_id, saved.view.result_id);
    assert_eq!(after.source_handles, saved.source_handles);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ifc_saved_open_preview_uses_the_dwg_snapshot_without_the_ifc_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unavailable.ifc");
    let (mut doc, block, _) = attached(&path, true);
    let saved = storage::read_snapshot(&doc, block).unwrap().unwrap();
    host::strip_resolved_xref_content(&mut doc);
    let (bytes, _) = document::Dwg.write(&doc).unwrap();
    let (mut reopened, _) = document::Dwg.read(&bytes).unwrap();
    let preview = saved_open_preview(&reopened).unwrap();
    assert_eq!(preview.len(), saved.view.lines.len());
    assert!(preview
        .iter()
        .flatten()
        .flatten()
        .all(|coordinate| (0. ..=1.).contains(coordinate)));
    reopened
        .block_records
        .get_mut("IFC")
        .unwrap()
        .flags
        .is_xref_unloaded = true;
    assert!(saved_open_preview(&reopened).is_none());
}

#[test]
fn ifc_site_uses_actual_role_on_new_plans_and_preserves_old_xref_layers() {
    use ocs_ifc::layers::LayerMode;
    let text = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap()
        .replace("#10,(#11)", "#10,(#40)")
        .replace("#40=IFCWALL('0000000000000000000006',$,'Fixed wall',$,$,#30,#25,$,.STANDARD.);",
            "#40=IFCSITE('0000000000000000000006',$,'Site',$,$,#30,#25,$,.ELEMENT.,$,$,$,$,$);")
        .replace("(#40,#41),#12", "(#41),#12")
        .replace("#42=IFCREL", "#43=IFCRELAGGREGATES('0000000000000000000009',$,$,$,#40,(#11));\n#42=IFCREL");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("site.ifc");
    std::fs::write(&path, &text).unwrap();
    let model = ifc_plan::load_model_for_xref(text.as_bytes(), "site.ifc").unwrap();
    assert!(model.object_layers().iter().any(|name| name == "IFC-SITE"));
    for (cut, role) in [(1.2, "IFC-CUT"), (4., "IFC-PROJECTION")] {
        let plan = ifc_plan::cad_plan(&model, "site.ifc", cut, 5.).unwrap();
        assert!(plan.entities.iter().any(|e| {
            ifc_plan::source::read(e.common()).unwrap().elements.iter()
                .any(|element| element.ifc_type == "IFCSITE") && e.common().layer == role
        }));
        for (mode, expected) in [
            (LayerMode::Standard, role),
            (LayerMode::LegacyStandard, "IFC-TERRAIN"),
            (LayerMode::Object, "IFC-SITE"),
        ] {
            let mut view = tracked_view(&model, 0, cut, 5.).unwrap();
            view.layers = mode;
            let ready = prepare_attachment(&model, &path, &view).unwrap();
            let (mut original, _, _) = attached_read(&path, &ready.view, ready.read, 0);
            host::strip_resolved_xref_content(&mut original);
            for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
                let (saved, loss) = format.write(&original).unwrap();
                assert!(loss.is_empty(), "{loss:?}");
                let (mut fresh, _) = format.read(&saved).unwrap();
                let infos = host::resolve_xrefs(&mut fresh, dir.path());
                assert_eq!(infos[0].status, XrefStatus::Loaded, "{:?}", infos[0].diagnostics);
                assert_eq!(view_requests(&fresh).values().next().unwrap().as_ref().unwrap().layers, mode);
                assert_eq!(fresh.layers.contains("IFC|IFC-TERRAIN"), mode == LayerMode::LegacyStandard);
                assert!(fresh.entities().any(|e| matches!(e, EntityType::Line(line)
                    if line.start.x < 1000. && line.common.layer == format!("IFC|{expected}"))),
                    "{mode:?} at {cut} m");
            }
        }
    }
}

fn attached(path: &Path, tracked: bool) -> (Document, Handle, Handle) {
    attached_with_floor(path, tracked, 0)
}
fn attached_with_floor(path: &Path, tracked: bool, floor: u64) -> (Document, Handle, Handle) {
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    attached_model(path, &model, 0, tracked, floor)
}

fn attached_model(
    path: &Path,
    model: &ifc_plan::PlanModel,
    storey: usize,
    tracked: bool,
    floor: u64,
) -> (Document, Handle, Handle) {
    let view = if tracked {
        tracked_view(model, storey, 1.2, 1.5).unwrap()
    } else {
        View::new(model, storey, 1.2, 1.5).unwrap()
    };
    attached_read(path, &view, from_model(model, path, &view).unwrap(), floor)
}

fn attached_read(
    path: &Path,
    view: &View,
    read: XrefRead,
    floor: u64,
) -> (Document, Handle, Handle) {
    let mut doc = Document::new();
    if floor != 0 {
        // Keep this test's deliberate global-map collision between its TWO
        // documents, away from other tests' normal low handle namespaces.
        let mut reservation =
            document::entities::Line::from_points(Vector3::ZERO, Vector3::new(1., 0., 0.));
        reservation.common.handle = Handle::new(floor);
        let h = doc.add_entity(EntityType::Line(reservation)).unwrap();
        doc.remove_entity(h);
        doc.block_records
            .get_mut("*Model_Space")
            .unwrap()
            .entity_handles
            .retain(|v| *v != h);
    }
    let mut b = document::tables::BlockRecord::new("IFC");
    b.handle = doc.allocate_handle();
    b.flags.is_xref = true;
    b.xref_path = path.to_string_lossy().into();
    let block = b.handle;
    doc.block_records.add(b).unwrap();
    host::ensure_block_entities(&mut doc, "IFC");
    let mut insert = document::entities::Insert::new("IFC", Vector3::ZERO);
    view.set_on_insert(&mut insert);
    let insert = doc.add_entity(EntityType::Insert(insert)).unwrap();
    let mut infos = vec![];
    host::merge_xref_reads(
        &mut doc,
        vec![("IFC".into(), path.to_string_lossy().into(), block, read)],
        &mut infos,
        None,
    );
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    (doc, block, insert)
}
fn reload(
    doc: &mut Document,
    path: &Path,
    block: Handle,
) -> (Vec<XrefInfo>, Vec<continuity::runtime::PendingUpgrade>) {
    host::resolve_xrefs_for_keys_with_ifc_upgrades(
        doc,
        path.parent().unwrap(),
        &[block].into_iter().collect(),
        None,
    )
}
fn association(doc: &mut Document, insert: Handle, copy: Handle, point: Vector3) -> Handle {
    let mut dim =
        document::entities::DimensionLinear::horizontal(point, point + Vector3::new(100., 0., 0.));
    dim.definition_point = point + Vector3::new(0., 100., 0.);
    let dimension = doc
        .add_entity(EntityType::Dimension(Box::new(
            document::entities::Dimension::Linear(dim),
        )))
        .unwrap();
    let h = doc.allocate_handle();
    let mut a = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
    a.handle = h;
    a.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
        dimension,
        associativity: 1,
        references: [
            vec![AssocDimensionReference {
                class_name: "AcDbOsnapPointRef".into(),
                osnap_type: 1,
                xrefs: vec![insert, copy],
                main_subent_type: 1,
                main_gs_marker: 0,
                osnap_distance: 0.,
                osnap_point: point,
                ..Default::default()
            }],
            vec![],
            vec![],
            vec![],
        ],
        ..Default::default()
    });
    doc.objects.insert(h, ObjectType::Associative(a));
    h
}
fn reference(doc: &Document, h: Handle) -> &AssocDimensionReference {
    let ObjectType::Associative(a) = doc.objects.get(&h).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &a.data else {
        panic!()
    };
    &a.references[0][0]
}

#[test]
fn tracked_ifc_reload_survives_fresh_dwg_dxf_and_unrelated_ifc_additions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (doc, block, insert) = attached(&path, true);
    let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(packet.view.context.generation.semantics.revision, "4");
    let mut doc = doc;
    let (copy, key) = source_keys(&doc, block)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    let text=std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap().replace("(#40,#41),#12","(#40,#41,#43),#12")
        .replace("#42=IFCRELCONTAINED", "#34=IFCCARTESIANPOINT((12.,0.,0.));\n#35=IFCAXIS2PLACEMENT3D(#34,#2,#3);\n#36=IFCLOCALPLACEMENT(#5,#35);\n#43=IFCWALL('0000000000000000000009',$,'New wall',$,$,#36,#25,$,.STANDARD.);\n#42=IFCRELCONTAINED");
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let mut saved = doc.clone();
        host::strip_resolved_xref_content(&mut saved);
        let (bytes, loss) = format.write(&saved).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let (mut fresh, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        std::fs::write(&path, &text).unwrap();
        let (infos, upgrades) = reload(&mut fresh, &path, block);
        assert!(upgrades.is_empty());
        assert_eq!(
            infos[0].status,
            XrefStatus::Loaded,
            "{:?}",
            infos[0].diagnostics
        );
        let new = storage::read_snapshot(&fresh, block).unwrap().unwrap();
        assert!(new.source_handles.contains(&key));
        assert!(new.source_handles.len() > packet.source_handles.len());
        assert!(reference(&fresh, assoc).xref_paths.is_empty());
        let current = source_keys(&fresh, block).unwrap();
        assert_eq!(current[reference(&fresh, assoc).xrefs.last().unwrap()], key);
    }
}

#[test]
fn v2_overview_review_cancel_apply_and_later_reload_never_reassign_unproven_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let (copy, key) = source_keys(&doc, block)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let assoc = association(&mut doc, insert, copy, Vector3::new(1e8, 1e8, 0.));
    let before = doc.clone();
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert_eq!(infos[0].status, XrefStatus::Failed);
    assert!(upgrades.is_empty());
    assert_eq!(doc, before);
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    assert_eq!(doc, before);
    drop(review); // Cancelling inspection saves neither a choice nor geometry.
    assert_eq!(doc, before);
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    let pending = review.current.unwrap();
    assert_eq!(pending.summary.unresolved_references, 1);
    pending.accept(&mut doc).unwrap();
    let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert!(!packet.source_handles.contains(&key));
    assert!(packet.issued_handles.contains(&key.value()));
    assert_eq!(
        reference(&doc, assoc).xref_paths,
        vec![format!("{:X}", key.value())]
    );
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    assert_eq!(unresolved(&doc, None, Some(block)), 1);
    assert_eq!(
        reference(&doc, assoc).xref_paths,
        vec![format!("{:X}", key.value())]
    );
}

#[test]
fn v2_reversed_historical_endpoints_are_recovered_only_from_the_saved_snap_point() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let (copy, key) = source_keys(&doc, block)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let EntityType::Line(line) = doc.get_entity_mut(copy).unwrap() else {
        panic!()
    };
    std::mem::swap(&mut line.start, &mut line.end);
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    super::method_review::prepare(&doc, block, dir.path())
        .unwrap()
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .unwrap();
    let r = reference(&doc, assoc);
    assert!(r.xref_paths.is_empty());
    let EntityType::Line(line) = doc.get_entity(*r.xrefs.last().unwrap()).unwrap() else {
        panic!()
    };
    assert_eq!(
        source_keys(&doc, block).unwrap()[r.xrefs.last().unwrap()],
        key
    );
    assert_eq!(
        if r.main_gs_marker == 0 {
            line.start
        } else {
            line.end
        },
        point
    );
}

#[test]
fn missing_tracked_packet_and_projection_failure_leave_accepted_ifc_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, true);
    std::fs::write(&path, "bad IFC").unwrap();
    let before = doc.clone();
    assert_eq!(
        reload(&mut doc, &path, block).0[0].status,
        XrefStatus::Failed
    );
    assert_eq!(doc, before);
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    storage::remove_snapshot(&mut doc, block).unwrap();
    let before = doc.clone();
    assert_eq!(
        reload(&mut doc, &path, block).0[0].status,
        XrefStatus::Failed
    );
    assert_eq!(doc, before);
}

#[test]
fn tracked_ifc_does_not_overwrite_manually_changed_body_or_clear_invalid_chains() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, true);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity_mut(copy).unwrap() else {
        panic!()
    };
    let original = line.start;
    line.start.x += 10.;
    let before = doc.clone();
    assert_eq!(
        reload(&mut doc, &path, block).0[0].status,
        XrefStatus::Failed
    );
    assert_eq!(doc, before);
    let EntityType::Line(line) = doc.get_entity_mut(copy).unwrap() else {
        panic!()
    };
    line.start = original;
    let h = association(&mut doc, insert, copy, original);
    let ObjectType::Associative(a) = doc.objects.get_mut(&h).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].xrefs.insert(0, Handle::new(u64::MAX));
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    assert!(!reference(&doc, h).xref_paths.is_empty());
    assert_eq!(unresolved(&doc, None, Some(block)), 1);
}

#[test]
fn explicit_v2_reload_keeps_legacy_nearest_references_and_cannot_downgrade_current() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = (line.start + line.end) * 0.5;
    let h = association(&mut doc, insert, copy, point);
    let ObjectType::Associative(a) = doc.objects.get_mut(&h).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].osnap_type = 10;
    a.references[0][0].osnap_distance = 0.5;
    let before = doc.clone();
    let blocked = reload_v2(&mut doc, dir.path());
    assert_eq!(blocked[0].status, XrefStatus::Failed);
    assert_eq!(
        doc, before,
        "legacy alias cannot bypass the overview choice"
    );
    super::method_review::prepare(&doc, block, dir.path())
        .unwrap()
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Legacy)
        .unwrap();
    let infos = reload_v2(&mut doc, dir.path());
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    assert!(reference(&doc, h).xref_paths.is_empty());
    assert!(storage::read_snapshot(&doc, block).unwrap().is_none());
    let (mut tracked, _, _) = attached(&path, true);
    let before = tracked.clone();
    assert!(reload_v2(&mut tracked, dir.path()).is_empty());
    assert_eq!(tracked, before);
}

#[test]
fn tracked_unload_keeps_source_paths_across_reload_and_fresh_dwg_dxf() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut original, block, insert) = attached(&path, true);
    let (copy, key) = source_keys(&original, block)
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let EntityType::Line(line) = original.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let end = association(&mut original, insert, copy, point);
    let near = association(&mut original, insert, copy, point);
    let ObjectType::Associative(a) = original.objects.get_mut(&near).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].osnap_type = 10;
    // A second placed occurrence shares the source snapshot, not its host path.
    let mut placed = match original.get_entity(insert).unwrap() {
        EntityType::Insert(i) => i.clone(),
        _ => panic!(),
    };
    placed.common.handle = Handle::NULL;
    placed.insert_point.x += 5000.;
    let second = original.add_entity(EntityType::Insert(placed)).unwrap();
    let second_end = association(
        &mut original,
        second,
        copy,
        point + Vector3::new(5000., 0., 0.),
    );
    let packet = storage::read_snapshot(&original, block).unwrap().unwrap();
    host::unload_reference(&mut original, block.value()).unwrap();
    for h in [end, near, second_end] {
        assert_eq!(
            reference(&original, h).xref_paths,
            vec![format!("{:X}", key.value())],
            "unload must store source keys before discarding host copies"
        );
    }
    assert_eq!(
        storage::read_snapshot(&original, block)
            .unwrap()
            .unwrap()
            .source_handles,
        packet.source_handles
    );
    for format in [
        None,
        Some(&document::Dwg as &dyn Format),
        Some(&document::Dxf as &dyn Format),
    ] {
        let mut doc = if let Some(format) = format {
            let (bytes, loss) = format.write(&original).unwrap();
            assert!(loss.is_empty(), "{loss:?}");
            let (doc, loss) = format.read(&bytes).unwrap();
            assert!(loss.is_empty(), "{loss:?}");
            doc
        } else {
            original.clone()
        };
        let (infos, upgrades) = reload(&mut doc, &path, block);
        assert!(upgrades.is_empty());
        assert_eq!(
            infos[0].status,
            XrefStatus::Loaded,
            "{:?}",
            infos[0].diagnostics
        );
        for h in [end, second_end] {
            assert!(reference(&doc, h).xref_paths.is_empty());
            assert_eq!(
                source_keys(&doc, block).unwrap()[reference(&doc, h).xrefs.last().unwrap()],
                key
            );
        }
        assert_eq!(reference(&doc, second_end).xrefs[0], second);
        assert!(!reference(&doc, near).xref_paths.is_empty());
        assert_eq!(unresolved(&doc, None, Some(block)), 1);
    }
}

#[test]
fn accepted_upgrade_records_removed_changed_and_added_live_entities_for_undo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    association(&mut doc, insert, copy, Vector3::new(1e8, 1e8, 0.));
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    let pending = review.current.unwrap();
    let before = doc.clone();
    let recorder = doc.begin_entity_change_recording();
    pending.accept(&mut doc).unwrap();
    doc.end_entity_change_recording();
    let recorded: std::collections::HashMap<_, _> =
        recorder.take_before_images().into_iter().collect();
    for entity in before.entities() {
        let h = entity.common().handle;
        if doc.get_entity(h) != Some(entity) {
            assert_eq!(
                recorded.get(&h).and_then(|v| v.as_deref()),
                Some(entity),
                "missing old entity {h:?}"
            );
        }
    }
    for entity in doc.entities() {
        let h = entity.common().handle;
        if before.get_entity(h).is_none() {
            assert!(
                matches!(recorded.get(&h), Some(None)),
                "new entity {h:?} must have recorded absence"
            );
        }
    }
}

#[test]
fn parent_insert_move_invalidates_upgrade_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let mut parent = document::tables::BlockRecord::new("PARENT");
    parent.handle = doc.allocate_handle();
    let owner = parent.handle;
    parent.entity_handles.push(insert);
    doc.block_records.add(parent).unwrap();
    doc.block_records
        .get_mut("*Model_Space")
        .unwrap()
        .entity_handles
        .retain(|h| *h != insert);
    doc.get_entity_mut(insert)
        .unwrap()
        .common_mut()
        .owner_handle = owner;
    let parent = doc
        .add_entity(EntityType::Insert(document::entities::Insert::new(
            "PARENT",
            Vector3::ZERO,
        )))
        .unwrap();
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let end = association(&mut doc, insert, copy, point);
    let ObjectType::Associative(a) = doc.objects.get_mut(&end).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].xrefs.insert(0, parent);
    let other = association(&mut doc, insert, copy, point);
    let ObjectType::Associative(a) = doc.objects.get_mut(&other).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].osnap_type = 10;
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    let pending = review.current.unwrap();
    let EntityType::Insert(p) = doc.get_entity_mut(parent).unwrap() else {
        panic!()
    };
    p.insert_point.x += 100.;
    let before = doc.clone();
    assert!(
        pending.accept(&mut doc).is_err(),
        "ancestor movement must invalidate the reviewed attachment decisions"
    );
    assert_eq!(doc, before);
}

#[test]
fn ordinary_saved_v2_open_keeps_legacy_geometry_and_nearest_links() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut original, block, insert) = attached(&path, false);
    ensure_app(&mut original);
    let copy = *source_keys(&original, block)
        .unwrap()
        .keys()
        .next()
        .unwrap();
    let EntityType::Line(l) = original.get_entity(copy).unwrap() else {
        panic!()
    };
    let p = (l.start + l.end) * 0.5;
    let near = association(&mut original, insert, copy, p);
    let ObjectType::Associative(a) = original.objects.get_mut(&near).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].osnap_type = 10;
    a.references[0][0].osnap_distance = 0.5;
    host::strip_resolved_xref_content(&mut original);
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&original).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let (mut doc, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let infos = host::resolve_xrefs(&mut doc, dir.path());
        assert_eq!(
            infos[0].status,
            XrefStatus::Loaded,
            "{:?}",
            infos[0].diagnostics
        );
        assert!(reference(&doc, near).xref_paths.is_empty());
        assert!(storage::read_snapshot(&doc, block).unwrap().is_none());
        assert_eq!(views(&doc)[&block].profile, ProjectionProfile::SharedV2);
        assert!(!source_keys(&doc, block).unwrap().is_empty());
    }
}

#[test]
fn legacy_ifc_reload_preserves_another_documents_dwg_copy_map() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut ifc, block, insert) = attached_with_floor(&path, false, 0xF_0000_0000);
    let copy = *source_keys(&ifc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(l) = ifc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = l.start;
    let mut dwg = ifc.clone();
    dwg.block_records.get_mut("IFC").unwrap().xref_path = "reference.dwg".into();
    let dim = association(&mut dwg, insert, copy, point);
    let sentinel: rustc_hash::FxHashMap<_, _> = dwg
        .entities()
        .filter(|e| e.common().owner_handle == block)
        .enumerate()
        .map(|(i, e)| (Handle::new(0x123456 + i as u64), e.common().handle))
        .collect();
    assert!(host::matches_block(&dwg, block, &sentinel));
    let source = *sentinel.iter().find(|(_, h)| **h == copy).unwrap().0;
    let old = host::merged_copies()
        .lock()
        .unwrap()
        .insert(block, sentinel);
    let mut control = dwg.clone();
    host::strip_resolved_xref_content(&mut control);
    assert_eq!(
        reference(&control, dim).xref_paths,
        vec![format!("{:X}", source.value())]
    );
    let review = super::method_review::prepare(&ifc, block, dir.path()).unwrap();
    review
        .apply(&mut ifc, dir.path(), super::reload_policy::Choice::Legacy)
        .unwrap();
    let infos = reload_v2(&mut ifc, dir.path());
    host::strip_resolved_xref_content(&mut dwg);
    let paths = reference(&dwg, dim).xref_paths.clone();
    let (saved, loss) = document::Dwg.write(&dwg).unwrap();
    assert!(loss.is_empty(), "{loss:?}");
    let (fresh, loss) = document::Dwg.read(&saved).unwrap();
    assert!(loss.is_empty(), "{loss:?}");
    let reopened_paths = reference(&fresh, dim).xref_paths.clone();
    {
        let mut map = host::merged_copies().lock().unwrap();
        if let Some(old) = old {
            map.insert(block, old);
        } else {
            map.remove(&block);
        }
    }
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert_eq!(
        paths,
        vec![format!("{:X}", source.value())],
        "IFC reload must not replace another host's DWG source map"
    );
    assert_eq!(
        reopened_paths, paths,
        "DWG save/reopen preserves that source path"
    );
}

#[test]
#[ignore = "explicit user-model warning qualification"]
fn warning_model_keeps_current_generation_and_roundtrips_with_its_actual_quality() {
    let path = std::env::var("BIM_DRAWING_SAMPLE_HOUSE_PATH").expect("explicit IFC path");
    let bytes = std::fs::read(path).unwrap();
    let model = ifc_plan::load_model_for_xref(&bytes, "building.ifc").unwrap();
    assert!(
        !model.preparation_warnings.is_empty(),
        "input must actually exercise source warnings"
    );
    let view = tracked_view(&model, 0, 1.2, 1.5).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("building.ifc");
    std::fs::write(&local, &bytes).unwrap();
    let ready = prepare_attachment(&model, &local, &view).unwrap();
    assert_eq!(ready.view.profile, ProjectionProfile::Current);
    assert!(ready.view.token.is_some());
    let pending = ready.read.ifc_reload.as_ref().unwrap();
    assert_eq!(
        pending.packet.view.preparation,
        if model.geometry_quality().unlocalized {
            bim_drawing::compare::PreparationQualification::UnlocalizedFailure
        } else {
            bim_drawing::compare::PreparationQualification::Qualified
        }
    );
    let quality = pending.packet.view.preparation.clone();
    let (mut original, block, _) = attached_read(&local, &ready.view, ready.read, 0);
    host::strip_resolved_xref_content(&mut original);
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (saved, loss) = format.write(&original).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let (mut fresh, loss) = format.read(&saved).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let infos = host::resolve_xrefs(&mut fresh, dir.path());
        assert_eq!(
            infos[0].status,
            XrefStatus::Loaded,
            "{:?}",
            infos[0].diagnostics
        );
        let packet = storage::read_snapshot(&fresh, block).unwrap().unwrap();
        assert_eq!(packet.view.context.generation.semantics.revision, "4");
        assert_eq!(packet.view.preparation, quality);
        let (infos, upgrades) = reload(&mut fresh, &local, block);
        assert!(upgrades.is_empty());
        assert_eq!(
            infos[0].status,
            XrefStatus::Loaded,
            "{:?}",
            infos[0].diagnostics
        );
        assert_eq!(
            storage::read_snapshot(&fresh, block)
                .unwrap()
                .unwrap()
                .view
                .preparation,
            quality
        );
    }
}

#[test]
#[ignore = "explicit representative snapshot/comparison measurement; not an isolated benchmark"]
fn ifc_continuity_snapshot_measurements() {
    use bim_drawing::compare::*;
    let path = std::env::var("BIM_DRAWING_SAMPLE_HOUSE_PATH").expect("explicit IFC path");
    let original = std::fs::read(path).unwrap();
    let repaired = std::str::from_utf8(&original)
        .unwrap()
        .replace("#1801,#2323,", "#1801,$,")
        .into_bytes();
    for (name, bytes) in [
        ("two-walls", ifc_plan::TWO_WALLS_FIXTURE.to_vec()),
        ("SampleHouse-warning", original),
        ("SampleHouse-private-repair", repaired),
    ] {
        let model = ifc_plan::load_model_for_xref(&bytes, "measurement.ifc").unwrap();
        let view = tracked_view(&model, 0, 1.2, 1.5).unwrap();
        let ready = prepare_attachment(&model, Path::new("measurement.ifc"), &view).unwrap();
        let lines = ready
            .read
            .outcome
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .document
            .entities()
            .count();
        let Some(pending) = ready.read.ifc_reload.as_ref() else {
            println!(
                "{}",
                serde_json::json!({"case":name,"lines":lines,"mode":"frozen-v2-unqualified","persisted_snapshot_bytes":0,"comparison":"not-permitted"})
            );
            continue;
        };
        let previous = &pending.packet;
        let next = ocs_ifc::comparison::project_cad_slice(
            &model,
            "measurement.ifc",
            view.elevation(&model).unwrap(),
            1.5,
            ProjectionProfile::Current,
            previous.token.as_str(),
        )
        .unwrap();
        let current = ocs_ifc::comparison::capture_view(&next).unwrap();
        // A partial projection must still fail strict whole-view comparison.
        // Measure the actual XREF staging path, including its localized checks.
        if current.completion == bim_drawing::output::Completion::Partial {
            let mut policy = ComparisonPolicy::unchanged_visible_v1();
            policy.allowed_generation_pairs.push(GenerationPair {
                previous: previous.view.context.generation.semantics.clone(),
                current: current.context.generation.semantics.clone(),
            });
            let error = compare_views(&previous.view, &current, &policy).unwrap_err();
            assert_eq!(error.code, ComparisonErrorCode::IncompleteView);
        }
        let start = std::time::Instant::now();
        let staged = continuity::reconcile::stage_reload(
            previous,
            &next,
            &previous.source_digest,
            &Default::default(),
        )
        .unwrap();
        let report = &staged.report;
        assert_eq!(report.matches.len() + report.current_unmatched.len(), lines);
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let mut unmatched_reasons = std::collections::BTreeMap::<String, usize>::new();
        for line in &report.current_unmatched {
            *unmatched_reasons
                .entry(format!("{:?}", line.reason))
                .or_default() += 1;
        }
        println!(
            "{}",
            serde_json::json!({"case":name,"mode":"tracked-v4","reuse_refusal":staged.reuse_refusal,"lines":lines,"persisted_snapshot_bytes":continuity::wire::encode_packet(previous).unwrap().len(),"next_snapshot_bytes":continuity::wire::encode_packet(&staged.packet).unwrap().len(),"issued_handles":staged.packet.issued_handles.len(),"candidate_pairs":report.candidate_pairs,"retained":report.matches.len(),"unmatched_reasons":unmatched_reasons,"staging_ms_indicative":ms})
        );
    }
}

#[test]
fn ordinary_reload_requires_an_explicit_legacy_method_choice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, false);
    let before = doc.clone();
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty(), "choices belong in External References");
    assert_eq!(infos[0].status, XrefStatus::Failed);
    assert!(infos[0]
        .diagnostics
        .iter()
        .any(|d| d.contains("External References")));
    assert_eq!(doc, before);
}

#[test]
fn overview_method_choice_is_transactional_and_current_reload_does_not_ask_again() {
    use super::reload_policy::{choice, Choice};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, false);
    let before = doc.clone();
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    assert_eq!(doc, before, "inspection is read-only");
    review.apply(&mut doc, dir.path(), Choice::Legacy).unwrap();
    assert_eq!(choice(&doc, block).unwrap(), Some(Choice::Legacy));
    assert!(storage::read_snapshot(&doc, block).unwrap().is_none());
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    review.apply(&mut doc, dir.path(), Choice::Current).unwrap();
    assert_eq!(choice(&doc, block).unwrap(), Some(Choice::Current));
    assert_eq!(
        storage::read_snapshot(&doc, block)
            .unwrap()
            .unwrap()
            .view
            .context
            .generation
            .semantics
            .revision,
        "4"
    );
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(infos[0].status, XrefStatus::Loaded);
}

#[test]
fn overview_review_refuses_a_changed_source_without_saving_a_choice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, false);
    let before = doc.clone();
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    std::fs::write(&path, b"not an IFC model anymore").unwrap();
    assert!(review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .is_err());
    assert_eq!(doc, before);
}

/// Viewports name the layers they freeze by handle.
#[test]
fn an_ifc_reload_keeps_the_handles_of_its_layers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, true);
    let handles = |doc: &Document| -> std::collections::BTreeMap<String, Handle> {
        doc.layers
            .iter()
            .filter(|layer| layer.name.starts_with("IFC|"))
            .map(|layer| (layer.name.clone(), layer.handle))
            .collect()
    };
    let before = handles(&doc);
    assert!(!before.is_empty());
    let text = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
        .unwrap()
        .replace("(6.,0.,0.)", "(7.,0.,0.)");
    std::fs::write(&path, text).unwrap();
    let (infos, _) = reload(&mut doc, &path, block);
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let after = handles(&doc);
    for (name, handle) in before {
        assert_eq!(after.get(&name), Some(&handle), "{name}");
    }
}

#[test]
fn current_reload_follows_end_and_midpoint_of_a_translated_or_extended_wall() {
    for (needle, replacement, x_shift, new_y) in [
        ("(6.,0.,0.)", "(7.,0.,0.)", 1000., 2000.),
        ("#21,0.2,4.)", "#21,0.2,4.5)", 0., 2250.),
    ] {
        for midpoint in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("building.ifc");
            std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
            let (mut doc, block, insert) = attached(&path, true);
            let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
            let index=packet.view.lines.iter().position(|l| l.ends_metres.iter().all(|p|p[1]>1.9) && l.contributors.iter().any(|c|matches!(&c.object.identity,bim_drawing::output::Identity::Persistent(id) if id.value=="0000000000000000000007"))).unwrap();
            let source_key = packet.source_handles[index];
            let copy = source_keys(&doc, block)
                .unwrap()
                .into_iter()
                .find(|(_, key)| *key == source_key)
                .unwrap()
                .0;
            let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
                panic!()
            };
            let old_start = line.start;
            let point = if midpoint {
                (line.start + line.end) * 0.5
            } else {
                line.start
            };
            let assoc = association(&mut doc, insert, copy, point);
            if midpoint {
                let ObjectType::Associative(a) = doc.objects.get_mut(&assoc).unwrap() else {
                    panic!()
                };
                let AssociativeData::DimensionAssociation(a) = &mut a.data else {
                    panic!()
                };
                a.references[0][0].osnap_type = 2;
                a.references[0][0].osnap_distance = 0.5;
            }
            let text = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
                .unwrap()
                .replace(needle, replacement);
            std::fs::write(&path, text).unwrap();
            let (infos, upgrades) = reload(&mut doc, &path, block);
            assert!(upgrades.is_empty());
            assert_eq!(
                infos[0].status,
                XrefStatus::Loaded,
                "{:?}",
                infos[0].diagnostics
            );
            let r = reference(&doc, assoc);
            assert!(r.xref_paths.is_empty());
            let EntityType::Line(line) = doc.get_entity(*r.xrefs.last().unwrap()).unwrap() else {
                panic!()
            };
            assert!((line.start.x - old_start.x - x_shift).abs() < 0.01);
            assert!((line.start.y - new_y).abs() < 0.01);
            assert_eq!(
                source_keys(&doc, block).unwrap()[r.xrefs.last().unwrap()],
                source_key
            );
        }
    }
}

#[test]
fn usable_changed_view_context_gets_fresh_keys_instead_of_blocking_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, true);
    let old = storage::read_snapshot(&doc, block).unwrap().unwrap();
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    let text=std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap()
        .replace("'Ground floor',$,$,#5", "'Ground floor',$,$,#82")
        .replace("#42=", "#80=IFCCARTESIANPOINT((0.,0.,1.));\n#81=IFCAXIS2PLACEMENT3D(#80,#2,#3);\n#82=IFCLOCALPLACEMENT($,#81);\n#42=");
    std::fs::write(&path, text).unwrap();
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let new = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert!((new.view.context.view.frame.origin_metres[2] - 2.2).abs() < 1e-8);
    assert!(new
        .source_handles
        .iter()
        .all(|h| !old.source_handles.contains(h)));
    assert!(old
        .source_handles
        .iter()
        .all(|h| new.issued_handles.contains(&h.value())));
    assert_eq!(unresolved(&doc, None, Some(block)), 1);
    assert!(!reference(&doc, assoc).xref_paths.is_empty());
}

#[test]
fn explicit_v1_current_method_is_a_fresh_regeneration_with_unproven_bindings_retained_for_repair() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let mut old_view = View::new(&model, 0, 1.2, 1.5).unwrap();
    old_view.profile = ProjectionProfile::OcsLegacyV1;
    let EntityType::Insert(i) = doc.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    old_view.set_on_insert(i);
    let read = from_model(&model, &path, &old_view).unwrap();
    let mut infos = vec![];
    host::merge_xref_reads(
        &mut doc,
        vec![("IFC".into(), path.to_string_lossy().into(), block, read)],
        &mut infos,
        None,
    );
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    let keys = source_keys(&doc, block).unwrap();
    let (&copy, &key) = keys.iter().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .unwrap();
    let new = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(new.view.context.generation.semantics.revision, "4");
    assert!(!new.source_handles.contains(&key));
    assert!(new.issued_handles.contains(&key.value()));
    assert!(!reference(&doc, assoc).xref_paths.is_empty());
    assert_eq!(unresolved_dimensions(&doc, Some(block)).len(), 1);
}

#[test]
fn review_apply_refuses_a_new_exact_source_replacing_the_inspected_basename_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, false);
    doc.block_records.get_mut("IFC").unwrap().xref_path = "sub/model.ifc".into();
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(
        dir.path().join("sub/model.ifc"),
        std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("(6.,0.,0.)", "(7.,0.,0.)"),
    )
    .unwrap();
    let before = doc.clone();
    assert!(review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .is_err());
    assert_eq!(doc, before);
}
#[test]
fn review_empty_current_candidate_cannot_clear_the_accepted_ifc() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, _) = attached(&path, true);
    let before = doc.clone();
    let text=std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap()
        .replace("'Ground floor',$,$,#5","'Ground floor',$,$,#82")
        .replace("#42=","#80=IFCCARTESIANPOINT((0.,0.,10.));\n#81=IFCAXIS2PLACEMENT3D(#80,#2,#3);\n#82=IFCLOCALPLACEMENT($,#81);\n#42=");
    std::fs::write(&path, text).unwrap();
    let (infos, upgrades) = reload(&mut doc, &path, block);
    assert!(upgrades.is_empty());
    assert_eq!(
        infos[0].status,
        XrefStatus::Failed,
        "{:?}",
        infos[0].diagnostics
    );
    assert_eq!(doc, before);
}
#[test]
fn review_v2_bootstrap_never_reactivates_an_unresolved_historical_tracked_range_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    let ObjectType::Associative(a) = doc.objects.get_mut(&assoc).unwrap() else {
        panic!()
    };
    let AssociativeData::DimensionAssociation(a) = &mut a.data else {
        panic!()
    };
    a.references[0][0].xrefs = vec![insert];
    a.references[0][0].xref_paths = vec!["8000000000000".into()];
    std::fs::write(
        &path,
        std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("0000000000000000000007", "0000000000000000000006"),
    )
    .unwrap();
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .unwrap();
    assert_eq!(
        reference(&doc, assoc).xref_paths,
        vec!["8000000000000"],
        "never attach an unproven old path to a fresh line"
    );
    let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert!(packet.issued_handles.contains(&(1 << 51)));
    assert!(!packet.source_handles.contains(&Handle::new(1 << 51)));
}
#[test]
fn review_accepted_source_warning_survives_offline_dwg_dxf_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let mut model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    model
        .preparation_warnings
        .push("ifc.review_warning: accepted source diagnostic".into());
    let view = tracked_view(&model, 0, 1.2, 1.5).unwrap();
    let ready = prepare_attachment(&model, &path, &view).unwrap();
    let EntityType::Insert(i) = doc.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    ready.view.set_on_insert(i);
    let mut infos = vec![];
    host::merge_xref_reads(
        &mut doc,
        vec![(
            "IFC".into(),
            path.to_string_lossy().into(),
            block,
            ready.read,
        )],
        &mut infos,
        None,
    );
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    host::strip_resolved_xref_content(&mut doc);
    std::fs::remove_file(&path).unwrap();
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let (fresh, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let packet = storage::read_snapshot(&fresh, block).unwrap().unwrap();
        let bytes = continuity::wire::encode_packet(&packet).unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            payload
                .get("diagnostics")
                .is_some_and(|d| d.to_string().contains("ifc.review_warning")),
            "accepted warning must be available without rereading the IFC"
        );
    }
}

#[test]
fn v4_real_saved_v3_xref_reloads_without_choice_and_preserves_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(
        &path,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ifc-xref/saved-v3-source.ifc"
        )),
    )
    .unwrap();
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/saved-v3-xref.dxf"
    ));
    let (original, loss) = document::Dxf.read(bytes).unwrap();
    assert!(loss.is_empty(), "{loss:?}");
    let block = original
        .block_records
        .iter()
        .find(|b| b.flags.is_xref && b.xref_path.ends_with(".ifc"))
        .unwrap()
        .handle;
    assert_eq!(
        storage::read_snapshot(&original, block)
            .unwrap()
            .unwrap()
            .view
            .context
            .generation
            .semantics
            .revision,
        "3"
    );
    // Compare persistent source keys and anchor semantics. Host-copy handles and
    // stored xref_paths necessarily change when a stripped drawing is resolved.
    let associations = |doc: &Document| {
        let keys = source_keys(doc, block).unwrap_or_default();
        let mut rows = doc
            .objects
            .iter()
            .filter_map(|(h, o)| {
                let ObjectType::Associative(a) = o else {
                    return None;
                };
                let AssociativeData::DimensionAssociation(d) = &a.data else {
                    return None;
                };
                let refs = d
                    .references
                    .iter()
                    .map(|slot| {
                        slot.iter()
                            .map(|r| {
                                let key = r
                                    .xref_paths
                                    .first()
                                    .and_then(|v| u64::from_str_radix(v, 16).ok())
                                    .or_else(|| {
                                        r.xrefs.last().and_then(|h| keys.get(h).map(|v| v.value()))
                                    });
                                (
                                    key,
                                    r.class_name.clone(),
                                    r.osnap_type,
                                    r.main_subent_type,
                                    r.main_gs_marker,
                                    r.osnap_distance,
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                Some((*h, refs))
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|r| r.0);
        rows
    };
    for format in [&document::Dwg as &dyn Format, &document::Dxf as &dyn Format] {
        let mut saved = original.clone();
        host::strip_resolved_xref_content(&mut saved);
        let (bytes, loss) = format.write(&saved).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let (mut doc, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty(), "{loss:?}");
        let old = storage::read_snapshot(&doc, block).unwrap().unwrap();
        let dimensions = associations(&doc);
        assert!(!dimensions.is_empty());
        for _ in 0..2 {
            let (infos, upgrades) = reload(&mut doc, &path, block);
            assert!(
                upgrades.is_empty(),
                "tracked V3/current must not request the legacy choice"
            );
            assert_eq!(
                infos[0].status,
                XrefStatus::Loaded,
                "{:?}",
                infos[0].diagnostics
            );
            let now = storage::read_snapshot(&doc, block).unwrap().unwrap();
            assert_eq!(now.schema, 4);
            assert_eq!(now.view.context.generation.semantics.revision, "4");
            assert_eq!(now.view.snapshot_contract_version, 2);
            assert_eq!(
                now.source_handles
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>(),
                old.source_handles
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>()
            );
            assert_eq!(associations(&doc), dimensions);
            assert!(unresolved_dimensions(&doc, Some(block)).is_empty());
        }
        let (bytes, loss) = format.write(&doc).unwrap();
        assert!(loss.is_empty());
        let (doc, loss) = format.read(&bytes).unwrap();
        assert!(loss.is_empty());
        assert_eq!(
            storage::read_snapshot(&doc, block).unwrap().unwrap().schema,
            4
        );
        assert_eq!(views(&doc)[&block].accepted_generation, Some(4));
    }
}

#[test]
fn ifc_xref_native_save_reopen_and_reload_keep_generation_and_dimensions() {
    let fixture = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/saved-v3-xref.dxf"
    ));
    let (original, _) = document::Dxf.read(fixture).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    let definition = |doc: &Document| {
        let native = document::Ifccad.export_ifccad(doc).unwrap().drawing;
        let generation = native.ifc_xref_definitions[0]
            .continuity
            .as_ref()
            .unwrap()
            .generation;
        let mut lengths = native
            .model
            .entities
            .iter()
            .filter_map(|entity| {
                use document::ifccad::{dimension::*, IfccadEntityKind};
                let IfccadEntityKind::Dimension(dim) = &entity.as_native()?.kind else {
                    return None;
                };
                let DimensionMeasurement::Distance(value) =
                    evaluate_dimension(&dim.definition).unwrap()
                else {
                    return None;
                };
                Some(value.round() as i32)
            })
            .collect::<Vec<_>>();
        lengths.sort_unstable();
        (generation, lengths)
    };
    for extension in ["ifcx", "cbor"] {
        let format = ocs_save::external_format(extension).unwrap();
        let bytes = ocs_save::write_external_for_edit(&original, format, true, None).unwrap();
        let (opened, session) = ocs_save::read_ifccad_for_edit(&bytes).unwrap();
        let mut doc = opened.document;
        let block = doc
            .block_records
            .iter()
            .find(|block| block.flags.is_xref && block.xref_path.ends_with(".ifc"))
            .unwrap()
            .handle;
        let (offline, _) = reload(&mut doc, &path, block);
        assert_ne!(offline[0].status, XrefStatus::Loaded);
        assert_eq!(definition(&doc), (3, vec![5900, 6000]));
        std::fs::write(
            &path,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/ifc-xref/saved-v3-source.ifc"
            )),
        )
        .unwrap();
        let (loaded, upgrades) = reload(&mut doc, &path, block);
        assert_eq!(
            loaded[0].status,
            XrefStatus::Loaded,
            "{:?}",
            loaded[0].diagnostics
        );
        assert!(upgrades.is_empty());
        assert!(unresolved_dimensions(&doc, Some(block)).is_empty());
        host::strip_resolved_xref_content(&mut doc);
        let bytes =
            ocs_save::write_external_for_edit(&doc, format, true, session.as_ref()).unwrap();
        let (reopened, _) = ocs_save::read_ifccad_for_edit(&bytes).unwrap();
        assert_eq!(definition(&reopened.document), (4, vec![5900, 6000]));
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn explicit_ifc_reload_with_partial_topology_preserves_independent_measurement() {
    use bim_drawing::output::Completion;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    let original = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let source = original
        .replace("(#40,#41),#12", "(#40,#41,#85),#12")
        .replace(
            "#42=IFCRELCONTAINEDINSPATIALSTRUCTURE",
            "#80=IFCCARTESIANPOINTLIST3D(((14.,0.,0.3),(16.,0.,0.3),(14.,1.,0.3),(14.,-1.,0.3),(14.,0.5,0.8)));\n\
             #81=IFCTRIANGULATEDFACESET(#80,$,.F.,((1,2,3),(2,1,4),(1,2,5)),$);\n\
             #82=IFCSHAPEREPRESENTATION(#7,'Body','Tessellation',(#81));\n\
             #83=IFCPRODUCTDEFINITIONSHAPE($,$,(#82));\n\
             #85=IFCBUILDINGELEMENTPROXY('0000000000000000000015',$,'Ambiguous independent object',$,$,#5,#83,$,.NOTDEFINED.);\n\
             #42=IFCRELCONTAINEDINSPATIALSTRUCTURE",
        );
    std::fs::write(&path, &source).unwrap();
    let model = ifc_plan::load_model(source.as_bytes()).unwrap();
    let (mut doc, block, insert) = attached_model(&path, &model, 0, true, 0);
    let old = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(old.view.completion, Completion::Partial);
    let (copy, key, start) = source_keys(&doc, block)
        .unwrap()
        .into_iter()
        .find_map(|(copy, key)| match doc.get_entity(copy) {
            Some(EntityType::Line(line)) if line.start.x > 5000. && line.start.x < 9000. => {
                Some((copy, key, line.start))
            }
            _ => None,
        })
        .unwrap();
    let anchor = association(&mut doc, insert, copy, start);
    std::fs::write(&path, source.replace("(6.,0.,0.)", "(7.,0.,0.)")).unwrap();

    let (infos, _) = reload(&mut doc, &path, block);
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let new = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(new.view.completion, Completion::Partial);
    assert_ne!(old.source_digest, new.source_digest);
    assert!(reference(&doc, anchor).xref_paths.is_empty());
    let copy = *reference(&doc, anchor).xrefs.last().unwrap();
    assert_eq!(source_keys(&doc, block).unwrap()[&copy], key);
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    assert!((line.start.x - start.x - 1000.).abs() < 0.01);
}

#[test]
fn v4_partial_topology_reload_keeps_accepted_document_and_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, true);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    association(&mut doc, insert, copy, point);
    super::reload_policy::set_choice(&mut doc, block, super::reload_policy::Choice::Current)
        .unwrap();
    let before = doc.clone();
    std::fs::write(
        &path,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ifc-xref/ambiguous-edge.ifc"
        )),
    )
    .unwrap();
    let infos = host::resolve_xrefs(&mut doc, path.parent().unwrap());
    assert_eq!(
        infos[0].status,
        XrefStatus::Failed,
        "{:?}",
        infos[0].diagnostics
    );
    assert!(format!("{:?}", infos[0].diagnostics).contains("incomplete projection"));
    assert_eq!(
        doc, before,
        "Partial must preserve the baseline, choice, dimensions and history"
    );
}

#[test]
fn v4_v1_explicit_upgrade_accepts_usable_partial_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let mut old_view = View::new(&model, 0, 1.2, 1.5).unwrap();
    old_view.profile = ProjectionProfile::OcsLegacyV1;
    let EntityType::Insert(i) = doc.get_entity_mut(insert).unwrap() else {
        panic!()
    };
    old_view.set_on_insert(i);
    let read = from_model(&model, &path, &old_view).unwrap();
    let mut infos = vec![];
    host::merge_xref_reads(
        &mut doc,
        vec![("IFC".into(), path.to_string_lossy().into(), block, read)],
        &mut infos,
        None,
    );
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    association(&mut doc, insert, copy, point);
    super::reload_policy::set_choice(&mut doc, block, super::reload_policy::Choice::Legacy)
        .unwrap();
    let before = doc.clone();
    std::fs::write(
        &path,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ifc-xref/ambiguous-edge.ifc"
        )),
    )
    .unwrap();
    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    assert_eq!(doc, before, "inspection does not change the drawing");
    let summary = review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .unwrap();
    assert_eq!(summary.unresolved_references, 1);
    let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(
        packet.view.completion,
        bim_drawing::output::Completion::Partial
    );
    assert!(!packet.source_handles.is_empty());
    assert_eq!(
        super::reload_policy::choice(&doc, block).unwrap(),
        Some(super::reload_policy::Choice::Current)
    );
}

#[test]
fn v4_v2_explicit_upgrade_accepts_partial_and_restores_the_same_saved_result() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
    let (mut doc, block, insert) = attached(&path, false);
    let copy = *source_keys(&doc, block).unwrap().keys().next().unwrap();
    let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
        panic!()
    };
    let point = line.start;
    let assoc = association(&mut doc, insert, copy, point);
    let before = doc.clone();
    std::fs::write(
        &path,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ifc-xref/ambiguous-edge.ifc"
        )),
    )
    .unwrap();

    let review = super::method_review::prepare(&doc, block, dir.path()).unwrap();
    assert_eq!(doc, before);
    let preview = review.current.as_ref().unwrap();
    assert!(preview.partial_projection);
    assert_eq!(preview.new_unresolved_dimensions, 1);
    let summary = review
        .apply(&mut doc, dir.path(), super::reload_policy::Choice::Current)
        .unwrap();
    assert_eq!(summary.unresolved_references, 1);
    assert_eq!(reference(&doc, assoc).osnap_point, point);
    let accepted = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(
        accepted.view.completion,
        bim_drawing::output::Completion::Partial
    );

    host::strip_resolved_xref_content(&mut doc);
    let (bytes, _) = document::Dwg.write(&doc).unwrap();
    let (mut reopened, _) = document::Dwg.read(&bytes).unwrap();
    let (infos, _) = reload(&mut reopened, &path, block);
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let restored = storage::read_snapshot(&reopened, block).unwrap().unwrap();
    assert_eq!(restored.source_handles, accepted.source_handles);
    assert_eq!(reference(&reopened, assoc).osnap_point, point);
}

#[test]
fn v4_first_attach_can_keep_honest_partial_quality_without_replacing_old_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("building.ifc");
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/ambiguous-edge.ifc"
    ));
    std::fs::write(&path, bytes).unwrap();
    let model = ifc_plan::load_model(bytes).unwrap();
    let view = tracked_view(&model, 0, 1.2, 1.5).unwrap();
    let read = from_model(&model, &path, &view).unwrap();
    let mut doc = Document::new();
    let mut record = document::tables::BlockRecord::new("IFC");
    record.handle = doc.allocate_handle();
    record.flags.is_xref = true;
    record.xref_path = path.to_string_lossy().into();
    let block = record.handle;
    doc.block_records.add(record).unwrap();
    host::ensure_block_entities(&mut doc, "IFC");
    let mut insert = document::entities::Insert::new("IFC", Vector3::ZERO);
    view.set_on_insert(&mut insert);
    doc.add_entity(EntityType::Insert(insert)).unwrap();
    let mut infos = vec![];
    host::merge_xref_reads(
        &mut doc,
        vec![("IFC".into(), path.to_string_lossy().into(), block, read)],
        &mut infos,
        None,
    );
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let packet = storage::read_snapshot(&doc, block).unwrap().unwrap();
    assert_eq!(packet.schema, 4);
    assert_eq!(
        packet.view.completion,
        bim_drawing::output::Completion::Partial
    );
    assert!(packet.diagnostics.unwrap().geometry_warning);
}

#[test]
#[ignore = "requires a local copy of Ifc4_SampleHouse.ifc"]
fn ifc_samplehouse_real_revision_reload() {
    use bim_drawing::{
        compare::LineEligibility,
        output::{Completion, Identity},
    };
    use serde_json::json;

    const DESK: &str = "3cUkl32yn9qRSPvBJVyZVU";
    const COFFEE: &str = "3cUkl32yn9qRSPvBJVyYoX";
    const REPLACEMENT_DESK: &str = "0eI71hnSv7J8FRN00DnB23";
    const MULLION: &str = "09J5N7xMHBfQZeQGAEMomK";
    let original =
        std::fs::read_to_string(std::env::var_os("OCS_SAMPLEHOUSE_IFC").unwrap()).unwrap();
    let model = ifc_plan::load_model_for_xref(original.as_bytes(), "Ifc4_SampleHouse.ifc").unwrap();
    let ground = model
        .storeys
        .iter()
        .position(|s| s.name == "Ground Floor" && s.elevation.abs() < 1e-8)
        .unwrap();
    let scenarios = [
        (
            "desk-200-mm",
            "#37549=IFCCARTESIANPOINT((6080.15150652817,4347.63233348278,0.));",
            "#37549=IFCCARTESIANPOINT((6280.15150652817,4347.63233348278,0.));",
            DESK,
            COFFEE,
            200.,
            Some(200.),
        ),
        (
            "coffee-table-250-mm",
            "#77392=IFCCARTESIANPOINT((-3934.84849347184,2433.58233348282,0.));",
            "#77392=IFCCARTESIANPOINT((-3684.84849347184,2433.58233348282,0.));",
            COFFEE,
            DESK,
            250.,
            Some(250.),
        ),
        (
            "desk-replaced-same-location",
            "IFCFURNITURE('3cUkl32yn9qRSPvBJVyZVU'",
            "IFCFURNITURE('0eI71hnSv7J8FRN00DnB23'",
            DESK,
            COFFEE,
            0.,
            None,
        ),
        (
            "mullion-125-mm",
            "#4407=IFCCARTESIANPOINT((-6101.51516013852,-1246.41766651719,0.));",
            "#4407=IFCCARTESIANPOINT((-5976.51516013852,-1246.41766651719,0.));",
            MULLION,
            COFFEE,
            125.,
            Some(125.),
        ),
    ];
    let mut failures = vec![];
    for (name, old, new, changed_object, stationary_object, shift, anchor_shift) in scenarios {
        assert_eq!(original.matches(old).count(), 1, "{name}");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Ifc4_SampleHouse.ifc");
        std::fs::write(&path, &original).unwrap();
        let (mut doc, block, insert) = attached_model(&path, &model, ground, true, 0);
        let before = storage::read_snapshot(&doc, block).unwrap().unwrap();
        assert_eq!(before.view.completion, Completion::Partial);
        let copies: std::collections::HashMap<_, _> = source_keys(&doc, block)
            .unwrap()
            .into_iter()
            .map(|(copy, source)| (source, copy))
            .collect();
        let dimensions: Vec<_> = [stationary_object, changed_object]
            .into_iter()
            .map(|id| {
                let (index, _) = before
                    .view
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| {
                        l.eligibility == LineEligibility::Eligible
                            && l.contributors.iter().all(|c| {
                                matches!(&c.object.identity, Identity::Persistent(p) if p.value == id)
                            })
                    })
                    .max_by(|(_, a), (_, b)| {
                        let length = |l: &bim_drawing::compare::ComparisonLine| {
                            (l.ends_metres[1][0] - l.ends_metres[0][0])
                                .hypot(l.ends_metres[1][1] - l.ends_metres[0][1])
                        };
                        length(a).total_cmp(&length(b))
                    })
                    .unwrap_or_else(|| panic!("{name}: no eligible line for {id}"));
                let key = before.source_handles[index];
                let copy = copies[&key];
                let EntityType::Line(line) = doc.get_entity(copy).unwrap() else { panic!() };
                let point = line.start;
                (association(&mut doc, insert, copy, point), key, point)
            })
            .collect();
        let accepted = doc.clone();
        let revised = original.replacen(old, new, 1);
        if let Some(output) = std::env::var_os("OCS_SAMPLEHOUSE_REPORT_DIR") {
            let folder = Path::new(&output).join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let mut portable = accepted.clone();
            host::strip_resolved_xref_content(&mut portable);
            let block = portable.block_records.get_mut("IFC").unwrap();
            block.xref_path = "Ifc4_SampleHouse.ifc".into();
            let (bytes, _) = document::Dxf.write(&portable).unwrap();
            std::fs::write(folder.join("before.dxf"), bytes).unwrap();
            std::fs::write(folder.join("Ifc4_SampleHouse.ifc"), &original).unwrap();
            std::fs::write(folder.join("revision.ifc"), &revised).unwrap();
        }
        std::fs::write(&path, revised).unwrap();
        let mut passive = doc.clone();
        let passive_infos = host::resolve_xrefs(&mut passive, dir.path());
        assert_eq!(
            passive_infos[0].status,
            XrefStatus::Failed,
            "{name}: passive refresh"
        );
        assert_eq!(
            passive, accepted,
            "{name}: passive refresh changed the drawing"
        );
        let (infos, upgrades) = reload(&mut doc, &path, block);
        assert!(upgrades.is_empty(), "{name}");
        let after = storage::read_snapshot(&doc, block).unwrap().unwrap();
        assert_eq!(after.view.completion, Completion::Partial);
        let copies = source_keys(&doc, block).unwrap();
        let mut anchors = vec![];
        for ((assoc, key, point), (label, expected_shift)) in dimensions
            .into_iter()
            .zip([("stationary", Some(0.)), ("changed", anchor_shift)])
        {
            let r = reference(&doc, assoc);
            let resolved =
                r.xref_paths.is_empty() && r.xrefs.last().and_then(|h| copies.get(h)).is_some();
            let actual = if resolved {
                let EntityType::Line(line) = doc.get_entity(*r.xrefs.last().unwrap()).unwrap()
                else {
                    panic!()
                };
                let metres = [line.start, line.end].map(|p| [p.x / 1000., p.y / 1000.]);
                let (_, p) = continuity::anchors::point_query(r, metres).unwrap();
                Some(Vector3::new(p[0] * 1000., p[1] * 1000., 0.))
            } else {
                None
            };
            let same_location = match (actual, expected_shift) {
                (Some(p), Some(dx)) => (p.x - point.x - dx).hypot(p.y - point.y) < 0.01,
                (None, None) => true,
                _ => false,
            };
            if !same_location {
                failures.push(format!("{name}: {label} anchor {key:?} {actual:?}, expected {expected_shift:?} relative to {point:?}"));
            }
            anchors.push(json!({
                "anchor": label,
                "before_mm": [point.x, point.y],
                "after_mm": actual.map(|p| [p.x, p.y]),
                "before_associated": true,
                "after_associated": resolved,
            }));
        }
        let status = &infos[0].status;
        if *status != XrefStatus::Loaded || before.source_digest == after.source_digest {
            failures.push(format!(
                "{name}: explicit reload did not accept the revised source"
            ));
        }
        if *status == XrefStatus::Loaded {
            assert!(infos[0]
                .diagnostics
                .iter()
                .any(|d| d.contains("silhouette_incomplete")));
            if anchor_shift.is_none() {
                assert!(infos[0]
                    .diagnostics
                    .iter()
                    .any(|d| d.contains("DIMREASSOCIATE")));
            }
            // Verify that the underlying projection actually changed. Project
            // line counts alone cannot distinguish a movement or replacement.
            let min_x = |packet: &super::continuity::wire::SavedIfcXrefSnapshotV1, id: &str| {
                packet
                    .view
                    .lines
                    .iter()
                    .filter(|line| {
                        line.contributors.iter().all(|c| {
                        matches!(&c.object.identity, Identity::Persistent(p) if p.value == id)
                    })
                    })
                    .flat_map(|line| line.ends_metres.map(|p| p[0]))
                    .reduce(f64::min)
            };
            let revised_object = if shift == 0. {
                REPLACEMENT_DESK
            } else {
                changed_object
            };
            if shift == 0. {
                assert!(min_x(&after, changed_object).is_none());
            }
            let old_x = min_x(&before, changed_object).unwrap();
            let new_x = min_x(&after, revised_object).unwrap();
            assert!(((new_x - old_x) * 1000. - shift).abs() < 0.01, "{name}");
            let saved = doc.clone();
            std::fs::write(&path, b"not an IFC file").unwrap();
            let (rejected, _) = reload(&mut doc, &path, block);
            assert_eq!(rejected[0].status, XrefStatus::Failed);
            assert_eq!(
                doc, saved,
                "{name}: failed projection changed the accepted drawing"
            );
        }
        if let Some(output) = std::env::var_os("OCS_SAMPLEHOUSE_REPORT_DIR") {
            let drawing = |packet: &super::continuity::wire::SavedIfcXrefSnapshotV1| -> Vec<_> {
                packet
                    .view
                    .lines
                    .iter()
                    .map(|line| line.ends_metres)
                    .collect()
            };
            let output = Path::new(&output).join(format!("{name}.json"));
            std::fs::write(
                output,
                json!({
                    "before_lines": drawing(&before),
                    "after_lines": drawing(&after),
                    "anchors": &anchors,
                })
                .to_string(),
            )
            .unwrap();
        }
        println!(
            "SAMPLEHOUSE_RELOAD {}",
            json!({
                "scenario": name,
                "status": format!("{status:?}"),
                "before_lines": before.source_handles.len(),
                "after_lines": after.source_handles.len(),
                "retained_keys": after.source_handles.iter().filter(|k| before.source_handles.contains(k)).count(),
                "anchors": anchors,
                "diagnostics": infos[0].diagnostics,
            })
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn native_ifc_source_binding_materializes_the_picture_and_is_isolated_per_tab() {
    use document::ifccad::IfccadExternalSourceLocation;
    use std::sync::Arc;
    let fixture = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/saved-v3-xref.dxf"
    ));
    let original_source = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/saved-v3-source.ifc"
    ));
    let moved_source = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/ifc-xref/wall-moved.ifc"
    ));
    let (original, _) = document::Dxf.read(fixture).unwrap();
    let mut native = document::Ifccad.export_ifccad(&original).unwrap().drawing;
    let name = "catalogue-tab-owned-source.ifc";
    for source in &mut native.external_sources {
        if matches!(
            source.source,
            document::ifccad::IfccadExternalSourceContent::Ifc { .. }
        ) {
            source.location = IfccadExternalSourceLocation::SearchFileName {
                file_name: name.into(),
            };
            source.cad_path_spelling = None;
        }
    }
    let bytes = document::ifccad::encode_ifccad_document(&native).unwrap();
    let mut tabs = Vec::new();
    for source in [original_source.as_slice(), moved_source.as_slice()] {
        let (opened, session) = ocs_save::read_ifccad_for_edit(bytes.bytes()).unwrap();
        let mut doc = opened.document;
        let session = session.unwrap();
        let block = doc
            .block_records
            .iter()
            .find(|r| r.xref_path == name)
            .unwrap()
            .handle;
        let source_id = session
            .external_source(block)
            .expect("IFC block exposes its native source")
            .id
            .0;
        assert_eq!(
            session.resource_source(1, source_id).unwrap().id.0,
            source_id
        );
        session.prepare_cad_external_sources(&mut doc).unwrap();
        session
            .bind_external_source_bytes(block, name, name.into(), Arc::new(source.to_vec()))
            .unwrap();
        let infos = crate::io::xref::resolve_xrefs_for_keys_in_session(
            &mut doc,
            Path::new(""),
            &[block].into_iter().collect(),
            Some(&session),
        );
        assert_eq!(
            infos[0].status,
            crate::io::xref::XrefStatus::Loaded,
            "{infos:?}"
        );
        tabs.push((doc, session, block));
    }
    let picture = |doc: &Document, block| {
        doc.entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line) if line.common.owner_handle == block => {
                    Some((line.start, line.end))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = picture(&tabs[0].0, tabs[0].2);
    let second = picture(&tabs[1].0, tabs[1].2);
    assert!(
        !first.is_empty(),
        "the IFC card needs actual materialized lines, not just its packet"
    );
    assert_ne!(
        first, second,
        "same source ID/name in another tab must use that tab's bytes"
    );
    let (doc, session, block) = &mut tabs[0];
    let infos = crate::io::xref::resolve_xrefs_for_keys_in_session(
        doc,
        Path::new(""),
        &[*block].into_iter().collect(),
        Some(session),
    );
    assert_eq!(infos[0].status, crate::io::xref::XrefStatus::Loaded);
    assert_eq!(picture(doc, *block), first);
    let packet = continuity::wire::encode_packet(
        &storage::read_snapshot(doc, *block).unwrap().unwrap(),
    )
    .unwrap();
    session
        .bind_external_source_bytes(*block, name, name.into(), Arc::new(b"invalid IFC".to_vec()))
        .unwrap();
    let failed = crate::io::xref::resolve_xrefs_for_keys_in_session(
        doc,
        Path::new(""),
        &[*block].into_iter().collect(),
        Some(session),
    );
    assert_eq!(failed[0].status, crate::io::xref::XrefStatus::Failed);
    assert_eq!(
        picture(doc, *block),
        first,
        "failed source leaves the accepted picture intact"
    );
    assert_eq!(
        continuity::wire::encode_packet(&storage::read_snapshot(doc, *block).unwrap().unwrap())
            .unwrap(),
        packet
    );
    assert!(
        crate::io::xref::registered_bytes(name).is_none(),
        "native binding must not populate the process-global filename registry"
    );
}
