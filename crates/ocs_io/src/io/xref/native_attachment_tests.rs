use super::*;
fn native_source_drawing() -> document::ifccad::IfccadDocument {
    let mut source = Document::new();
    source.header.insertion_units = 6;
    source
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            0., 0., 0., 2., 0., 0.,
        )))
        .unwrap();
    document::Ifccad.export_ifccad(&source).unwrap().drawing
}

#[test]
fn native_ifccad_source_json_and_cbor_load_with_declared_metadata() {
    for binary in [false, true] {
        for registered in [true, false] {
            let (_, root, _) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
            let source = native_source_drawing();
            let mut main = document::ifccad::load_ifccad_bytes(
                include_bytes!("../../../../ocs_save/tests/fixtures/xref.ifcx"),
                Default::default(),
            )
            .unwrap()
            .into_document();
            main.external_sources[0].source =
                document::ifccad_external_source_content(&source).unwrap();
            let main_bytes = document::ifccad::encode_ifccad_document(&main).unwrap();
            let (loaded, session) = ocs_save::read_ifccad_for_edit(main_bytes.bytes()).unwrap();
            let mut host = loaded.document;
            let session = session.unwrap();
            let record = host.block_records.get("grondplan").unwrap().clone();
            let bytes = if binary {
                document::ifccad::encode_ifccad_cbor_document(&source)
                    .unwrap()
                    .bytes()
                    .to_vec()
            } else {
                document::ifccad::encode_ifccad_document(&source)
                    .unwrap()
                    .bytes()
                    .to_vec()
            };
            if registered {
                session
                    .bind_external_source_bytes(
                        record.handle,
                        &record.xref_path,
                        "source.dwg".into(),
                        Arc::new(bytes),
                    )
                    .unwrap();
            } else {
                std::fs::write(root.join("Referenties/grondplan.dwg"), bytes).unwrap();
            }
            let keys = [record.handle].into_iter().collect();
            let infos = resolve_xrefs_for_keys_in_session(
                &mut host,
                &root.join("Tekeningen"),
                &keys,
                Some(&session),
            );
            std::fs::remove_dir_all(&root).unwrap();
            assert_eq!(
                infos[0].status,
                XrefStatus::Loaded,
                "{:?}",
                infos[0].diagnostics
            );
            assert!(!infos[0].other_drawing);
            let line = host
                .entities()
                .find_map(|entity| match entity {
                    EntityType::Line(line) if line.common.owner_handle == record.handle => {
                        Some(line)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(line.start, Vector3::ZERO);
            assert_eq!(line.end, Vector3::new(2., 0., 0.));
        }
    }
}

#[test]
fn corrupt_native_source_failure_keeps_previous_body() {
    let (mut host, root, session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let record = host.block_records.get("grondplan").unwrap().clone();
    let keys = [record.handle].into_iter().collect();
    let loaded = resolve_xrefs_for_keys_in_session(
        &mut host,
        &root.join("Tekeningen"),
        &keys,
        Some(&session),
    );
    assert_eq!(loaded[0].status, XrefStatus::Loaded);
    let before = host
        .entities()
        .filter(|entity| entity.common().owner_handle == record.handle)
        .count();
    session
        .register_external_source(
            &host,
            record.handle,
            document::ifccad_external_source_content(&native_source_drawing()).unwrap(),
        )
        .unwrap();
    session
        .bind_external_source_bytes(
            record.handle,
            &record.xref_path,
            "nested.ifccad".into(),
            Arc::new(b"malformed native source".to_vec()),
        )
        .unwrap();
    let infos = resolve_xrefs_for_keys_in_session(&mut host, &root, &keys, Some(&session));
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(infos[0].status, XrefStatus::Failed);
    assert!(
        infos[0]
            .diagnostics
            .iter()
            .any(|message| !message.is_empty()),
        "{:?}",
        infos[0].diagnostics
    );
    assert_eq!(
        host.entities()
            .filter(|entity| entity.common().owner_handle == record.handle)
            .count(),
        before
    );
}

#[test]
fn native_ifccad_source_direct_self_reference_has_a_clear_diagnostic() {
    let (mut host, root, session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let record = host.block_records.get("grondplan").unwrap().clone();
    let path = host.source_path.clone().unwrap();
    std::fs::write(
        &path,
        include_bytes!("../../../../ocs_save/tests/fixtures/xref.ifcx"),
    )
    .unwrap();
    session
        .register_external_source(
            &host,
            record.handle,
            document::ifccad_external_source_content(&native_source_drawing()).unwrap(),
        )
        .unwrap();
    host.block_records.get_mut("grondplan").unwrap().xref_path = path;
    let keys = [record.handle].into_iter().collect();
    let infos = resolve_xrefs_for_keys_in_session(&mut host, &root, &keys, Some(&session));
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert!(
        infos[0]
            .diagnostics
            .iter()
            .any(|message| message.contains("self-reference")),
        "{:?}",
        infos[0].diagnostics
    );
}
#[test]
fn registered_dxf_source_uses_declared_format_with_misleading_filename() {
    let (mut host, root, session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let record = host.block_records.get("grondplan").unwrap().clone();
    let mut source = Document::new();
    source.header.insertion_units = 6;
    source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
    source.header.fingerprint_guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}".into();
    source
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            10., 20., 0., 12., 20., 0.,
        )))
        .unwrap();
    session
        .register_external_source(
            &host,
            record.handle,
            document::dxf_external_source_content(&source),
        )
        .unwrap();
    let bytes = document::DxfWriter::new(&source).write_to_vec().unwrap();
    session
        .bind_external_source_bytes(
            record.handle,
            &record.xref_path,
            "misleading.dwg".into(),
            Arc::new(bytes),
        )
        .unwrap();
    let keys = [record.handle].into_iter().collect();
    let infos = resolve_xrefs_for_keys_in_session(
        &mut host,
        &root.join("Tekeningen"),
        &keys,
        Some(&session),
    );
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        infos[0].status,
        XrefStatus::Loaded,
        "{:?}",
        infos[0].diagnostics
    );
    let line = host
        .entities()
        .find_map(|entity| match entity {
            EntityType::Line(line) if line.common.owner_handle == record.handle => Some(line),
            _ => None,
        })
        .unwrap();
    assert_eq!(line.start, Vector3::ZERO);
    assert_eq!(line.end, Vector3::new(2., 0., 0.));
}
fn fixture(guid: &str) -> (Document, PathBuf, ocs_save::IfccadSession) {
    // Not a name from the clock: two tests that start together read the
    // same time, and one then reads and removes the files of the other.
    let root = tempfile::Builder::new()
        .prefix("ocs-native-xref-")
        .tempdir()
        .unwrap()
        .keep();
    std::fs::create_dir_all(root.join("Tekeningen")).unwrap();
    std::fs::create_dir_all(root.join("Referenties")).unwrap();
    let mut source = Document::new();
    source.header.insertion_units = 6;
    source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
    source.header.fingerprint_guid = guid.into();
    source
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            10., 20., 0., 12., 20., 0.,
        )))
        .unwrap();
    std::fs::write(
        root.join("Referenties/grondplan.dwg"),
        document::DwgWriter::write_to_vec(&source).unwrap(),
    )
    .unwrap();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(include_bytes!(
        "../../../../ocs_save/tests/fixtures/xref.ifcx"
    ))
    .unwrap();
    let mut host = loaded.document;
    host.source_path = Some(
        root.join("Tekeningen/hoofd.ifcx")
            .to_string_lossy()
            .into_owned(),
    );
    host.header.fingerprint_guid = format!("native-host-{}", root.display());
    crate::io::normalize_block_origins(&mut host);
    (host, root, session.unwrap())
}

#[test]
fn native_xref_source_base_is_subtracted_once_before_effective_scale() {
    let (mut host, root, _session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let infos = resolve_xrefs(&mut host, &root.join("Tekeningen"));
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    let owner = host.block_records.get("grondplan").unwrap().handle;
    let line = host
        .entities()
        .find_map(|e| match e {
            EntityType::Line(l) if l.common.owner_handle == owner => Some(l),
            _ => None,
        })
        .unwrap();
    assert_eq!(line.start, Vector3::ZERO);
    assert_eq!(line.end, Vector3::new(2., 0., 0.));
    let insert = host
        .model_space_entities()
        .find_map(|e| match e {
            EntityType::Insert(i) => Some(i),
            _ => None,
        })
        .unwrap();
    assert_eq!(insert.x_scale(), 500.);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn matching_xref_dependencies_load_once_and_conflicts_keep_the_previous_geometry() {
    let guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}";
    let (mut host, root, _) = fixture(guid);
    let mut duplicate = host
        .file_dependencies
        .iter()
        .find(|row| row.feature.eq_ignore_ascii_case("Acad:XRef"))
        .unwrap()
        .clone();
    duplicate.file_name = duplicate.file_name.replace('/', "\\");
    duplicate.fingerprint_guid = Some(guid.to_ascii_lowercase());
    duplicate.found_path.clear();
    host.file_dependencies.push(duplicate);
    let count = host.file_dependencies.len();
    let dir = root.join("Tekeningen");
    let handle = host.block_records.get("grondplan").unwrap().handle;
    let loaded = resolve_xrefs(&mut host, &dir);
    assert_eq!(
        loaded[0].status,
        XrefStatus::Loaded,
        "{:?}",
        loaded[0].diagnostics
    );
    assert!(!loaded[0].other_drawing);
    assert_eq!(host.file_dependencies.len(), count);
    let lines = |doc: &Document| {
        doc.entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line) if line.common.owner_handle == handle => {
                    Some(line.common.handle)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let keys = [handle].into_iter().collect();
    let again = resolve_xrefs_for_keys(&mut host, &dir, &keys);
    assert_eq!(again[0].status, XrefStatus::Loaded);
    let before = lines(&host);
    assert_eq!(before.len(), 1);
    for invalid in [
        Some("{11111111-2222-3333-4444-555555555555}".to_string()),
        None,
        Some("invalid".to_string()),
    ] {
        host.file_dependencies.last_mut().unwrap().fingerprint_guid = invalid;
        let reload = resolve_xrefs_for_keys(&mut host, &dir, &keys);
        assert_eq!(reload[0].status, XrefStatus::Failed);
        assert!(reload[0]
            .diagnostics
            .iter()
            .any(|d| d.contains("ambiguous FileDepList")));
        assert_eq!(lines(&host), before);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn matching_xref_dependencies_still_warn_about_a_replaced_drawing() {
    let (mut host, root, _) = fixture("{11111111-2222-3333-4444-555555555555}");
    let dep = host
        .file_dependencies
        .iter()
        .find(|row| row.feature.eq_ignore_ascii_case("Acad:XRef"))
        .unwrap()
        .clone();
    host.file_dependencies.extend([dep.clone(), dep]);
    let loaded = resolve_xrefs(&mut host, &root.join("Tekeningen"));
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(loaded[0].status, XrefStatus::Loaded);
    assert!(loaded[0].other_drawing);
}

#[test]
fn native_and_dwg_file_dependency_guid_seed_the_same_warning() {
    let (mut host, root, _session) = fixture("{11111111-2222-3333-4444-555555555555}");
    let infos = resolve_xrefs(&mut host, &root.join("Tekeningen"));
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    assert!(infos[0].other_drawing);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_source_bytes_are_scoped_and_failed_reload_keeps_body() {
    let (mut first, root, session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let (second, other_root, other_session) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let record = first.block_records.get("grondplan").unwrap().clone();
    let bytes = Arc::new(std::fs::read(root.join("Referenties/grondplan.dwg")).unwrap());
    session
        .bind_external_source_bytes(
            record.handle,
            &record.xref_path,
            "grondplan.dwg".into(),
            bytes,
        )
        .unwrap();
    let other_record = second.block_records.get("grondplan").unwrap();
    assert!(other_session
        .external_source_bytes(other_record.handle, &other_record.xref_path)
        .is_none());
    let keys = [record.handle].into_iter().collect();
    let infos = resolve_xrefs_for_keys_in_session(&mut first, &root, &keys, Some(&session));
    assert_eq!(infos[0].status, XrefStatus::Loaded);
    let before = first
        .entities()
        .filter(|e| e.common().owner_handle == record.handle)
        .count();
    let mut changed = Document::new();
    changed.header.insertion_units = 6;
    changed.header.model_space_insertion_base = Vector3::new(11., 20., 0.);
    changed
        .add_entity(EntityType::Line(document::entities::Line::from_coords(
            11., 20., 0., 14., 20., 0.,
        )))
        .unwrap();
    let bytes = document::DwgWriter::write_to_vec(&changed).unwrap();
    let mut infos = Vec::new();
    merge_xref_reads_in_session(
        &mut first,
        vec![(
            record.name.clone(),
            record.xref_path.clone(),
            record.handle,
            read_source_bytes("grondplan.dwg", &bytes),
        )],
        &mut infos,
        None,
        Some(&session),
    );
    assert_eq!(infos[0].status, XrefStatus::Failed);
    assert!(infos[0]
        .diagnostics
        .iter()
        .any(|d| d.contains("base point")));
    assert_eq!(
        first
            .entities()
            .filter(|e| e.common().owner_handle == record.handle)
            .count(),
        before
    );
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(other_root).unwrap();
}

/// A project folder copied from another computer keeps its references: the
/// stored full path is followed from the folder both paths name.
#[test]
fn a_reference_moved_with_its_host_is_found() {
    let (_, root, _) = fixture("{0B5C2F7D-6B1E-4B52-9C61-1D3A8E7F2A10}");
    let host = root.join("Site").join("Electrical");
    let plans = root.join("Site").join("Architect");
    std::fs::create_dir_all(&host).unwrap();
    std::fs::create_dir_all(&plans).unwrap();
    std::fs::write(plans.join("ground.dwg"), b"plan").unwrap();
    let found = resolve_path_in(r"Q:\Work\Site\Architect\Ground.dwg", &host, &[]).unwrap();
    // Windows opens the file under either name, and keeps the one stored.
    let (found, plan) = (found.to_string_lossy(), plans.join("ground.dwg"));
    assert!(found.eq_ignore_ascii_case(&plan.to_string_lossy()), "{found}");
    assert_eq!(
        resolve_path_in(r"Q:\Work\Elsewhere\ground.dwg", &host, &[]),
        None
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_xref_search_order_is_direct_host_structured_then_configured() {
    let (_, root, _) = fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let host = root.join("Tekeningen");
    std::fs::create_dir_all(host.join("xref")).unwrap();
    let configured = root.join("search");
    std::fs::create_dir_all(&configured).unwrap();
    let name = "ground.dwg";
    for path in [
        configured.join(name),
        host.join("xref").join(name),
        host.join(name),
    ] {
        std::fs::write(&path, b"chosen").unwrap();
    }
    let dirs = [configured.clone()];
    assert_eq!(
        resolve_path_in("../missing/ground.dwg", &host, &dirs),
        Some(host.join(name))
    );
    std::fs::remove_file(host.join(name)).unwrap();
    assert_eq!(
        resolve_path_in("../missing/ground.dwg", &host, &dirs),
        Some(host.join("xref").join(name))
    );
    std::fs::remove_file(host.join("xref").join(name)).unwrap();
    assert_eq!(
        resolve_path_in("../missing/ground.dwg", &host, &dirs),
        Some(configured.join(name))
    );
    assert_eq!(
        resolve_path_in("../Referenties/grondplan.dwg", &host, &dirs),
        Some(host.join("../Referenties/grondplan.dwg"))
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_guid_warning_is_scoped_to_same_named_open_documents() {
    let (mut first, first_root, first_session) =
        fixture("{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}");
    let (mut second, second_root, second_session) =
        fixture("{11111111-2222-3333-4444-555555555555}");
    for (doc, root, session) in [
        (&mut first, &first_root, &first_session),
        (&mut second, &second_root, &second_session),
    ] {
        doc.header.fingerprint_guid.clear();
        doc.source_path = Some("same.ifcx".into());
        let record = doc.block_records.get("grondplan").unwrap();
        session
            .bind_external_source_bytes(
                record.handle,
                &record.xref_path,
                "grondplan.dwg".into(),
                Arc::new(std::fs::read(root.join("Referenties/grondplan.dwg")).unwrap()),
            )
            .unwrap();
    }
    let keys = [first.block_records.get("grondplan").unwrap().handle]
        .into_iter()
        .collect();
    let first_info =
        resolve_xrefs_for_keys_in_session(&mut first, &first_root, &keys, Some(&first_session));
    assert_eq!(first_info[0].status, XrefStatus::Loaded, "{first_info:?}");
    assert!(!first_info[0].other_drawing);
    let second_info = resolve_xrefs_for_keys_in_session(
        &mut second,
        &second_root,
        &keys,
        Some(&second_session),
    );
    assert_eq!(second_info[0].status, XrefStatus::Loaded, "{second_info:?}");
    assert!(second_info[0].other_drawing);
    let first_reload =
        resolve_xrefs_for_keys_in_session(&mut first, &first_root, &keys, Some(&first_session));
    assert!(
        !first_reload[0].other_drawing,
        "the second tab must not change the first tab's GUID baseline"
    );
    std::fs::remove_dir_all(first_root).unwrap();
    std::fs::remove_dir_all(second_root).unwrap();
}
