use super::collect_entries;
use super::collect_entries_with_prev;
use super::HashSet;
use super::{
    apply_pathtype, child_key, detach_reference, replace_path_prefix, resolve_xrefs_for_keys,
    restore_dependent_layers, set_ref_path, set_ref_type, snapshot_dependent_layers,
    unload_reference, XrefStatus,
};
use crate::io::xref_model::{Pathtype, RefKind, RefStatus, RefType};
#[test]
fn nested_media_keep_their_owner_and_never_replace_a_host_definition() {
    use crate::io::xref_model::{RefKind, RefStatus};
    use document::entities::RasterImage;
    use document::objects::{ImageDefinition, ObjectType, UnderlayDefinition};
    use document::Document;

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let sub = base.join("parts");
    std::fs::create_dir(&sub).unwrap();
    let mut media = Document::new();
    let image = media.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("tile.tif", 2, 2);
    def.handle = image;
    media
        .objects
        .insert(image, ObjectType::ImageDefinition(def));
    let mut raster = RasterImage::new("tile.tif", Vector3::ZERO, 2., 2.);
    raster.definition_handle = Some(image);
    media.add_entity(EntityType::RasterImage(Box::new(raster))).unwrap();
    let pdf = media.allocate_handle();
    let mut def = UnderlayDefinition::pdf("notes.pdf", "1");
    def.handle = pdf;
    media
        .objects
        .insert(pdf, ObjectType::UnderlayDefinition(def));
    let drawing = sub.join("sheet.dwg");
    std::fs::write(
        &drawing,
        crate::io::save_to_bytes(&media, "dwg", media.version).unwrap(),
    )
    .unwrap();
    let (mut host, first) = xref_doc_with("WEST", &drawing.to_string_lossy());
    let mut east = document::tables::BlockRecord::new("EAST");
    east.handle = host.allocate_handle();
    east.flags.is_xref = true;
    east.xref_path = drawing.to_string_lossy().into_owned();
    let second = east.handle.value();
    host.block_records.add(east).unwrap();
    for name in ["WEST", "EAST"] {
        host.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            name,
            Vector3::ZERO,
        ))))
        .unwrap();
    }
    let direct = host.allocate_handle();
    let mut local = ImageDefinition::with_dimensions("tile.tif", 2, 2);
    local.handle = direct;
    host.objects
        .insert(direct, ObjectType::ImageDefinition(local));
    let verify = |doc: &Document, status| {
        let entries = collect_entries(doc, base, &Default::default());
        assert_eq!(entries.len(), 7);
        assert!(entries
            .iter()
            .any(|e| e.key == direct.value() && e.parent_key.is_none()));
        let mut keys = std::collections::HashSet::new();
        for parent in [first, second] {
            let child = |kind| {
                entries
                    .iter()
                    .find(|e| e.parent_key == Some(parent) && e.kind == kind)
                    .unwrap()
            };
            assert_eq!(child(RefKind::Image).status, status);
            if status == RefStatus::Loaded {
                assert_eq!(
                    child(RefKind::Image).found_at.as_deref().map(std::path::Path::new),
                    Some(sub.join("tile.tif").as_path())
                );
            }
            assert_eq!(child(RefKind::Underlay).status, RefStatus::Unreferenced);
            assert!(keys.insert(child(RefKind::Image).key));
        }
    };
    // A same-named host image must not satisfy a nested reference.
    std::fs::write(base.join("tile.tif"), b"unrelated").unwrap();
    verify(&host, RefStatus::NotFound);
    std::fs::write(sub.join("tile.tif"), b"path lookup only").unwrap();
    for _ in 0..2 {
        super::resolve_xrefs(&mut host, base);
        verify(&host, RefStatus::Loaded);
    }
    super::strip_resolved_xref_content(&mut host);
    assert!(host.objects.contains_key(&direct));
    assert_eq!(host.objects.values().filter(|o| matches!(o,
        ObjectType::ImageDefinition(_) | ObjectType::UnderlayDefinition(_))).count(), 1);
}


#[test]
fn refedit_xref_remaps_both_multileader_text_styles() {
    use document::{Document, EntityType, Handle};
    let mut maps = super::XrefSymbolMaps::default();
    maps.text_style_handles
        .insert(Handle::new(31), Handle::new(44));
    maps.text_style_handles
        .insert(Handle::new(32), Handle::new(45));
    let mut leader = document::entities::MultiLeader::new();
    leader.text_style_handle = Some(Handle::new(31));
    leader.context.text_style_handle = Some(Handle::new(32));
    let mut entity = EntityType::MultiLeader(Box::new(leader));
    super::remap_xref_entity(&Document::new(), &mut entity, &maps);
    let EntityType::MultiLeader(leader) = entity else {
        unreachable!()
    };
    assert_eq!(leader.text_style_handle, Some(Handle::new(44)));
    assert_eq!(leader.context.text_style_handle, Some(Handle::new(45)));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn collect_single_xref_loaded_with_verbatim_path() {
    let tmp = std::env::temp_dir().join(format!(
        "ocs_xref_collect_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&tmp, b"").unwrap();
    let saved = tmp.to_string_lossy().into_owned();

    let mut doc = document::Document::new();
    let mut br = document::tables::BlockRecord::new("PLAN");
    br.flags.is_xref = true;
    br.xref_path = saved.clone();
    br.handle = doc.allocate_handle();
    doc.block_records.add(br).expect("add xref block record");

    let base = tmp.parent().unwrap();
    let entries = collect_entries(&doc, base, &std::collections::HashSet::new());

    std::fs::remove_file(&tmp).ok();

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].status, RefStatus::Loaded);
    assert_eq!(entries[0].saved_path, saved);
    assert_eq!(entries[0].kind, RefKind::DwgXref);
}

fn xref_doc_with(name: &str, saved: &str) -> (document::Document, u64) {
    let mut doc = document::Document::new();
    let mut br = document::tables::BlockRecord::new(name);
    br.flags.is_xref = true;
    br.xref_path = saved.to_string();
    br.handle = doc.allocate_handle();
    let key = br.handle.value();
    doc.block_records.add(br).expect("add xref");
    (doc, key)
}

fn xref_tmpdir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ocs_xref_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn display_keeps_the_source_image_path_but_binding_uses_the_new_definition() {
    use super::{import_xref_symbols, remap_xref_entity, BindTaken, SymbolNaming};
    use document::entities::RasterImage;
    use document::objects::{ImageDefinition, ObjectType};
    use document::types::Vector3;
    use document::{Document, EntityType};

    let mut source = Document::new();
    let handle = source.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("tile.tif", 8, 8);
    def.handle = handle;
    source
        .objects
        .insert(handle, ObjectType::ImageDefinition(def));
    let path = "references/child/tile.tif";
    let mut image = RasterImage::new(path, Vector3::ZERO, 8.0, 8.0);
    image.definition_handle = Some(handle);
    let mut entity = EntityType::RasterImage(Box::new(image));
    for prefix in ["CHILD", "PARENT"] {
        let mut host = Document::new();
        let mut naming = SymbolNaming::MergePipe {
            prefix: prefix.into(),
        };
        let maps = import_xref_symbols(&mut host, &source, &mut naming);
        remap_xref_entity(&host, &mut entity, &maps);
        let EntityType::RasterImage(img) = &entity else {
            unreachable!()
        };
        assert_eq!(img.file_path, path);
        let def = host.objects.get(&img.definition_handle.unwrap()).unwrap();
        assert!(matches!(def, ObjectType::ImageDefinition(d) if d.file_name == "tile.tif"));
        source = host;
    }

    let mut host = Document::new();
    let mut naming = SymbolNaming::BindInsert {
        taken: BindTaken::default(),
    };
    let maps = import_xref_symbols(&mut host, &source, &mut naming);
    remap_xref_entity(&host, &mut entity, &maps);
    let EntityType::RasterImage(img) = entity else {
        unreachable!()
    };
    assert_eq!(img.file_path, "tile.tif");
}

fn write_nested_fixture(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    // mid.dwgxrefs inner.dwg; both must parse (enumeration reads the
    // mid file's block-record table). Returns (mid, inner) abs paths.
    let mut inner = document::Document::new();
    inner
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            0., 0., 0., 1., 0., 0.,
        )))
        .unwrap();
    std::fs::write(
        dir.join("inner.dwg"),
        crate::io::save_to_bytes(&inner, "dwg", inner.version).unwrap(),
    )
    .unwrap();
    let mut mid = document::Document::new();
    let mut br = document::tables::BlockRecord::new("INNER");
    br.flags.is_xref = true;
    br.xref_path = dir.join("inner.dwg").to_string_lossy().into_owned();
    mid.block_records.add(br).unwrap();
    mid.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "INNER",
        Vector3::ZERO,
    ))))
    .unwrap();
    let bytes = crate::io::save_to_bytes(&mid, "dwg", mid.version).unwrap();
    std::fs::write(dir.join("mid.dwg"), &bytes).unwrap();
    (dir.join("mid.dwg"), dir.join("inner.dwg"))
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn xref_unloading_hides_saved_mirrors_but_keeps_real_host_placements() {
    use crate::io::xref_model::{RefStatus, UnloadKey};
    let dir = xref_tmpdir("hierarchy");
    let (mid, inner) = write_nested_fixture(&dir);
    let (mut host, parent) = xref_doc_with("MID", &mid.to_string_lossy());
    let other = dir.join("other.dwg");
    std::fs::copy(&inner, &other).unwrap();
    for (name, path) in [
        ("SAVED_COPY", &inner),
        ("DIRECT", &inner),
        ("INNER", &other),
    ] {
        let mut record = document::tables::BlockRecord::new(name);
        record.flags.is_xref = true;
        record.handle = host.allocate_handle();
        record.xref_path = path.to_string_lossy().into_owned();
        host.block_records.add(record).unwrap();
    }
    for name in ["MID", "DIRECT"] {
        host.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            name,
            Vector3::ZERO,
        ))))
        .unwrap();
    }
    let unloaded = [UnloadKey::Direct(parent)].into_iter().collect();
    // Open with the parent already unloaded, then reload, unload and reload again.
    for off in [true, false, true, false] {
        let loaded = Default::default();
        let rows = collect_entries(&host, &dir, if off { &unloaded } else { &loaded });
        assert!(!rows.iter().any(|e| e.name == "SAVED_COPY"));
        for name in ["DIRECT", "INNER"] {
            assert!(
                rows.iter()
                    .any(|e| e.name == name && e.parent_key.is_none()),
                "{name}"
            );
        }
        assert_eq!(
            rows.iter()
                .any(|e| e.name == "INNER" && e.parent_key == Some(parent)),
            !off
        );
        assert_eq!(
            rows.iter().find(|e| e.key == parent).unwrap().status == RefStatus::Unloaded,
            off
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Saved on another machine, the host's copy can resolve to another file
/// of the same name than the parent's walk does (#2838).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_saved_copy_that_resolves_to_another_folder_is_listed_once() {
    let dir = tempfile::tempdir().unwrap();
    let parts = dir.path().join("parts");
    std::fs::create_dir(&parts).unwrap();
    let (mid, inner) = write_nested_fixture(&parts);
    std::fs::copy(&inner, dir.path().join("inner.dwg")).unwrap();
    let (mut host, _) = xref_doc_with("MID", &mid.to_string_lossy());
    let mut copy = document::tables::BlockRecord::new("INNER");
    copy.flags.is_xref = true;
    copy.handle = host.allocate_handle();
    copy.xref_path = "C:/Users/other/Desktop/inner.dwg".into();
    host.block_records.add(copy).unwrap();
    host.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "MID",
        Vector3::ZERO,
    ))))
    .unwrap();
    let rows = collect_entries(&host, dir.path(), &Default::default());
    assert_eq!(rows.iter().filter(|e| e.name == "INNER").count(), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn xref_missing_rows_do_not_trigger_a_scan_of_unloaded_drawings() {
    use crate::io::xref_model::UnloadKey;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let (mid, inner) = write_nested_fixture(base);
    let other = base.join("direct.dwg");
    std::fs::rename(&inner, &other).unwrap();
    let (mut host, parent) = xref_doc_with("MID", &mid.to_string_lossy());
    for (name, path) in [("INNER", &inner), ("DIRECT", &other)] {
        let mut record = document::tables::BlockRecord::new(name);
        record.flags.is_xref = true;
        record.handle = host.allocate_handle();
        record.xref_path = path.to_string_lossy().into_owned();
        host.block_records.add(record).unwrap();
    }
    let mut line = document::entities::Line::new();
    line.common.owner_handle = host.block_records.get("DIRECT").unwrap().handle;
    host.add_entity(EntityType::Line(line)).unwrap();
    let off = [UnloadKey::Direct(parent)].into_iter().collect();
    // Reading MID just to match an unresolved name would hide INNER.
    // DIRECT has real content, so it must not trigger that read either.
    let entries = collect_entries(&host, base, &off);
    assert!(entries.iter().any(|e| {
        e.name == "INNER" && e.parent_key.is_none() && e.status == RefStatus::NotFound
    }));
    assert!(entries.iter().any(|e| e.name == "DIRECT"));
}

#[test]
fn unloading_one_occurrence_hides_only_its_descendants() {
    use crate::io::xref_model::UnloadKey;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let (mid, _) = write_nested_fixture(base);
    let (mut outer, _) = xref_doc_with("MID", &mid.to_string_lossy());
    outer
        .add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            "MID",
            Vector3::ZERO,
        ))))
        .unwrap();
    let path = base.join("outer.dwg");
    std::fs::write(
        &path,
        crate::io::save_to_bytes(&outer, "dwg", outer.version).unwrap(),
    )
    .unwrap();
    let (mut host, west) = xref_doc_with("WEST", &path.to_string_lossy());
    let mut east = document::tables::BlockRecord::new("EAST");
    east.handle = host.allocate_handle();
    east.flags.is_xref = true;
    east.xref_path = path.to_string_lossy().into_owned();
    host.block_records.add(east).unwrap();
    for name in ["WEST", "EAST"] {
        host.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
            name,
            Vector3::ZERO,
        ))))
        .unwrap();
    }
    let all = collect_entries(&host, base, &Default::default());
    let id = all.iter().find(|r| r.parent_key == Some(west)).unwrap().key;
    let off = [UnloadKey::Nested(id)].into_iter().collect();
    let shown = collect_entries(&host, base, &off);
    assert_eq!(all.len(), 6);
    assert_eq!(shown.len(), 5);
    assert!(!shown.iter().any(|e| e.parent_key == Some(id)));
    assert_eq!(shown.iter().filter(|e| e.name == "INNER").count(), 1);
    assert_eq!(
        shown.iter().find(|e| e.key == id).unwrap().status,
        crate::io::xref_model::RefStatus::Unloaded
    );
    let ids = |rows: Vec<crate::io::xref_model::ReferenceEntry>| {
        rows.into_iter()
            .map(|e| (e.key, e.parent_key))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(collect_entries(&host, base, &Default::default())),
        ids(all)
    );
}

fn read_line_xref(key: u64, length: f64) -> (String, String, Handle, super::XrefRead) {
    let mut source = document::Document::new();
    source
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            0., 0., 0., length, 0., 0.,
        )))
        .unwrap();
    let bytes = crate::io::save_to_bytes(&source, "dwg", source.version).unwrap();
    (
        "ROAD".into(),
        "road.dwg".into(),
        Handle::new(key),
        super::read_source_bytes("road.dwg", &bytes),
    )
}

#[test]
fn batch_replaces_a_block_populated_earlier_in_the_same_batch() {
    let (mut host, key) = xref_doc_with("ROAD", "road.dwg");
    let reads = vec![read_line_xref(key, 1.), read_line_xref(key, 2.)];
    let mut results = Vec::new();
    super::merge_xref_reads(&mut host, reads, &mut results, None);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|r| r.status == XrefStatus::Loaded));
    let record = host.block_records.get("ROAD").unwrap();
    assert_eq!(record.entity_handles.len(), 1);
    let line = record.entity_handles[0];
    assert!(matches!(host.get_entity(line), Some(EntityType::Line(l)) if l.end.x == 2.));
    assert!(record.block_end_handle.value() > line.value());
    assert_eq!(
        host.entities()
            .filter(|e| e.common().owner_handle == record.handle)
            .count(),
        1
    );
}

#[test]
fn batch_finds_old_copies_missing_from_root_and_dependent_membership_lists() {
    let (mut host, key) = xref_doc_with("ROAD", "road.dwg");
    let mut nested = document::tables::BlockRecord::new("road|detail");
    nested.handle = host.allocate_handle();
    host.block_records.add(nested).unwrap();
    let mut old = Vec::new();
    for name in ["ROAD", "road|detail"] {
        let mut line = document::entities::Line::new();
        line.common.owner_handle = host.block_records.get(name).unwrap().handle;
        old.push(host.add_entity(EntityType::Line(line)).unwrap());
        host.block_records
            .get_mut(name)
            .unwrap()
            .entity_handles
            .clear();
    }
    let mut results = Vec::new();
    let reads = vec![read_line_xref(key, 3.), read_line_xref(key, 4.)];
    super::merge_xref_reads(&mut host, reads, &mut results, None);
    assert!(results.iter().all(|r| r.status == XrefStatus::Loaded));
    assert!(old.iter().all(|h| host.get_entity(*h).is_none()));
    assert!(host.block_records.get("road|detail").is_none());
}

#[test]
fn bulk_layer_cleanup_matches_individual_removal_including_duplicate_keys() {
    use document::tables::Layer;
    for duplicate in [false, true] {
        let mut host = document::Document::new();
        for index in 0..256 {
            for prefix in ["SiTe", "SITE2"] {
                let mut layer = Layer::new(format!("{prefix}|{index}"));
                layer.handle = host.allocate_handle();
                layer.description = format!("Layer {index}");
                host.layers.add(layer).unwrap();
            }
        }
        if duplicate {
            let mut extra = Layer::new("SITE|2");
            extra.handle = host.allocate_handle();
            host.layers.add_allow_duplicate(extra);
        }
        let mut expected = host.layers.clone();
        for index in 0..256 {
            expected.remove(&format!("SITE|{index}"));
        }
        super::remove_pipe_symbols(&mut host, "site");
        assert_eq!(host.layers.handle(), expected.handle());
        assert!(host.layers.iter().eq(expected.iter()));
        assert_eq!(host.layers.get("SITE|2"), expected.get("SITE|2"));
    }
}

#[test]
fn source_copy_uses_chain_order_once_then_unlisted_entities_in_stream_order() {
    let mut source = document::Document::new();
    let mut add = || {
        source
            .add_entity(EntityType::Line(document::entities::Line::new()))
            .unwrap()
    };
    let [a, b, c, d] = [add(), add(), add(), add()];
    let model = source.block_records.get_mut("*Model_Space").unwrap();
    model.entity_handles = vec![c, a, c, Handle::NULL];
    let handles: Vec<_> = super::ordered_source_entities(&source)
        .map(|(h, _)| h)
        .collect();
    assert_eq!(handles, [c, a, b, d]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn opening_defers_only_an_unplaced_copy_of_a_loaded_nested_dwg() {
    use super::resolve_xrefs_with_progress;
    let dir = xref_tmpdir("deferred-nested");
    let (mid, inner) = write_nested_fixture(&dir);
    let (mut doc, _) = xref_doc_with("MID", &mid.to_string_lossy());
    doc.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "MID",
        Vector3::ZERO,
    ))))
    .unwrap();
    let mut alias = document::tables::BlockRecord::new("HOST_COPY");
    alias.handle = doc.allocate_handle();
    alias.flags.is_xref = true;
    alias.xref_path = inner.to_string_lossy().into_owned();
    let key = alias.handle;
    doc.block_records.add(alias).unwrap();
    let mut independent = document::tables::BlockRecord::new("STANDALONE");
    independent.handle = doc.allocate_handle();
    independent.flags.is_xref = true;
    independent.xref_path = dir.join("other.dwg").to_string_lossy().into_owned();
    std::fs::copy(&inner, &independent.xref_path).unwrap();
    doc.block_records.add(independent).unwrap();
    let infos = resolve_xrefs_with_progress(&mut doc, &dir, None);
    assert!(infos
        .iter()
        .any(|r| r.name == "HOST_COPY" && r.status == XrefStatus::Deferred));
    assert!(infos
        .iter()
        .any(|r| r.name == "STANDALONE" && r.status == XrefStatus::Loaded));
    let copy = doc.block_records.get("HOST_COPY").unwrap();
    assert!(!copy.flags.is_xref_unloaded && copy.entity_handles.is_empty());

    let scan_key = super::NestedScanKey {
        root_key: key.value(),
        path: super::resolve_path(&copy.xref_path, &dir)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        locator: copy.xref_path.clone(),
        host: doc.source_path.clone(),
    };
    let cached = super::nested_scans()
        .lock()
        .unwrap()
        .get(&scan_key)
        .unwrap();
    assert!(cached.rows.is_empty() && cached.is_current());
    let rows = collect_entries(&doc, &dir, &Default::default());
    assert!(!rows.iter().any(|e| e.name == "HOST_COPY"));
    assert!(rows.iter().any(|e| e.name == "STANDALONE"));
    assert!(std::sync::Arc::ptr_eq(
        &cached,
        &super::nested_scans()
            .lock()
            .unwrap()
            .get(&scan_key)
            .unwrap()
    ));
    doc.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "HOST_COPY",
        Vector3::ZERO,
    ))))
    .unwrap();
    let infos = super::resolve_xrefs_for_keys(&mut doc, &dir, &[key].into_iter().collect());
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert!(doc
        .entities()
        .any(|e| matches!(e, EntityType::Line(line) if line.common.owner_handle == key)));
    strip_resolved_xref_content(&mut doc);
    let bytes = crate::io::save_to_bytes(&doc, "dwg", doc.version).unwrap();
    let mut reopened = crate::io::load_bytes("host.dwg", bytes).unwrap();
    let infos = resolve_xrefs_with_progress(&mut reopened, &dir, None);
    assert!(infos
        .iter()
        .any(|r| r.name == "HOST_COPY" && r.status == XrefStatus::Loaded));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn nested_dwg_session_toggle_keeps_the_parent_and_other_branch_intact() {
    use crate::io::xref_model::{child_key, UnloadKey, UnloadSet};
    let dir = xref_tmpdir("nested-session");
    let (mid, inner) = write_nested_fixture(&dir);
    let before = std::fs::read(&mid).unwrap();
    let (mut doc, first) = xref_doc_with("FIRST", &mid.to_string_lossy());
    let mut other = document::tables::BlockRecord::new("SECOND");
    other.handle = doc.allocate_handle();
    other.flags.is_xref = true;
    other.xref_path = mid.to_string_lossy().into_owned();
    let second = other.handle.value();
    doc.block_records.add(other).unwrap();
    for name in ["FIRST", "SECOND"] {
        doc.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(name, Vector3::ZERO)))).unwrap();
    }
    let count = |doc: &document::Document| doc.entities()
        .filter(|e| matches!(e, EntityType::Line(_))).count();
    let mut hidden = UnloadSet::default();
    for root in [first, second] {
        super::refresh_nested_dwg(&mut doc, &dir, root, &hidden).unwrap();
    }
    assert_eq!(count(&doc), 2);
    let child = UnloadKey::Nested(child_key(first, "INNER", &inner.to_string_lossy()));
    hidden.add_key(child);
    super::refresh_nested_dwg(&mut doc, &dir, first, &hidden).unwrap();
    assert_eq!(count(&doc), 1);
    assert!(!doc.block_records.get("FIRST").unwrap().flags.is_xref_unloaded);
    assert_eq!(std::fs::read(&mid).unwrap(), before);
    hidden.remove_key(&child);
    super::refresh_nested_dwg(&mut doc, &dir, first, &hidden).unwrap();
    assert_eq!(count(&doc), 2);
    assert_eq!(std::fs::read(&mid).unwrap(), before);
}

#[test]
fn nested_stale_propagates_to_parent() {
    // Plan §3.1: a Loaded parent with a Stale nested descendant shows
    // Stale. The nested baseline predates the live mtime (epoch), so the
    // child is Stale and the reverse pass carries it to the parent —
    // without touching Unloaded/Failed rows.
    use std::time::UNIX_EPOCH;
    let dir = xref_tmpdir("staleprop");
    let (mid_path, inner_path) = write_nested_fixture(&dir);
    let (doc, mid_key) = xref_doc_with("MID", &mid_path.to_string_lossy());
    let inner_key = child_key(mid_key, "INNER", &inner_path.to_string_lossy());
    let mut prev = std::collections::HashMap::new();
    prev.insert(
        inner_key,
        crate::io::xref_model::RefBaseline::Modified(UNIX_EPOCH),
    );
    let entries =
        collect_entries_with_prev(&doc, &dir, &std::collections::HashSet::new(), &prev);
    let inner = entries
        .iter()
        .find(|e| e.key == inner_key)
        .expect("nested INNER listed");
    assert_eq!(inner.status, RefStatus::Stale);
    let mid = entries
        .iter()
        .find(|e| e.key == mid_key)
        .expect("MID listed");
    assert_eq!(mid.status, RefStatus::Stale, "parent reflects stale child");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn xref_end_to_end_engine_lifecycle() {
    // One true integration pass over a real DWG fixture (nested xref +
    // referenced image + unreferenced PDF): attach-equivalent list →
    // unload → targeted reload → detach. Catches integration skew that
    // unit tests on single ops cannot.
    use document::objects::{ImageDefinition, ObjectType, UnderlayDefinition};
    let dir = xref_tmpdir("e2e");
    let (mid_path, _) = write_nested_fixture(&dir);
    std::fs::write(dir.join("img.png"), b"fake-png").unwrap();
    let (mut doc, mid_key) = xref_doc_with("MID", &mid_path.to_string_lossy());
    // Referenced image → Loaded entry.
    let img_h = doc.allocate_handle();
    let mut img_def = ImageDefinition::with_dimensions("img.png", 8, 8);
    img_def.handle = img_h;
    doc.objects
        .insert(img_h, ObjectType::ImageDefinition(img_def));
    let mut img = document::entities::RasterImage::new(
        "img.png",
        document::types::Vector3::ZERO,
        8.0,
        8.0,
    );
    img.definition_handle = Some(img_h);
    doc.add_entity(document::EntityType::RasterImage(Box::new(img)))
        .unwrap();
    // Unreferenced PDF definition → listed, never merged.
    let pdf_h = doc.allocate_handle();
    let mut pdf_def = UnderlayDefinition::pdf("doc.pdf", "1");
    pdf_def.handle = pdf_h;
    doc.objects
        .insert(pdf_h, ObjectType::UnderlayDefinition(pdf_def));

    let empty = std::collections::HashSet::new();
    let no_prev = std::collections::HashMap::new();
    // 1. List: everything visible with the right statuses.
    let listed = collect_entries_with_prev(&doc, &dir, &empty, &no_prev);
    assert!(listed
        .iter()
        .any(|e| e.name == "MID" && e.status == RefStatus::Loaded));
    assert!(listed
        .iter()
        .any(|e| e.name == "INNER" && e.parent_key.is_some()));
    assert!(listed
        .iter()
        .any(|e| e.name == "img.png" && e.status == RefStatus::Loaded));
    assert!(listed
        .iter()
        .any(|e| e.name == "doc.pdf" && e.status == RefStatus::Unreferenced));
    // 2. Unload: definition retained, content marked.
    unload_reference(&mut doc, mid_key).expect("unload");
    let mut unloaded = std::collections::HashSet::new();
    unloaded.insert(crate::io::xref_model::UnloadKey::Direct(mid_key));
    let listed = collect_entries_with_prev(&doc, &dir, &unloaded, &no_prev);
    assert!(listed
        .iter()
        .any(|e| e.name == "MID" && e.status == RefStatus::Unloaded));
    assert!(
        doc.block_records.get("MID").is_some(),
        "definition retained"
    );
    // 3. Targeted reload: back to Loaded.
    let mut handles = HashSet::default();
    handles.insert(doc.block_records.get("MID").unwrap().handle);
    let infos = resolve_xrefs_for_keys(&mut doc, &dir, &handles);
    assert!(infos.iter().any(|i| i.name == "MID"));
    let listed = collect_entries_with_prev(&doc, &dir, &empty, &no_prev);
    assert!(listed
        .iter()
        .any(|e| e.name == "MID" && e.status == RefStatus::Loaded));
    // 4. Detach: instances, definition, and nested rows all gone.
    detach_reference(&mut doc, mid_key).expect("detach");
    let listed = collect_entries_with_prev(&doc, &dir, &empty, &no_prev);
    assert!(!listed.iter().any(|e| e.name == "MID" || e.name == "INNER"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn set_ref_path_stores_verbatim() {
    let (mut doc, key) = xref_doc_with("PLAN", "old/path.dwg");
    set_ref_path(&mut doc, key, "new\\raw path.dwg").expect("set path");
    let br = doc.block_records.get("PLAN").unwrap();
    assert_eq!(br.xref_path, "new\\raw path.dwg");
}

#[test]
fn apply_pathtype_across_drives_errors() {
    let (mut doc, key) = xref_doc_with("PLAN", "D:/Lib/plan.dwg");
    let host = std::path::Path::new("C:/Drawings/host.dwg");
    let err = apply_pathtype(&mut doc, key, Pathtype::Relative, host).unwrap_err();
    assert_eq!(err, "XREF: cannot make path relative across drives.");
}

#[test]
#[cfg(windows)]
fn apply_pathtype_full_resolves_existing_relative_path() {
    let (mut doc, key) = xref_doc_with("PLAN", "refs/plan.dwg");
    let host = std::path::Path::new("C:/Drawings/host.dwg");
    apply_pathtype(&mut doc, key, Pathtype::Full, host).expect("full path");
    assert_eq!(
        doc.block_records.get("PLAN").unwrap().xref_path,
        "C:/Drawings/refs/plan.dwg"
    );
}

#[test]
fn overlay_on_image_errors() {
    use document::objects::{ImageDefinition, ObjectType};
    let mut doc = document::Document::new();
    let h = doc.allocate_handle();
    let mut def = ImageDefinition::with_dimensions("img.png", 8, 8);
    def.handle = h;
    doc.objects.insert(h, ObjectType::ImageDefinition(def));
    let err = set_ref_type(&mut doc, h.value(), RefType::Overlay).unwrap_err();
    assert_eq!(err, "XREF: overlays apply to drawing references only.");
}

#[test]
fn ref_type_attach_reachable_roundtrip() {
    // F10: `set_ref_type(Attach)` (palette Type control, Attach
    // direction) flips an overlay back to a full attach.
    let (mut doc, key) = xref_doc_with("PLAN", "plan.dwg");
    set_ref_type(&mut doc, key, RefType::Overlay).expect("to overlay");
    assert!(doc.block_records.get("PLAN").unwrap().flags.is_xref_overlay);
    let name = set_ref_type(&mut doc, key, RefType::Attach).expect("to attach");
    assert_eq!(name, "PLAN");
    let br = doc.block_records.get("PLAN").unwrap();
    assert!(br.flags.is_xref && !br.flags.is_xref_overlay);
}

#[test]
fn unload_drops_merged_entities_keeps_definition() {
    let (mut doc, key) = xref_doc_with("PLAN", "missing.dwg");
    let br_h = doc.block_records.get("PLAN").unwrap().handle;
    let mut line = document::entities::Line::new();
    line.common.handle = document::types::Handle::NULL;
    line.common.owner_handle = br_h;
    doc.add_entity(document::EntityType::Line(line)).unwrap();
    assert_eq!(
        doc.block_records.get("PLAN").unwrap().entity_handles.len(),
        1
    );
    unload_reference(&mut doc, key).expect("unload");
    assert!(doc.block_records.get("PLAN").is_some());
    let owned: Vec<_> = doc
        .entities()
        .filter(|e| e.common().owner_handle == br_h)
        .collect();
    assert!(owned.is_empty());
}

#[test]
fn a_reload_relinks_dimension_references_to_the_new_copies() {
    use document::objects::{
        AssocDimensionAssociation, AssocDimensionReference, AssociativeData, AssociativeObject,
        ObjectType,
    };
    let dir = xref_tmpdir("relink");
    let mut source = document::Document::new();
    let mut line = document::entities::Line::new();
    line.end = document::types::Vector3::new(5.0, 0.0, 0.0);
    line.common.owner_handle = source.header.model_space_block_handle;
    let source_line = source.add_entity(document::EntityType::Line(line)).unwrap();
    let path = dir.join("walls.dwg");
    let write = |doc: &document::Document| {
        std::fs::write(
            &path,
            crate::io::save_to_bytes(doc, "dwg", doc.version).unwrap(),
        )
        .unwrap();
    };
    write(&source);

    // Handles of its own, so the session map is not shared with other tests.
    let mut doc = document::Document::new();
    for _ in 0..4096 {
        doc.allocate_handle();
    }
    let mut br = document::tables::BlockRecord::new("WALLS");
    br.flags.is_xref = true;
    br.xref_path = path.to_string_lossy().into_owned();
    br.handle = doc.allocate_handle();
    let br_handle = br.handle;
    doc.block_records.add(br).unwrap();
    let keys: HashSet<_> = [br_handle].into_iter().collect();
    let copy = |doc: &document::Document| {
        doc.entities()
            .find(|e| {
                e.common().owner_handle == br_handle
                    && matches!(e, document::EntityType::Line(_))
            })
            .map(|e| e.common().handle)
            .unwrap()
    };
    resolve_xrefs_for_keys(&mut doc, &dir, &keys);
    let first = copy(&doc);
    let association_handle = doc.allocate_handle();
    let mut association = AssociativeObject::new("ACDBDIMASSOC", "AcDbDimAssoc");
    association.handle = association_handle;
    let mut references: [Vec<AssocDimensionReference>; 4] = Default::default();
    references[0].push(AssocDimensionReference {
        xrefs: vec![first],
        ..Default::default()
    });
    association.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
        references,
        ..Default::default()
    });
    doc.objects
        .insert(association_handle, ObjectType::Associative(association));

    if let Some(document::EntityType::Line(line)) = source.get_entity_mut(source_line) {
        line.end.x = 6.0;
    }
    write(&source);
    resolve_xrefs_for_keys(&mut doc, &dir, &keys);
    let second = copy(&doc);
    assert_ne!(first, second, "the reload merged a fresh copy");
    let Some(ObjectType::Associative(object)) = doc.objects.get(&association_handle) else {
        panic!("association kept");
    };
    let AssociativeData::DimensionAssociation(association) = &object.data else {
        panic!("dimension association");
    };
    assert_eq!(association.references[0][0].xrefs, vec![second]);
    let relinked = doc.get_entity(second).unwrap();
    assert!(relinked.common().reactors.contains(&association_handle));
    std::fs::remove_dir_all(&dir).ok();
}

use super::{ensure_block_entities, merged_copies, strip_resolved_xref_content};
use document::types::{Handle, Vector3};
use document::EntityType;

/// Removing many entities at once leaves the drawing exactly as removing
/// each with `Document::remove_entity` does: the entities, the objects
/// they own through an owner chain (an extension dictionary and what it
/// holds), and nothing else; an extended entity takes the cascading path.
#[test]
fn bulk_removal_matches_removing_each_entity() {
    use document::entities::{EntityCommon, ExtendedEntity, ExtendedEntityData};
    use document::objects::{ObjectType, XRecord};
    let mut doc = document::Document::new();
    let model = doc.header.model_space_block_handle;
    let mut handles = Vec::new();
    for i in 0..300 {
        let mut line = document::entities::Line::new();
        line.end = Vector3::new(i as f64, 1.0, 0.0);
        line.common.owner_handle = model;
        handles.push(doc.add_entity(EntityType::Line(line)).unwrap());
    }
    // Every fifth line owns an extension dictionary holding a record.
    for &line in handles.iter().step_by(5) {
        let dictionary = doc.ensure_extension_dictionary(line);
        let record = doc.allocate_handle();
        let mut xrecord = XRecord::new();
        (xrecord.handle, xrecord.owner) = (record, dictionary);
        doc.objects.insert(record, ObjectType::XRecord(xrecord));
    }
    let mut camera = EntityCommon::new();
    camera.owner_handle = model;
    let camera = doc
        .add_entity(EntityType::Extended(Box::new(ExtendedEntity {
            common: camera,
            data: ExtendedEntityData::Camera {
                view_handle: Handle::NULL,
            },
        })))
        .unwrap();
    // A record no removed entity owns stays.
    let kept_record = doc.allocate_handle();
    let mut xrecord = XRecord::new();
    (xrecord.handle, xrecord.owner) = (kept_record, model);
    doc.objects.insert(kept_record, ObjectType::XRecord(xrecord));
    // Every other line (half of the owners) and the camera go.
    let mut doomed: Vec<Handle> = handles.iter().copied().step_by(2).collect();
    doomed.push(camera);

    let mut each = doc.clone();
    for &handle in &doomed {
        each.remove_entity(handle);
    }
    let mut bulk = doc.clone();
    super::remove_entities(&mut bulk, doomed.clone());

    let entity_handles = |d: &document::Document| {
        let mut v: Vec<u64> = d.entities().map(|e| e.common().handle.value()).collect();
        v.sort_unstable();
        v
    };
    let object_handles = |d: &document::Document| {
        let mut v: Vec<u64> = d.objects.keys().map(|h| h.value()).collect();
        v.sort_unstable();
        v
    };
    assert_eq!(entity_handles(&bulk), entity_handles(&each));
    assert_eq!(object_handles(&bulk), object_handles(&each));
    assert_eq!(entity_handles(&bulk).len(), 150);
    assert!(doomed.iter().all(|h| bulk.get_entity(*h).is_none()));
    assert!(bulk.objects.contains_key(&kept_record));
    // The owners that stay keep their dictionary and record.
    assert_eq!(object_handles(&bulk).len(), object_handles(&doc).len() - 30 * 2);
}

/// A host with a dimension association on the line of a DWG xref, as a
/// session leaves it: the INSERT that places the xref, then the host's
/// copy of the line.
struct DimensionedXref {
    dir: std::path::PathBuf,
    path: std::path::PathBuf,
    source: document::Document,
    source_line: Handle,
    host: document::Document,
    br_handle: Handle,
    insert: Handle,
    association: Handle,
}

impl DimensionedXref {
    /// `spare` handles are allocated first, so the session map of the
    /// copies is this fixture's own.
    fn new(tag: &str, spare: usize) -> Self {
        use document::objects::{
            AssocDimensionAssociation, AssocDimensionReference, AssociativeData,
            AssociativeObject, ObjectType,
        };
        let dir = xref_tmpdir(tag);
        let mut source = document::Document::new();
        let mut line = document::entities::Line::new();
        line.end = Vector3::new(5.0, 0.0, 0.0);
        line.common.owner_handle = source.header.model_space_block_handle;
        let source_line = source.add_entity(EntityType::Line(line)).unwrap();
        let path = dir.join("walls.dwg");
        let mut host = document::Document::new();
        for _ in 0..spare {
            host.allocate_handle();
        }
        let mut br = document::tables::BlockRecord::new("WALLS");
        br.flags.is_xref = true;
        br.xref_path = path.to_string_lossy().into_owned();
        br.handle = host.allocate_handle();
        let br_handle = br.handle;
        host.block_records.add(br).unwrap();
        ensure_block_entities(&mut host, "WALLS");
        let mut insert = document::entities::Insert::new("WALLS", Vector3::ZERO);
        insert.common.owner_handle = host.header.model_space_block_handle;
        let insert = host.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let mut fixture = Self {
            dir,
            path,
            source,
            source_line,
            host,
            br_handle,
            insert,
            association: Handle::NULL,
        };
        fixture.write_source();
        let keys: HashSet<_> = [br_handle].into_iter().collect();
        resolve_xrefs_for_keys(&mut fixture.host, &fixture.dir, &keys);
        let copy = Self::copy_of_the_line(&fixture.host);

        let association = fixture.host.allocate_handle();
        let mut object = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
        object.handle = association;
        let mut references: [Vec<AssocDimensionReference>; 4] = Default::default();
        references[0].push(AssocDimensionReference {
            class_name: "AcDbOsnapPointRef".to_owned(),
            osnap_type: 1,
            xrefs: vec![insert, copy],
            ..Default::default()
        });
        object.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
            associativity: 1,
            references,
            ..Default::default()
        });
        fixture
            .host
            .objects
            .insert(association, ObjectType::Associative(object));
        fixture.association = association;
        fixture
    }

    fn write_source(&self) {
        let bytes = crate::io::save_to_bytes(&self.source, "dwg", self.source.version).unwrap();
        std::fs::write(&self.path, bytes).unwrap();
    }

    /// The host's copy of the xref's line.
    fn copy_of_the_line(host: &document::Document) -> Handle {
        let br = host.block_records.get("WALLS").unwrap().handle;
        host.entities()
            .find(|e| e.common().owner_handle == br && matches!(e, EntityType::Line(_)))
            .map(|e| e.common().handle)
            .expect("the xref is loaded")
    }

    /// The first reference of the only dimension association of `doc`.
    fn reference(doc: &document::Document) -> document::objects::AssocDimensionReference {
        Self::reference_at(doc, 0)
    }

    /// The reference in `slot` of the only dimension association of `doc`.
    fn reference_at(
        doc: &document::Document,
        slot: usize,
    ) -> document::objects::AssocDimensionReference {
        use document::objects::{AssociativeData, ObjectType};
        doc.objects
            .values()
            .find_map(|object| match object {
                ObjectType::Associative(object) => match &object.data {
                    AssociativeData::DimensionAssociation(association) => {
                        association.references[slot].first().cloned()
                    }
                    _ => None,
                },
                _ => None,
            })
            .expect("the dimension association")
    }

    /// The host as a save writes it and another session reads it.
    fn reopened(&self, format: &str) -> document::Document {
        let mut saved = self.host.clone();
        strip_resolved_xref_content(&mut saved);
        let bytes = crate::io::save_to_bytes(&saved, format, saved.version).unwrap();
        // Nothing is left of the copies of the session that saved it.
        merged_copies().lock().unwrap().take(&self.host, self.br_handle);
        let host_path = self.dir.join(format!("host.{format}"));
        let mut reopened = crate::io::load_bytes_finalized(&host_path, bytes).unwrap();
        let br = reopened.block_records.get("WALLS").unwrap().handle;
        let keys: HashSet<_> = [br].into_iter().collect();
        resolve_xrefs_for_keys(&mut reopened, &self.dir, &keys);
        reopened
    }
}

/// A file does not hold the objects of an xref, and the copies a session
/// works with have handles of that session. What the file keeps of a
/// reference to one is the INSERT of the xref and the handle the object
/// has in the xref's own drawing.
#[test]
fn a_saved_host_keeps_a_dimension_reference_by_the_handle_in_the_xref_drawing() {
    let fixture = DimensionedXref::new("stored", 8192);
    let mut saved = fixture.host.clone();
    strip_resolved_xref_content(&mut saved);
    let stored = DimensionedXref::reference(&saved);
    assert_eq!(stored.xrefs, vec![fixture.insert]);
    assert_eq!(
        stored.xref_paths,
        vec![format!("{:X}", fixture.source_line.value())]
    );
    // The open drawing is not touched: it still follows its copy.
    let open = DimensionedXref::reference(&fixture.host);
    assert_eq!(
        open.xrefs,
        vec![
            fixture.insert,
            DimensionedXref::copy_of_the_line(&fixture.host)
        ]
    );
    assert!(open.xref_paths.is_empty());
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_reopened_host_points_the_dimension_reference_at_the_xref_copy() {
    for (format, spare) in [("dwg", 12288), ("dxf", 16384)] {
        let fixture = DimensionedXref::new(&format!("reopen_{format}"), spare);
        let reopened = fixture.reopened(format);
        let copy = DimensionedXref::copy_of_the_line(&reopened);
        let reference = DimensionedXref::reference(&reopened);
        assert_eq!(reference.xrefs, vec![fixture.insert, copy], "{format}");
        assert!(reference.xref_paths.is_empty(), "{format}");
        let reactors = &reopened.get_entity(copy).unwrap().common().reactors;
        assert!(reactors.contains(&fixture.association), "{format}");
        std::fs::remove_dir_all(&fixture.dir).ok();
    }
}

/// The case of the report: the host is saved and reopened, the source
/// changes, and the xref is reloaded.
#[test]
fn a_reload_after_the_host_was_reopened_keeps_the_dimension_on_the_xref_line() {
    let mut fixture = DimensionedXref::new("reopen_reload", 20480);
    let mut reopened = fixture.reopened("dwg");
    let first = DimensionedXref::copy_of_the_line(&reopened);
    if let Some(EntityType::Line(line)) = fixture.source.get_entity_mut(fixture.source_line) {
        line.end.x = 6.0;
    }
    fixture.write_source();
    let br = reopened.block_records.get("WALLS").unwrap().handle;
    let keys: HashSet<_> = [br].into_iter().collect();
    resolve_xrefs_for_keys(&mut reopened, &fixture.dir, &keys);
    let second = DimensionedXref::copy_of_the_line(&reopened);
    assert_ne!(first, second, "the reload merged a fresh copy");
    let Some(EntityType::Line(line)) = reopened.get_entity(second) else {
        panic!("the copy is a line");
    };
    assert_eq!(line.end.x, 6.0);
    let reference = DimensionedXref::reference(&reopened);
    assert_eq!(reference.xrefs, vec![fixture.insert, second]);
    let reactors = &reopened.get_entity(second).unwrap().common().reactors;
    assert!(reactors.contains(&fixture.association));
    std::fs::remove_dir_all(&fixture.dir).ok();
}

/// An object the xref no longer has leaves the reference as it was read.
#[test]
fn a_reference_to_an_object_the_xref_lost_stays_as_it_was_saved() {
    let mut fixture = DimensionedXref::new("lost", 24576);
    let mut saved = fixture.host.clone();
    strip_resolved_xref_content(&mut saved);
    let bytes = crate::io::save_to_bytes(&saved, "dwg", saved.version).unwrap();
    merged_copies().lock().unwrap().take(&fixture.host, fixture.br_handle);
    // The source is drawn again: its line has another handle.
    let stored = format!("{:X}", fixture.source_line.value());
    fixture.source = document::Document::new();
    for _ in 0..64 {
        fixture.source.allocate_handle();
    }
    let mut line = document::entities::Line::new();
    line.end = Vector3::new(5.0, 0.0, 0.0);
    line.common.owner_handle = fixture.source.header.model_space_block_handle;
    let redrawn = fixture.source.add_entity(EntityType::Line(line)).unwrap();
    assert_ne!(redrawn, fixture.source_line);
    fixture.write_source();
    let host_path = fixture.dir.join("host.dwg");
    let mut reopened = crate::io::load_bytes_finalized(&host_path, bytes).unwrap();
    let br = reopened.block_records.get("WALLS").unwrap().handle;
    let keys: HashSet<_> = [br].into_iter().collect();
    resolve_xrefs_for_keys(&mut reopened, &fixture.dir, &keys);
    let reference = DimensionedXref::reference(&reopened);
    assert_eq!(reference.xrefs, vec![fixture.insert]);
    assert_eq!(reference.xref_paths, vec![stored]);
    std::fs::remove_dir_all(&fixture.dir).ok();
}

/// A reference to an object in a block of the xref goes through the
/// INSERT of that block inside the xref. The file keeps a handle for each
/// step after the INSERT of the xref itself.
#[test]
fn a_reference_through_a_block_of_the_xref_keeps_a_handle_for_each_step() {
    use document::objects::{AssocDimensionReference, AssociativeData, ObjectType};
    let mut fixture = DimensionedXref::new("nested", 28672);
    // The source gets a block that holds a line, and a reference of it.
    let mut post = document::tables::BlockRecord::new("POST");
    post.handle = fixture.source.allocate_handle();
    let post_handle = post.handle;
    fixture.source.block_records.add(post).unwrap();
    ensure_block_entities(&mut fixture.source, "POST");
    let mut inner = document::entities::Line::new();
    inner.end = Vector3::new(0.0, 3.0, 0.0);
    inner.common.owner_handle = post_handle;
    let inner = fixture.source.add_entity(EntityType::Line(inner)).unwrap();
    let mut placed = document::entities::Insert::new("POST", Vector3::new(2.0, 0.0, 0.0));
    placed.common.owner_handle = fixture.source.header.model_space_block_handle;
    let placed = fixture
        .source
        .add_entity(EntityType::Insert(Box::new(placed)))
        .unwrap();
    fixture.write_source();
    let keys: HashSet<_> = [fixture.br_handle].into_iter().collect();
    resolve_xrefs_for_keys(&mut fixture.host, &fixture.dir, &keys);

    // The host's copies of those two: the INSERT in the xref's block and
    // the line in the block it places.
    let steps = |host: &document::Document| -> Vec<Handle> {
        let walls = host.block_records.get("WALLS").unwrap().handle;
        let (insert, block) = host
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(insert) if insert.common.owner_handle == walls => Some((
                    insert.common.handle,
                    host.block_records.get(&insert.block_name)?.handle,
                )),
                _ => None,
            })
            .expect("the copy of the INSERT");
        let line = host
            .entities()
            .find(|e| e.common().owner_handle == block && matches!(e, EntityType::Line(_)))
            .map(|e| e.common().handle)
            .expect("the copy of the line");
        vec![insert, line]
    };
    let chain: Vec<Handle> = std::iter::once(fixture.insert)
        .chain(steps(&fixture.host))
        .collect();
    let Some(ObjectType::Associative(object)) =
        fixture.host.objects.get_mut(&fixture.association)
    else {
        panic!("the association");
    };
    let AssociativeData::DimensionAssociation(association) = &mut object.data else {
        panic!("a dimension association");
    };
    association.associativity |= 2;
    association.references[1].push(AssocDimensionReference {
        class_name: "AcDbOsnapPointRef".to_owned(),
        osnap_type: 1,
        xrefs: chain,
        ..Default::default()
    });

    let mut saved = fixture.host.clone();
    strip_resolved_xref_content(&mut saved);
    let stored = DimensionedXref::reference_at(&saved, 1);
    assert_eq!(stored.xrefs, vec![fixture.insert]);
    assert_eq!(
        stored.xref_paths,
        vec![
            format!("{:X}", placed.value()),
            format!("{:X}", inner.value())
        ]
    );

    let reopened = fixture.reopened("dwg");
    let linked = DimensionedXref::reference_at(&reopened, 1);
    let expected: Vec<Handle> = std::iter::once(fixture.insert)
        .chain(steps(&reopened))
        .collect();
    assert_eq!(linked.xrefs, expected);
    assert!(linked.xref_paths.is_empty());
    std::fs::remove_dir_all(&fixture.dir).ok();
}

#[test]
fn a_reloaded_reference_ends_its_definition_after_the_merged_body() {
    // A reload replaces the definition body. The terminator written before
    // the merge belongs after the imported entities, not below them.
    let dir = xref_tmpdir("endorder");
    let mut source = document::Document::new();
    let mut line = document::entities::Line::new();
    line.start = document::types::Vector3::ZERO;
    line.end = document::types::Vector3::new(5.0, 0.0, 0.0);
    line.common.owner_handle = source.header.model_space_block_handle;
    source.add_entity(document::EntityType::Line(line)).unwrap();
    let bytes = crate::io::save_to_bytes(&source, "dwg", source.version).unwrap();
    let path = dir.join("order.dwg");
    std::fs::write(&path, &bytes).unwrap();

    let (mut doc, key) = xref_doc_with("ORDER", &path.to_string_lossy());
    let mut keys = HashSet::default();
    keys.insert(document::types::Handle::new(key));
    let infos = resolve_xrefs_for_keys(&mut doc, &dir, &keys);
    assert!(infos
        .iter()
        .any(|info| info.name == "ORDER" && info.status == XrefStatus::Loaded));

    let record = doc.block_records.get("ORDER").expect("the record exists");
    let marker = record.block_entity_handle.value();
    let end = record.block_end_handle.value();
    let body: Vec<_> = record
        .entity_handles
        .iter()
        .map(|handle| handle.value())
        .collect();
    assert!(!body.is_empty(), "the reload merged the source body");
    assert!(body.iter().all(|handle| *handle > marker));
    let last = body.iter().max().copied().unwrap();
    assert!(
        end > last,
        "the ENDBLK follows the merged body: body {body:?}, end {end}"
    );
    assert!(matches!(
        doc.get_entity(document::types::Handle::new(end)),
        Some(document::EntityType::BlockEnd(_))
    ));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn detach_erases_inserts_and_definition() {
    let (mut doc, key) = xref_doc_with("PLAN", "missing.dwg");
    let ins = document::entities::Insert::new("PLAN", document::types::Vector3::ZERO);
    doc.add_entity(document::EntityType::Insert(Box::new(ins))).unwrap();
    detach_reference(&mut doc, key).expect("detach");
    assert!(doc.block_records.get("PLAN").is_none());
    assert!(!doc.entities().any(|e| matches!(
        e,
        document::EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case("PLAN")
    )));
}

/// A drawing with PLAN attached, and a viewport that freezes the layer
/// `PLAN|E-LITE` and gives it a colour and the linetype `PLAN|DASHED`.
fn viewport_on_xref_layer(
    tag: &str,
) -> (
    std::path::PathBuf,
    document::Document,
    u64,
    document::Handle,
) {
    use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
    let dir = xref_tmpdir(tag);
    let mut source = document::Document::new();
    let mut dashed = document::tables::LineType::new("DASHED");
    dashed.handle = source.allocate_handle();
    source.line_types.add(dashed).unwrap();
    for name in ["A-WALL", "E-LITE"] {
        let mut layer = document::tables::Layer::new(name);
        layer.handle = source.allocate_handle();
        source.layers.add(layer).unwrap();
        let mut line = document::entities::Line::new();
        line.common.layer = name.into();
        source.add_entity(document::EntityType::Line(line)).unwrap();
    }
    let path = dir.join("plan.dwg");
    std::fs::write(&path, document::DwgWriter::write_to_vec(&source).unwrap()).unwrap();
    let (mut doc, key) = xref_doc_with("PLAN", &path.to_string_lossy());
    reload_plan(&mut doc, key, &dir);
    let layer = doc.layers.get("PLAN|E-LITE").unwrap().handle;
    let linetype = doc.line_types.get("PLAN|DASHED").unwrap().handle;
    let mut viewport = document::entities::Viewport::new();
    viewport.frozen_layers.push(layer);
    let viewport = doc
        .add_entity(document::EntityType::Viewport(Box::new(viewport)))
        .unwrap();
    for (kind, value) in [
        (Kind::LayerViewportColorOverride, Value::Int32(8)),
        (Kind::LayerViewportLinetypeOverride, Value::Handle(linetype)),
    ] {
        assert!(doc.set_layer_viewport_override(layer, kind, viewport, value));
    }
    (dir, doc, key, viewport)
}

fn reload_plan(doc: &mut document::Document, key: u64, dir: &std::path::Path) {
    let keys = [document::types::Handle::new(key)].into_iter().collect();
    let infos = resolve_xrefs_for_keys(doc, dir, &keys);
    assert_eq!(infos[0].status, XrefStatus::Loaded);
}

/// `viewport` freezes the layer `name` and no other, and still has its
/// colour on it.
fn assert_viewport_layer(doc: &document::Document, viewport: document::Handle, name: &str) {
    use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
    let layer = doc.layers.get(name).unwrap().handle;
    let Some(document::EntityType::Viewport(entity)) = doc.get_entity(viewport) else {
        panic!("the viewport is gone");
    };
    assert_eq!(entity.frozen_layers, [layer]);
    assert_eq!(
        doc.layer_viewport_overrides(layer, Kind::LayerViewportColorOverride),
        [(viewport, Value::Int32(8))]
    );
}

fn assert_viewport_linetype(doc: &document::Document, viewport: document::Handle) {
    use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
    let layer = doc.layers.get("PLAN|E-LITE").unwrap().handle;
    let linetype = doc.line_types.get("PLAN|DASHED").unwrap().handle;
    assert_eq!(
        doc.layer_viewport_overrides(layer, Kind::LayerViewportLinetypeOverride),
        [(viewport, Value::Handle(linetype))]
    );
}

#[test]
fn xref_rename_keeps_viewport_overrides_through_reload() {
    let (dir, mut doc, key, viewport) = viewport_on_xref_layer("vp_rename");
    let layer = doc.layers.get("PLAN|E-LITE").unwrap().handle;
    let linetype = doc.line_types.get("PLAN|DASHED").unwrap().handle;
    super::rename_reference(&mut doc, key, "Site").unwrap();
    assert_viewport_layer(&doc, viewport, "Site|E-LITE");
    reload_plan(&mut doc, key, &dir);
    assert_eq!(doc.layers.get("Site|E-LITE").unwrap().handle, layer);
    assert_eq!(doc.line_types.get("Site|DASHED").unwrap().handle, linetype);
    assert_viewport_layer(&doc, viewport, "Site|E-LITE");
    assert!(!doc.layers.contains("PLAN|E-LITE"));
    for ext in ["dwg", "dxf"] {
        let bytes = crate::io::save_to_bytes(&doc, ext, doc.version).unwrap();
        let mut opened = crate::io::load_bytes(&format!("host.{ext}"), bytes).unwrap();
        let owner = opened.block_records.get("Site").unwrap().handle;
        let layer = opened.layers.get("Site|E-LITE").unwrap();
        let dashed = opened.line_types.get("Site|DASHED").unwrap();
        assert_eq!(layer.xref_block_record_handle, owner, "{ext}");
        assert_eq!(dashed.xref_block_record_handle, owner, "{ext}");
        reload_plan(&mut opened, owner.value(), &dir);
        assert_viewport_layer(&opened, viewport, "Site|E-LITE");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_reload_keeps_viewport_freezes_and_overrides_on_xref_layers() {
    for visretain in [true, false] {
        let (dir, mut doc, key, viewport) = viewport_on_xref_layer("vp_reload");
        doc.header.retain_xref_visibility = visretain;
        reload_plan(&mut doc, key, &dir);
        assert_viewport_layer(&doc, viewport, "PLAN|E-LITE");
        assert_viewport_linetype(&doc, viewport);
        let handles: HashSet<_> = doc.layers.iter().map(|layer| layer.handle).collect();
        assert_eq!(
            handles.len(),
            doc.layers.iter().count(),
            "each layer has a handle of its own"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn a_reload_gives_a_handle_to_an_xref_layer_that_had_none() {
    let (dir, mut doc, key, _) = viewport_on_xref_layer("vp_null");
    doc.layers.get_mut("PLAN|A-WALL").unwrap().handle = document::Handle::NULL;
    reload_plan(&mut doc, key, &dir);
    assert!(!doc.layers.get("PLAN|A-WALL").unwrap().handle.is_null());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_saved_drawing_opens_with_its_viewport_freezes_on_xref_layers() {
    let (dir, mut doc, _, viewport) = viewport_on_xref_layer("vp_open");
    super::strip_resolved_xref_content(&mut doc);
    let bytes = document::DwgWriter::write_to_vec(&doc).unwrap();
    let mut opened = document::DwgReader::from_stream(std::io::Cursor::new(bytes))
        .read()
        .unwrap();
    let infos = super::resolve_xrefs(&mut opened, &dir);
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert_viewport_layer(&opened, viewport, "PLAN|E-LITE");
    assert_viewport_linetype(&opened, viewport);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_bind_keeps_viewport_freezes_and_overrides_on_the_bound_layers() {
    let (dir, mut doc, key, viewport) = viewport_on_xref_layer("vp_bind");
    super::bind_reference(&mut doc, key, &dir, &dir).expect("bind");
    assert_viewport_layer(&doc, viewport, "PLAN$0$E-LITE");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn visretain_snapshot_restore_roundtrip() {
    // VISRETAIN=1 reload path: host-side overrides on `name|*` layers
    // must survive purge + re-merge. Exercises the mechanism directly:
    // snapshot → mutate to defaults → restore → overrides back.
    let (mut doc, _) = xref_doc_with("PLAN", "plan.dwg");
    let mut layer = document::tables::Layer::new("PLAN|WALLS");
    layer.flags.off = true;
    layer.flags.frozen = true;
    layer.color = document::types::Color::from_index(1);
    doc.layers.add_or_replace(layer);
    let kept = snapshot_dependent_layers(&doc, "PLAN");
    assert!(kept.contains_key("PLAN|WALLS"));
    // Simulate the purge + file-default re-merge.
    doc.layers.remove("PLAN|WALLS");
    doc.layers
        .add_or_replace(document::tables::Layer::new("PLAN|WALLS"));
    assert!(!doc.layers.get("PLAN|WALLS").unwrap().flags.off);
    restore_dependent_layers(&mut doc, "PLAN", kept);
    let back = doc.layers.get("PLAN|WALLS").unwrap();
    assert!(back.flags.off, "off override restored");
    assert!(back.flags.frozen, "frozen override restored");
    assert_eq!(back.color, document::types::Color::from_index(1));
}

#[test]
fn visretain_restore_ignores_deleted_layers() {
    // Layers gone from the new file version stay gone — restore only
    // touches entries present post-merge, never resurrects.
    let (mut doc, _) = xref_doc_with("PLAN", "plan.dwg");
    let mut layer = document::tables::Layer::new("PLAN|GONE");
    layer.flags.off = true;
    doc.layers.add_or_replace(layer);
    let kept = snapshot_dependent_layers(&doc, "PLAN");
    doc.layers.remove("PLAN|GONE");
    restore_dependent_layers(&mut doc, "PLAN", kept);
    assert!(doc.layers.get("PLAN|GONE").is_none());
}

#[test]
fn replace_prefix_rewrites_all() {
    let (mut doc, _) = xref_doc_with("PLAN", "refs/old/plan.dwg");
    let n = replace_path_prefix(&mut doc, "refs/old", "refs/new");
    assert_eq!(n, 1);
    assert_eq!(
        doc.block_records.get("PLAN").unwrap().xref_path,
        "refs/new/plan.dwg"
    );
}

#[test]
fn replace_prefix_dotdot_saved_path() {
    // `..`-laden saved path normalizes to the old prefix; the splice must
    // follow normalized components, not raw bytes.
    let (mut doc, _) = xref_doc_with("PLAN", "refs/a/../old/plan.dwg");
    let n = replace_path_prefix(&mut doc, "refs/old", "refs/new");
    assert_eq!(n, 1);
    assert_eq!(
        doc.block_records.get("PLAN").unwrap().xref_path,
        "refs/new/plan.dwg"
    );
}

#[test]
#[cfg(windows)]
fn replace_prefix_case_folded_match() {
    let (mut doc, _) = xref_doc_with("PLAN", "REFS/OLD/plan.dwg");
    let n = replace_path_prefix(&mut doc, "refs/old", "refs/new");
    assert_eq!(n, 1);
    assert_eq!(
        doc.block_records.get("PLAN").unwrap().xref_path,
        "refs/new/plan.dwg"
    );
}

#[test]
fn replace_prefix_multibyte_no_panic() {
    // Old code cut the RAW string by `old.len()` bytes after matching on
    // normalized forms — a normalized match with a shorter raw prefix
    // panics on a mid-char cut. Component-wise rejoin never slices raw.
    // Here old `a/` normalizes to `a`, which prefixes normalized
    // `aé/x.dwg`; raw cut at 2 lands inside `é` → old code panicked.
    let (mut doc, _) = xref_doc_with("PLAN", "aé/x.dwg");
    let n = replace_path_prefix(&mut doc, "a/", "q/");
    assert_eq!(n, 0);
    assert_eq!(doc.block_records.get("PLAN").unwrap().xref_path, "aé/x.dwg");
    let (mut doc2, _) = xref_doc_with("PLAN", "répértoire/old/plan.dwg");
    let n2 = replace_path_prefix(&mut doc2, "répértoire/old", "répértoire/new");
    assert_eq!(n2, 1);
    assert_eq!(
        doc2.block_records.get("PLAN").unwrap().xref_path,
        "répértoire/new/plan.dwg"
    );
}

#[test]
fn stale_only_after_cached_baseline() {
    use std::collections::{HashMap, HashSet};
    use std::time::{Duration, UNIX_EPOCH};
    // No fs: drive decide_status directly via fabricated times is covered
    // in xref_model; here assert the collect wrapper threads `prev`
    // through without touching the filesystem (missing file → NotFound,
    // never Stale even with a prev entry).
    let (doc, key) = xref_doc_with("PLAN", "definitely-missing-xyz.dwg");
    let mut prev = HashMap::new();
    prev.insert(
        key,
        crate::io::xref_model::RefBaseline::Modified(UNIX_EPOCH + Duration::from_secs(1)),
    );
    let entries = super::collect_entries_with_prev(
        &doc,
        std::path::Path::new("."),
        &HashSet::new(),
        &prev,
    );
    assert_eq!(entries[0].status, RefStatus::NotFound);
}

// ── BIND (Task 9) ────────────────────────────────────────────────────
mod bind_tests {
    use super::super::bind_reference;
    use super::xref_doc_with;

    fn bind_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ocs_xref_bind_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_xref_file(
        dir: &std::path::Path,
        name: &str,
        build: impl FnOnce(&mut document::Document),
    ) -> String {
        let mut doc = document::Document::new();
        build(&mut doc);
        let bytes = crate::io::save_to_bytes(&doc, "dwg", doc.version).expect("save xref");
        let path = dir.join(name);
        std::fs::write(&path, &bytes).expect("write xref");
        path.to_string_lossy().into_owned()
    }

    fn line_on(layer: &str) -> document::EntityType {
        let mut line = document::entities::Line::new();
        line.common.layer = layer.to_string();
        document::EntityType::Line(line)
    }

    fn add_layer(doc: &mut document::Document, name: &str) {
        doc.layers
            .add(document::tables::Layer::new(name))
            .expect("add layer");
    }

    #[test]
    fn xbind_layer_copies_only_the_named_layer() {
        use super::super::{xbind_symbols, XbindKind};
        let dir = bind_dir("xbindlayer");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            add_layer(doc, "HIDDEN");
            let mut title = document::tables::BlockRecord::new("TITLE");
            title.handle = doc.allocate_handle();
            doc.block_records.add(title).expect("add title");
            doc.add_entity(line_on("HIDDEN")).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);

        let outcome = xbind_symbols(
            &mut host,
            key,
            &dir,
            &[(XbindKind::Layer, "WALLS".to_string())],
        )
        .expect("xbind");

        assert_eq!(outcome.imported.len(), 1, "{outcome:?}");
        assert!(host.layers.get("PLAN$0$WALLS").is_some());
        assert!(host.layers.get("PLAN$0$HIDDEN").is_none());
        assert!(host.block_records.get("PLAN$0$TITLE").is_none());
        // The reference itself stays attached.
        let reference = host.block_records.get("PLAN").expect("reference");
        assert!(reference.flags.is_xref);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn xbind_block_brings_its_geometry_and_stays_insertable_after_detach() {
        use super::super::{detach_reference, xbind_symbols, XbindKind};
        let dir = bind_dir("xbindblock");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            add_layer(doc, "HIDDEN");
            doc.text_styles
                .add(document::tables::TextStyle::new("NOTE"))
                .expect("add text style");
            // TITLE: one line on WALLS and one note in NOTE.
            let mut title = document::tables::BlockRecord::new("TITLE");
            title.handle = doc.allocate_handle();
            let title_handle = title.handle;
            doc.block_records.add(title).expect("add title");
            let mut line = document::entities::Line::new();
            line.common.layer = "WALLS".to_string();
            line.common.owner_handle = title_handle;
            doc.add_entity(document::EntityType::Line(line)).unwrap();
            let mut text = document::entities::Text::new();
            text.style = "NOTE".to_string();
            text.common.owner_handle = title_handle;
            doc.add_entity(document::EntityType::Text(Box::new(text))).unwrap();
            // OTHER: not selected.
            let mut other = document::tables::BlockRecord::new("OTHER");
            other.handle = doc.allocate_handle();
            let other_handle = other.handle;
            doc.block_records.add(other).expect("add other");
            let mut other_line = document::entities::Line::new();
            other_line.common.layer = "HIDDEN".to_string();
            other_line.common.owner_handle = other_handle;
            doc.add_entity(document::EntityType::Line(other_line))
                .unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);

        let outcome = xbind_symbols(
            &mut host,
            key,
            &dir,
            &[(XbindKind::Block, "TITLE".to_string())],
        )
        .expect("xbind");

        assert_eq!(outcome.imported.len(), 1, "{outcome:?}");
        let block = host
            .block_records
            .get("PLAN$0$TITLE")
            .expect("bound block")
            .clone();
        assert!(host.block_records.get("PLAN$0$OTHER").is_none());
        let owned: Vec<_> = host
            .entities()
            .filter(|entity| entity.common().owner_handle == block.handle)
            .collect();
        assert_eq!(owned.len(), 2, "the block keeps its geometry");
        let layers: Vec<_> = owned
            .iter()
            .map(|entity| entity.common().layer.clone())
            .collect();
        assert!(layers.contains(&"PLAN$0$WALLS".to_string()), "{layers:?}");
        assert!(host.layers.get("PLAN$0$HIDDEN").is_none());
        assert!(host.text_styles.get("PLAN$0$NOTE").is_some());
        let styles: Vec<_> = owned
            .iter()
            .filter_map(|entity| match entity {
                document::EntityType::Text(text) => Some(text.style.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(styles, vec!["PLAN$0$NOTE".to_string()]);

        // Leaving the reference keeps the import usable on its own.
        detach_reference(&mut host, key).expect("detach");
        assert!(host.block_records.get("PLAN").is_none());
        assert!(host.block_records.get("PLAN$0$TITLE").is_some());
        let insert =
            document::entities::Insert::new("PLAN$0$TITLE", document::types::Vector3::ZERO);
        let handle = host
            .add_entity(document::EntityType::Insert(Box::new(insert)))
            .expect("insert");
        assert!(host.get_entity(handle).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn xbind_reports_symbols_it_cannot_find() {
        use super::super::{xbind_symbols, XbindKind};
        let dir = bind_dir("xbindmissing");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);

        let outcome = xbind_symbols(
            &mut host,
            key,
            &dir,
            &[
                (XbindKind::Layer, "NOPE".to_string()),
                (XbindKind::Block, "GHOST".to_string()),
            ],
        )
        .expect("xbind");

        assert!(outcome.imported.is_empty());
        assert_eq!(outcome.missing.len(), 2, "{outcome:?}");
        assert!(!host.layers.names().any(|name| name.contains("$0$")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_as_insert_keeps_names_and_the_hosts_symbols() {
        let dir = bind_dir("insert");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            add_layer(doc, "DOORS");
            doc.add_entity(line_on("WALLS")).unwrap();
            doc.add_entity(line_on("DOORS")).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        add_layer(&mut host, "WALLS");
        let host_walls = host.layers.get("WALLS").unwrap().handle;
        super::super::bind_reference_as(&mut host, key, &dir, &dir, true).expect("bind");
        let br = host.block_records.get("PLAN").unwrap();
        assert!(!br.flags.is_xref);
        assert_eq!(host.layers.get("WALLS").unwrap().handle, host_walls, "host's layer kept");
        assert!(host.layers.get("DOORS").is_some());
        assert!(!host.layers.names().any(|n| n.contains('$') || n.contains('|')));
        let mut layers: Vec<_> = host
            .entities()
            .filter(|e| e.common().owner_handle == br.handle)
            .map(|e| e.common().layer.clone())
            .collect();
        layers.sort();
        assert_eq!(layers, ["DOORS", "WALLS"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_rename_basic() {
        let dir = bind_dir("basic");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            doc.add_entity(line_on("WALLS")).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        let outcome = bind_reference(&mut host, key, &dir, &dir).expect("bind");
        assert_eq!(outcome.name, "PLAN");
        assert_eq!(outcome.unremapped, 0);
        let br = host.block_records.get("PLAN").unwrap();
        assert!(!br.flags.is_xref && !br.flags.is_xref_overlay);
        assert!(br.xref_path.is_empty());
        assert!(host.layers.get("PLAN$0$WALLS").is_some());
        let owned: Vec<_> = host
            .entities()
            .filter(|e| e.common().owner_handle == br.handle)
            .collect();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].common().layer, "PLAN$0$WALLS");
        assert!(!host.layers.names().any(|n| n.contains('|')));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_keeps_host_overrides_and_names_bound_linetypes() {
        use document::tables::{Layer, LineType};
        let dir = bind_dir("overrides");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            doc.line_types.add(LineType::new("DASHED")).unwrap();
            let mut walls = Layer::new("WALLS");
            walls.line_type = "DASHED".to_string();
            doc.layers.add(walls).unwrap();
            add_layer(doc, "DOORS");
            add_layer(doc, "ROOF");
            doc.add_entity(line_on("WALLS")).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        host.line_types.add(LineType::new("HIDDEN")).unwrap();
        let mut doors = Layer::new("PLAN|DOORS");
        doors.flags.off = true;
        doors.flags.frozen = true;
        host.layers.add(doors).unwrap();
        let mut walls = Layer::new("PLAN|WALLS");
        walls.line_type = "DASHED".to_string();
        host.layers.add(walls).unwrap();
        let mut roof = Layer::new("PLAN|ROOF");
        roof.line_type = "HIDDEN".to_string();
        host.layers.add(roof).unwrap();
        bind_reference(&mut host, key, &dir, &dir).expect("bind");
        let doors = host.layers.get("PLAN$0$DOORS").unwrap();
        assert!(doors.flags.off && doors.flags.frozen);
        assert_eq!(host.layers.get("PLAN$0$WALLS").unwrap().line_type, "PLAN$0$DASHED");
        assert_eq!(host.layers.get("PLAN$0$ROOF").unwrap().line_type, "HIDDEN");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_collision_increments() {
        let dir = bind_dir("collision");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            doc.add_entity(line_on("WALLS")).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        add_layer(&mut host, "PLAN$0$WALLS");
        let outcome = bind_reference(&mut host, key, &dir, &dir).expect("bind");
        assert_eq!(outcome.name, "PLAN");
        assert!(host.layers.get("PLAN$1$WALLS").is_some());
        let br = host.block_records.get("PLAN").unwrap();
        let owned: Vec<_> = host
            .entities()
            .filter(|e| e.common().owner_handle == br.handle)
            .collect();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].common().layer, "PLAN$1$WALLS");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_transitive_chain() {
        let dir = bind_dir("chain");
        let detail_path = write_xref_file(&dir, "detail.dwg", |doc| {
            add_layer(doc, "WALLS");
            doc.add_entity(line_on("WALLS")).unwrap();
        });
        let plan_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "PLANLAYER");
            doc.add_entity(line_on("PLANLAYER")).unwrap();
            let mut br = document::tables::BlockRecord::new("DETAIL");
            br.flags.is_xref = true;
            br.xref_path = detail_path.clone();
            doc.block_records.add(br).expect("add nested xref");
        });
        let (mut host, key) = xref_doc_with("PLAN", &plan_path);
        let outcome = bind_reference(&mut host, key, &dir, &dir).expect("bind");
        assert_eq!(outcome.name, "PLAN");
        assert!(host.layers.get("PLAN$0$DETAIL$0$WALLS").is_some());
        assert!(host.layers.get("PLAN$0$PLANLAYER").is_some());
        let child = host
            .block_records
            .get("PLAN$0$DETAIL")
            .expect("bound child block");
        assert!(!child.flags.is_xref && !child.flags.is_xref_overlay);
        assert!(!host
            .block_records
            .iter()
            .any(|b| b.flags.is_xref || b.flags.is_xref_overlay));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_skips_nested_overlays() {
        let dir = bind_dir("overlay");
        let detail_path = write_xref_file(&dir, "detail.dwg", |doc| {
            add_layer(doc, "WALLS");
            doc.add_entity(line_on("WALLS")).unwrap();
        });
        let overlay_path = write_xref_file(&dir, "labels.dwg", |doc| {
            add_layer(doc, "LABELS");
            doc.add_entity(line_on("LABELS")).unwrap();
        });
        let plan_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "PLANLAYER");
            doc.add_entity(line_on("PLANLAYER")).unwrap();
            let mut detail = document::tables::BlockRecord::new("DETAIL");
            detail.flags.is_xref = true;
            detail.xref_path = detail_path.clone();
            doc.block_records.add(detail).expect("add nested attach");
            let mut labels = document::tables::BlockRecord::new("LABELS");
            labels.flags.is_xref_overlay = true;
            labels.xref_path = overlay_path.clone();
            doc.block_records.add(labels).expect("add nested overlay");
        });
        let (mut host, key) = xref_doc_with("PLAN", &plan_path);
        let outcome = bind_reference(&mut host, key, &dir, &dir).expect("bind");
        assert_eq!(outcome.name, "PLAN");
        assert!(
            host.layers.get("PLAN$0$DETAIL$0$WALLS").is_some(),
            "the attachment's layers join the binding"
        );
        assert!(
            !host.layers.get("PLAN$0$LABELS").is_some(),
            "the overlay's layers stay out of the binding"
        );
        let overlay = host
            .block_records
            .iter()
            .find(|record| record.name == "PLAN$0$LABELS");
        assert!(
            overlay.is_none(),
            "an overlay reference is not rewritten by the binding"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_remaps_hatch_dim_block_refs() {
        let dir = bind_dir("refs");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            add_layer(doc, "WALLS");
            // Nested block with content + a model-space INSERT of it.
            let mut door = document::tables::BlockRecord::new("DOOR");
            door.handle = doc.allocate_handle();
            let door_h = door.handle;
            doc.block_records.add(door).expect("add door");
            let mut inner = document::entities::Line::new();
            inner.common.layer = "WALLS".to_string();
            inner.common.owner_handle = door_h;
            doc.add_entity(document::EntityType::Line(inner)).unwrap();
            let ins = document::entities::Insert::new("DOOR", document::types::Vector3::ZERO);
            doc.add_entity(document::EntityType::Insert(Box::new(ins))).unwrap();
            // Hatch (pattern names have no table — preserved verbatim).
            let mut hatch = document::entities::Hatch::new();
            hatch.pattern.name = "ANSI31".to_string();
            doc.add_entity(document::EntityType::Hatch(Box::new(hatch)))
                .unwrap();
            // Dim-style reference via a tolerance entity.
            doc.dim_styles
                .add(document::tables::DimStyle::new("ARCH"))
                .expect("add dimstyle");
            let mut tol = document::entities::Tolerance::new();
            tol.dimension_style_name = "ARCH".to_string();
            doc.add_entity(document::EntityType::Tolerance(Box::new(tol)))
                .unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        bind_reference(&mut host, key, &dir, &dir).expect("bind");
        let door = host.block_records.get("PLAN$0$DOOR").expect("bound block");
        assert!(!door.flags.is_xref);
        let inserts: Vec<_> = host
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Insert(i) => Some(i.block_name.clone()),
                _ => None,
            })
            .collect();
        assert!(inserts.iter().any(|n| n == "PLAN$0$DOOR"), "{inserts:?}");
        let door_lines: Vec<_> = host
            .entities()
            .filter(|e| e.common().owner_handle == door.handle)
            .collect();
        assert_eq!(door_lines.len(), 1);
        assert_eq!(door_lines[0].common().layer, "PLAN$0$WALLS");
        let br = host.block_records.get("PLAN").unwrap();
        let hatches: Vec<_> = host
            .entities()
            .filter(|e| {
                e.common().owner_handle == br.handle
                    && matches!(e, document::EntityType::Hatch(_))
            })
            .collect();
        assert_eq!(hatches.len(), 1);
        assert!(host.dim_styles.get("PLAN$0$ARCH").is_some());
        let tols: Vec<_> = host
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Tolerance(t) => Some(t.dimension_style_name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tols, vec!["PLAN$0$ARCH".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_remaps_text_styles_and_counts_unmapped() {
        let dir = bind_dir("styles");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            doc.text_styles
                .add(document::tables::TextStyle::new("NOTE"))
                .expect("add text style");
            let mut text = document::entities::Text::new();
            text.style = "NOTE".to_string();
            doc.add_entity(document::EntityType::Text(Box::new(text))).unwrap();
            // Two foreign handles that cannot be remapped (plotstyle_flags
            // set as a real writer would — otherwise the round-trip
            // drops the handle).
            let mut line = document::entities::Line::new();
            line.common.plotstyle_flags = 0b11;
            line.common.plotstyle_handle = Some(doc.allocate_handle());
            doc.add_entity(document::EntityType::Line(line)).unwrap();
            let mut mline = document::entities::MLine::new();
            mline.style_name = "STD".to_string();
            mline.style_handle = Some(doc.allocate_handle());
            doc.add_entity(document::EntityType::MLine(Box::new(mline))).unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        let outcome = bind_reference(&mut host, key, &dir, &dir).expect("bind");
        assert_eq!(outcome.unremapped, 2);
        assert!(host.text_styles.get("PLAN$0$NOTE").is_some());
        let styles: Vec<_> = host
            .entities()
            .filter_map(|e| match e {
                document::EntityType::Text(t) => Some(t.style.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(styles, vec!["PLAN$0$NOTE".to_string()]);
        let br = host.block_records.get("PLAN").unwrap();
        let lines: Vec<_> = host
            .entities()
            .filter(|e| {
                e.common().owner_handle == br.handle
                    && matches!(e, document::EntityType::Line(_))
            })
            .collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].common().plotstyle_handle.is_none());
        let mlines: Vec<_> = host
            .entities()
            .filter_map(|e| match e {
                document::EntityType::MLine(m) => Some(m.style_handle),
                _ => None,
            })
            .collect();
        assert_eq!(mlines, vec![None]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_image_collect_copies_file() {
        use document::objects::{ImageDefinition, ObjectType};
        let src_dir = bind_dir("imgsrc");
        let host_dir = bind_dir("imghost");
        std::fs::write(src_dir.join("pixel.png"), b"fakepng").unwrap();
        let xref_path = write_xref_file(&src_dir, "plan.dwg", |doc| {
            let h = doc.allocate_handle();
            let mut def = ImageDefinition::with_dimensions("pixel.png", 8, 8);
            def.handle = h;
            doc.objects.insert(h, ObjectType::ImageDefinition(def));
            let mut img = document::entities::RasterImage::new(
                "pixel.png",
                document::types::Vector3::ZERO,
                8.0,
                8.0,
            );
            img.definition_handle = Some(h);
            doc.add_entity(document::EntityType::RasterImage(Box::new(img)))
                .unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        bind_reference(&mut host, key, &src_dir, &host_dir).expect("bind");
        let copied = host_dir.join("pixel.png");
        assert!(copied.exists());
        assert_eq!(std::fs::read(&copied).unwrap(), b"fakepng");
        let defs: Vec<_> = host
            .objects
            .values()
            .filter_map(|o| match o {
                ObjectType::ImageDefinition(d) => Some(d.file_name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(defs, vec!["pixel.png".to_string()]);
        std::fs::remove_dir_all(&src_dir).ok();
        std::fs::remove_dir_all(&host_dir).ok();
    }

    #[test]
    fn bind_image_in_an_unsaved_host_keeps_its_full_path() {
        use document::objects::{ImageDefinition, ObjectType};
        let src_dir = bind_dir("imgunsaved");
        std::fs::write(src_dir.join("pixel.png"), b"fakepng").unwrap();
        let xref_path = write_xref_file(&src_dir, "plan.dwg", |doc| {
            let h = doc.allocate_handle();
            let mut def = ImageDefinition::with_dimensions("pixel.png", 8, 8);
            def.handle = h;
            doc.objects.insert(h, ObjectType::ImageDefinition(def));
            let mut img = document::entities::RasterImage::new(
                "pixel.png",
                document::types::Vector3::ZERO,
                8.0,
                8.0,
            );
            img.definition_handle = Some(h);
            doc.add_entity(document::EntityType::RasterImage(Box::new(img)))
                .unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        bind_reference(&mut host, key, &src_dir, std::path::Path::new("")).expect("bind");
        let defs: Vec<_> = host
            .objects
            .values()
            .filter_map(|o| match o {
                ObjectType::ImageDefinition(d) => Some(d.file_name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(defs, vec![src_dir.join("pixel.png").to_string_lossy().into_owned()]);
        std::fs::remove_dir_all(&src_dir).ok();
    }

    #[test]
    fn bind_image_missing_errors_without_partial_state() {
        use document::objects::{ImageDefinition, ObjectType};
        let dir = bind_dir("imgmissing");
        let xref_path = write_xref_file(&dir, "plan.dwg", |doc| {
            let h = doc.allocate_handle();
            let mut def = ImageDefinition::with_dimensions("ghost.png", 8, 8);
            def.handle = h;
            doc.objects.insert(h, ObjectType::ImageDefinition(def));
            let mut img = document::entities::RasterImage::new(
                "ghost.png",
                document::types::Vector3::ZERO,
                8.0,
                8.0,
            );
            img.definition_handle = Some(h);
            doc.add_entity(document::EntityType::RasterImage(Box::new(img)))
                .unwrap();
        });
        let (mut host, key) = xref_doc_with("PLAN", &xref_path);
        let err = bind_reference(&mut host, key, &dir, &dir).unwrap_err();
        assert!(err.contains("ghost.png"), "got: {err:?}");
        // No partial state: the definition is untouched.
        let br = host.block_records.get("PLAN").unwrap();
        assert!(br.flags.is_xref);
        assert_eq!(br.xref_path, xref_path);
        assert!(!host.layers.names().any(|n| n.contains("PLAN$0")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bind_pdf_errors() {
        use document::objects::{ObjectType, UnderlayDefinition};
        let mut host = document::Document::new();
        let h = host.allocate_handle();
        let mut def = UnderlayDefinition::pdf("doc.pdf", "1");
        def.handle = h;
        host.objects.insert(h, ObjectType::UnderlayDefinition(def));
        let err = bind_reference(
            &mut host,
            h.value(),
            std::path::Path::new("."),
            std::path::Path::new("."),
        )
        .unwrap_err();
        assert_eq!(
            err,
            "XREF: PDF bind (vector import) is not available in this version."
        );
    }

    #[test]
    fn bind_unknown_key_errors() {
        let (mut host, _) = xref_doc_with("PLAN", "missing.dwg");
        let err = bind_reference(
            &mut host,
            0xDEAD_BEEF,
            std::path::Path::new("."),
            std::path::Path::new("."),
        )
        .unwrap_err();
        assert_eq!(err, "XREF: no loaded reference with that key.");
    }
}
