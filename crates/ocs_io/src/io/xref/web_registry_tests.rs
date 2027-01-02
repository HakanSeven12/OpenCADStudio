use super::*;

/// The registries are process-global and the default harness runs tests
/// in parallel; the eviction test's inserts can evict a sibling test's
/// entry mid-assert. Registry tests hold this lock for their duration.
fn registry_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn outcome() -> document::ReadOutcome {
    document::ReadOutcome::new(Document::new(), document::ReadStats::default())
}

#[test]
fn file_name_key_takes_the_trailing_component_case_folded() {
    assert_eq!(file_name_key("Site Plan.dwg"), "site plan.dwg");
    assert_eq!(
        file_name_key(r"D:\Projects\Arch\XREFS\Elevation.DWG"),
        "elevation.dwg"
    );
    assert_eq!(file_name_key("../consultant/model.dxf"), "model.dxf");
    assert_eq!(file_name_key(""), "");
}

#[test]
fn same_file_name_ignores_path_and_case_but_not_empty() {
    assert!(same_file_name(
        r"C:\foreign\abs\PATH\Elevation.DWG",
        "elevation.dwg"
    ));
    assert!(same_file_name("a/x.dwg", r"b\X.Dwg"));
    assert!(!same_file_name("elevation.dwg", "elevation-2.dwg"));
    // An empty trailing component names nothing — never a match, or a
    // drawing with a blank xref path would resolve to any empty key.
    assert!(!same_file_name("", ""));
    assert!(!same_file_name("", "x.dwg"));
}

#[test]
fn registry_finds_a_registered_source_by_trailing_name() {
    let _registry = registry_guard();
    let registered = "Registry-Find-Site.dwg";
    register_source(registered, Arc::new(vec![1, 2, 3]));
    // The drawing's stored path is the author's absolute foreign path;
    // only the trailing name can match, case-insensitively.
    assert_eq!(
        find_registered_source(r"E:\2009\Consultant\REGISTRY-FIND-SITE.DWG"),
        Some(registered.to_string())
    );
    assert_eq!(find_registered_source("registry-find-site.dxf"), None);
    assert_eq!(
        registered_bytes(registered).map(|bytes| bytes.as_ref().clone()),
        Some(vec![1, 2, 3])
    );
}

/// Beyond SOURCE_CAP registrations the oldest leave first, and a
/// re-registration of a live name neither evicts nor duplicates it.
#[test]
fn source_registry_evicts_oldest_beyond_the_cap() {
    let _registry = registry_guard();
    for i in 0..(SOURCE_CAP + 2) {
        register_source(&format!("f{i}.dwg"), Arc::new(vec![i as u8]));
    }
    let (map_len, order_len, has_newest, has_oldest) = {
        // Scoped: the guard must drop before register_source locks again.
        let cache = source_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            cache.0.len(),
            cache.1.len(),
            cache.0.contains_key(&format!("f{}.dwg", SOURCE_CAP + 1)),
            cache.0.contains_key("f0.dwg"),
        )
    };
    assert_eq!(map_len, SOURCE_CAP);
    assert_eq!(order_len, SOURCE_CAP);
    assert!(has_newest);
    assert!(!has_oldest);
    // Re-registering a live name refreshes its bytes without reordering.
    register_source(&format!("f{}.dwg", SOURCE_CAP + 1), Arc::new(vec![255]));
    let (order_len, refreshed) = {
        let cache = source_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            cache.1.len(),
            cache
                .0
                .get(&format!("f{}.dwg", SOURCE_CAP + 1))
                .map(|b| b.to_vec()),
        )
    };
    assert_eq!(order_len, SOURCE_CAP, "no duplicate order entry");
    assert_eq!(refreshed, Some(vec![255]));
}

#[test]
fn register_source_supersedes_a_cached_parse_of_the_same_file() {
    let _registry = registry_guard();
    let name = "Registry-Supersede-Plan.dwg";
    register_source(name, Arc::new(vec![1]));
    register_parsed(name, outcome());
    // Re-registering the same file under a differently-cased path name
    // must drop the stale parse so a reload re-reads the new bytes.
    register_source("registry-supersede-plan.DWG", Arc::new(vec![9]));
    assert!(take_parsed(name).is_none());
    assert!(registered_bytes(name).is_none());
    // And the fresh bytes are what the registry hands back.
    assert_eq!(
        find_registered_source(name).as_deref(),
        Some("registry-supersede-plan.DWG")
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn registered_ifc_slices_share_one_model_per_reload_batch() {
    let _registry = registry_guard();
    let file = "Registry-Shared-Model.ifc";
    let alias = "registry-shared-model.IFC";
    let original = crate::ifc_plan::TWO_WALLS_FIXTURE;
    register_source(file, Arc::new(original.to_vec()));
    let model = crate::ifc_plan::load_model(original).unwrap();
    let cut = ifc_slice::View::new(&model, 0, 1.2, 1.5).unwrap();
    let lower_cut = ifc_slice::View::new(&model, 0, 1.0, 1.5).unwrap();
    let batch = ifc_slice::ReadBatch::from_registry();
    let first = batch.read(file, Path::new(""), &cut);
    assert!(matches!(first.outcome, Some(Ok(_))));

    register_source(alias, Arc::new(b"not an IFC file".to_vec()));
    // A second slice of the source in the same operation uses its
    // first snapshot, even if a source is registered in the meantime.
    let second = batch.read(alias, Path::new(""), &lower_cut);
    assert!(matches!(second.outcome, Some(Ok(_))));
    let fresh = ifc_slice::ReadBatch::from_registry().read(file, Path::new(""), &cut);
    assert!(matches!(fresh.outcome, Some(Err(ref error)) if error.contains("STEP content")));
}

#[test]
fn unresolved_xref_names_lists_not_found_entries_only() {
    let infos = vec![
        XrefInfo {
            name: "Loaded.dwg".into(),
            path: "Loaded.dwg".into(),
            status: XrefStatus::Loaded,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            missing_below: Vec::new(),
            other_drawing: false,
        },
        XrefInfo {
            name: "Missing A.dwg".into(),
            path: r"C:\gone\Missing A.dwg".into(),
            status: XrefStatus::NotFound,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            missing_below: Vec::new(),
            other_drawing: false,
        },
        XrefInfo {
            name: "Broken.dwg".into(),
            path: "Broken.dwg".into(),
            status: XrefStatus::Failed,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            missing_below: Vec::new(),
            other_drawing: false,
        },
        XrefInfo {
            name: "Missing B.dxf".into(),
            path: "Missing B.dxf".into(),
            status: XrefStatus::NotFound,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            missing_below: Vec::new(),
            other_drawing: false,
        },
    ];
    assert_eq!(
        unresolved_xref_names(&infos),
        vec!["Missing A.dwg".to_string(), "Missing B.dxf".to_string()]
    );
    assert!(unresolved_xref_names(&[]).is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn collect_bind_images_reserves_same_basename_and_avoids_dangling_symlink() {
    let root = std::env::temp_dir().join(format!(
        "ocs-collect-bind-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let src1 = root.join("dir1");
    let src2 = root.join("dir2");
    let host = root.join("host");
    std::fs::create_dir_all(&src1).unwrap();
    std::fs::create_dir_all(&src2).unwrap();
    std::fs::create_dir_all(&host).unwrap();
    std::fs::write(src1.join("pic.png"), b"first").unwrap();
    std::fs::write(src2.join("pic.png"), b"second").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("nonexistent.png"), host.join("pic.png")).unwrap();

    let mut source = Document::new();
    let mut def1 = document::objects::ImageDefinition::new("dir1/pic.png");
    def1.handle = source.allocate_handle();
    let h1 = def1.handle;
    source
        .objects
        .insert(h1, document::objects::ObjectType::ImageDefinition(def1));
    let mut def2 = document::objects::ImageDefinition::new("dir2/pic.png");
    def2.handle = source.allocate_handle();
    let h2 = def2.handle;
    source
        .objects
        .insert(h2, document::objects::ObjectType::ImageDefinition(def2));

    collect_bind_images(&mut source, "test", &root, &host, None).unwrap();

    let n1 = match source.objects.get(&h1) {
        Some(document::objects::ObjectType::ImageDefinition(d)) => d.file_name.clone(),
        other => panic!("{other:?}"),
    };
    let n2 = match source.objects.get(&h2) {
        Some(document::objects::ObjectType::ImageDefinition(d)) => d.file_name.clone(),
        other => panic!("{other:?}"),
    };
    assert_ne!(n1, n2);
    #[cfg(unix)]
    {
        assert_ne!(n1, "pic.png");
        assert_ne!(n2, "pic.png");
    }
    assert_eq!(std::fs::read(host.join(&n1)).unwrap(), b"first");
    assert_eq!(std::fs::read(host.join(&n2)).unwrap(), b"second");

    let _ = std::fs::remove_dir_all(&root);
}
