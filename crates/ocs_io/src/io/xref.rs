// XREF resolution — scan a loaded document for external-reference blocks and
// populate them with geometry from the referenced DWG/DXF files.

use crate::io::held_files::{self, HeldFile};
use document::entities::{Block, BlockEnd};
use document::tables::TableEntry;
use document::types::{Handle, Vector3};
use document::{Document, EntityType};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
pub mod graph;
mod hierarchy;
mod rename;
pub use rename::rename_reference;
#[cfg(test)]
pub mod graph_tests;
mod source_read;

pub struct ReferenceMergeCheckpoint(Vec<(Handle, Option<Vec<HashMap<Handle, Handle>>>)>);
pub fn capture_reference_merges(handles: &HashSet<Handle>) -> ReferenceMergeCheckpoint {
    ReferenceMergeCheckpoint(
        merged_copies()
            .lock()
            .map(|m| handles.iter().map(|h| (*h, m.0.get(h).cloned())).collect())
            .unwrap_or_default(),
    )
}
pub fn restore_reference_merges(checkpoint: ReferenceMergeCheckpoint) {
    if let Ok(mut copies) = merged_copies().lock() {
        for (handle, previous) in checkpoint.0 {
            if let Some(previous) = previous {
                copies.0.insert(handle, previous);
            } else {
                copies.0.remove(&handle);
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_attachment_tests {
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
                    include_bytes!("../../../ocs_save/tests/fixtures/xref.ifcx"),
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
            include_bytes!("../../../ocs_save/tests/fixtures/xref.ifcx"),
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
            "../../../ocs_save/tests/fixtures/xref.ifcx"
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
}

/// Names of the xrefs that resolved to nothing (`NotFound`) — the list the
/// one-line "unresolved references" warning after a web open shows.
pub fn unresolved_xref_names(infos: &[XrefInfo]) -> Vec<String> {
    infos
        .iter()
        .filter(|info| info.status == XrefStatus::NotFound)
        // The file name is what the user must drop on the page; the block
        // name may be a renamed `A$C$...` alias that matches no file.
        // Split on both separators: drawings carry Windows paths, which
        // `Path` does not split off Windows.
        .map(|info| {
            info.path
                .rsplit(['/', '\\'])
                .next()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map_or_else(|| info.name.clone(), str::to_string)
        })
        .collect()
}

// ── In-session xref byte registry (web) ────────────────────────────────
//
// The browser exposes no filesystem behind the path a drawing's XREF block
// carries, so the web build keeps the bytes of every DWG/DXF or IFC the user picked
// or dropped, keyed by file name — the xref counterpart of
// `image_model::register_source`. Resolution matches a block-record's
// `xref_path` against the registry by trailing file name (case-insensitive),
// the only component two machines can be expected to agree on. Native builds
// never consult the registry: `resolve_path` reads the real filesystem, so
// their behaviour is byte-identical to before. The registry itself compiles
// on every target so its pure matching logic stays unit-testable on the
// native host.

/// Lower-cased trailing component of a path-style xref reference. Drawings
/// store xref paths as the author wrote them (often an absolute foreign
/// path), so the file name is the only part a picked or dropped file on
/// another machine can be expected to match.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn file_name_key(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Do two xref references name the same file? Compares trailing components
/// case-insensitively (the web has no path beyond the name at all, and the
/// Windows paths most drawings were authored on are case-insensitive).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn same_file_name(a: &str, b: &str) -> bool {
    let (a, b) = (file_name_key(a), file_name_key(b));
    !a.is_empty() && a == b
}

/// Upper bound on registered drawings. Every open, drop, and XATTACH pick
/// registers its bytes; without a cap a day of opening large drawings grows
/// the wasm heap until the tab dies. Oldest registrations leave first —
/// enough for a parent drawing plus its usual handful of references.
const SOURCE_CAP: usize = 6;

fn source_cache() -> &'static Mutex<(HashMap<String, Arc<Vec<u8>>>, VecDeque<String>)> {
    static SOURCES: OnceLock<Mutex<(HashMap<String, Arc<Vec<u8>>>, VecDeque<String>)>> =
        OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new((HashMap::default(), VecDeque::new())))
}

/// Source handle → host copy of every entity merged from a DWG xref, per
/// xref block. The copies get fresh handles on every merge, so a reload
/// re-links the dimension references that point at the old copies through
/// the source handle, which the source file keeps. A save writes those
/// references by that handle ([`store_references_by_source`]).
// ponytail: process-global and session-only. Open drawings whose xref blocks
// share a handle (two made from one template) each keep their own map, told
// apart by `matches_block`; closed ones keep theirs until `MERGES_KEPT` newer
// ones came. A reopened host starts empty and fills it as its xrefs are merged.
#[derive(Default)]
pub struct MergedCopies(HashMap<Handle, Vec<HashMap<Handle, Handle>>>);

/// The maps kept for one block record handle.
const MERGES_KEPT: usize = 32;

impl MergedCopies {
    pub fn insert(&mut self, br_handle: Handle, copies: HashMap<Handle, Handle>) {
        let kept = self.0.entry(br_handle).or_default();
        if kept.len() >= MERGES_KEPT {
            kept.remove(0);
        }
        kept.push(copies);
    }

    fn position(&self, doc: &Document, br_handle: Handle) -> Option<usize> {
        let kept = self.0.get(&br_handle)?;
        kept.iter().rposition(|copies| matches_block(doc, br_handle, copies))
    }

    /// The map of the copies `doc` holds in `br_handle` now.
    fn of(&self, doc: &Document, br_handle: Handle) -> Option<&HashMap<Handle, Handle>> {
        Some(&self.0.get(&br_handle)?[self.position(doc, br_handle)?])
    }

    /// Takes the map of the copies `doc` holds in `br_handle` out.
    pub fn take(&mut self, doc: &Document, br_handle: Handle) -> Option<HashMap<Handle, Handle>> {
        let at = self.position(doc, br_handle)?;
        Some(self.0.get_mut(&br_handle)?.remove(at))
    }
}

pub fn merged_copies() -> &'static Mutex<MergedCopies> {
    static MERGED: OnceLock<Mutex<MergedCopies>> = OnceLock::new();
    MERGED.get_or_init(Mutex::default)
}

/// The plot style each dependent layer has in its own drawing, by name, keyed
/// by the reference's block record and the layer's name in the host. The
/// Layer manager marks a dependent layer whose plot style in the host differs
/// as overridden.
// ponytail: session-wide like `merged_copies`; two open hosts with the same
// block record handle and dependent layer name share an entry.
fn xref_layer_plot_styles() -> &'static Mutex<HashMap<(Handle, String), String>> {
    static STYLES: OnceLock<Mutex<HashMap<(Handle, String), String>>> = OnceLock::new();
    STYLES.get_or_init(|| Mutex::new(HashMap::default()))
}

/// The plot style the dependent layer `layer` of the reference `block` has in
/// the referenced drawing, when it was loaded in this session.
pub fn xref_layer_plot_style(block: Handle, layer: &str) -> Option<String> {
    xref_layer_plot_styles()
        .lock()
        .ok()?
        .get(&(block, layer.to_uppercase()))
        .cloned()
}

/// FingerprintGUID of the drawing each xref block last loaded, keyed by the
/// host's own GUID and the block, so a reload can tell a revision (same
/// GUID) from another drawing that took the file's place.
// Observations are session-only; the first load also uses the stored
// AcDb:FileDepList expectation (native import populates that same list).
fn loaded_identities() -> &'static Mutex<HashMap<(String, Handle), String>> {
    static IDS: OnceLock<Mutex<HashMap<(String, Handle), String>>> = OnceLock::new();
    IDS.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Some exporters repeat the same Acad:XRef row using different slashes.
/// Only resolve the ambiguity when *every* matching row has the same valid
/// fingerprint. Keep the document's dependency list intact for round trips.
fn expected_xref_guid(
    doc: &Document,
    record: &document::tables::BlockRecord,
) -> Result<Option<String>, String> {
    let error = match document::dwg_xref_fingerprint_guid(doc, record) {
        Ok(expected) => return Ok(expected),
        Err(error) => error.to_string(),
    };
    let path = record.xref_path.replace('\\', "/");
    let mut guids = doc
        .file_dependencies
        .iter()
        .filter(|row| {
            row.feature.eq_ignore_ascii_case("Acad:XRef")
                && row.file_name.replace('\\', "/").eq_ignore_ascii_case(&path)
        })
        .map(|row| {
            row.fingerprint_guid
                .as_deref()
                .and_then(document::ifccad::normalize_ifccad_fingerprint_guid)
        });
    let (Some(Some(first)), Some(Some(second))) = (guids.next(), guids.next()) else {
        return Err(error);
    };
    if first != second || guids.any(|guid| guid.as_ref() != Some(&first)) {
        return Err(error);
    }
    Ok(Some(first))
}

/// Point every dimension reference at an old xref copy to the copy of the
/// same source entity the reload just merged.
fn relink_reloaded_references(
    doc: &mut Document,
    br_handle: Handle,
    previous: HashMap<Handle, Handle>,
) {
    let current = match merged_copies().lock() {
        Ok(map) => map.of(doc, br_handle).cloned().unwrap_or_default(),
        Err(_) => return,
    };
    let moved: HashMap<Handle, Handle> = previous
        .iter()
        .filter_map(|(source, old)| Some((*old, *current.get(source)?)))
        .filter(|(old, new)| old != new)
        .collect();
    if moved.is_empty() {
        return;
    }
    use document::objects::{AssociativeData, ObjectType};
    let mut reactors: Vec<(Handle, Handle)> = Vec::new();
    for (handle, object) in doc.objects.iter_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            for slot in reference
                .xrefs
                .iter_mut()
                .chain(reference.intersection_objects.iter_mut())
            {
                if let Some(&new) = moved.get(slot) {
                    *slot = new;
                    reactors.push((new, *handle));
                }
            }
        }
    }
    for (entity, association) in reactors {
        if let Some(entity) = doc.get_entity_mut(entity) {
            if !entity.common().reactors.contains(&association) {
                entity.common_mut().reactors.push(association);
            }
        }
    }
}

/// Whether `copies` is the map of the copies `doc` holds in `br_handle` now:
/// every copy is still there, and it names exactly the block's own entities.
fn matches_block(doc: &Document, br_handle: Handle, copies: &HashMap<Handle, Handle>) -> bool {
    let mut direct = 0usize;
    for copy in copies.values() {
        let Some(entity) = doc.get_entity(*copy) else {
            return false;
        };
        if entity.common().owner_handle == br_handle {
            direct += 1;
        }
    }
    direct == doc.entities().filter(|e| e.common().owner_handle == br_handle).count()
}

/// The INSERTs that place the xref block `br_handle`.
fn xref_inserts(doc: &Document, br_handle: Handle) -> HashSet<Handle> {
    doc.entities()
        .filter_map(|entity| match entity {
            EntityType::Insert(insert)
                if doc
                    .block_records
                    .get(&insert.block_name)
                    .is_some_and(|br| br.handle == br_handle) =>
            {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .collect()
}

/// The handle each copy of the xref `br_handle` has in the xref's own
/// drawing, by the copy's handle. `None` when the xref is not loaded.
pub fn source_handles(doc: &Document, br_handle: Handle) -> Option<HashMap<Handle, Handle>> {
    if let Some(keys) = ifc_slice::source_keys(doc, br_handle) {
        return Some(keys);
    }
    let map = merged_copies().lock().ok()?;
    let copies = map.of(doc, br_handle)?;
    Some(copies.iter().map(|(source, copy)| (*copy, *source)).collect())
}

/// Point the lines that follow a line of the xref `br_handle` at the copies
/// the drawing holds now (see [`crate::entities::follow_line`]).
fn link_following_lines(doc: &mut Document, br_handle: Handle) {
    if crate::entities::follow_line::followers(doc).is_empty() {
        return;
    }
    let copies: HashMap<Handle, Handle> = source_handles(doc, br_handle)
        .unwrap_or_default()
        .into_iter()
        .map(|(copy, source)| (source, copy))
        .collect();
    let inserts = xref_inserts(doc, br_handle);
    crate::entities::follow_line::relink(doc, |h| inserts.contains(&h), false, |source| copies.get(&source).copied());
}

/// Write the dimension references that end on a copy of an object of the
/// xref `br_handle` the way a file keeps them: the chain as far as the INSERT
/// that places the xref, and the handles the rest of it has in the xref's
/// own drawing (`xref_paths`). A file does not hold the copies, and their
/// handles last one session; [`link_stored_references`] is the way back.
fn store_references_by_source(doc: &mut Document, br_handle: Handle) {
    let Some(sources) = source_handles(doc, br_handle) else {
        return;
    };
    let inserts = xref_inserts(doc, br_handle);
    if inserts.is_empty() {
        return;
    }
    let store = |chain: &mut Vec<Handle>, paths: &mut Vec<String>| {
        let Some(at) = chain.iter().position(|handle| inserts.contains(handle)) else {
            return;
        };
        if at + 1 == chain.len() || !paths.is_empty() {
            return;
        }
        let stored: Option<Vec<String>> = chain[at + 1..]
            .iter()
            .map(|copy| {
                sources
                    .get(copy)
                    .map(|source| format!("{:X}", source.value()))
            })
            .collect();
        if let Some(stored) = stored {
            *paths = stored;
            chain.truncate(at + 1);
        }
    };
    use document::objects::{AssociativeData, ObjectType};
    for object in doc.objects.values_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            store(&mut reference.xrefs, &mut reference.xref_paths);
            store(
                &mut reference.intersection_objects,
                &mut reference.intersection_xref_paths,
            );
        }
    }
}

/// Point the dimension references a file kept by source handle (see
/// [`store_references_by_source`]) at the copies the merge of the xref
/// `br_handle` just made, and make the dimension's association a reactor of
/// them. A reference whose object the xref no longer has stays as it was read.
fn link_stored_references(doc: &mut Document, br_handle: Handle, copies: &HashMap<Handle, Handle>) {
    use document::objects::{AssociativeData, ObjectType};
    let stored = doc.objects.values().any(|object| match object {
        ObjectType::Associative(object) => match &object.data {
            AssociativeData::DimensionAssociation(association) => {
                association.references.iter().flatten().any(|reference| {
                    !reference.xref_paths.is_empty()
                        || !reference.intersection_xref_paths.is_empty()
                })
            }
            _ => false,
        },
        _ => false,
    });
    if !stored {
        return;
    }
    let inserts = xref_inserts(doc, br_handle);
    let link = |chain: &mut Vec<Handle>, paths: &mut Vec<String>| -> Vec<Handle> {
        if paths.is_empty() || !chain.last().is_some_and(|last| inserts.contains(last)) {
            return Vec::new();
        }
        let found: Option<Vec<Handle>> = paths
            .iter()
            .map(|path| {
                let source = u64::from_str_radix(path.trim(), 16).ok()?;
                copies.get(&Handle::new(source)).copied()
            })
            .collect();
        let Some(found) = found else {
            return Vec::new();
        };
        chain.extend(found.iter().copied());
        paths.clear();
        found
    };
    let mut reactors: Vec<(Handle, Handle)> = Vec::new();
    for (handle, object) in doc.objects.iter_mut() {
        let ObjectType::Associative(object) = object else {
            continue;
        };
        let AssociativeData::DimensionAssociation(association) = &mut object.data else {
            continue;
        };
        for reference in association.references.iter_mut().flatten() {
            let linked = link(&mut reference.xrefs, &mut reference.xref_paths)
                .into_iter()
                .chain(link(
                    &mut reference.intersection_objects,
                    &mut reference.intersection_xref_paths,
                ));
            reactors.extend(linked.map(|copy| (copy, *handle)));
        }
    }
    for (entity, association) in reactors {
        if let Some(entity) = doc.get_entity_mut(entity) {
            if !entity.common().reactors.contains(&association) {
                entity.common_mut().reactors.push(association);
            }
        }
    }
}

fn parsed_cache() -> &'static Mutex<HashMap<String, document::ReadOutcome>> {
    static PARSED: OnceLock<Mutex<HashMap<String, document::ReadOutcome>>> = OnceLock::new();
    PARSED.get_or_init(|| Mutex::new(HashMap::default()))
}

/// Keep a picked or dropped drawing's bytes, keyed by the file name the
/// drawing's xref references will be matched against. Registering supersedes
/// any eager parse cached for the same file, so a re-pick (or a drop that
/// finally supplies a missing reference) reloads from the new bytes.
///
/// Names are bare on the web, so two DISTINCT same-named drawings cannot be
/// told apart: the newest registration wins for resolution, ARCHIVE, and
/// XRELOAD alike — consistent with what the drawing itself displays, but a
/// fundamental browser limit (native distinguishes them by folder).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // mirrors image_model::register_source
pub fn register_source(name: &str, bytes: Arc<Vec<u8>>) {
    {
        let mut cache = source_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (map, order) = &mut *cache;
        // A differently-cased name is still the same browser source.
        // Keep only the newest spelling/bytes so lookup cannot return a
        // previous revision from a hash-map iteration in arbitrary order.
        map.retain(|key, _| key == name || !same_file_name(key, name));
        order.retain(|key| key == name || !same_file_name(key, name));
        if !map.contains_key(name) {
            order.push_back(name.to_string());
            while order.len() > SOURCE_CAP {
                if let Some(evicted) = order.pop_front() {
                    map.remove(&evicted);
                }
            }
        }
        map.insert(name.to_string(), bytes);
    }
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|parsed, _| !same_file_name(parsed, name));
}

/// Cache an off-thread parse (web parse worker) for the next resolve to
/// merge. The entry is one-shot: a resolve consumes it, so a later reload
/// re-reads the registered bytes instead of replaying a stale document.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn register_parsed(name: &str, outcome: document::ReadOutcome) {
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_string(), outcome);
}

/// Registry key whose trailing file name matches `raw` (case-insensitive) —
/// the web stand-in for `resolve_path`, which has no filesystem to consult.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // unit-tested on native
pub fn find_registered_source(raw: &str) -> Option<String> {
    source_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
        .keys()
        .find(|key| same_file_name(key, raw))
        .cloned()
}

/// Bytes registered under exactly `key`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn registered_bytes(key: &str) -> Option<Arc<Vec<u8>>> {
    source_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
        .get(key)
        .cloned()
}

/// Take the cached parse for `key`, if one is pending.
#[cfg(any(target_arch = "wasm32", test))]
fn take_parsed(key: &str) -> Option<document::ReadOutcome> {
    parsed_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(key)
}

/// Read a registered xref on the web: the cached off-thread parse when the
/// pick/open pre-pass produced one, otherwise a direct parse of the
/// registered bytes (the eager parse never caches recoverable outcomes —
/// those must keep their stats so phase 2 reports them as Failed, like the
/// native reader does).
#[cfg(target_arch = "wasm32")]
fn read_registered_outcome(
    key: &str,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> Result<document::ReadOutcome, String> {
    if let Some(mut outcome) = take_parsed(key) {
        finalize_xref_outcome(&mut outcome);
        return Ok(outcome);
    }
    let Some(bytes) = registered_bytes(key) else {
        return Err(format!("no registered bytes for xref \"{key}\""));
    };
    let mut outcome = read_outcome_from_bytes(key, bytes, progress)?;
    finalize_xref_outcome(&mut outcome);
    Ok(outcome)
}

/// Parse a registered drawing for transmittal dependency discovery without
/// consuming the one-shot parse cache used by XREF resolution.
#[cfg(target_arch = "wasm32")]
pub fn registered_document(key: &str) -> Result<Document, String> {
    let bytes =
        registered_bytes(key).ok_or_else(|| format!("no registered bytes for xref \"{key}\""))?;
    let mut outcome = read_outcome_from_bytes(key, bytes, None)?;
    finalize_xref_outcome(&mut outcome);
    Ok(outcome.document)
}

/// Apply the same post-parse fixups the file-open tail applies, so merged
/// xref content behaves like natively loaded content.
fn finalize_xref_outcome(outcome: &mut document::ReadOutcome) {
    let doc = &mut outcome.document;
    super::normalize_block_origins(doc);
    if outcome.stats.source_format == Some(document::SourceFormat::Dxf) {
        super::fix_dxf_layout_plot_settings(doc);
    }
    super::fix_viewport_status_flags(doc);
    crate::entities::mtext::settle_linked_columns(doc);
    super::take_back_civil_proxies(doc);
    super::fix_current_style_names(doc);
}

/// Parse DWG/DXF bytes into a reader outcome — `load_file_with_progress`
/// for the browser, where the "file" is the registry entry. Recoverable
/// parse issues stay in the stats instead of failing the read, matching the
/// native xref loader's behaviour (phase 2 turns them into Failed).
#[cfg(target_arch = "wasm32")]
fn read_outcome_from_bytes(
    name: &str,
    bytes: Arc<Vec<u8>>,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> Result<document::ReadOutcome, String> {
    use document::DwgReader;
    use document::DxfReader;
    // The readers keep their stream and want an owned, 'static buffer —
    // take the registry `Arc`'s contents by value (one copy; the worker
    // pre-parse makes this fallback path the exception, not the rule).
    let bytes = bytes.to_vec();
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    // A `.bak`/`.sv$` copy hides the real format behind its extension —
    // sniff the leading bytes, exactly as the path-based reader does.
    let effective = if matches!(ext.as_str(), "bak" | "sv$") {
        super::sniff_dwg_or_dxf_bytes(&bytes).to_string()
    } else {
        ext.clone()
    };
    let file_len = bytes.len() as u64;
    let outcome = match effective.as_str() {
        "dwg" => {
            let options = ocs_save::dwg_read_options(false, file_len);
            let mut reader =
                DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), options);
            if let Some(progress) = progress {
                reader.set_progress_callback(progress);
            }
            reader.read_with_stats()
        }
        "dxf" => DxfReader::from_reader(std::io::Cursor::new(bytes))
            .and_then(|reader| reader.read_with_stats()),
        _ => return Err(format!("Unsupported file format: .{ext}")),
    };
    let outcome = outcome.map_err(|error| ocs_save::dwg_read_error_message(&error, file_len))?;
    if !outcome.stats.has_usable_drawing_data() {
        return Err("initial read returned no source drawing records".to_string());
    }
    Ok(outcome)
}

/// Scan `doc` for XREF block-records, resolve their paths relative to
/// `base_dir`, and populate each xref block with entities from the
/// referenced file.
///
/// Returns a list of [`XrefInfo`] describing each xref block found.
pub fn resolve_xrefs(doc: &mut Document, base_dir: &Path) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, None, false, None)
}

/// Refresh a single DWG tree for an editing session. The source documents
/// stay read-only. Only the derived display geometry in the host is replaced.
pub fn refresh_nested_dwg(
    doc: &mut Document,
    base_dir: &Path,
    root: u64,
    hidden: &crate::io::xref_model::UnloadSet,
) -> Result<(), String> {
    use crate::io::xref_model::UnloadKey;
    let handle = Handle::new(root);
    let br = doc.block_records.iter().find(|r| r.handle == handle)
        .filter(|r| (r.flags.is_xref || r.flags.is_xref_overlay) && !r.flags.is_xref_unloaded)
        .ok_or("The parent reference is unavailable.")?;
    if !Path::new(&br.xref_path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwg")) {
        return Err("The parent must be a DWG reference.".into());
    }
    let raw = br.xref_path.clone();
    let name = br.name.clone();
    let mut read = read_xref_file(&raw, base_dir, None);
    let Some(Ok(outcome)) = read.outcome.as_ref() else {
        return Err("Could not read the parent DWG.".into());
    };
    if outcome.stats.recovered() || !outcome.stats.stream_completed || outcome.stats.skipped_source_records > 0 {
        return Err("A complete parent DWG is required.".into());
    }
    read.session_hidden = hidden.as_set().iter().filter_map(|k| match k {
        UnloadKey::Nested(key) => Some(*key),
        UnloadKey::Direct(_) => None,
    }).collect();
    let mut results = Vec::new();
    merge_xref_reads(doc, vec![(name, raw, handle, read)], &mut results, None);
    if results.first().is_some_and(|r| r.status == XrefStatus::Loaded) {
        Ok(())
    } else {
        Err("Could not rebuild the nested reference.".into())
    }
}

/// The pictures and underlays that show in `doc` and whose file is nowhere to
/// be found, each once, under the path the drawing stores. Opening names them
/// like a missing reference.
#[cfg(not(target_arch = "wasm32"))]
pub fn missing_pictures(doc: &Document, base_dir: &Path) -> Vec<XrefInfo> {
    use document::objects::ObjectType;

    let shown = doc.entities().filter_map(|entity| match entity {
        EntityType::RasterImage(image) => image.definition_handle,
        EntityType::Underlay(underlay) => Some(underlay.definition_handle),
        _ => None,
    });
    let paths: std::collections::BTreeSet<&str> = shown
        .filter_map(|handle| match doc.objects.get(&handle)? {
            ObjectType::ImageDefinition(definition) => Some(definition.file_name.as_str()),
            ObjectType::UnderlayDefinition(definition) if !definition.unloaded => {
                Some(definition.file_path.as_str())
            }
            _ => None,
        })
        .filter(|path| !path.trim().is_empty())
        .collect();
    paths
        .into_iter()
        .filter(|path| crate::paths::resolve_image_file(path, Some(base_dir)).is_none())
        .map(|path| XrefInfo {
            name: path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
            path: path.to_string(),
            status: XrefStatus::NotFound,
            diagnostics: Vec::new(),
            read_stats: None,
            source_sha256: None,
            ifc_receipt: None,
            other_drawing: false,
        })
        .collect()
}

/// Reload only the direct xref block records identified by `keys`.
///
/// Unlike [`resolve_xrefs`], this never touches unmatched references.  This is
/// the operation behind `XREF Reload <name>`: a targeted reload must not
/// silently reload (or alter the stale baseline of) every other reference.
pub fn resolve_xrefs_for_keys(
    doc: &mut Document,
    base_dir: &Path,
    keys: &HashSet<Handle>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, Some(keys), false, None)
}

pub fn resolve_xrefs_for_keys_in_session(
    doc: &mut Document,
    base_dir: &Path,
    keys: &HashSet<Handle>,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, None, Some(keys), false, session)
}

/// Resolve XREFs while reporting completed work units. This is the open
/// path: a reference the file stores as unloaded stays unloaded.
///
/// Each reference contributes 1000 parse units and 1000 merge units. Parsing
/// progress comes directly from the DWG reader when available, so one large
/// XREF advances smoothly instead of making the file-open bar appear frozen.
pub fn resolve_xrefs_with_progress(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, progress, None, true, None)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_xrefs_with_preview(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
    batch: ifc_slice::ReadBatch,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_ifc_batch(doc, base_dir, progress, None, true, session, batch, None)
}

pub fn resolve_xrefs_with_progress_in_session(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_filter(doc, base_dir, progress, None, true, session)
}

fn resolve_xrefs_with_filter(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
    only: Option<&HashSet<Handle>>,
    honor_unloaded: bool,
    session: Option<&ocs_save::IfccadSession>,
) -> Vec<XrefInfo> {
    resolve_xrefs_with_ifc_batch(
        doc,
        base_dir,
        progress,
        only,
        honor_unloaded,
        session,
        ifc_slice::ReadBatch::default(),
        None,
    )
}

/// Exercise the browser's registered-source reader and the same resolver
/// and merge on the native test host.
#[cfg(any(test, feature = "test-hooks"))]
pub fn resolve_xrefs_from_registered_ifc(doc: &mut Document) -> Vec<XrefInfo> {
    resolve_xrefs_with_ifc_batch(
        doc,
        Path::new(""),
        None,
        None,
        false,
        None,
        ifc_slice::ReadBatch::from_registry(),
        None,
    )
}

/// Direct and embedded block placements, including paper-space and table pictures.
#[cfg(not(target_arch = "wasm32"))]
fn visit_placed_blocks(doc: &Document, entity: &EntityType, mut visit: impl FnMut(Handle)) {
    use crate::entities::dim_override;

    match entity {
        EntityType::Insert(insert) => {
            if let Some(record) = doc.block_records.get(&insert.block_name) {
                visit(record.handle);
            }
        }
        EntityType::Dimension(dim) => {
            if let Some(record) = doc.block_records.get(&dim.base().block_name) {
                visit(record.handle);
            }
            for code in [
                dim_override::DIMBLK,
                dim_override::DIMBLK1,
                dim_override::DIMBLK2,
                dim_override::DIMLDRBLK,
            ] {
                if let Some(handle) = dim_override::handle(&entity.common().extended_data, code) {
                    visit(handle);
                }
            }
        }
        EntityType::Leader(leader) => {
            if let Some(handle) =
                dim_override::handle(&leader.common.extended_data, dim_override::DIMLDRBLK)
            {
                visit(handle);
            }
        }
        EntityType::Table(table) => {
            if let Some(handle) = table.block_record_handle {
                visit(handle);
            }
            for usage in crate::entities::block_ref::entity_owned_block_uses(doc, entity, 1.0) {
                visit(usage.block);
            }
        }
        EntityType::MultiLeader(leader) => {
            if let Some(handle) = leader.arrowhead_handle {
                visit(handle);
            }
            for line in leader
                .context
                .leader_roots
                .iter()
                .flat_map(|root| &root.lines)
            {
                if let Some(handle) = line.arrowhead_handle {
                    visit(handle);
                }
            }
            for usage in crate::entities::block_ref::entity_owned_block_uses(doc, entity, 1.0) {
                visit(usage.block);
            }
        }
        _ => {}
    }
}

/// Only an empty definition without an owner or any placement can be
/// redundant. Inspect references in every space before reading any DWGs.
#[cfg(not(target_arch = "wasm32"))]
fn unplaced_definition_candidates(doc: &Document) -> HashSet<Handle> {
    let roots: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|r| (r.flags.is_xref || r.flags.is_xref_overlay) && !r.xref_path.is_empty())
        .map(|r| r.handle)
        .collect();
    if roots.len() < 2 {
        return HashSet::default();
    }
    let mut candidates: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|r| {
            roots.contains(&r.handle)
                && !r.flags.is_xref_unloaded
                && r.insert_handles.is_empty()
                && r.entity_handles.is_empty()
                && Path::new(&r.xref_path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
        })
        .map(|r| r.handle)
        .collect();
    if candidates.is_empty() {
        return HashSet::default();
    }
    for style in doc.dim_styles.iter() {
        for handle in [style.dimblk, style.dimblk1, style.dimblk2, style.dimldrblk] {
            candidates.remove(&handle);
        }
        for name in [&style.dimblk_name, &style.dimblk1_name, &style.dimblk2_name] {
            if let Some(record) = doc.block_records.get(name) {
                candidates.remove(&record.handle);
            }
        }
    }
    // Count placements in every block, including paperspace and unused local
    // definitions. Preserve any pre-existing body even with a stale member list.
    for entity in doc.entities() {
        visit_placed_blocks(doc, entity, |handle| {
            candidates.remove(&handle);
        });
        if !matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            candidates.remove(&entity.common().owner_handle);
        }
    }
    let placed: HashSet<_> = roots.difference(&candidates).copied().collect();
    if placed.is_empty() || candidates.is_empty() {
        return HashSet::default();
    }
    candidates
}

fn resolve_xrefs_with_ifc_batch(
    doc: &mut Document,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
    only: Option<&HashSet<Handle>>,
    honor_unloaded: bool,
    session: Option<&ocs_save::IfccadSession>,
    ifc_sources: ifc_slice::ReadBatch,
    upgrades: Option<&mut Vec<ifc_slice::continuity::runtime::PendingUpgrade>>,
) -> Vec<XrefInfo> {
    let mut result = Vec::new();
    // Resolve real placements first on open. Explicit reloads (including
    // inserting a deferred definition) must always read the requested files.
    #[cfg(not(target_arch = "wasm32"))]
    let pending = if only.is_none() && honor_unloaded && session.is_none() {
        unplaced_definition_candidates(doc)
    } else {
        HashSet::default()
    };
    #[cfg(target_arch = "wasm32")]
    let pending: HashSet<Handle> = HashSet::default();
    let ifc_views = ifc_slice::view_requests(doc);
    // Auto-resolve every xref — frustum + LOD culling keep GPU cost bounded.
    let mut xref_entries: Vec<(String, String, Handle)> = Vec::new();
    for br in doc.block_records.iter() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay)
            || br.xref_path.is_empty()
            || !only.is_none_or(|keys| keys.contains(&br.handle))
        {
            continue;
        }
        if pending.contains(&br.handle) {
            continue;
        }
        if honor_unloaded && br.flags.is_xref_unloaded {
            result.push(XrefInfo {
                name: br.name.clone(),
                path: br.xref_path.clone(),
                status: XrefStatus::Unloaded,
                diagnostics: Vec::new(),
                read_stats: None,
                source_sha256: None,
                #[cfg(not(target_arch = "wasm32"))]
                ifc_receipt: None,
                other_drawing: false,
            });
            continue;
        }
        xref_entries.push((br.name.clone(), br.xref_path.clone(), br.handle));
    }
    let xref_count = xref_entries.len();
    let total_units = xref_count.saturating_mul(2000);
    if let Some(progress) = &progress {
        progress(0, total_units);
    }

    // Phase 1 — parse every referenced file in parallel. Each `load_file`
    // reads and decodes an independent DWG/DXF and touches nothing in the host
    // `doc`, so the expensive parse of several large discipline files overlaps
    // instead of running back-to-back. (The merge in phase 2 mutates `doc`, so
    // it stays serial.) `resolve_path` is pure and `base_dir` is shared &-ref.
    use crate::par::prelude::*;
    let parse_units: std::sync::Arc<Vec<std::sync::atomic::AtomicU16>> = std::sync::Arc::new(
        (0..xref_count)
            .map(|_| std::sync::atomic::AtomicU16::new(0))
            .collect(),
    );
    let parsed: Vec<(String, String, Handle, XrefRead)> = xref_entries
        .into_par_iter()
        .enumerate()
        .map(|(xref_index, (block_name, raw_path, br_handle))| {
            let guard = (
                raw_path.clone(),
                doc.block_records
                    .iter()
                    .find(|r| r.handle == br_handle)
                    .is_some_and(|r| r.flags.is_xref_unloaded),
                session.map_or(0, |s| s.source_generation()),
            );
            let units = std::sync::Arc::clone(&parse_units);
            let nested_progress = progress.as_ref().map(|progress| {
                let progress = std::sync::Arc::clone(progress);
                let callback: std::sync::Arc<dyn Fn(u16) + Send + Sync> =
                    std::sync::Arc::new(move |value| {
                        units[xref_index]
                            .store(value.min(1000), std::sync::atomic::Ordering::Relaxed);
                        let completed = units
                            .iter()
                            .map(|unit| unit.load(std::sync::atomic::Ordering::Relaxed) as usize)
                            .sum();
                        progress(completed, total_units);
                    });
                callback
            });
            let format = session
                .and_then(|s| s.external_source(br_handle))
                .map(|source| source.source.format());
            let ifc_read = ifc_views.get(&br_handle).map(|view| match view {
                Ok(view) => match session.and_then(|s| s.external_source_bytes(br_handle, &raw_path)) {
                    Some(source) => ifc_sources.read_bound_for_host(&raw_path, base_dir, view, (doc, br_handle), upgrades.is_some(), &source),
                    None => ifc_sources.read_for_host(&raw_path, base_dir, view, doc, br_handle, upgrades.is_some()),
                },
                Err(error) => ifc_slice::failed_read(&raw_path, base_dir, error),
            });
            let mut read = if let Some(read) = ifc_read {
                read
            } else if let Some(bytes) =
                session.and_then(|s| s.external_source_bytes(br_handle, &raw_path))
            {
                let mut read = if bytes.resource_id == 1 {
                    let mut read = read_source_bytes_for_format(
                        &bytes.file_name,
                        &bytes.bytes,
                        format.unwrap_or(document::ifccad::IfccadExternalSourceFormat::Ifccad),
                        None,
                    );
                    read.content = session
                        .and_then(|s| s.external_source(br_handle))
                        .map(|s| s.source);
                    read.outcome = Some(Ok(document::ReadOutcome::new(
                        Document::new(),
                        document::ReadStats {
                            record_stream_read: true,
                            stream_completed: true,
                            source_records: 1,
                            decoded_source_records: 1,
                            ..Default::default()
                        },
                    )));
                    read
                } else {
                    read_source_bytes_for_format(
                        &bytes.file_name,
                        &bytes.bytes,
                        format.unwrap_or_else(|| source_read::inferred_format(&bytes.bytes)),
                        nested_progress,
                    )
                };
                read.resource_id = Some(bytes.resource_id);
                read
            } else if cfg!(target_arch = "wasm32")
                && session.and_then(|s| s.external_source(br_handle)).is_some()
            {
                XrefRead {
                    root_stamp: None,
                    resolved: None,
                    outcome: None,
                    source_sha256: None,
                    content: None,
                    context: None,
                    resource_id: None,
                    nested_rows: Vec::new(),
                    graph_diagnostics: Vec::new(),
                    session_hidden: Default::default(),
                    guard: None,
                    circular_root: false,
                    ifc_reload: None,
                }
            } else {
                read_xref_file_for_format(&raw_path, base_dir, nested_progress, format)
            };
            parse_units[xref_index].store(1000, std::sync::atomic::Ordering::Relaxed);
            if let Some(progress) = &progress {
                let completed = parse_units
                    .iter()
                    .map(|unit| unit.load(std::sync::atomic::Ordering::Relaxed) as usize)
                    .sum();
                progress(completed, total_units);
            }
            read.guard = Some(guard);
            (block_name, raw_path, br_handle, read)
        })
        .collect();
    drop(ifc_sources);
    let updated_ifc: Vec<_> = parsed
        .iter()
        .filter(|(_, _, handle, read)| {
            ifc_views.contains_key(handle) && matches!(read.outcome.as_ref(), Some(Ok(_)))
        })
        .map(|(name, _, handle, _)| (name.clone(), *handle))
        .collect();
    for (_, handle) in &updated_ifc {
        if parsed
            .iter()
            .any(|(_, _, h, r)| h == handle && r.ifc_reload.is_none())
        {
            store_references_by_source(doc, *handle);
        }
    }
    let mut children = HashMap::default();
    merge_xref_reads_with_ifc_upgrades(
        doc,
        parsed,
        &mut result,
        progress.as_ref(),
        session,
        upgrades,
        (!pending.is_empty()).then_some(&mut children),
    );
    #[cfg(not(target_arch = "wasm32"))]
    if !pending.is_empty() {
        let mut remaining = HashSet::default();
        for record in doc.block_records.iter().filter(|r| pending.contains(&r.handle)) {
            let matched = resolve_path(&record.xref_path, base_dir).and_then(|path| {
                let stamp = children.get(&graph::desktop_identity(&path))?;
                Some((path, *stamp))
            });
            if let Some((path, leaf_stamp)) = matched {
                // CAD files may repeat a nested drawing in the host table.
                // A successfully traversed leaf has no rows to re-key. Reuse
                // only that fact, never a partial or parent-specific tree.
                if let Some(stamp) = leaf_stamp {
                    let key = NestedScanKey {
                        path: path.to_string_lossy().into_owned(),
                        root_key: record.handle.value(),
                        locator: record.xref_path.clone(),
                        host: doc.source_path.clone(),
                    };
                    remember_nested_scan(key, Some(stamp), NestedScan::default());
                }
                result.push(XrefInfo {
                    name: record.name.clone(),
                    path: path.to_string_lossy().into_owned(),
                    status: XrefStatus::Deferred,
                    diagnostics: Vec::new(),
                    read_stats: None,
                    source_sha256: None,
                    ifc_receipt: None,
                    other_drawing: false,
                });
            } else {
                remaining.insert(record.handle);
            }
        }
        if !remaining.is_empty() {
            result.extend(resolve_xrefs_with_filter(
                doc, base_dir, None, Some(&remaining), true, session,
            ));
        }
    }
    ifc_slice::warn_unresolved(doc, &updated_ifc, &mut result);
    result
}

pub mod ifc_slice;

/// What the read of one referenced drawing found, before the merge: the
/// file it resolved to, the reader's outcome (none when no file was found)
/// and the source hash of a damaged read.
#[derive(Clone, Debug)]
pub struct XrefRead {
    root_stamp: Option<(u64, std::time::SystemTime)>,
    resolved: Option<PathBuf>,
    pub outcome: Option<Result<document::ReadOutcome, String>>,
    source_sha256: Option<String>,
    content: Option<document::ifccad::IfccadExternalSourceContent>,
    context: Option<document::IfccadRoundtripContext>,
    resource_id: Option<u64>,
    nested_rows: Vec<ocs_save::ExternalReferenceRow>,
    graph_diagnostics: Vec<String>,
    session_hidden: HashSet<u64>,
    guard: Option<(String, bool, u64)>,
    circular_root: bool,
    ifc_reload: Option<Box<ifc_slice::continuity::runtime::PendingReload>>,
}

impl XrefRead {
    pub fn insertion_units(&self) -> Option<i16> {
        Some(
            self.outcome
                .as_ref()?
                .as_ref()
                .ok()?
                .document
                .header
                .insertion_units,
        )
    }

    pub fn source_content(&self) -> Option<document::ifccad::IfccadExternalSourceContent> {
        let outcome = self.outcome.as_ref()?.as_ref().ok()?;
        if let Some(content) = &self.content {
            return Some(content.clone());
        }
        match outcome.stats.source_format {
            Some(document::SourceFormat::Dwg) => {
                Some(document::dwg_external_source_content(&outcome.document))
            }
            Some(document::SourceFormat::Dxf) => {
                Some(document::dxf_external_source_content(&outcome.document))
            }
            _ => None,
        }
    }
}

pub fn read_source_bytes(name: &str, bytes: &[u8]) -> XrefRead {
    read_source_bytes_for_format(name, bytes, source_read::inferred_format(bytes), None)
}

fn read_source_bytes_for_format(
    name: &str,
    bytes: &[u8],
    format: document::ifccad::IfccadExternalSourceFormat,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    let mut read = source_read::read(name, bytes, format, progress);
    if let Some(Ok(outcome)) = read.outcome.as_mut() {
        finalize_xref_outcome(outcome);
    }
    read
}

/// Read and parse the drawing that a reference stored as `raw_path` names,
/// resolved against `base_dir`. It touches no host document, so it can run
/// on any thread; [`merge_xref_reads`] merges the result.
pub fn read_xref_file(
    raw_path: &str,
    base_dir: &Path,
    progress: Option<std::sync::Arc<dyn Fn(u16) + Send + Sync>>,
) -> XrefRead {
    read_xref_file_for_format(raw_path, base_dir, progress, None)
}

fn read_xref_file_for_format(
    raw_path: &str,
    base_dir: &Path,
    progress: Option<Arc<dyn Fn(u16) + Send + Sync>>,
    format: Option<document::ifccad::IfccadExternalSourceFormat>,
) -> XrefRead {
    // Native unknown schemes are retained, but must never reach filename fallback.
    if let Err(error) = document::external_source_location_from_cad_path(raw_path)
        .and_then(|location| document::external_source_location_to_cad_path(&location))
    {
        return XrefRead {
            root_stamp: None,
            resolved: None,
            outcome: Some(Err(format!(
                "Unsupported source location {raw_path}: {error}"
            ))),
            source_sha256: None,
            content: None,
            context: None,
            resource_id: None,
            nested_rows: Vec::new(),
            graph_diagnostics: Vec::new(),
            session_hidden: Default::default(),
            guard: None,
            circular_root: false,
            ifc_reload: None,
        };
    }
    let resolved = resolve_path(raw_path, base_dir);
    // Stamp the input before parsing. A replacement during the read must invalidate the walk.
    let root_stamp = resolved
        .as_deref()
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dwg"))
        })
        .and_then(|path| file_stamp(path.to_str()?));
    #[cfg(not(target_arch = "wasm32"))]
    let initial_fingerprint = resolved
        .as_ref()
        .and_then(|path| crate::io::edit_lock::FileFingerprint::capture(path).ok());
    let mut content = None;
    let mut context = None;
    #[cfg(not(target_arch = "wasm32"))]
    let outcome = resolved.as_ref().map(|path| {
        use document::ifccad::IfccadExternalSourceFormat;
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let ordinary_cad_path = match format {
            Some(IfccadExternalSourceFormat::Dwg) => matches!(ext.as_str(), "dwg" | "dwt" | "dws"),
            Some(IfccadExternalSourceFormat::Dxf) => ext == "dxf",
            Some(IfccadExternalSourceFormat::Ifccad) => false,
            Some(_) => false,
            None => matches!(ext.as_str(), "dwg" | "dwt" | "dws" | "dxf"),
        };
        if ordinary_cad_path {
            return super::load_file_with_progress(path, progress);
        }
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        let read = source_read::read(
            &path.to_string_lossy(),
            &bytes,
            format.unwrap_or_else(|| source_read::inferred_format(&bytes)),
            progress,
        );
        content = read.content;
        context = read.context;
        read.outcome
            .unwrap_or_else(|| Err("Source read returned no outcome".into()))
            .and_then(|outcome| super::finalize_loaded_outcome(path, outcome))
    });
    // Web: read the registry — the cached off-thread parse when the
    // pick/open pre-pass made one, otherwise the registered bytes.
    #[cfg(target_arch = "wasm32")]
    let outcome = resolved.as_ref().map(|path| {
        let bytes = registered_bytes(&path.to_string_lossy());
        if format.is_none()
            && bytes.as_ref().is_some_and(|bytes| {
                source_read::inferred_format(bytes)
                    != document::ifccad::IfccadExternalSourceFormat::Ifccad
            })
        {
            return read_registered_outcome(&path.to_string_lossy(), progress);
        }
        let format = format.or_else(|| {
            bytes
                .as_ref()
                .map(|bytes| source_read::inferred_format(bytes))
        });
        match (format, bytes) {
            (Some(format), Some(bytes)) => {
                let read =
                    read_source_bytes_for_format(&path.to_string_lossy(), &bytes, format, progress);
                content = read.content;
                context = read.context;
                read.outcome
                    .unwrap_or_else(|| Err("Source read returned no outcome".into()))
            }
            _ => read_registered_outcome(&path.to_string_lossy(), progress),
        }
    });
    let source_sha256 = resolved.as_ref().and_then(|path| {
        let needs_fingerprint = match &outcome {
            Some(Ok(outcome)) => {
                outcome.stats.recovered()
                    || outcome.stats.skipped_source_records > 0
                    || !outcome.stats.stream_completed
            }
            Some(Err(_)) => true,
            None => false,
        };
        if !needs_fingerprint {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            super::stable_sha256_file(path, initial_fingerprint.as_ref())
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::io::recovery::sha256_file(path).ok()
        }
    });
    XrefRead {
        root_stamp,
        resolved,
        outcome,
        source_sha256,
        content,
        context,
        resource_id: None,
        nested_rows: Vec::new(),
        graph_diagnostics: Vec::new(),
        session_hidden: Default::default(),
        guard: None,
        circular_root: false,
        ifc_reload: None,
    }
}

/// Merge each read into its reference's block (`block_name`, the stored
/// `raw_path`, the block record `br_handle`), in the order given, so handle
/// allocation is deterministic. It reads no file.
pub fn merge_xref_reads(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&std::sync::Arc<dyn Fn(usize, usize) + Send + Sync>>,
) {
    merge_xref_reads_in_session(doc, parsed, result, progress, None)
}

pub fn merge_xref_reads_in_session(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
) {
    merge_xref_reads_with_ifc_upgrades(doc, parsed, result, progress, session, None, None)
}

/// A block's membership list can omit copies still in the flat entity store.
/// Check ownership once, before the first merge starts growing that store.
fn empty_xref_blocks(doc: &Document) -> HashSet<Handle> {
    let mut empty: HashSet<_> = doc
        .block_records
        .iter()
        .filter(|br| (br.flags.is_xref || br.flags.is_xref_overlay) && br.entity_handles.is_empty())
        .map(|br| br.handle)
        .collect();
    for entity in doc.entities() {
        if empty.is_empty() {
            break;
        }
        empty.remove(&entity.common().owner_handle);
    }
    empty
}

fn merge_xref_reads_with_ifc_upgrades(
    doc: &mut Document,
    parsed: Vec<(String, String, Handle, XrefRead)>,
    result: &mut Vec<XrefInfo>,
    progress: Option<&Arc<dyn Fn(usize, usize) + Send + Sync>>,
    session: Option<&ocs_save::IfccadSession>,
    mut upgrades: Option<&mut Vec<ifc_slice::continuity::runtime::PendingUpgrade>>,
    mut loaded_children: Option<&mut HashMap<graph::XrefResourceId, Option<FileStamp>>>,
) {
    let xref_count = parsed.len();
    let total_units = xref_count.saturating_mul(2000);
    result.reserve(parsed.len());
    // Ordinary merges populate only the target and freshly allocated nested
    // blocks. An IFC continuity update can replace the host, so don't carry
    // any knowledge of empty blocks across such an update.
    let mut empty = if xref_count > 1 && parsed.iter().all(|(_, _, _, r)| r.ifc_reload.is_none()) {
        empty_xref_blocks(doc)
    } else {
        HashSet::default()
    };
    for (merge_index, (block_name, raw_path, br_handle, mut read)) in parsed.into_iter().enumerate()
    {
        if read
            .guard
            .as_ref()
            .is_some_and(|(path, unloaded, generation)| {
                session.map_or(0, |s| s.source_generation()) != *generation
                    || !doc.block_records.iter().any(|r| {
                        r.handle == br_handle
                            && r.xref_path == *path
                            && r.flags.is_xref_unloaded == *unloaded
                    })
            })
        {
            result.push(XrefInfo {
                name: block_name,
                path: raw_path,
                status: XrefStatus::Failed,
                diagnostics: vec![
                    "Reference changed while loading; obsolete source result ignored".into(),
                ],
                read_stats: None,
                source_sha256: None,
                #[cfg(not(target_arch = "wasm32"))]
                ifc_receipt: None,
                other_drawing: false,
            });
            continue;
        }
        if read.ifc_reload.is_some() {
            use ifc_slice::continuity::runtime::{self, Applied, ApplyMode};
            let mut diagnostics: Vec<String> = read
                .outcome
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .map(|o| {
                    o.document
                        .notifications
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let mode = if upgrades.is_some() {
                ApplyMode::Reload
            } else {
                ApplyMode::Materialize
            };
            let status = match runtime::apply(doc, &block_name, br_handle, &read, mode) {
                Ok(Applied::Committed(s)) => {
                    if mode == ApplyMode::Reload
                        && read.ifc_reload.as_ref().is_some_and(|pending| {
                            pending.packet.view.completion == bim_drawing::output::Completion::Partial
                        })
                    {
                        diagnostics.push("The IFC projection has warnings. Some lines may be missing.".into());
                    }
                    link_following_lines(doc, br_handle);
                    diagnostics.push(format!(
                        "IFC XREF: {} retained line bindings, {} fresh lines, {} unresolved dimension references.",
                        s.retained_lines, s.fresh_lines, s.unresolved_references
                    ));
                    XrefStatus::Loaded
                }
                Ok(Applied::Preview(p)) => {
                    diagnostics.push(format!("IFC v3 upgrade requires review: {} dimension references will remain unresolved. Keep v2 or accept the upgrade.",p.summary.unresolved_references));
                    if let Some(queue) = upgrades.as_deref_mut() {
                        queue.push(p);
                    }
                    XrefStatus::Failed
                }
                Err(error) => {
                    diagnostics.push(error);
                    XrefStatus::Failed
                }
            };
            #[cfg(not(target_arch = "wasm32"))]
            let ifc_receipt = read.ifc_reload.as_deref()
                .filter(|_| status == XrefStatus::Loaded)
                .and_then(|pending| ifc_slice::continuity::reuse::receipt(doc, br_handle, pending));
            result.push(XrefInfo {
                name: block_name,
                path: read
                    .resolved
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or(raw_path),
                status,
                diagnostics,
                read_stats: read
                    .outcome
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .map(|o| o.stats.clone()),
                source_sha256: read.source_sha256.clone(),
                #[cfg(not(target_arch = "wasm32"))]
                ifc_receipt,
                other_drawing: false,
            });
            if let Some(progress) = progress {
                progress(
                    xref_count
                        .saturating_mul(1000)
                        .saturating_add((merge_index + 1).saturating_mul(1000)),
                    total_units,
                );
            }
            continue;
        }
        if let Err(error) = graph::prepare_read(doc, br_handle, &raw_path, &mut read, session) {
            read.outcome = Some(Err(error));
        }
        let source_content = read.source_content();
        // Only a complete ordinary DWG walk can stand in for the palette's own scan.
        // Never publish session-specific choices or a tree with hidden descendants.
        let cache_walk = session.is_none()
            && read.session_hidden.is_empty()
            && read.resource_id.is_none()
            && read
                .guard
                .as_ref()
                .is_some_and(|(_, unloaded, _)| !*unloaded)
            && read.root_stamp.is_some();
        let root_stamp = read.root_stamp;
        let first_diagnostic = read.graph_diagnostics.first().cloned();
        let XrefRead {
            resolved,
            outcome: xref_outcome,
            source_sha256,
            nested_rows,
            graph_diagnostics,
            circular_root,
            ..
        } = read;
        let xref_outcome = {
            xref_outcome.map(|outcome| {
                outcome.and_then(|outcome| {
                    let expected = match doc.block_records.iter().find(|r| r.handle == br_handle) {
                        Some(record) => expected_xref_guid(doc, record)?,
                        None => None,
                    };
                    if let Some(session) = session {
                        if !circular_root && session.external_source(br_handle).is_some() {
                            let content = source_content
                                .as_ref()
                                .ok_or("Source format metadata is unavailable")?;
                            session.check_external_source_reload(br_handle, content)?;
                        }
                    }
                    Ok((outcome, expected))
                })
            })
        };
        let mut other_drawing = false;
        let (status, diagnostics, read_stats) = match xref_outcome {
            Some(Ok((outcome, expected))) => {
                let recovered = outcome.stats.recovered()
                    || outcome.stats.skipped_source_records > 0
                    || !outcome.stats.stream_completed
                    || outcome.document.notifications.iter().any(|item| {
                        item.notification_type == document::notification::NotificationType::Error
                    });
                let mut diagnostics: Vec<String> = outcome
                    .document
                    .notifications
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                diagnostics.extend(
                    outcome
                        .stats
                        .diagnostics
                        .iter()
                        .map(|diagnostic| diagnostic.message.clone()),
                );
                diagnostics.extend(graph_diagnostics);
                if recovered {
                    (XrefStatus::Failed, diagnostics, Some(outcome.stats))
                } else {
                    // Reload is replacement, never append. Keep the prior merge
                    // intact until parsing succeeded, then discard its generated
                    // entities, sortents, and dependent symbols immediately before
                    // importing the replacement content.
                    //
                    // VISRETAIN=1 (`header.retain_xref_visibility`): host-side
                    // layer overrides survive the purge — snapshot them first and
                    // re-apply onto the freshly merged layers below. Without this
                    // every reload silently reset frozen/off/color tweaks the
                    // user made on `name|*` layers back to file defaults.
                    let loaded_guid = match source_content.as_ref() {
                        Some(content) => content.fingerprint_guid().unwrap_or(""),
                        None => &outcome.document.header.fingerprint_guid,
                    };
                    let observed = session.and_then(|session| {
                        session.observe_external_source_guid(br_handle, loaded_guid)
                    });
                    if let Some(changed) = observed {
                        other_drawing = changed;
                    } else if let Some(loaded) =
                        document::ifccad::normalize_ifccad_fingerprint_guid(loaded_guid)
                    {
                        let has_host_identity =
                            !doc.header.fingerprint_guid.is_empty() || doc.source_path.is_some();
                        let previous = if has_host_identity {
                            let host_key = format!(
                                "{}|{}",
                                doc.header.fingerprint_guid,
                                doc.source_path.as_deref().unwrap_or_default()
                            );
                            loaded_identities()
                                .lock()
                                .ok()
                                .and_then(|mut ids| {
                                    ids.insert((host_key, br_handle), loaded.clone())
                                })
                                .or(expected)
                        } else {
                            expected
                        };
                        other_drawing = previous
                            .is_some_and(|previous| !previous.eq_ignore_ascii_case(&loaded));
                    }
                    let visretain = doc.header.retain_xref_visibility;
                    let kept_layers = if visretain {
                        snapshot_dependent_layers(doc, &block_name)
                    } else {
                        HashMap::default()
                    };
                    let kept_handles = DependentHandles::of(doc, &block_name);
                    let is_ifc = ifc_slice::is_ifc(Path::new(&raw_path));
                    let previous = if is_ifc { None } else {
                        merged_copies().lock().ok()
                            .and_then(|mut map| map.take(doc, br_handle))
                    };
                    // A second read of this handle must unload the first one's copies.
                    let _ =
                        unload_reference_inner(doc, br_handle.value(), empty.remove(&br_handle));
                    remove_pipe_symbols(doc, &block_name);
                    ensure_block_entities(doc, &block_name);
                    if is_ifc {
                        merge_xref_display_block(doc, &block_name, br_handle, outcome.document);
                        let copies = ifc_slice::source_keys(doc, br_handle).unwrap_or_default()
                            .into_iter().map(|(copy,source)|(source,copy)).collect();
                        link_stored_references(doc, br_handle, &copies);
                    } else {
                        merge_xref_into_block(doc, &block_name, br_handle, outcome.document);
                    }
                    kept_handles.put_back(doc);
                    link_following_lines(doc, br_handle);
                    // Frozen IFC relinking is host-local; never read/write another
                    // drawing's numeric-keyed DWG copy map.
                    if let Some(previous) = previous.filter(|_| !is_ifc) {
                        relink_reloaded_references(doc, br_handle, previous);
                    }
                    // The merged body landed above the pre-merge ENDBLK; any
                    // definition whose terminator now trails its body is
                    // re-terminated.
                    crate::entities::block_ref::normalize_block_terminators(doc);
                    if visretain {
                        restore_dependent_layers(doc, &block_name, kept_layers);
                    }
                    // Only a successful merge counts. Missing, circular and
                    // deliberately unloaded edges must not suppress a host DWG.
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(children) = loaded_children.as_deref_mut() {
                        let parents: HashSet<_> =
                            nested_rows.iter().map(|r| r.parent_key).collect();
                        for row in &nested_rows {
                            if row.status != "Loaded" {
                                continue;
                            }
                            if let Some(path) = row.found_at.as_deref().map(Path::new) {
                                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwg")) {
                                    let stamp = if parents.contains(&row.key) {
                                        None
                                    } else {
                                        path.to_str().and_then(file_stamp)
                                    };
                                    children
                                        .entry(graph::desktop_identity(path))
                                        .and_modify(|previous| {
                                            if *previous != stamp {
                                                *previous = None;
                                            }
                                        })
                                        .or_insert(stamp);
                                }
                            }
                        }
                    }
                    if let Some(session) = session {
                        session.set_nested_source_rows(br_handle, nested_rows);
                    } else if cache_walk {
                        if let Some(path) = resolved.as_deref().and_then(Path::to_str) {
                            let key = NestedScanKey {
                                path: path.to_owned(),
                                root_key: br_handle.value(),
                                locator: raw_path.clone(),
                                host: doc.source_path.clone(),
                            };
                            let scan = NestedScan {
                                stamps: Vec::new(),
                                missing: Vec::new(),
                                circular_root,
                                diagnostic: first_diagnostic,
                                rows: nested_rows,
                            };
                            remember_nested_scan(key, root_stamp, scan);
                        }
                    }
                    (XrefStatus::Loaded, diagnostics, Some(outcome.stats))
                }
            }
            Some(Err(error)) => (XrefStatus::Failed, vec![error], None),
            None => (XrefStatus::NotFound, Vec::new(), None),
        };

        result.push(XrefInfo {
            name: block_name,
            path: resolved
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(raw_path),
            status,
            diagnostics,
            read_stats,
            source_sha256,
            #[cfg(not(target_arch = "wasm32"))]
            ifc_receipt: None,
            other_drawing,
        });
        if let Some(progress) = &progress {
            progress(
                xref_count
                    .saturating_mul(1000)
                    .saturating_add((merge_index + 1).saturating_mul(1000)),
                total_units,
            );
        }
    }
}

/// Underlay files named by a relative (or moved) path: read them from where
/// the drawing is and register the bytes under the stored path, which is
/// what the underlay's definition names.
#[cfg(not(target_arch = "wasm32"))]
pub fn register_underlay_sources(doc: &Document, base_dir: &Path) {
    for object in doc.objects.values() {
        let document::objects::ObjectType::UnderlayDefinition(def) = object else {
            continue;
        };
        let stored = def.file_path.as_str();
        if stored.is_empty()
            || Path::new(stored).is_absolute()
                && crate::servers::allowed(stored)
                && Path::new(stored).exists()
        {
            continue;
        }
        if let Some(bytes) = resolve_path(stored, base_dir).and_then(|p| std::fs::read(p).ok()) {
            crate::media::pdf_source::register_source(stored, std::sync::Arc::new(bytes));
        }
    }
    // Point cloud scans are large and read lazily: register where they are.
    for object in doc.objects.values() {
        let document::objects::ObjectType::ClassObject(object) = object else {
            continue;
        };
        let (document::objects::ClassObjectData::PointCloudDefinitionEx(def)
        | document::objects::ClassObjectData::PointCloudDefinition(def)) = &object.data
        else {
            continue;
        };
        let stored = def.source_filename.trim();
        if let Some(found) = (!stored.is_empty())
            .then(|| resolve_path(stored, base_dir))
            .flatten()
        {
            crate::entities::point_cloud::register_source(stored, found);
        }
    }
}

/// Layer properties an override can change, as compared for the
/// "Layer property overrides" row.
#[derive(Clone, PartialEq)]
struct LayerLook {
    color: document::types::Color,
    line_type: String,
    line_weight: document::types::LineWeight,
    off: bool,
    frozen: bool,
    locked: bool,
    plottable: bool,
}

impl LayerLook {
    fn of(layer: &document::tables::Layer) -> Self {
        Self {
            color: layer.color,
            line_type: layer.line_type.to_uppercase(),
            line_weight: layer.line_weight,
            off: layer.flags.off,
            frozen: layer.flags.frozen,
            locked: layer.flags.locked,
            plottable: layer.is_plottable,
        }
    }
}

/// The source file's layers by upper-case name, read once per file version.
fn source_layers(path: &Path) -> Option<HashMap<String, LayerLook>> {
    type Cache =
        std::sync::Mutex<HashMap<PathBuf, (std::time::SystemTime, HashMap<String, LayerLook>)>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let cache = CACHE.get_or_init(Default::default);
    if let Some((stamp, layers)) = cache.lock().ok()?.get(path) {
        if *stamp == modified {
            return Some(layers.clone());
        }
    }
    let doc = super::load_file(path).ok()?;
    let layers: HashMap<String, LayerLook> = doc
        .layers
        .iter()
        .map(|layer| (layer.name.to_uppercase(), LayerLook::of(layer)))
        .collect();
    cache
        .lock()
        .ok()?
        .insert(path.to_path_buf(), (modified, layers.clone()));
    Some(layers)
}

/// Whether any of reference `name`'s layers was changed in the host — the
/// Properties "Layer property overrides" row. Compares the host's dependent
/// layers with the source file's own.
pub fn layer_overrides(doc: &Document, name: &str, raw_path: &str, base_dir: &Path) -> bool {
    let Some(source) = resolve_path(raw_path, base_dir).and_then(|p| source_layers(&p)) else {
        return false;
    };
    let prefix = format!("{}|", name.to_uppercase());
    doc.layers.iter().any(|layer| {
        let upper = layer.name.to_uppercase();
        let Some(own) = upper.strip_prefix(&prefix) else {
            return false;
        };
        let Some(original) = source.get(own) else {
            return false;
        };
        let mut here = LayerLook::of(layer);
        // Dependent linetypes carry the reference prefix.
        if let Some(stripped) = here.line_type.strip_prefix(&prefix) {
            here.line_type = stripped.to_string();
        }
        here != *original
    })
}

/// Web: there is no filesystem behind a stored path, so a reference resolves
/// to the name-keyed bytes registry instead (trailing-name match); the
/// returned path is the registry key.
#[cfg(target_arch = "wasm32")]
pub fn resolve_path(raw: &str, _base_dir: &Path) -> Option<PathBuf> {
    find_registered_source(raw).map(PathBuf::from)
}

/// Try to build an absolute path from a raw xref path string.
/// Handles absolute paths, relative paths, and Windows-style separators.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_path(raw: &str, base_dir: &Path) -> Option<PathBuf> {
    let dirs = std::env::var_os("OCS_XREF_PATH")
        .map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
        .unwrap_or_default();
    resolve_path_in(raw, base_dir, &dirs)
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_path_in(raw: &str, base_dir: &Path, search_dirs: &[PathBuf]) -> Option<PathBuf> {
    let p = PathBuf::from(raw.replace('\\', "/"));
    // A path on a server that the user has not allowed is not opened: only
    // its file name is looked for.
    if crate::servers::allowed(raw) {
        let direct = if p.is_absolute() {
            p.clone()
        } else {
            base_dir.join(&p)
        };
        if direct.is_file() {
            return Some(direct);
        }
        if let Some(found) = host_path_variants(&direct)
            .into_iter()
            .find_map(|c| crate::paths::find_ignoring_case(&c))
        {
            return Some(found);
        }
    }
    let name = p.file_name()?;
    std::iter::once(base_dir.to_path_buf())
        .chain(std::iter::once(base_dir.join("xref")))
        .chain(search_dirs.iter().cloned())
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .or_else(|| {
            // Last, where the file lies if it moved together with the drawing.
            if !crate::servers::allowed(raw) {
                return None;
            }
            crate::paths::moved_with_drawing(raw, base_dir)
                .into_iter()
                .find_map(|candidate| crate::paths::find_ignoring_case(&candidate))
        })
}

/// `path` with its `..` steps taken (never above the root), and the same
/// host file seen from the other side of a Flatpak sandbox: a path saved
/// inside it reads `/run/host/var/home/...`, outside it `/var/home/...`
/// (#4709).
#[cfg(not(target_arch = "wasm32"))]
fn host_path_variants(path: &Path) -> Vec<PathBuf> {
    use std::path::Component;
    let mut clean = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                if !matches!(clean.components().next_back(), None | Some(Component::RootDir | Component::Prefix(_))) {
                    clean.pop();
                }
            }
            Component::CurDir => {}
            c => clean.push(c),
        }
    }
    let mut out = vec![clean.clone()];
    if let Ok(rest) = clean.strip_prefix("/run/host") {
        out.push(Path::new("/").join(rest));
    } else if clean.has_root() && !clean.starts_with("/run") {
        out.push(Path::new("/run/host").join(clean.strip_prefix("/").unwrap_or(&clean)));
    }
    out
}

/// Give a block record its BLOCK / ENDBLK markers, linked through the
/// record's marker handles. The DWG writer emits the markers the record
/// points at; a record left pointing at a null handle is written with
/// handle 0, which makes the whole drawing unreadable elsewhere.
pub fn ensure_block_entities(doc: &mut Document, block_name: &str) {
    let Some((owner, begin, end, path)) = doc.block_records.get(block_name).map(|br| {
        (
            br.handle,
            br.block_entity_handle,
            br.block_end_handle,
            br.xref_path.clone(),
        )
    }) else {
        return;
    };
    if begin.is_null() || !matches!(doc.get_entity(begin), Some(EntityType::Block(_))) {
        let handle = doc.allocate_handle();
        let mut block = Block::new(block_name, Vector3::zero());
        if !path.is_empty() {
            block = block.with_xref_path(&path);
        }
        block.common.handle = handle;
        block.common.owner_handle = owner;
        let _ = doc.add_entity(EntityType::Block(Box::new(block)));
        if let Some(br) = doc.block_records.get_mut(block_name) {
            br.block_entity_handle = handle;
        }
    }
    if end.is_null() || !matches!(doc.get_entity(end), Some(EntityType::BlockEnd(_))) {
        let handle = doc.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = handle;
        block_end.common.owner_handle = owner;
        let _ = doc.add_entity(EntityType::BlockEnd(block_end));
        if let Some(br) = doc.block_records.get_mut(block_name) {
            br.block_end_handle = handle;
        }
    }
}

/// Shared symbol-remap core for XREF load-merge and BIND (SPIKE3 REFACTOR
/// verdict: extract, don't duplicate).
///
/// Both paths import the source doc's symbol tables into the host and rewrite
/// every entity reference to the imported copies. They differ only in naming:
/// the load path prefixes `{xref}|{sym}` (collisions overwrite), BIND renames
/// `{parent}$N${sym}` (N bumped past collisions).
///
/// `bind_limitations` — symbol references this helper can NOT remap (counted
/// as unremapped; BIND reports the count per bind, the load path ignores it):
/// - MLINE `style_name`/`style_handle`: no host MLineStyle-table import —
///   the handle is nulled, the name kept verbatim.
/// - Material / plotstyle / full-face-edge visual-style / color-book handles
///   (`EntityCommon` + ACIS `material_handle` bindings on `Solid3D`): the
///   target objects are never imported — handles nulled.
/// - Tolerance `dimension_style_handle`, Shape `style_handle`, MultiLeader
///   `style_handle` and missing text styles, Table `table_style_handle` and an
///   unmapped `block_record_handle`: nulled.
/// - Kept verbatim (audited, benign): linetype handles (the name carries the
///   lookup), Leader `annotation_handle` (hatch links remap after allocation),
///   `attdef_handle`, reactors, xdata, extension dictionaries, graphic data,
///   Dimension anonymous-block names on BIND (`*D…` — geometry regenerates
///   from the style), Hatch pattern names (no pattern table exists), Shape style
///   names, MultiLeader line-type/arrowhead handles, Table cell internals
///   (rows/cells keep xref text-style names), Viewport visual-style handles,
///   SectionSymbol style handles, `Extended` entities.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum SymbolKind {
    Layer,
    Linetype,
    TextStyle,
    DimStyle,
    Block,
}

/// Per-kind collision sets for BIND naming, preloaded from the host doc
/// (uppercased — table lookup is case-insensitive).
#[derive(Debug, Default)]
struct BindTaken {
    layers: HashSet<String>,
    linetypes: HashSet<String>,
    text_styles: HashSet<String>,
    dim_styles: HashSet<String>,
    blocks: HashSet<String>,
}

impl BindTaken {
    fn capture(doc: &Document) -> Self {
        let upper_names =
            |names: Vec<String>| names.into_iter().map(|n| n.to_uppercase()).collect();
        Self {
            layers: upper_names(doc.layers.names().map(|s| s.to_string()).collect()),
            linetypes: upper_names(doc.line_types.names().map(|s| s.to_string()).collect()),
            text_styles: upper_names(doc.text_styles.names().map(|s| s.to_string()).collect()),
            dim_styles: upper_names(doc.dim_styles.names().map(|s| s.to_string()).collect()),
            blocks: upper_names(doc.block_records.iter().map(|b| b.name.clone()).collect()),
        }
    }

    fn set(&mut self, kind: SymbolKind) -> &mut HashSet<String> {
        match kind {
            SymbolKind::Layer => &mut self.layers,
            SymbolKind::Linetype => &mut self.linetypes,
            SymbolKind::TextStyle => &mut self.text_styles,
            SymbolKind::DimStyle => &mut self.dim_styles,
            SymbolKind::Block => &mut self.blocks,
        }
    }

    /// Claim `{parent}$N${sym}`, bumping N past every taken name, and record
    /// the winner so sequential imports compose transitive chains like
    /// `PLAN$0$DETAIL$0$WALLS`.
    fn claim(&mut self, kind: SymbolKind, parent: &str, sym: &str) -> String {
        let mut n = 0u32;
        loop {
            let candidate = format!("{parent}${n}${sym}");
            if self.set(kind).insert(candidate.to_uppercase()) {
                return candidate;
            }
            n += 1;
        }
    }
}

/// How imported symbol names are formed.
enum SymbolNaming {
    /// Load path: `{prefix}|{sym}` (collisions overwrite via add_or_replace).
    MergePipe { prefix: String },
    /// BIND path: `{parent}$N${sym}` with per-kind collision dedup.
    BindDollar { parent: String, taken: BindTaken },
    /// BIND as Insert (BINDTYPE 1): `{sym}` as it is; a name the host had
    /// already keeps the host's symbol.
    BindInsert { taken: BindTaken },
}

impl SymbolNaming {
    fn name_for(&mut self, kind: SymbolKind, sym: &str) -> String {
        match self {
            SymbolNaming::MergePipe { prefix } => format!("{prefix}|{sym}"),
            SymbolNaming::BindDollar { parent, taken } => taken.claim(kind, parent, sym),
            SymbolNaming::BindInsert { .. } => sym.to_string(),
        }
    }

    /// Whether the host's own symbol of this name stands in for the source's.
    fn host_keeps(&mut self, kind: SymbolKind, sym: &str) -> bool {
        match self {
            SymbolNaming::BindInsert { taken } => taken.set(kind).contains(&sym.to_uppercase()),
            _ => false,
        }
    }

    fn into_taken(self) -> BindTaken {
        match self {
            SymbolNaming::BindDollar { taken, .. } | SymbolNaming::BindInsert { taken } => taken,
            SymbolNaming::MergePipe { .. } => unreachable!("bind merge never uses MergePipe"),
        }
    }
}

/// Imported-name maps for one source document (old UPPER name → new name,
/// old handle → new handle).
#[derive(Default)]
struct XrefSymbolMaps {
    layers: HashMap<String, String>,
    linetypes: HashMap<String, String>,
    text_styles: HashMap<String, String>,
    text_style_handles: HashMap<Handle, Handle>,
    dim_styles: HashMap<String, String>,
    blocks: HashMap<String, String>,
    br_handles: HashMap<Handle, Handle>,
    /// Source blocks an insert-bind left to the host's block of the same
    /// name: their members are not merged in.
    kept_blocks: HashSet<Handle>,
    image_defs: HashMap<Handle, Handle>,
    /// A display copy keeps the path resolved relative to its source DWG.
    keep_image_paths: bool,
    underlay_defs: HashMap<Handle, Handle>,
    /// New layer name → the plot style it has in the source drawing.
    layer_plot_styles: HashMap<String, String>,
    /// Layers cloned under a new name: (source name upper-case, new name).
    cloned_layers: Vec<(String, String)>,
}

/// Entries (name, placeholder handle) of a drawing's ACAD_PLOTSTYLENAME
/// dictionary: the root dictionary's entry first, the header pointer otherwise.
fn plot_style_names(doc: &Document) -> Vec<(String, Handle)> {
    use document::objects::ObjectType;
    let entries = |handle: Handle| match doc.objects.get(&handle)? {
        ObjectType::DictionaryWithDefault(d) => Some(d.entries.clone()),
        ObjectType::Dictionary(d) => Some(d.entries.clone()),
        _ => None,
    };
    let from_root = match doc.objects.get(&doc.header.named_objects_dict_handle) {
        Some(ObjectType::Dictionary(root)) => root
            .entries
            .iter()
            .find(|(name, _)| name == "ACAD_PLOTSTYLENAME")
            .and_then(|(_, h)| entries(*h)),
        _ => None,
    };
    from_root
        .or_else(|| entries(doc.header.acad_plotstylename_dict_handle))
        .unwrap_or_default()
}

/// Import a source doc's symbol tables + IMAGE/UNDERLAY definitions into the
/// host doc under `naming`, returning the old→new maps for entity remap.
///
/// Covers layers (incl. "0"), linetypes (minus sentinels), text styles,
/// dim styles, nested block records (layout `*` records and nested xrefs
/// skipped — BIND resolves those before merging), and every image/underlay
/// definition (fresh handle, detached owner, verbatim path — BIND retargets
/// image paths via COLLECT before merging).
fn import_xref_symbols(
    doc: &mut Document,
    xref_doc: &Document,
    naming: &mut SymbolNaming,
) -> XrefSymbolMaps {
    let mut maps = XrefSymbolMaps {
        keep_image_paths: matches!(naming, SymbolNaming::MergePipe { .. }),
        ..Default::default()
    };

    // A layer's plot style and material point at objects of the file it came
    // from; carried over verbatim they point at whatever the host keeps under
    // those handles. A dependent layer the host already records keeps the host's
    // values (the host saved them, overrides included); otherwise the plot style
    // is found by name in the host's ACAD_PLOTSTYLENAME, else the host's
    // defaults (its layer 0) are taken.
    // ponytail: materials are not mapped by name; a new dependent layer gets
    // the host's layer 0 material.
    let host_styles = plot_style_names(doc);
    let xref_styles = plot_style_names(xref_doc);
    let (host_plotstyle, host_material) = doc
        .layers
        .get("0")
        .map(|layer| (layer.plotstyle_handle, layer.material))
        .unwrap_or((Handle::NULL, Handle::NULL));

    for layer in xref_doc.layers.iter() {
        let old = layer.name.clone();
        // Layer 0 and Defpoints are never dependent symbols: the reference's
        // objects on them use the host's layer of the same name (made from
        // the reference's when the host has none), on load and on bind.
        if old == "0" || old.eq_ignore_ascii_case("Defpoints") {
            if !doc.layers.contains(&old) {
                let mut cloned = layer.clone();
                cloned.plotstyle_handle = host_plotstyle;
                cloned.material = host_material;
                cloned.flags.xref_dependent = false;
                cloned.xref_block_record_handle = Handle::NULL;
                cloned.set_handle(doc.allocate_handle());
                let _ = doc.layers.add(cloned);
            }
            let host = doc.layers.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.layers.insert(old.to_uppercase(), host);
            continue;
        }
        if naming.host_keeps(SymbolKind::Layer, &old) {
            let host = doc.layers.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.layers.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::Layer, &old);
        let mut cloned = layer.clone();
        cloned.name = new.clone();
        let source_style = xref_styles.iter().find(|(_, h)| *h == layer.plotstyle_handle);
        if let Some((name, _)) = source_style {
            maps.layer_plot_styles.insert(new.clone(), name.clone());
        }
        let by_name = source_style
            .and_then(|(name, _)| host_styles.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)))
            .map(|(_, h)| *h);
        match doc.layers.get(&new) {
            Some(saved) if host_styles.iter().any(|(_, h)| *h == saved.plotstyle_handle) => {
                cloned.plotstyle_handle = saved.plotstyle_handle;
                cloned.material = saved.material;
            }
            _ => {
                cloned.plotstyle_handle = by_name.unwrap_or(host_plotstyle);
                cloned.material = host_material;
            }
        }
        cloned.set_handle(doc.allocate_handle());
        doc.layers.add_or_replace(cloned);
        maps.cloned_layers.push((old.to_uppercase(), new.clone()));
        maps.layers.insert(old.to_uppercase(), new);
    }

    for ts in xref_doc.text_styles.iter() {
        // A shape-file style has no name of its own; the host's style for the
        // same shape file serves the imported linetypes.
        if ts.is_shape_file {
            let same_file = doc
                .text_styles
                .iter()
                .find(|host| {
                    host.is_shape_file && host.font_file.eq_ignore_ascii_case(&ts.font_file)
                })
                .map(|host| host.handle);
            if let Some(host_handle) = same_file {
                maps.text_style_handles.insert(ts.handle, host_handle);
                continue;
            }
        }
        let old = ts.name.clone();
        if naming.host_keeps(SymbolKind::TextStyle, &old) {
            if let Some(host) = doc.text_styles.get(&old) {
                maps.text_style_handles.insert(ts.handle, host.handle);
                maps.text_styles.insert(old.to_uppercase(), host.name.clone());
                continue;
            }
        }
        let new = naming.name_for(SymbolKind::TextStyle, &old);
        let mut cloned = ts.clone();
        cloned.name = new.clone();
        let new_handle = doc.allocate_handle();
        cloned.set_handle(new_handle);
        cloned.xref_dependent = false;
        doc.text_styles.add_or_replace(cloned);
        maps.text_style_handles.insert(ts.handle, new_handle);
        maps.text_styles.insert(old.to_uppercase(), new);
    }

    for lt in xref_doc.line_types.iter() {
        let old = lt.name.clone();
        if is_sentinel_linetype(&old) {
            continue;
        }
        if naming.host_keeps(SymbolKind::Linetype, &old) {
            let host = doc.line_types.get(&old).map_or(old.clone(), |l| l.name.clone());
            maps.linetypes.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::Linetype, &old);
        let mut cloned = lt.clone();
        cloned.name = new.clone();
        // Shape and text segments name their style by handle: point them at
        // the imported copy, not at the source file's record.
        for element in &mut cloned.elements {
            if let Some(complex) = element.complex.as_mut() {
                if let Some(new_style) = maps.text_style_handles.get(&complex.style_handle) {
                    complex.style_handle = *new_style;
                }
            }
        }
        cloned.set_handle(doc.allocate_handle());
        doc.line_types.add_or_replace(cloned);
        maps.linetypes.insert(old.to_uppercase(), new);
    }

    // A cloned layer keeps naming its linetype: point it at the imported copy
    // (`X|DASHED`, `X$0$DASHED`), not at the file's own name, which in the
    // host is another linetype or none at all (#5644).
    for (source_name, new) in &maps.cloned_layers {
        let Some(source_layer) = xref_doc.layers.get(source_name) else {
            continue;
        };
        let Some(linetype) = maps.linetypes.get(&source_layer.line_type.to_uppercase()) else {
            continue;
        };
        if let Some(layer) = doc.layers.get_mut(new) {
            layer.line_type = linetype.clone();
        }
    }

    for ds in xref_doc.dim_styles.iter() {
        let old = ds.name.clone();
        if naming.host_keeps(SymbolKind::DimStyle, &old) {
            let host = doc.dim_styles.get(&old).map_or(old.clone(), |d| d.name.clone());
            maps.dim_styles.insert(old.to_uppercase(), host);
            continue;
        }
        let new = naming.name_for(SymbolKind::DimStyle, &old);
        let mut cloned = ds.clone();
        cloned.name = new.clone();
        cloned.set_handle(doc.allocate_handle());
        cloned.xref_reference = false;
        cloned.xref_resolved = false;
        cloned.xref_dependent = false;
        cloned.xref_handle = Handle::NULL;
        // The dimension text style came in prefixed too (#5338).
        if let Some(style) = maps.text_styles.get(&cloned.dimtxsty.to_uppercase()) {
            cloned.dimtxsty = style.clone();
        }
        if let Some(&style) = maps.text_style_handles.get(&cloned.dimtxsty_handle) {
            cloned.dimtxsty_handle = style;
        }
        doc.dim_styles.add_or_replace(cloned);
        maps.dim_styles.insert(old.to_uppercase(), new);
    }

    // Nested block records: prefixed clones with cleared membership, detached
    // layout pointer, fresh handles (same shape as the load path always made).
    // The load path also takes the anonymous pictures (`*D` dimensions, `*U`
    // block representations): a dimension draws from its block by name, and
    // without the copy it falls back to a host block of the same name or a
    // regeneration that misses the file's own overrides. BIND keeps skipping
    // them, as a `$N$` prefix would make an invalid anonymous name.
    let take_anonymous = matches!(naming, SymbolNaming::MergePipe { .. });
    for br in xref_doc.block_records.iter() {
        let anonymous = br.name.starts_with('*');
        let layout_block = br.is_layout()
            || br.name.eq_ignore_ascii_case("*Model_Space")
            || br.name.to_ascii_lowercase().starts_with("*paper_space");
        if (anonymous && (!take_anonymous || layout_block))
            || br.flags.is_xref
            || br.flags.is_xref_overlay
        {
            continue;
        }
        let old = br.name.clone();
        if naming.host_keeps(SymbolKind::Block, &old) {
            if let Some(host) = doc.block_records.get(&old) {
                maps.br_handles.insert(br.handle, host.handle);
                maps.kept_blocks.insert(br.handle);
                maps.blocks.insert(old.to_uppercase(), host.name.clone());
                continue;
            }
        }
        let new = naming.name_for(SymbolKind::Block, &old);
        let mut cloned = br.clone();
        cloned.name = new.clone();
        cloned.flags.is_external = matches!(naming, SymbolNaming::MergePipe { .. });
        cloned.entity_handles.clear();
        cloned.insert_handles.clear();
        cloned.layout = Handle::NULL;
        let new_h = doc.allocate_handle();
        cloned.set_handle(new_h);
        cloned.block_entity_handle = doc.allocate_handle();
        cloned.block_end_handle = doc.allocate_handle();
        maps.br_handles.insert(br.handle, new_h);
        maps.blocks.insert(old.to_uppercase(), new);
        doc.block_records.add_or_replace(cloned);
    }

    // IMAGE / UNDERLAY definitions: the entities reference these by handle,
    // so without an import every bound image loses its file link. Fresh
    // handle, detached owner; the path stays verbatim here.
    {
        use document::objects::ObjectType;
        for (handle, obj) in xref_doc.objects.iter() {
            match obj {
                ObjectType::ImageDefinition(def) => {
                    let mut cloned = def.clone();
                    let new_h = doc.allocate_handle();
                    cloned.handle = new_h;
                    cloned.owner = Handle::NULL;
                    // The source drawing's reactors; the bound images
                    // drop their reactor links too.
                    cloned.reactors.clear();
                    doc.objects
                        .insert(new_h, ObjectType::ImageDefinition(cloned));
                    maps.image_defs.insert(*handle, new_h);
                }
                ObjectType::UnderlayDefinition(def) => {
                    let mut cloned = def.clone();
                    let new_h = doc.allocate_handle();
                    cloned.handle = new_h;
                    cloned.owner_handle = Handle::NULL;
                    cloned.reactors.clear();
                    doc.objects
                        .insert(new_h, ObjectType::UnderlayDefinition(cloned));
                    maps.underlay_defs.insert(*handle, new_h);
                }
                _ => {}
            }
        }
    }

    maps
}

/// Null one optional foreign handle, counting it as unremapped when set.
/// Returns 1 when a handle was cleared, 0 otherwise.
fn null_handle(handle: &mut Option<Handle>) -> usize {
    if handle.is_some() {
        *handle = None;
        1
    } else {
        0
    }
}

/// Symbol names shared by load, bind and rename. Only import crosses
/// drawings and therefore has to replace or drop foreign handles.
fn remap_xref_names(entity: &mut EntityType, rename: impl Fn(SymbolKind, &mut String)) {
    let c = entity.common_mut();
    rename(SymbolKind::Layer, &mut c.layer);
    if !is_sentinel_linetype(&c.linetype) {
        rename(SymbolKind::Linetype, &mut c.linetype);
    }
    let remap_mtext_style = |mtext: &mut document::entities::MText| {
        rename(SymbolKind::TextStyle, &mut mtext.style);
    };
    match entity {
        EntityType::Text(t) => rename(SymbolKind::TextStyle, &mut t.style),
        EntityType::MText(m) => remap_mtext_style(m),
        EntityType::AttributeDefinition(a) => {
            rename(SymbolKind::TextStyle, &mut a.text_style);
            if let Some(m) = a.embedded_mtext.as_mut() {
                remap_mtext_style(m);
            }
        }
        EntityType::AttributeEntity(a) => {
            rename(SymbolKind::TextStyle, &mut a.text_style);
            if let Some(m) = a.embedded_mtext.as_mut() {
                remap_mtext_style(m);
            }
        }
        // ── Dim-style names + the dimension's picture block ──
        EntityType::Dimension(d) => {
            rename(SymbolKind::DimStyle, &mut d.base_mut().style_name);
            rename(SymbolKind::Block, &mut d.base_mut().block_name);
        }
        EntityType::Leader(l) => rename(SymbolKind::DimStyle, &mut l.dimension_style),
        EntityType::Tolerance(t) => {
            rename(SymbolKind::DimStyle, &mut t.dimension_style_name);
        }
        // ── Block refs by name ──
        EntityType::Insert(ins) => {
            rename(SymbolKind::Block, &mut ins.block_name);
            // The reference's own attributes take the prefixed symbols as
            // the block's members do (#5338).
            for a in &mut ins.attributes {
                rename(SymbolKind::TextStyle, &mut a.text_style);
                if let Some(m) = a.embedded_mtext.as_mut() {
                    remap_mtext_style(m);
                }
                rename(SymbolKind::Layer, &mut a.common.layer);
                if !is_sentinel_linetype(&a.common.linetype) {
                    rename(SymbolKind::Linetype, &mut a.common.linetype);
                }
            }
        }
        EntityType::Table(t) => rename(SymbolKind::Block, &mut t.block_name),
        _ => {}
    }
}

/// Rewrite one entity's symbol references to the imported copies in place.
/// Returns the count of unremappable foreign handles (see
/// `bind_limitations` above) — ignored on the load path, reported per BIND.
fn remap_xref_entity(host: &Document, entity: &mut EntityType, maps: &XrefSymbolMaps) -> usize {
    let mut unremapped = 0usize;
    remap_xref_names(entity, |kind, name| {
        let map = match kind {
            SymbolKind::Layer => &maps.layers,
            SymbolKind::Linetype => &maps.linetypes,
            SymbolKind::TextStyle => &maps.text_styles,
            SymbolKind::DimStyle => &maps.dim_styles,
            SymbolKind::Block => &maps.blocks,
        };
        if let Some(new) = map.get(&name.to_uppercase()) {
            *name = new.clone();
        }
    });
    {
        let c = entity.common_mut();
        unremapped += null_handle(&mut c.material_handle);
        unremapped += null_handle(&mut c.plotstyle_handle);
        unremapped += null_handle(&mut c.full_visual_style_handle);
        unremapped += null_handle(&mut c.face_visual_style_handle);
        unremapped += null_handle(&mut c.edge_visual_style_handle);
        unremapped += null_handle(&mut c.color_book_handle);
    }
    // Materials stay behind, so those of single faces go like the object's.
    crate::entities::acis_import::repoint_materials(entity, |_| None);

    match entity {
        EntityType::Tolerance(t) => {
            unremapped += null_handle(&mut t.dimension_style_handle);
        }
        EntityType::Table(t) => {
            unremapped += null_handle(&mut t.table_style_handle);
            if let Some(br) = t.block_record_handle {
                match maps.br_handles.get(&br) {
                    Some(&new_br) => t.block_record_handle = Some(new_br),
                    None => {
                        t.block_record_handle = None;
                        unremapped += 1;
                    }
                }
            }
        }
        // ── MultiLeader / MLine / Shape style handles (names verbatim) ──
        EntityType::MultiLeader(m) => {
            unremapped += null_handle(&mut m.style_handle);
            // The context supplies the font for existing labels. A source
            // handle can name an unrelated style in the host drawing.
            for field in [&mut m.text_style_handle, &mut m.context.text_style_handle] {
                if let Some(handle) = *field {
                    *field = maps.text_style_handles.get(&handle).copied();
                    unremapped += usize::from(field.is_none());
                }
            }
        }
        EntityType::MLine(m) => {
            unremapped += null_handle(&mut m.style_handle);
        }
        EntityType::Shape(s) => {
            unremapped += null_handle(&mut s.style_handle);
        }
        EntityType::Solid3D(s) => {
            for m in &mut s.acis_data.materials {
                unremapped += null_handle(&mut m.material_handle);
            }
        }
        // ── IMAGE / UNDERLAY definition links ──
        EntityType::RasterImage(img) => {
            if let Some(old) = img.definition_handle {
                if let Some(&new) = maps.image_defs.get(&old) {
                    img.definition_handle = Some(new);
                    // The saved definition can be relative to a nested DWG.
                    // Only binding (including COLLECT) retargets its images.
                    if !maps.keep_image_paths || img.file_path.is_empty() {
                        if let Some(document::objects::ObjectType::ImageDefinition(def)) =
                            host.objects.get(&new)
                        {
                            img.file_path = def.file_name.clone();
                        }
                    }
                }
            }
            img.definition_reactor_handle = None;
        }
        EntityType::Underlay(ul) => {
            if let Some(&new) = maps.underlay_defs.get(&ul.definition_handle) {
                ul.definition_handle = new;
            }
        }
        _ => {}
    }
    unremapped
}

/// Re-point a source doc's draw-order tables at the merged blocks/handles, so
/// an explicit DRAWORDER inside the source survives the merge.
fn copy_xref_sortents(
    doc: &mut Document,
    xref_doc: &Document,
    target_owner: Handle,
    br_handle_map: &HashMap<Handle, Handle>,
    entity_handle_map: &HashMap<Handle, Handle>,
) {
    use document::objects::{ObjectType, SortEntitiesTable};
    let xref_ms_handle = xref_doc.header.model_space_block_handle;
    for obj in xref_doc.objects.values() {
        let ObjectType::SortEntitiesTable(t) = obj else {
            continue;
        };
        if t.is_empty() {
            continue;
        }
        let new_block = if t.block_owner_handle == xref_ms_handle {
            target_owner
        } else if let Some(&h) = br_handle_map.get(&t.block_owner_handle) {
            h
        } else {
            continue;
        };
        let mut nt = SortEntitiesTable::new();
        nt.handle = doc.allocate_handle();
        nt.block_owner_handle = new_block;
        for e in t.entries() {
            let Some(&ne) = entity_handle_map.get(&e.entity_handle) else {
                continue;
            };
            let ns = entity_handle_map
                .get(&e.sort_handle)
                .copied()
                .unwrap_or(e.sort_handle);
            nt.add_entry(ne, ns);
        }
        if !nt.is_empty() {
            doc.objects
                .insert(nt.handle, ObjectType::SortEntitiesTable(nt));
        }
    }
}

/// Merge an external-reference document into `doc`'s xref block.
///
/// Copies the xref's model-space entities into the host xref block, AND
/// (crucially for correct rendering) merges the xref's layer / linetype
/// tables and any *nested* block records into the host doc under prefixed
/// names ("{xref_name}|{symbol_name}"). Without this remapping, every
/// xref entity using ByLayer resolves against the host doc's layer table
/// — which doesn't know about the xref's layers — and silently falls
/// back to WHITE / 1 px line weight. AutoCAD's BIND command uses the
/// same naming scheme.
fn merge_xref_into_block(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    xref_doc: Document,
) {
    merge_xref_block_content(doc, xref_block_name, br_handle, xref_doc, true);
}

fn merge_xref_display_block(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    xref_doc: Document,
) {
    merge_xref_block_content(doc, xref_block_name, br_handle, xref_doc, false);
}

fn merge_xref_block_content(
    doc: &mut Document,
    xref_block_name: &str,
    br_handle: Handle,
    mut xref_doc: Document,
    track: bool,
) {
    let prefix = xref_block_name;

    // Fields in a reference show the host's values (its DWGNAME, …), not the
    // ones the referenced file computed for itself when it was read.
    crate::entities::field::update_xref_fields(&mut xref_doc, doc);

    // Carry the xref's INSUNITS onto the host BlockRecord. Used at INSERT
    // time so the inserted xref scales to the host's units (INSUNITS).
    let src_insunits = xref_doc.header.insertion_units;
    if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == br_handle) {
        br.units = src_insunits;
    }

    // ── Symbol tables + definitions (shared helper) ─────────────────────
    // Same prefixed scheme as before ("{xref}|{sym}"); the helper additionally
    // imports text styles, dim styles, and IMAGE/UNDERLAY definitions.
    let mut naming = SymbolNaming::MergePipe {
        prefix: prefix.to_string(),
    };
    let maps = import_xref_symbols(doc, &xref_doc, &mut naming);
    // Display definitions are temporary. Tag only imported copies, never the
    // definitions the host owns or the permanent copies made by BIND.
    for handle in maps.image_defs.values() {
        if let Some(document::objects::ObjectType::ImageDefinition(def)) =
            doc.objects.get_mut(handle)
        {
            def.owner = br_handle;
        }
    }
    for handle in maps.underlay_defs.values() {
        if let Some(document::objects::ObjectType::UnderlayDefinition(def)) =
            doc.objects.get_mut(handle)
        {
            if def.underlay_type == document::entities::UnderlayType::Pdf {
                def.owner_handle = br_handle;
            }
        }
    }
    // Dependent layers and linetypes carry the xref flag and their owning
    // reference, the way the file stores them; without it the host writes
    // plain records with a "|" in the name, which other readers reject.
    // Layer 0 and Defpoints map to the host's own layers, which stay plain.
    for (source, name) in &maps.layers {
        if name.eq_ignore_ascii_case(source) {
            continue;
        }
        if let Some(layer) = doc.layers.get_mut(name) {
            layer.flags.xref_dependent = true;
            layer.xref_block_record_handle = br_handle;
        }
        if let (Some(style), Ok(mut styles)) =
            (maps.layer_plot_styles.get(name), xref_layer_plot_styles().lock())
        {
            styles.insert((br_handle, name.to_uppercase()), style.clone());
        }
    }
    for name in maps.linetypes.values() {
        if let Some(linetype) = doc.line_types.get_mut(name) {
            linetype.xref_dependent = true;
            linetype.xref_block_record_handle = br_handle;
        }
    }

    // ── Entities (shared helper) ────────────────────────────────────────
    // The unremapped-handle count is ignored on the load path (BIND reports
    // it per bind).
    let (_, entity_handle_map) = merge_source_entities(doc, &xref_doc, br_handle, &maps);
    if track {
        if let Ok(mut merged) = merged_copies().lock() {
            merged.insert(br_handle, entity_handle_map.clone());
        }
        link_stored_references(doc, br_handle, &entity_handle_map);
    }

    // ── Draw-order overrides (shared helper) ──────────────────────────────
    copy_xref_sortents(
        doc,
        &xref_doc,
        br_handle,
        &maps.br_handles,
        &entity_handle_map,
    );
}

/// Source entities in display order: each block record's `entity_handles`
/// chain is the draw order inside that block, while the flat entity list is
/// stream order — merging in stream order scrambles the source's own stacking
/// (fills over outlines etc.), since the host ranks draw order by the
/// freshly-allocated handles. Entities missing from every chain keep their
/// stream order at the end. BLOCK/BlockEnd markers are excluded. Buffer only
/// the order so the merge needs just one cloned entity at a time.
fn ordered_source_entities(xref_doc: &Document) -> impl Iterator<Item = (Handle, EntityType)> + '_ {
    let mut ordered: Vec<Handle> = Vec::new();
    let mut seen: HashSet<Handle> = HashSet::default();
    for br in xref_doc.block_records.iter() {
        for &h in &br.entity_handles {
            if seen.insert(h) {
                ordered.push(h);
            }
        }
    }
    for e in xref_doc.entities() {
        let h = e.common().handle;
        if seen.insert(h) {
            ordered.push(h);
        }
    }
    ordered
        .into_iter()
        .filter_map(|h| xref_doc.get_entity(h).map(|e| (h, e)))
        .filter(|(_, e)| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)))
        .map(|(h, e)| (h, e.clone()))
}

fn xref_clips(source: &Document) -> Vec<ocs_session::clipboard::ClipExtObjects> {
    // Extension dictionaries can be large even on drawings without XCLIP.
    // Every captured clip must include a spatial filter from this object store.
    if !source
        .objects
        .values()
        .any(|o| matches!(o, document::objects::ObjectType::SpatialFilter(_)))
    {
        return Vec::new();
    }

    // Clip objects are owned by occurrences, not by their block definition.
    // Reuse the clipboard's object graph capture/remapping, retaining raw
    // matrices and inversion records rather than recreating a planar boundary.
    let clip_owners: Vec<_> = source
        .entities()
        .filter(|entity| {
            matches!(entity, EntityType::Insert(_)) && entity.common().xdictionary_handle.is_some()
        })
        .cloned()
        .collect();
    ocs_session::clipboard::ClipboardDeps::capture_extension_objects(source, &clip_owners)
        .into_iter()
        .filter(|capture| {
            capture.attribute_index.is_none()
                && capture.objects.iter().any(|(_, object)| {
                    matches!(object, document::objects::ObjectType::SpatialFilter(_))
                })
        })
        .collect()
}

/// Merge one source doc's entities into `target`, routing model-space content
/// into `target_br` and nested-block content into its imported counterpart
/// (`maps.br_handles`). Returns the unremapped-handle count and the old→new
/// entity handle map for the sortents copy.
fn merge_source_entities(
    target: &mut Document,
    source: &Document,
    target_br: Handle,
    maps: &XrefSymbolMaps,
) -> (usize, HashMap<Handle, Handle>) {
    let source_ms_handle = source.header.model_space_block_handle;
    let clips = xref_clips(source);
    let clip_handles: HashSet<_> = clips
        .iter()
        .map(|capture| capture.src_entity_handle)
        .collect();
    let mut entity_handle_map: HashMap<Handle, Handle> = HashMap::default();
    let mut associative = Vec::new();
    let mut unremapped = 0usize;
    for (old_h, mut entity) in ordered_source_entities(source) {
        // Remap every symbol reference so the host's resolver hits the copies
        // just imported (load path ignores the unremapped count; BIND reports
        // it per bind).
        unremapped += remap_xref_entity(target, &mut entity, maps);
        // Route entity to the correct host block record. Entities owned by
        // the source model_space land in the target block; entities owned by
        // one of the nested BRs land in its imported counterpart.
        // Paper-space / unknown owners are skipped.
        let old_owner = entity.common().owner_handle;
        let new_owner = if old_owner == source_ms_handle {
            let base = source.header.model_space_insertion_base;
            // A zero base (the common XREF case) makes the translate an
            // identity — but for ACIS volume entities `translate` still parses
            // and re-serializes every body's SAB to recompose the placement
            // (measured at ~1.9 s across the five-file Clinic XREF set), so
            // skip it outright when there is nothing to apply.
            if base != Vector3::ZERO {
                crate::entities::insert::translate_member(&mut entity, base * -1.0);
            }
            target_br
        } else if maps.kept_blocks.contains(&old_owner) {
            continue;
        } else if let Some(&h) = maps.br_handles.get(&old_owner) {
            h
        } else {
            continue;
        };
        entity.common_mut().owner_handle = new_owner;
        if clip_handles.contains(&old_h) {
            // The source root is a foreign handle until its own graph is copied.
            entity.common_mut().xdictionary_handle = None;
        }
        // Clear the foreign handle so document assigns a new one.
        set_handle(&mut entity, Handle::NULL);
        let linked = matches!(&entity, EntityType::Hatch(h) if h.is_associative);
        if let Ok(new_h) = target.add_entity(entity) {
            entity_handle_map.insert(old_h, new_h);
            if linked {
                associative.push(new_h);
            }
        }
    }
    remap_hatch_links(target, &associative, &entity_handle_map, true);
    if clips.is_empty() {
        return (unremapped, entity_handle_map);
    }
    let mut records: std::collections::HashMap<_, _> = maps
        .br_handles
        .iter()
        .map(|(&old, &new)| (old, new))
        .collect();
    records.extend(entity_handle_map.iter().map(|(&old, &new)| (old, new)));
    for capture in clips {
        let Some(&owner) = entity_handle_map.get(&capture.src_entity_handle) else {
            continue;
        };
        if let Some(root) = ocs_session::clipboard::kernel::recreate_ext_subtree(
            target,
            &capture,
            Some(owner),
            &records,
        ) {
            if let Some(entity) = target.get_entity_mut(owner) {
                entity.common_mut().xdictionary_handle = Some(root);
            }
        }
    }
    (unremapped, entity_handle_map)
}

/// Hatches can precede their outlines in a DWG. Once both are allocated,
/// move their links together, including the outline's return reactor.
/// A partial in-place edit may leave an outline in the same definition.
pub fn remap_hatch_links(
    doc: &mut Document,
    hatches: &[Handle],
    copies: &HashMap<Handle, Handle>,
    cross_drawing: bool,
) {
    for &handle in hatches {
        let Some(EntityType::Hatch(hatch)) = doc.get_entity_mut(handle) else {
            continue;
        };
        let mut outlines = Vec::new();
        for path in &mut hatch.paths {
            if cross_drawing
                && path
                    .boundary_handles
                    .iter()
                    .any(|h| !copies.contains_key(h))
            {
                path.boundary_handles.clear();
                path.flags.set_external(false);
                continue;
            }
            for h in &mut path.boundary_handles {
                if let Some(&next) = copies.get(h) {
                    *h = next;
                    outlines.push(next);
                }
            }
        }
        if cross_drawing {
            hatch.is_associative = !outlines.is_empty();
        }
        for outline in outlines {
            if let Some(entity) = doc.get_entity_mut(outline) {
                for reactor in &mut entity.common_mut().reactors {
                    if copies.get(reactor) == Some(&handle) {
                        *reactor = handle;
                    }
                }
            }
        }
    }
}

fn is_sentinel_linetype(name: &str) -> bool {
    name.eq_ignore_ascii_case("ByLayer")
        || name.eq_ignore_ascii_case("ByBlock")
        || name.eq_ignore_ascii_case("Continuous")
}

/// Set the handle field of any entity variant.
fn set_handle(entity: &mut EntityType, h: Handle) {
    entity.common_mut().handle = h;
}

pub use crate::entities::xref_info::{XrefInfo, XrefStatus};
/// Re-exported so CLI + tests share one derivation with the model.
pub use crate::io::xref_model::child_key;

/// Unified reference list for the XREF manager.
///
/// Scans `doc` for DWG xref block-records, RasterImage-linked image
/// definitions, and PDF underlay definitions. `saved_path` is always the raw
/// stored string verbatim; `found_at`/`size_bytes`/`modified` come from
/// [`resolve_path`] against `base_dir`. Keys in `unloaded` come back as
/// `Unloaded` (loaded=false) without touching the filesystem.
///
/// `prev` holds per-key load baselines, including unresolved drawings (see
/// [`RefStatCache`](crate::io::xref_model::RefStatCache)). A newly accessible
/// drawing awaits reload if the last read failed. Otherwise a timestamp
/// change of more than one second in either direction makes a row `Stale`.
/// Nested children whose host entry is `NotFound`/`Failed` report
/// `Orphaned` (overriding `Loaded`).
///
/// Key namespacing: top-level keys are host handle values (unchanged).
/// Nested child keys are
/// [`child_key`](crate::io::xref_model::child_key)`(parent_key, name,
/// saved_path)` so foreign handles that collide with host handles never
/// alias a host row. Both `collect_entries` and the palette refresh path go
/// through this fn, and the palette keys rows off `(key, saved_path)`, so
/// nested rows keep resolving.
///
/// Nested rows use the same finite production traversal as dependent graphics.
/// Parsed resources and the active ancestor chain remain separate, so shared
/// descendants are not cycles. A direct self-reference reports Circular on its
/// own row; a closing edge deeper in the graph reports it on that nested row.
/// Native sessions replace filesystem-derived rows with their owner-scoped report.
pub fn collect_entries(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    collect_entries_with_prev(doc, base_dir, unloaded, &std::collections::HashMap::new())
}

/// [`collect_entries`] with a load-time mtime baseline for `Stale` detection.
/// See [`collect_entries`] for the full contract.
pub fn collect_entries_with_prev(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    collect_entries_impl(doc, base_dir, unloaded, prev, true)
}

/// Apply explicit per-tab source choices to the existing manager/report rows.
pub fn apply_native_source_status(
    entries: &mut Vec<crate::io::xref_model::ReferenceEntry>,
    session: Option<&ocs_save::IfccadSession>,
) {
    use crate::io::xref_model::{RefKind, RefStatus};
    let Some(session) = session else {
        return;
    };
    let roots: HashSet<u64> = session
        .nested_source_rows()
        .iter()
        .map(|(h, _)| h.value())
        .collect();
    let mut remove: HashSet<u64> = HashSet::default();
    loop {
        let before = remove.len();
        for entry in entries.iter() {
            if entry
                .parent_key
                .is_some_and(|p| roots.contains(&p) || remove.contains(&p))
            {
                remove.insert(entry.key);
            }
        }
        if before == remove.len() {
            break;
        }
    }
    entries.retain(|e| !remove.contains(&e.key));
    for entry in entries.iter_mut() {
        if entry.kind != RefKind::DwgXref || entry.parent_key.is_some() {
            continue;
        }
        if let Some(source) = session.external_source(Handle::new(entry.key)) {
            entry.owner_resource = Some(1);
            entry.source_id = Some(source.id.0);
        }
        if let Some(source) =
            session.external_source_bytes(Handle::new(entry.key), &entry.saved_path)
        {
            entry.found_at = Some(source.file_name);
            entry.size_bytes = Some(source.bytes.len() as u64);
            if entry.status != RefStatus::Unloaded {
                // Resource 1 is the current drawing, explicitly reused in the
                // browser. Report its cycle on this authored row, not a fake child.
                if source.resource_id == 1 {
                    entry.status = RefStatus::Circular;
                    entry.diagnostic = Some(
                        "Circular XREF: direct self-reference interrupted for this session".into(),
                    );
                } else if entry.status != RefStatus::Circular {
                    entry.status = RefStatus::Loaded;
                }
            }
        } else if cfg!(target_arch = "wasm32")
            && session.external_source(Handle::new(entry.key)).is_some()
        {
            entry.found_at = None;
            entry.size_bytes = None;
            if entry.status != RefStatus::Unloaded {
                entry.status = RefStatus::NotFound;
            }
        }
    }
    let active_roots: HashSet<u64> = entries
        .iter()
        .filter(|e| {
            e.parent_key.is_none()
                && e.status != RefStatus::Unloaded
                && e.status != RefStatus::NotFound
        })
        .map(|e| e.key)
        .collect();
    for (root, row) in session.nested_source_rows() {
        if !active_roots.contains(&root.value()) {
            continue;
        }
        let entry = reference_entry_from_row(row);
        entries.push(entry);
    }
}

/// Size and modification time of a file: what a remembered read of it is
/// checked against. `None` on the web and for a file that cannot be read, so
/// nothing is reused there.
pub fn file_stamp(path: &str) -> Option<(u64, std::time::SystemTime)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let meta = std::fs::metadata(path).ok()?;
        Some((meta.len(), meta.modified().ok()?))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        None
    }
}

/// One directly referenced drawing as the reference list walks it.
#[derive(Clone, PartialEq, Eq, Hash)]
struct NestedScanKey {
    path: String,
    root_key: u64,
    locator: String,
    host: Option<String>,
}

type FileStamp = (u64, std::time::SystemTime);

/// What walking a referenced drawing found, with the files it read.
#[derive(Default)]
struct NestedScan {
    stamps: Vec<(String, FileStamp)>,
    missing: Vec<(PathBuf, String)>,
    circular_root: bool,
    diagnostic: Option<String>,
    rows: Vec<ocs_save::ExternalReferenceRow>,
}

// Charge one unit per root and nested row. Cap the charge per tree so
// even large trees retain the old capacity of 64 roots. A drawing with
// only leaf references can reuse up to 8192 walks.
const MAX_SCAN_WEIGHT: usize = 128;
const SCAN_BUDGET: usize = 64 * MAX_SCAN_WEIGHT;

impl NestedScan {
    fn weight(&self) -> usize {
        (1 + self.rows.len()).min(MAX_SCAN_WEIGHT)
    }

    fn is_current(&self) -> bool {
        self.stamps
            .iter()
            .all(|(path, stamp)| file_stamp(path) == Some(*stamp))
            && self
                .missing
                .iter()
                .all(|(dir, locator)| resolve_path(locator, dir).is_none())
    }
}

/// The palette walks every root after each edit. Clearing the entire cache
/// at a fixed root count turned a large drawing into a miss on every pass.
struct NestedScanCache {
    scans: lru::LruCache<NestedScanKey, Arc<NestedScan>>,
    weight: usize,
    budget: usize,
}

impl NestedScanCache {
    fn new(budget: usize) -> Self {
        Self {
            scans: lru::LruCache::unbounded(),
            weight: 0,
            budget,
        }
    }

    fn get(&mut self, key: &NestedScanKey) -> Option<Arc<NestedScan>> {
        self.scans.get(key).cloned()
    }

    fn insert(&mut self, key: NestedScanKey, scan: Arc<NestedScan>) {
        self.weight += scan.weight();
        if let Some(old) = self.scans.put(key, scan) {
            self.weight -= old.weight();
        }
        while self.weight > self.budget {
            let Some((_, old)) = self.scans.pop_lru() else {
                break;
            };
            self.weight -= old.weight();
        }
    }
}

/// Reuse the reference palette's already-read tree for a read-only pick.
/// A handle alone is not unique across open documents.
pub fn cached_nested_entries_for_root(
    doc: &Document,
    root_key: u64,
    saved_path: &str,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    let Some(host) = doc.source_path.as_deref() else {
        return Vec::new();
    };
    let snapshot = {
        let cache = nested_scans().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let found = cache.scans.iter().find(|(k, _)| {
            k.root_key == root_key && k.locator == saved_path && k.host.as_deref() == Some(host)
        }).map(|(_, v)| Arc::clone(v));
        found
    };
    snapshot.map(|scan| scan.rows.iter().cloned().map(reference_entry_from_row).collect())
        .unwrap_or_default()
}

fn nested_scans() -> &'static Mutex<NestedScanCache> {
    static SCANS: OnceLock<Mutex<NestedScanCache>> = OnceLock::new();
    SCANS.get_or_init(|| Mutex::new(NestedScanCache::new(SCAN_BUDGET)))
}

/// Recheck missing DWGs relative to their owner even if the parent is unchanged.
fn remember_nested_scan(
    key: NestedScanKey,
    root_stamp: Option<(u64, std::time::SystemTime)>,
    mut scan: NestedScan,
) -> Arc<NestedScan> {
    let Some(stamp) = root_stamp else {
        return Arc::new(scan);
    };
    scan.stamps.push((key.path.clone(), stamp));
    let mut owners = HashMap::default();
    owners.insert(key.root_key, key.path.as_str());
    for row in &scan.rows {
        // Media have their paths rechecked on every report, independently of this walk.
        if !matches!(row.kind, ocs_save::ExternalReferenceKind::Drawing) {
            continue;
        }
        if row.status == "Unloaded" {
            continue;
        }
        let Some(found) = &row.found_at else {
            if row.status != "NotFound" {
                return Arc::new(scan);
            }
            let Some(dir) = owners
                .get(&row.parent_key)
                .and_then(|p| Path::new(p).parent())
            else {
                return Arc::new(scan);
            };
            // Use the same locator conversion and search policy as the graph resolver.
            let Ok(locator) = document::external_source_location_from_cad_path(&row.locator)
                .and_then(|l| document::external_source_location_to_cad_path(&l))
            else {
                return Arc::new(scan);
            };
            scan.missing.push((dir.to_owned(), locator));
            continue;
        };
        owners.insert(row.key, found.as_str());
        let Some(stamp) = file_stamp(found) else {
            return Arc::new(scan);
        };
        scan.stamps.push((found.clone(), stamp));
    }
    let scan = Arc::new(scan);
    nested_scans()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key, Arc::clone(&scan));
    scan
}

fn reference_entry_from_row(
    mut row: ocs_save::ExternalReferenceRow,
) -> crate::io::xref_model::ReferenceEntry {
    use crate::io::xref_model::{RefKind, RefStatus};
    graph::refresh_media(&mut row);
    let kind = match row.kind {
        ocs_save::ExternalReferenceKind::Drawing => RefKind::DwgXref,
        ocs_save::ExternalReferenceKind::Image(_) => RefKind::Image,
        ocs_save::ExternalReferenceKind::Pdf(_) => RefKind::Underlay,
    };
    let mut entry = crate::io::xref_model::ReferenceEntry::new(row.key, row.name, kind);
    entry.parent_key = Some(row.parent_key);
    entry.saved_path = row.locator;
    entry.found_at = row.found_at;
    entry.owner_resource = row.owner_resource;
    entry.source_id = (kind == RefKind::DwgXref).then_some(row.source_id);
    entry.diagnostic = row.diagnostic;
    entry.status = match row.status.as_str() {
        "Loaded" => RefStatus::Loaded,
        "Circular" => RefStatus::Circular,
        "Unloaded" => RefStatus::Unloaded,
        "Failed" => RefStatus::Failed,
        "Stale" => RefStatus::Stale,
        "Unreferenced" => RefStatus::Unreferenced,
        _ => RefStatus::NotFound,
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(meta) = entry
        .found_at
        .as_ref()
        .and_then(|path| std::fs::metadata(path).ok())
    {
        entry.size_bytes = Some(meta.len());
        entry.modified = meta.modified().ok();
    }
    entry
}

/// Resolve one host-owned row without applying the manager's nested-row
/// deduplication filter. A direct, uninserted record can intentionally be
/// hidden by that filter immediately after a path edit; lifecycle responses
/// still need to serialize the row they just changed.
pub fn collect_direct_entry_with_prev(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
    key: u64,
) -> Option<crate::io::xref_model::ReferenceEntry> {
    collect_entries_impl(doc, base_dir, unloaded, prev, false)
        .into_iter()
        .find(|entry| entry.key == key && entry.parent_key.is_none())
}

fn collect_entries_impl(
    doc: &document::Document,
    base_dir: &Path,
    unloaded: &std::collections::HashSet<crate::io::xref_model::UnloadKey>,
    prev: &std::collections::HashMap<u64, crate::io::xref_model::RefBaseline>,
    deduplicate_nested: bool,
) -> Vec<crate::io::xref_model::ReferenceEntry> {
    use crate::io::xref_model::{
        decide_status, RefKind, RefStatus, RefType, ReferenceEntry, UnloadKey,
    };
    use document::objects::ObjectType;

    /// Resolve `raw` via `base_dir`; on success record `found_at`, stat
    /// size/mtime, and flip the entry to Loaded. Missing/empty stays NotFound.
    ///
    /// The filesystem stat is desktop-only by `cfg` (not a runtime check): the
    /// wasm binary contains no `std::fs::metadata` call at all, so a web
    /// session can never block on — or fail from — a host-filesystem probe.
    /// Path-based web references resolve through the file-handle loader: a
    /// source present in that registry reports Loaded here, and only truly
    /// unregistered ones stay `NotFound`.
    fn stat_into(entry: &mut ReferenceEntry, raw: &str, base_dir: &Path) {
        if raw.is_empty() {
            return;
        }
        // Web (and the native tests exercising it): `resolve_path` probes the
        // filesystem, which the browser does not have — consult the source
        // registry instead. A registered drawing IS loaded; its byte length
        // comes free from the in-memory bytes (no read), and there is no
        // mtime to report.
        #[cfg(any(target_arch = "wasm32", test))]
        if let Some(key) = find_registered_source(raw) {
            entry.size_bytes = registered_bytes(&key).map(|b| b.len() as u64);
            entry.found_at = Some(key);
            entry.status = RefStatus::Loaded;
            return;
        }
        let Some(found) = resolve_path(raw, base_dir) else {
            return;
        };
        record_file(entry, &found);
    }

    fn record_file(entry: &mut ReferenceEntry, found: &Path) {
        entry.found_at = Some(found.to_string_lossy().into_owned());
        entry.status = RefStatus::Loaded;
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(meta) = std::fs::metadata(found) {
            entry.size_bytes = Some(meta.len());
            entry.modified = meta.modified().ok();
        }
    }

    /// Resolve `raw` into `found_at` without statting: unloaded rows keep no
    /// size/date (spec) but still know where their file lives, so previews
    /// and path operations work without loading.
    fn resolve_only(entry: &mut ReferenceEntry, raw: &str, base_dir: &Path) {
        if raw.is_empty() {
            return;
        }
        if let Some(found) = resolve_path(raw, base_dir) {
            entry.found_at = Some(found.to_string_lossy().into_owned());
        }
    }

    fn file_name_only(raw: &str) -> &str {
        raw.rsplit(['/', '\\']).next().unwrap_or(raw)
    }

    let mut entries: Vec<ReferenceEntry> = Vec::new();

    // ── DWG xrefs ──
    let mut xref_owners: HashSet<Handle> = HashSet::default();
    for br in doc.block_records.iter() {
        let is_xref = br.flags.is_xref || br.flags.is_xref_overlay;
        // A picture can also belong to a nested block copied by import_xref_symbols.
        if is_xref || br.flags.is_external {
            xref_owners.insert(br.handle);
        }
        if !is_xref {
            continue;
        }
        let key = br.handle.value();
        let mut entry = ReferenceEntry::new(key, br.name.clone(), RefKind::DwgXref);
        entry.ref_type = if br.flags.is_xref_overlay {
            RefType::Overlay
        } else {
            RefType::Attach
        };
        entry.saved_path = br.xref_path.clone();
        if unloaded.contains(&UnloadKey::Direct(key)) {
            entry.status = RefStatus::Unloaded;
            resolve_only(&mut entry, &br.xref_path, base_dir);
        } else {
            stat_into(&mut entry, &br.xref_path, base_dir);
            entry.status =
                decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
        }
        entries.push(entry);
    }

    // ── Raster images ────────────────────────────────────────────────────
    // Include unreferenced definitions too. They are actionable file
    // references (and standard reference managers expose them) rather than
    // silently disappearing from the palette.
    // The entity retains the path resolved beside its source drawing. IMAGEDEF
    // retains the saved spelling, which can mean a different file beside the host.
    let mut referenced_images: HashMap<Handle, Option<&str>> = HashMap::default();
    for e in doc.entities() {
        if let EntityType::RasterImage(img) = e {
            if let Some(h) = img.definition_handle {
                let source = (!cfg!(target_arch = "wasm32")
                    && xref_owners.contains(&img.common.owner_handle)
                    && Path::new(&img.file_path).is_absolute())
                .then_some(img.file_path.as_str());
                referenced_images.entry(h).or_insert(source);
            }
        }
    }
    let image_names = rename::image_names(doc);
    for (handle, obj) in doc.objects.iter() {
        let ObjectType::ImageDefinition(def) = obj else {
            continue;
        };
        // The current reader reports imported media with the owning DWG.
        // Older imported images without that tag still need their entity path.
        if xref_owners.contains(&def.owner) {
            continue;
        }
        let source = referenced_images.get(handle);
        let key = handle.value();
        let name = image_names
            .get(handle)
            .copied()
            .unwrap_or_else(|| file_name_only(&def.file_name));
        let mut entry = ReferenceEntry::new(key, name, RefKind::Image);
        entry.saved_path = def.file_name.clone();
        let is_unloaded = unloaded.contains(&UnloadKey::Direct(key));
        if let Some(Some(path)) = source {
            // Never substitute a same-named host file if this source disappears.
            #[cfg(not(target_arch = "wasm32"))]
            if crate::servers::allowed(path) && Path::new(path).is_file() {
                if is_unloaded {
                    entry.found_at = Some((*path).to_owned());
                } else {
                    record_file(&mut entry, Path::new(path));
                }
            }
        } else if is_unloaded {
            resolve_only(&mut entry, &def.file_name, base_dir);
        } else {
            stat_into(&mut entry, &def.file_name, base_dir);
        }
        if is_unloaded {
            entry.status = RefStatus::Unloaded;
        } else {
            entry.status =
                decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
            if source.is_none() {
                entry.status = RefStatus::Unreferenced;
            }
        }
        entries.push(entry);
    }

    // ── PDF underlays ──
    // Same referenced/unreferenced split as raster images: an underlay
    // definition no entity points at lists as Unreferenced (manageable, never
    // merged) rather than vanishing from the palette.
    let mut referenced_underlays: HashSet<Handle> = HashSet::default();
    for e in doc.entities() {
        if let EntityType::Underlay(u) = e {
            if u.definition_handle.is_valid() {
                referenced_underlays.insert(u.definition_handle);
            }
        }
    }
    for (handle, obj) in doc.objects.iter() {
        let ObjectType::UnderlayDefinition(def) = obj else {
            continue;
        };
        if xref_owners.contains(&def.owner_handle) {
            continue;
        }
        let key = handle.value();
        let name = if def.name.trim().is_empty() {
            file_name_only(&def.file_path).to_owned()
        } else {
            def.name.clone()
        };
        let mut entry = ReferenceEntry::new(key, name, RefKind::Underlay);
        entry.saved_path = def.file_path.clone();
        if def.unloaded || unloaded.contains(&UnloadKey::Direct(key)) {
            entry.status = RefStatus::Unloaded;
            resolve_only(&mut entry, &def.file_path, base_dir);
        } else {
            stat_into(&mut entry, &def.file_path, base_dir);
            entry.status =
                decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
            if !referenced_underlays.contains(handle) {
                entry.status = RefStatus::Unreferenced;
            }
        }
        entries.push(entry);
    }

    // ── Point clouds ──
    // Listed under their definitions' names; a definition no cloud uses is
    // Unreferenced, as for images and underlays.
    let mut referenced_clouds: HashSet<Handle> = HashSet::default();
    for e in doc.entities() {
        if let EntityType::Extended(extended) = e {
            if let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data {
                referenced_clouds.insert(data.definition_handle);
            }
        }
    }
    let cloud_names: HashMap<Handle, String> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Dictionary(dictionary) => Some(dictionary),
            _ => None,
        })
        .flat_map(|dictionary| {
            dictionary
                .entries
                .iter()
                .map(|(name, handle)| (*handle, name.clone()))
        })
        .collect();
    for (handle, obj) in doc.objects.iter() {
        let ObjectType::ClassObject(object) = obj else {
            continue;
        };
        let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &object.data else {
            continue;
        };
        let key = handle.value();
        let name = cloud_names.get(handle).cloned().unwrap_or_else(|| {
            Path::new(&def.source_filename.replace('\\', "/"))
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let mut entry = ReferenceEntry::new(key, name, RefKind::PointCloud);
        entry.saved_path = def.source_filename.clone();
        if !def.is_loaded {
            entry.status = RefStatus::Unloaded;
            resolve_only(&mut entry, &def.source_filename, base_dir);
        } else {
            stat_into(&mut entry, &def.source_filename, base_dir);
            entry.status =
                decide_status(entry.status, entry.modified, prev.get(&key).copied(), false);
            if !referenced_clouds.contains(handle) {
                entry.status = RefStatus::Unreferenced;
            }
        }
        entries.push(entry);
    }

    // Use the same typed production traversal as geometry loading. Native
    // tab reports replace these rows in apply_native_source_status, including
    // explicitly selected browser resources which have no filesystem path.
    // Take cheap references to this pass's hits before inserting misses.
    // Even when the project exceeds the budget, an early miss cannot evict
    // a later hit before we use it. Never hold the cache lock for file I/O.
    let roots: Vec<_> = {
        let mut scans = nested_scans()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        entries
            .iter()
            .filter(|e| {
                e.kind == RefKind::DwgXref
                    && e.parent_key.is_none()
                    && matches!(e.status, RefStatus::Loaded | RefStatus::Stale)
            })
            .filter_map(|root| {
                let key = NestedScanKey {
                    path: root.found_at.clone()?,
                    root_key: root.key,
                    locator: root.saved_path.clone(),
                    host: doc.source_path.clone(),
                };
                let cached = scans.get(&key);
                Some((key, cached))
            })
            .collect()
    };
    for (key, cached) in roots {
        let root_key = key.root_key;
        let scan = match cached.filter(|scan| scan.is_current()) {
            Some(scan) => scan,
            None => {
                let stamp = file_stamp(&key.path);
                let mut read = read_xref_file_for_format(&key.path, base_dir, None, None);
                if graph::prepare_read(doc, Handle::new(root_key), &key.locator, &mut read, None)
                    .is_err()
                {
                    continue;
                }
                let scan = NestedScan {
                    stamps: Vec::new(),
                    missing: Vec::new(),
                    circular_root: read.circular_root,
                    diagnostic: read.graph_diagnostics.first().cloned(),
                    rows: std::mem::take(&mut read.nested_rows),
                };
                remember_nested_scan(key, stamp, scan)
            }
        };
        if scan.circular_root {
            if let Some(entry) = entries.iter_mut().find(|e| e.key == root_key) {
                entry.status = RefStatus::Circular;
                entry.diagnostic = scan.diagnostic.clone();
            }
        }
        // A walk we could not cache owns its rows outright.
        let rows = Arc::try_unwrap(scan).map_or_else(|s| s.rows.clone(), |s| s.rows);
        for row in rows {
            let mut entry = reference_entry_from_row(row);
            entry.status = decide_status(
                entry.status,
                entry.modified,
                prev.get(&entry.key).copied(),
                false,
            );
            if unloaded.contains(&UnloadKey::Nested(entry.key)) {
                entry.status = RefStatus::Unloaded;
            }
            entries.push(entry);
        }
    }

    if deduplicate_nested {
        hierarchy::prune(doc, &mut entries);
    }

    // Stale propagation (plan §3.1): a Loaded parent with a Stale descendant
    // shows Stale. Roots append before their children, so one reverse pass
    // carries staleness transitively up any depth: by the time the iteration
    // reaches a parent, the parent already reflects its own subtree.
    // Unloaded/NotFound/Failed rows are never overridden.
    {
        let index: HashMap<u64, usize> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.key, i))
            .collect();
        for rev in (0..entries.len()).rev() {
            if entries[rev].status != RefStatus::Stale {
                continue;
            }
            if let Some(pk) = entries[rev].parent_key {
                if let Some(&pi) = index.get(&pk) {
                    if entries[pi].status == RefStatus::Loaded {
                        entries[pi].status = RefStatus::Stale;
                    }
                }
            }
        }
    }

    entries
}

/// Direct (host-owned) reference target for a top-level key.
///
/// Nested child keys are stable hashes, never handle values, so they resolve
/// to `None` here — callers treat that as "not directly actionable".
enum RefTarget {
    DwgXref { handle: Handle, name: String },
    Image { handle: Handle, name: String },
    Pdf { handle: Handle, name: String },
    PointCloud { handle: Handle, name: String },
}

fn find_target(doc: &Document, key: u64) -> Option<RefTarget> {
    for br in doc.block_records.iter() {
        if (br.flags.is_xref || br.flags.is_xref_overlay) && br.handle.value() == key {
            return Some(RefTarget::DwgXref {
                handle: br.handle,
                name: br.name.clone(),
            });
        }
    }
    for (handle, obj) in doc.objects.iter() {
        use document::objects::ObjectType;
        match obj {
            ObjectType::ImageDefinition(def) if handle.value() == key => {
                return Some(RefTarget::Image {
                    handle: *handle,
                    name: rename::image_names(doc)
                        .get(handle)
                        .copied()
                        .unwrap_or(&def.file_name)
                        .to_owned(),
                });
            }
            ObjectType::ClassObject(object) if handle.value() == key => {
                if let document::objects::ClassObjectData::PointCloudDefinitionEx(def) =
                    &object.data
                {
                    return Some(RefTarget::PointCloud {
                        handle: *handle,
                        name: def.source_filename.clone(),
                    });
                }
            }
            ObjectType::UnderlayDefinition(def) if handle.value() == key => {
                return Some(RefTarget::Pdf {
                    handle: *handle,
                    name: if def.name.trim().is_empty() {
                        def.file_path.clone()
                    } else {
                        def.name.clone()
                    },
                });
            }
            _ => {}
        }
    }
    None
}

/// Drop merged content for one xref without removing its definition.
///
/// Deletes every entity whose `owner_handle` is the xref BlockRecord handle
/// plus that block's draw-order tables; the BlockRecord (flags, path) stays.
/// Image/PDF keys need no doc mutation (session-unloaded covers them) and
/// return `Ok`. Unknown (nested-hash) keys error — nested rows are never
/// directly unloadable.
pub fn unload_reference(doc: &mut Document, key: u64) -> Result<String, String> {
    unload_reference_inner(doc, key, false)
}

fn unload_reference_inner(doc: &mut Document, key: u64, empty: bool) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            if ifc_slice::source_keys(doc, handle).is_some() {
                store_references_by_source(doc, handle);
            }
            let owned = if empty {
                Vec::new()
            } else {
                doc.entities()
                    .filter(|e| e.common().owner_handle == handle)
                    .map(|e| e.common().handle)
                    .collect()
            };
            let owned_set: HashSet<Handle> = owned.iter().copied().collect();
            remove_entities(doc, owned);
            // Prune the membership chain so the block reads back empty.
            if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == handle) {
                br.entity_handles.retain(|h| !owned_set.contains(h));
            }
            // Drop draw-order overrides owned by the unloaded block.
            {
                use document::objects::ObjectType;
                let dead: Vec<Handle> = doc
                    .objects
                    .iter()
                    .filter_map(|(h, o)| match o {
                        ObjectType::SortEntitiesTable(t) if t.block_owner_handle == handle => {
                            Some(*h)
                        }
                        _ => None,
                    })
                    .collect();
                for h in dead {
                    doc.objects.remove(&h);
                }
            }
            Ok(name)
        }
        RefTarget::Image { name, .. } => Ok(name),
        // A PDF keeps its unloaded state on the definition (saved with it).
        RefTarget::Pdf { handle, name } => {
            if let Some(document::objects::ObjectType::UnderlayDefinition(def)) =
                doc.objects.get_mut(&handle)
            {
                def.unloaded = true;
            }
            Ok(name)
        }
        // So does a point cloud (its definition's loaded flag).
        RefTarget::PointCloud { handle, name } => {
            set_point_cloud_loaded(doc, handle, false);
            Ok(name)
        }
    }
}

/// A point cloud definition's loaded flag (Unload / Reload).
pub fn set_point_cloud_loaded(doc: &mut Document, handle: Handle, loaded: bool) {
    if let Some(document::objects::ObjectType::ClassObject(object)) = doc.objects.get_mut(&handle) {
        if let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &mut object.data {
            def.is_loaded = loaded;
        }
    }
}

/// Detach one direct reference: erase all its instances, delete the
/// BlockRecord/definition and this xref's `name|*` dependent symbols.
///
/// - Nested keys (stable hashes, no direct definition) have no `find_target`
///   hit → `Err`. The CLI maps entries with `parent_key.is_some()` to the
///   "cannot detach nested" message with the entry name.
/// - INSERT erase walks the flat store, which holds block-owned entities too
///   (SPIKE2 item 6), so instances inside other block definitions are covered.
/// - Images/PDFs: remove the definition object plus every entity referencing
///   it by handle.
pub fn detach_reference(doc: &mut Document, key: u64) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            if ifc_slice::is_ifc(Path::new(
                &doc.block_records
                    .get(&name)
                    .ok_or("Missing XREF block")?
                    .xref_path,
            )) {
                ifc_slice::continuity::storage::remove_snapshot(doc, handle)?;
            }
            // (b) erase ALL INSERT instances (flat store includes block-owned).
            let inserts: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Insert(ins) if ins.block_name.eq_ignore_ascii_case(&name) => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in inserts {
                doc.remove_entity(h);
            }
            // Merged content owned by the xref block.
            let owned: Vec<Handle> = doc
                .entities()
                .filter(|e| e.common().owner_handle == handle)
                .map(|e| e.common().handle)
                .collect();
            remove_entities(doc, owned);
            // (c) `name|*` dependents for THIS xref only (case-insensitive).
            remove_pipe_symbols(doc, &name);
            // Draw-order tables owned by the detached block.
            {
                use document::objects::ObjectType;
                let dead: Vec<Handle> = doc
                    .objects
                    .iter()
                    .filter_map(|(h, o)| match o {
                        ObjectType::SortEntitiesTable(t) if t.block_owner_handle == handle => {
                            Some(*h)
                        }
                        _ => None,
                    })
                    .collect();
                for h in dead {
                    doc.objects.remove(&h);
                }
            }
            doc.block_records.remove(&name);
            Ok(name)
        }
        RefTarget::Image { handle, name } => {
            let refs: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::RasterImage(img) if img.definition_handle == Some(handle) => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in refs {
                doc.remove_entity(h);
            }
            rename::remove_image_name(doc, handle);
            doc.objects.remove(&handle);
            Ok(name)
        }
        RefTarget::Pdf { handle, name } => {
            let refs: Vec<Handle> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Underlay(ul) if ul.definition_handle == handle => {
                        Some(e.common().handle)
                    }
                    _ => None,
                })
                .collect();
            for h in refs {
                doc.remove_entity(h);
            }
            doc.objects.remove(&handle);
            Ok(name)
        }
        // The clouds, their reactors, the definition and its dictionary
        // entry.
        RefTarget::PointCloud { handle, name } => {
            use document::entities::ExtendedEntityData;
            let clouds: Vec<(Handle, Handle)> = doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Extended(extended) => match &extended.data {
                        ExtendedEntityData::PointCloudEx(data)
                            if data.definition_handle == handle =>
                        {
                            Some((e.common().handle, data.reactor_handle))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            for (cloud, reactor) in clouds {
                doc.remove_entity(cloud);
                doc.objects.remove(&reactor);
            }
            for object in doc.objects.values_mut() {
                if let document::objects::ObjectType::Dictionary(dictionary) = object {
                    dictionary.entries.retain(|(_, h)| *h != handle);
                }
            }
            doc.objects.remove(&handle);
            Ok(name)
        }
    }
}

// ── BIND (Task 9) ─────────────────────────────────────────────────────────

/// Outcome of binding one reference.
#[derive(Debug)]
pub struct BindOutcome {
    /// Bound block / definition name.
    pub name: String,
    /// Foreign style handles that could not be remapped (see
    /// `bind_limitations` on the shared remap helper).
    pub unremapped: usize,
}

/// Bind one direct reference: fold the external file into the host drawing.
///
/// - DWG xrefs become plain local blocks (same name, so existing INSERTs keep
///   resolving). Dependent symbols `name|sym` become `name$0$sym` (N bumped
///   past collisions); nested children bind first so chains compose
///   transitively (`PLAN$0$DETAIL$0$WALLS`); the whole bind-closure is
///   merged — nested geometry is never dropped.
/// - Images are COLLECTed: the file is copied next to the host drawing and
///   the definition retargeted to the relative filename. A copy failure
///   errors before the host doc is touched (no partial state).
/// - PDFs error explicitly — vector import is unavailable, and silently
///   dropping them would lose data.
/// - Nested keys have no host definition and never reach here (callers map
///   them to the "bind it in its host drawing" message, mirroring Detach).
pub fn bind_reference(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    host_dir: &Path,
) -> Result<BindOutcome, String> {
    bind_reference_as(doc, key, base_dir, host_dir, false)
}

/// [`bind_reference`], with `insert` (BINDTYPE 1) binding as Insert: the
/// reference's layers, styles and blocks keep their own names, and a name
/// the host drawing has already takes the host's.
pub fn bind_reference_as(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    host_dir: &Path,
    insert: bool,
) -> Result<BindOutcome, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { handle, name } => {
            bind_dwg(doc, handle, &name, base_dir, host_dir, insert)
        }
        RefTarget::Image { handle, name } => {
            collect_bind_images(doc, &name, base_dir, host_dir, Some(handle))?;
            Ok(BindOutcome {
                name,
                unremapped: 0,
            })
        }
        RefTarget::Pdf { .. } => Err(crate::t!(
            "XREF: PDF bind (vector import) is not available in this version."
        )
        .to_string()),
        RefTarget::PointCloud { .. } => {
            Err(crate::t!("XREF: bind applies to drawing references only.").to_string())
        }
    }
}

fn bind_failed(name: &str, reason: impl std::fmt::Display) -> String {
    crate::tf!("XREF: cannot bind \"{}\": {}.", name, reason.to_string()).to_string()
}

// ── XBIND — copy named symbols out of one reference ────────────────────

/// The symbol kinds XBIND can copy out of a referenced drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum XbindKind {
    Layer,
    Block,
    Linetype,
    TextStyle,
    DimStyle,
}

impl XbindKind {
    /// The word reports and prompts use.
    pub fn label(self) -> &'static str {
        match self {
            XbindKind::Layer => "layer",
            XbindKind::Block => "block",
            XbindKind::Linetype => "linetype",
            XbindKind::TextStyle => "text style",
            XbindKind::DimStyle => "dim style",
        }
    }

    /// Every bindable name of this kind in `doc`, using the drawing's own
    /// spelling. Anonymous blocks, layout records and nested references are
    /// not bindable named objects, so they are not listed.
    fn names(self, doc: &Document) -> Vec<String> {
        match self {
            XbindKind::Layer => doc.layers.names().map(str::to_string).collect(),
            XbindKind::Linetype => doc.line_types.names().map(str::to_string).collect(),
            XbindKind::TextStyle => doc.text_styles.names().map(str::to_string).collect(),
            XbindKind::DimStyle => doc.dim_styles.names().map(str::to_string).collect(),
            XbindKind::Block => doc
                .block_records
                .iter()
                .filter(|br| {
                    !br.name.starts_with('*')
                        && !br.is_layout()
                        && !br.flags.is_xref
                        && !br.flags.is_xref_overlay
                })
                .map(|br| br.name.clone())
                .collect(),
        }
    }
}

/// What one XBIND call copied.
#[derive(Debug, Default)]
pub struct XbindOutcome {
    /// The reference the symbols came from.
    pub reference: String,
    /// `(kind, source name, host name)` for every symbol written.
    pub imported: Vec<(XbindKind, String, String)>,
    /// `(kind, requested pattern)` that matched nothing bindable.
    pub missing: Vec<(XbindKind, String)>,
}

/// Everything a selective import must carry, as upper-case names.
#[derive(Debug, Default)]
struct XbindSelection {
    layers: HashSet<String>,
    blocks: HashSet<String>,
    linetypes: HashSet<String>,
    text_styles: HashSet<String>,
    dim_styles: HashSet<String>,
    image_defs: HashSet<Handle>,
    underlay_defs: HashSet<Handle>,
}

/// Import `requests` of `(kind, name-or-wildcard)` from the drawing reference
/// `key` into `doc`, under BIND names (`PLAN$0$WALLS`), leaving the reference
/// itself attached. Only the selected symbols and the symbols they actually
/// draw with (a block's layers, styles and nested blocks) are copied.
pub fn xbind_symbols(
    doc: &mut Document,
    key: u64,
    base_dir: &Path,
    requests: &[(XbindKind, String)],
) -> Result<XbindOutcome, String> {
    let Some(RefTarget::DwgXref { handle, name }) = find_target(doc, key) else {
        return Err(crate::t!("XBIND: applies to drawing references only.").to_string());
    };
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(crate::t!("XBIND: the reference file was not found.").to_string());
    };
    let source = load_bind_source(&name, &found)?;

    let mut selection = XbindSelection::default();
    let mut outcome = XbindOutcome {
        reference: name.clone(),
        ..Default::default()
    };
    let mut requested: Vec<(XbindKind, String)> = Vec::new();
    for (kind, pattern) in requests {
        let hits: Vec<String> = kind
            .names(&source)
            .into_iter()
            .filter(|candidate| crate::io::xref_model::wildcard_match(candidate, pattern))
            .collect();
        if hits.is_empty() {
            outcome.missing.push((*kind, pattern.clone()));
            continue;
        }
        for hit in hits {
            let upper = hit.to_uppercase();
            let set = match kind {
                XbindKind::Layer => &mut selection.layers,
                XbindKind::Block => &mut selection.blocks,
                XbindKind::Linetype => &mut selection.linetypes,
                XbindKind::TextStyle => &mut selection.text_styles,
                XbindKind::DimStyle => &mut selection.dim_styles,
            };
            set.insert(upper);
            if !requested
                .iter()
                .any(|(k, n)| k == kind && n.eq_ignore_ascii_case(&hit))
            {
                requested.push((*kind, hit));
            }
        }
    }
    if requested.is_empty() {
        return Ok(outcome);
    }

    collect_xbind_dependencies(&source, &mut selection);
    let filtered = prune_source_for_xbind(&source, &selection);

    let taken = BindTaken::capture(doc);
    let mut naming = SymbolNaming::BindDollar {
        parent: name.clone(),
        taken,
    };
    let maps = import_xref_symbols(doc, &filtered, &mut naming);

    if !selection.blocks.is_empty() {
        copy_xbind_block_entities(doc, &filtered, &maps);
        for host_block in maps.blocks.values() {
            ensure_block_entities(doc, host_block);
        }
    }

    for (kind, source_name) in requested {
        let upper = source_name.to_uppercase();
        let host = match kind {
            XbindKind::Layer => maps.layers.get(&upper),
            XbindKind::Block => maps.blocks.get(&upper),
            XbindKind::Linetype => maps.linetypes.get(&upper),
            XbindKind::TextStyle => maps.text_styles.get(&upper),
            XbindKind::DimStyle => maps.dim_styles.get(&upper),
        };
        match host {
            Some(host) => outcome.imported.push((kind, source_name, host.clone())),
            None => outcome.missing.push((kind, source_name)),
        }
    }
    Ok(outcome)
}

/// Every bindable named object in one drawing reference, grouped by kind.
/// Backs the bare `XBIND <reference>` listing.
pub fn xbind_list(
    doc: &Document,
    key: u64,
    base_dir: &Path,
) -> Result<Vec<(XbindKind, String)>, String> {
    let Some(RefTarget::DwgXref { handle, name }) = find_target(doc, key) else {
        return Err(crate::t!("XBIND: applies to drawing references only.").to_string());
    };
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(crate::t!("XBIND: the reference file was not found.").to_string());
    };
    let source = load_bind_source(&name, &found)?;
    let mut symbols = Vec::new();
    for kind in [
        XbindKind::Layer,
        XbindKind::Block,
        XbindKind::Linetype,
        XbindKind::TextStyle,
        XbindKind::DimStyle,
    ] {
        for symbol in kind.names(&source) {
            if kind == XbindKind::Layer
                && (symbol == "0" || symbol.eq_ignore_ascii_case("Defpoints"))
            {
                continue;
            }
            if kind == XbindKind::Linetype && is_sentinel_linetype(&symbol) {
                continue;
            }
            symbols.push((kind, symbol));
        }
    }
    Ok(symbols)
}

/// Follow the selected blocks through their geometry, collecting every layer,
/// linetype, text style, dimension style, image/underlay definition and nested
/// block an INSERT of those blocks would need.
fn collect_xbind_dependencies(source: &Document, selection: &mut XbindSelection) {
    let mut queue: Vec<String> = selection.blocks.iter().cloned().collect();
    let mut visited: HashSet<String> = HashSet::default();
    while let Some(upper) = queue.pop() {
        if !visited.insert(upper.clone()) {
            continue;
        }
        let Some(record) = source.block_records.get(&upper) else {
            continue;
        };
        let mut handles: HashSet<Handle> = record.entity_handles.iter().copied().collect();
        for entity in source.entities() {
            if entity.common().owner_handle == record.handle {
                handles.insert(entity.common().handle);
            }
        }
        for handle in handles {
            let Some(entity) = source.get_entity(handle) else {
                continue;
            };
            let common = entity.common();
            if !common.layer.is_empty() {
                selection.layers.insert(common.layer.to_uppercase());
            }
            if !common.linetype.is_empty() && !is_sentinel_linetype(&common.linetype) {
                selection.linetypes.insert(common.linetype.to_uppercase());
            }
            match entity {
                EntityType::Text(text) => {
                    selection.text_styles.insert(text.style.to_uppercase());
                }
                EntityType::MText(mtext) => {
                    selection.text_styles.insert(mtext.style.to_uppercase());
                }
                EntityType::AttributeDefinition(attribute) => {
                    selection
                        .text_styles
                        .insert(attribute.text_style.to_uppercase());
                }
                EntityType::AttributeEntity(attribute) => {
                    selection
                        .text_styles
                        .insert(attribute.text_style.to_uppercase());
                }
                EntityType::Dimension(dimension) => {
                    let base = dimension.base();
                    if !base.style_name.is_empty() {
                        selection.dim_styles.insert(base.style_name.to_uppercase());
                    }
                    queue_bindable_block(source, &base.block_name, selection, &mut queue);
                }
                EntityType::Leader(leader) => {
                    if !leader.dimension_style.is_empty() {
                        selection
                            .dim_styles
                            .insert(leader.dimension_style.to_uppercase());
                    }
                }
                EntityType::Tolerance(tolerance) => {
                    if !tolerance.dimension_style_name.is_empty() {
                        selection
                            .dim_styles
                            .insert(tolerance.dimension_style_name.to_uppercase());
                    }
                }
                EntityType::Insert(insert) => {
                    queue_bindable_block(source, &insert.block_name, selection, &mut queue);
                }
                EntityType::Table(table) => {
                    queue_bindable_block(source, &table.block_name, selection, &mut queue);
                }
                EntityType::RasterImage(image) => {
                    if let Some(definition) = image.definition_handle {
                        selection.image_defs.insert(definition);
                    }
                }
                EntityType::Underlay(underlay) => {
                    selection.underlay_defs.insert(underlay.definition_handle);
                }
                _ => {}
            }
        }
    }

    // A layer's linetype and a linetype's compound text style are part of
    // what the layer or linetype draws with.
    for name in selection.layers.clone() {
        if let Some(layer) = source.layers.get(&name) {
            if !layer.line_type.is_empty() && !is_sentinel_linetype(&layer.line_type) {
                selection.linetypes.insert(layer.line_type.to_uppercase());
            }
        }
    }
    for name in selection.linetypes.clone() {
        let Some(linetype) = source.line_types.get(&name) else {
            continue;
        };
        for element in &linetype.elements {
            let Some(complex) = element.complex.as_ref() else {
                continue;
            };
            if let Some(style) = source
                .text_styles
                .iter()
                .find(|style| style.handle == complex.style_handle)
            {
                selection.text_styles.insert(style.name.to_uppercase());
            }
        }
    }
}

fn queue_bindable_block(
    source: &Document,
    name: &str,
    selection: &mut XbindSelection,
    queue: &mut Vec<String>,
) {
    let upper = name.to_uppercase();
    let Some(record) = source.block_records.get(name) else {
        return;
    };
    if record.name.starts_with('*')
        || record.is_layout()
        || record.flags.is_xref
        || record.flags.is_xref_overlay
    {
        return;
    }
    if selection.blocks.insert(upper.clone()) {
        queue.push(upper);
    }
}

/// A copy of `source` reduced to what the selection needs, so the shared
/// `import_xref_symbols` copies the chosen symbols and nothing else.
fn prune_source_for_xbind(source: &Document, selection: &XbindSelection) -> Document {
    let mut filtered = source.clone();
    let model_space = filtered.header.model_space_block_handle;

    let block_names: Vec<String> = filtered
        .block_records
        .iter()
        .map(|record| record.name.clone())
        .collect();
    for name in block_names {
        let keep = filtered
            .block_records
            .get(&name)
            .map(|record| {
                record.handle == model_space || selection.blocks.contains(&name.to_uppercase())
            })
            .unwrap_or(false);
        if !keep {
            filtered.block_records.remove(&name);
        }
    }

    let kept_blocks: HashSet<Handle> = filtered
        .block_records
        .iter()
        .map(|record| record.handle)
        .collect();
    let mut keep_entities: HashSet<Handle> = HashSet::default();
    for record in filtered.block_records.iter() {
        keep_entities.extend(record.entity_handles.iter().copied());
    }
    for entity in source.entities() {
        if kept_blocks.contains(&entity.common().owner_handle) {
            keep_entities.insert(entity.common().handle);
        }
    }
    let entity_handles: Vec<Handle> = filtered
        .entities()
        .map(|entity| entity.common().handle)
        .collect();
    for handle in entity_handles {
        if !keep_entities.contains(&handle) {
            filtered.remove_entity(handle);
        }
    }

    let keep_table = |table_names: Vec<String>, keep: &HashSet<String>| {
        table_names
            .into_iter()
            .filter(|name| !keep.contains(&name.to_uppercase()))
            .collect::<Vec<_>>()
    };
    for name in keep_table(
        filtered.layers.names().map(str::to_string).collect(),
        &selection.layers,
    ) {
        // Layer 0 and Defpoints are shared, never dependent copies.
        if name != "0" && !name.eq_ignore_ascii_case("Defpoints") {
            filtered.layers.remove(&name);
        }
    }
    for name in keep_table(
        filtered.line_types.names().map(str::to_string).collect(),
        &selection.linetypes,
    ) {
        filtered.line_types.remove(&name);
    }
    for name in keep_table(
        filtered.text_styles.names().map(str::to_string).collect(),
        &selection.text_styles,
    ) {
        filtered.text_styles.remove(&name);
    }
    for name in keep_table(
        filtered.dim_styles.names().map(str::to_string).collect(),
        &selection.dim_styles,
    ) {
        filtered.dim_styles.remove(&name);
    }

    let dead_objects: Vec<Handle> = filtered
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            document::objects::ObjectType::ImageDefinition(_)
                if !selection.image_defs.contains(handle) =>
            {
                Some(*handle)
            }
            document::objects::ObjectType::UnderlayDefinition(_)
                if !selection.underlay_defs.contains(handle) =>
            {
                Some(*handle)
            }
            _ => None,
        })
        .collect();
    for handle in dead_objects {
        filtered.objects.remove(&handle);
    }

    filtered
}

/// Copy the selected blocks' geometry into the host. The imported block
/// records arrive with cleared membership, so `add_entity` re-chains each
/// entity under its new owner and `import_xref_symbols` has already renamed
/// every symbol its geometry references.
fn copy_xbind_block_entities(target: &mut Document, source: &Document, maps: &XrefSymbolMaps) {
    for (_, mut entity) in ordered_source_entities(source) {
        let old_owner = entity.common().owner_handle;
        let Some(&new_owner) = maps.br_handles.get(&old_owner) else {
            continue;
        };
        remap_xref_entity(target, &mut entity, maps);
        entity.common_mut().owner_handle = new_owner;
        set_handle(&mut entity, Handle::NULL);
        let _ = target.add_entity(entity);
    }
}

fn bind_dwg(
    doc: &mut Document,
    br_handle: Handle,
    name: &str,
    base_dir: &Path,
    host_dir: &Path,
    insert: bool,
) -> Result<BindOutcome, String> {
    let saved = doc
        .block_records
        .iter()
        .find(|b| b.handle == br_handle)
        .map(|b| b.xref_path.clone())
        .unwrap_or_default();
    // Native-only path: `resolve_path` reads the real filesystem, so DWG
    // bind stays desktop-only (the web has no fs to load a bind source from).
    let Some(found) = resolve_path(&saved, base_dir) else {
        return Err(bind_failed(name, "file not found"));
    };
    let source_dir = found
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    // Load the closure (this file + every nested xref, children first). All
    // file copies happen below, before the host doc is touched — a copy or
    // parse failure leaves no partial document state.
    let mut source = load_bind_source(name, &found)?;
    check_no_pdf_underlays(&source)?;
    let mut stack = vec![crate::io::xref_model::normalize_lexical(
        &found.to_string_lossy(),
    )];
    let mut unremapped =
        bind_nested_closure(&mut source, &source_dir, host_dir, &mut stack, insert)?;
    collect_bind_images(&mut source, name, &source_dir, host_dir, None)?;
    // What the host changed on `name|*` layers (off, frozen, linetype...)
    // carries over to the bound layers (#5644).
    let kept = snapshot_dependent_layers(doc, name);
    // Drop the previous merge + `name|*` symbols. INSERTs of the xref stay —
    // they now reference the bound block.
    unload_reference(doc, br_handle.value())?;
    remove_pipe_symbols(doc, name);
    let taken = BindTaken::capture(doc);
    let (u, _, maps) = merge_bound_doc(doc, name, br_handle, &source, taken, insert);
    unremapped += u;
    carry_host_overrides(doc, name, &kept, &source, &maps);
    // Convert the xref BlockRecord into a plain local block (same name, so
    // existing INSERTs keep resolving).
    if let Some(br) = doc.block_records.iter_mut().find(|b| b.handle == br_handle) {
        br.flags.is_xref = false;
        br.flags.is_xref_overlay = false;
        br.xref_path.clear();
    }
    Ok(BindOutcome {
        name: name.to_string(),
        unremapped,
    })
}

fn load_bind_source(ref_name: &str, found: &Path) -> Result<Document, String> {
    match super::load_file(found) {
        Ok(doc) => Ok(doc),
        Err(e) => Err(bind_failed(ref_name, e)),
    }
}

/// Reject PDF underlays anywhere in a bind closure: vector import is
/// unavailable, and silently dropping them would lose data.
fn check_no_pdf_underlays(source: &Document) -> Result<(), String> {
    use document::entities::UnderlayType;
    use document::objects::ObjectType;
    let has_pdf = source.objects.values().any(
        |o| matches!(o, ObjectType::UnderlayDefinition(d) if d.underlay_type == UnderlayType::Pdf),
    );
    if has_pdf {
        return Err(
            crate::t!("XREF: PDF bind (vector import) is not available in this version.")
                .to_string(),
        );
    }
    Ok(())
}

/// Recursively bind every nested xref inside `source`, children first, so the
/// parent merge composes transitive chains (`PLAN$0$DETAIL$0$WALLS`).
/// Unresolvable nested files error the whole bind; cyclic closures enumerate
/// once (mirroring `collect_entries`). Returns the nested unremapped count.
fn bind_nested_closure(
    source: &mut Document,
    source_dir: &Path,
    host_dir: &Path,
    stack: &mut Vec<String>,
    insert: bool,
) -> Result<usize, String> {
    let children: Vec<(String, Handle, String)> = source
        .block_records
        .iter()
        // An overlay never re-exports through the host: it has no business
        // being bound when the host is bound. Only drawing attachments join
        // the closure.
        .filter(|br| br.flags.is_xref && !br.flags.is_xref_overlay && !br.xref_path.is_empty())
        .map(|br| (br.name.clone(), br.handle, br.xref_path.clone()))
        .collect();
    let mut taken = BindTaken::capture(source);
    let mut unremapped = 0usize;
    for (child_name, child_br, child_saved) in children {
        let Some(child_found) = resolve_path(&child_saved, source_dir) else {
            return Err(bind_failed(&child_name, "file not found"));
        };
        let norm = crate::io::xref_model::normalize_lexical(&child_found.to_string_lossy());
        if stack.contains(&norm) {
            continue;
        }
        stack.push(norm);
        let mut child_doc = load_bind_source(&child_name, &child_found)?;
        let child_dir = child_found
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        unremapped += bind_nested_closure(&mut child_doc, &child_dir, host_dir, stack, insert)?;
        stack.pop();
        check_no_pdf_underlays(&child_doc)?;
        collect_bind_images(&mut child_doc, &child_name, &child_dir, host_dir, None)?;
        let (u, taken_back, _) =
            merge_bound_doc(source, &child_name, child_br, &child_doc, taken, insert);
        unremapped += u;
        taken = taken_back;
        if let Some(br) = source
            .block_records
            .iter_mut()
            .find(|b| b.handle == child_br)
        {
            br.flags.is_xref = false;
            br.flags.is_xref_overlay = false;
            br.xref_path.clear();
        }
    }
    Ok(unremapped)
}

/// Merge one fully child-bound source doc into `target` under BIND names
/// (`{parent}$N${sym}`), threading `taken` through for collision dedup.
/// Returns the merge's unremapped count, the updated taken sets and the
/// symbol maps.
fn merge_bound_doc(
    target: &mut Document,
    parent: &str,
    target_br: Handle,
    source: &Document,
    taken: BindTaken,
    insert: bool,
) -> (usize, BindTaken, XrefSymbolMaps) {
    ensure_block_entities(target, parent);
    let mut naming = if insert {
        SymbolNaming::BindInsert { taken }
    } else {
        SymbolNaming::BindDollar {
            parent: parent.to_string(),
            taken,
        }
    };
    let maps = import_xref_symbols(target, source, &mut naming);
    let (unremapped, entity_handle_map) = merge_source_entities(target, source, target_br, &maps);
    let inserts = xref_inserts(target, target_br);
    crate::entities::follow_line::relink(target, |h| inserts.contains(&h), true, |source| {
        entity_handle_map.get(&source).copied()
    });
    copy_xref_sortents(
        target,
        source,
        target_br,
        &maps.br_handles,
        &entity_handle_map,
    );
    (unremapped, naming.into_taken(), maps)
}

/// Re-apply the host's overrides of `name|L` layers (a
/// [`snapshot_dependent_layers`] taken before the bind) onto the bound copies.
/// A linetype override names `name|LT` (→ the bound copy of LT) or a host
/// linetype; a dependent layer still naming the file's own linetype has no
/// override and keeps the bound copy `import_xref_symbols` chose.
fn carry_host_overrides(
    doc: &mut Document,
    name: &str,
    kept: &HashMap<String, document::tables::Layer>,
    source: &Document,
    maps: &XrefSymbolMaps,
) {
    let prefix = format!("{}|", name.to_uppercase());
    for (source_name, new) in &maps.cloned_layers {
        let Some(old) = kept.get(&format!("{prefix}{source_name}")) else {
            continue;
        };
        let own = source
            .layers
            .get(source_name)
            .map(|l| l.line_type.clone())
            .unwrap_or_default();
        let upper = old.line_type.to_uppercase();
        let line_type = if let Some(dependent) = upper.strip_prefix(&prefix) {
            maps.linetypes.get(dependent).cloned()
        } else if old.line_type.eq_ignore_ascii_case(&own) {
            None
        } else {
            doc.line_types.get(&old.line_type).map(|lt| lt.name.clone())
        };
        let Some(layer) = doc.layers.get_mut(new) else {
            continue;
        };
        // Viewports name the layer by its handle, in their frozen layers and
        // their overrides.
        if !old.handle.is_null() {
            layer.handle = old.handle;
        }
        layer.flags.off = old.flags.off;
        layer.flags.frozen = old.flags.frozen;
        layer.flags.locked = old.flags.locked;
        layer.flags.frozen_in_new_viewport = old.flags.frozen_in_new_viewport;
        layer.color = old.color;
        layer.color_name = old.color_name.clone();
        layer.book_name = old.book_name.clone();
        layer.line_weight = old.line_weight;
        layer.is_plottable = old.is_plottable;
        layer.transparency = old.transparency;
        if let Some(line_type) = line_type {
            layer.line_type = line_type;
        }
    }
}

/// COLLECT every raster image in `source`: copy the file next to the host
/// drawing (first claimant keeps the filename, later same-name collisions get
/// `stem$N.ext`) and retarget definitions + entity paths to the relative
/// filename. Copies run before any host mutation — a failure errors with no
/// partial document state. `only` restricts the pass to one definition
/// (direct image bind); `None` collects the whole closure. An unsaved host has
/// no folder (`host_dir` is empty): the images stay where they are and are
/// named by their full path.
fn collect_bind_images(
    source: &mut Document,
    ref_name: &str,
    source_dir: &Path,
    host_dir: &Path,
    only: Option<Handle>,
) -> Result<(), String> {
    use document::objects::ObjectType;
    let defs: Vec<(Handle, String)> = source
        .objects
        .iter()
        .filter_map(|(h, o)| match o {
            ObjectType::ImageDefinition(d) if only.is_none_or(|want| want == *h) => {
                Some((*h, d.file_name.clone()))
            }
            _ => None,
        })
        .collect();
    if defs.is_empty() {
        return Ok(());
    }
    // Plan every copy first (dedupe repeat references to one source file, and
    // reserve chosen destination names so two distinct folders' same-named
    // images never collide during the copy pass).
    let mut planned: HashMap<String, String> = HashMap::default();
    let mut reserved: std::collections::HashSet<String> = std::collections::HashSet::default();
    let mut ops: Vec<(Handle, PathBuf, String)> = Vec::new();
    for (handle, saved) in &defs {
        // Native-only path: `resolve_path` stats the real filesystem (and
        // the copy below reads it), so image COLLECT stays desktop-only.
        let Some(resolved) = resolve_path(saved, source_dir) else {
            return Err(bind_failed(ref_name, format!("image not found: {saved}")));
        };
        let norm = crate::io::xref_model::normalize_lexical(&resolved.to_string_lossy());
        let dest_name = if host_dir.as_os_str().is_empty() {
            std::path::absolute(&resolved).unwrap_or_else(|_| resolved.clone()).to_string_lossy().into_owned()
        } else if let Some(prior) = planned.get(&norm) {
            prior.clone()
        } else {
            let Some(base) = safe_bind_file_name(saved) else {
                return Err(bind_failed(
                    ref_name,
                    format!("invalid image filename: {saved}"),
                ));
            };
            let mut candidate = base.clone();
            let mut n = 0u32;
            loop {
                let dest_path = host_dir.join(&candidate);
                let key = candidate.to_ascii_lowercase();
                let disk_collision = std::fs::symlink_metadata(&dest_path).is_ok()
                    && !same_file(&resolved, &dest_path);
                if !reserved.contains(&key) && !disk_collision {
                    reserved.insert(key);
                    break;
                }
                n += 1;
                candidate = unique_file_name(&base, n);
            }
            planned.insert(norm, candidate.clone());
            candidate
        };
        ops.push((*handle, resolved, dest_name));
    }
    for (_, src, dest_name) in &ops {
        let dest = host_dir.join(dest_name);
        if same_file(src, &dest) {
            continue;
        }
        if let Err(e) = std::fs::copy(src, &dest) {
            return Err(bind_failed(ref_name, format!("cannot collect image: {e}")));
        }
    }
    // Retarget definitions + entity paths to the collected relative names.
    for (handle, _, dest_name) in ops {
        if let Some(ObjectType::ImageDefinition(def)) = source.objects.get_mut(&handle) {
            def.file_name = dest_name.clone();
        }
        let owned: Vec<Handle> = source
            .entities()
            .filter_map(|e| match e {
                EntityType::RasterImage(img) if img.definition_handle == Some(handle) => {
                    Some(e.common().handle)
                }
                _ => None,
            })
            .collect();
        for eh in owned {
            if let Some(EntityType::RasterImage(img)) = source.get_entity_mut(eh) {
                img.file_path = dest_name.clone();
            }
        }
    }
    Ok(())
}

fn safe_bind_file_name(raw: &str) -> Option<String> {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return None;
    }
    Some(name.to_string())
}

fn unique_file_name(base: &str, n: u32) -> String {
    match base.rfind('.') {
        Some(i) if i > 0 => format!("{}${n}.{}", &base[..i], &base[i + 1..]),
        _ => format!("{base}${n}"),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Marks a point cloud definition (by handle) among the references made
/// relative on the drawing's first save.
pub const POINT_CLOUD_KEY: &str = "pointcloud:";

/// Make the named references' paths relative to `host` (their drawing's
/// first save); a reference that cannot be relative keeps its full path.
pub fn make_relative(doc: &mut Document, names: &rustc_hash::FxHashSet<String>, host: &Path) {
    for name in names {
        if let Some(handle) = name.strip_prefix(POINT_CLOUD_KEY) {
            if let Ok(handle) = u64::from_str_radix(handle, 16) {
                relative_point_cloud_path(doc, Handle::new(handle), host);
            }
            continue;
        }
        let Some(key) = doc.block_records.get(name).map(|br| br.handle.value()) else {
            continue;
        };
        let _ = apply_pathtype(doc, key, crate::io::xref_model::Pathtype::Relative, host);
    }
}

/// Drop from a save copy what resolving each xref merged into the host but
/// the file never stores: the reference's own geometry, its nested block
/// definitions and its text and dimension styles. Dependent layers and
/// linetypes stay (flagged), so layer overrides kept under VISRETAIN persist.
pub fn strip_resolved_xref_content(doc: &mut Document) {
    let xrefs: Vec<(String, Handle)> = doc
        .block_records
        .iter()
        .filter(|br| br.flags.is_xref || br.flags.is_xref_overlay)
        .map(|br| (br.name.clone(), br.handle))
        .collect();
    for (name, handle) in xrefs {
        // Before the copies go: what refers to them is written by the
        // handles their objects have in the xref's drawing.
        store_references_by_source(doc, handle);
        let inserts = xref_inserts(doc, handle);
        crate::entities::follow_line::relink(doc, |h| inserts.contains(&h), false, |_| None);
        let (begin, end) = doc
            .block_records
            .get(&name)
            .map(|br| (br.block_entity_handle, br.block_end_handle))
            .unwrap_or((Handle::NULL, Handle::NULL));
        let owned: Vec<Handle> = doc
            .entities()
            .filter(|e| e.common().owner_handle == handle)
            .map(|e| e.common().handle)
            .filter(|h| *h != begin && *h != end)
            .collect();
        remove_entities(doc, owned);
        if let Some(br) = doc.block_records.get_mut(&name) {
            br.entity_handles.clear();
        }
        remove_dependent_symbols(doc, &name, false);
    }
}

/// Remove many entities as [`Document::remove_entity`] removes each one.
///
/// `remove_entity` sweeps every object of the drawing for the ones the entity
/// owns, so removing a large xref's content one entity at a time costs
/// entities × objects (seconds on a cadastral map) and deep-copies each entity
/// a save copy still shares. One pass over the objects finds the entities
/// that own any; only those, and the Arch-capable extended entities whose
/// anchored entities go with them, take `remove_entity`. Every other one
/// leaves exactly as `remove_entity` would remove it, through
/// [`Document::remove_entity_arc`].
///
/// This mirrors acadrust's `remove_entity` (its `owned_by` chain rule, 24
/// steps deep, and `is_architecture_entity`, both crate-private): re-check it
/// when acadrust changes them. An xref made mostly of extended entities still
/// pays one object sweep for each of them.
fn remove_entities(doc: &mut Document, handles: Vec<Handle>) {
    if handles.is_empty() {
        return;
    }
    let doomed: HashSet<Handle> = handles.iter().copied().collect();
    let mut owners: HashSet<Handle> = HashSet::default();
    for &object in doc.objects.keys() {
        // The owner chain `remove_entity` follows, objects up to an entity.
        let mut handle = object;
        for _ in 0..24 {
            let Some(owner) = doc.object_owner(handle) else {
                break;
            };
            if doomed.contains(&owner) {
                owners.insert(owner);
                break;
            }
            if owner.is_null() || owner == handle {
                break;
            }
            handle = owner;
        }
    }
    for handle in handles {
        let cascades = owners.contains(&handle)
            || matches!(doc.get_entity(handle), Some(EntityType::Extended(_)));
        if cascades {
            doc.remove_entity(handle);
        } else {
            doc.remove_entity_arc(handle);
        }
    }
}

/// Text styles a kept linetype draws its shapes or text with.
fn linetype_styles(doc: &Document) -> HashSet<Handle> {
    doc.line_types
        .iter()
        .flat_map(|linetype| linetype.elements.iter())
        .filter_map(|element| element.complex.as_ref().map(|complex| complex.style_handle))
        .filter(|handle| !handle.is_null())
        .collect()
}

/// Remove one xref's `name|*` dependent symbols (case-insensitive): layers,
/// linetypes, text styles, dim styles, and nested block records — plus every
/// entity and draw-order table owned by those dependent blocks.
///
/// Shared by Detach (which then also erases the BlockRecord itself) and BIND
/// (which drops the previous merge before re-merging under `$N$` names). The
/// xref BlockRecord itself, its INSERTs, and non-prefixed symbols stay.
fn remove_pipe_symbols(doc: &mut Document, name: &str) {
    remove_dependent_symbols(doc, name, true);
}

fn remove_dependent_symbols(doc: &mut Document, name: &str, layers_too: bool) {
    let owner = doc
        .block_records
        .get(name)
        .map(|br| br.handle)
        .filter(|h| !h.is_null());
    let prefix = format!("{}|", name.to_uppercase());
    let is_dep = |n: &str| n.to_uppercase().starts_with(&prefix);
    // Dependent blocks first — their handles route the owned-entity cleanup.
    let dep_brs: HashSet<Handle> = doc
        .block_records
        .iter()
        .filter(|b| is_dep(&b.name))
        .map(|b| b.handle)
        .collect();
    if !dep_brs.is_empty() {
        let owned = doc
            .entities()
            .filter(|e| dep_brs.contains(&e.common().owner_handle))
            .map(|e| e.common().handle)
            .collect();
        remove_entities(doc, owned);
    }
    {
        use document::objects::ObjectType;
        let dead: Vec<Handle> = doc
            .objects
            .iter()
            .filter_map(|(h, o)| match o {
                ObjectType::SortEntitiesTable(t) if dep_brs.contains(&t.block_owner_handle) => {
                    Some(*h)
                }
                ObjectType::ImageDefinition(def) if Some(def.owner) == owner => Some(*h),
                ObjectType::UnderlayDefinition(def) if Some(def.owner_handle) == owner => Some(*h),
                _ => None,
            })
            .collect();
        for h in dead {
            doc.objects.remove(&h);
        }
    }
    if layers_too {
        remove_xref_layers(doc, is_dep);
    }
    let lts: Vec<String> = doc
        .line_types
        .names()
        .filter(|n| layers_too && is_dep(n))
        .map(|s| s.to_string())
        .collect();
    for n in lts {
        doc.line_types.remove(&n);
    }
    // Styles a kept dependent linetype still draws with stay, flagged.
    let used = if layers_too {
        HashSet::default()
    } else {
        linetype_styles(doc)
    };
    let styles: Vec<String> = doc
        .text_styles
        .iter()
        .filter(|style| is_dep(&style.name) && !used.contains(&style.handle))
        .map(|style| style.name.clone())
        .collect();
    for n in styles {
        doc.text_styles.remove(&n);
    }
    let owner = doc
        .block_records
        .get(name)
        .map(|br| br.handle)
        .unwrap_or(Handle::NULL);
    for style in doc.text_styles.iter_mut() {
        if is_dep(&style.name) {
            style.xref_dependent = true;
            style.xref_block_record_handle = owner;
        }
    }
    let dims: Vec<String> = doc
        .dim_styles
        .names()
        .filter(|n| is_dep(n))
        .map(|s| s.to_string())
        .collect();
    for n in dims {
        doc.dim_styles.remove(&n);
    }
    let brs: Vec<String> = doc
        .block_records
        .iter()
        .map(|b| b.name.clone())
        .filter(|n| is_dep(n))
        .collect();
    for n in brs {
        doc.block_records.remove(&n);
    }
}

fn remove_xref_layers(doc: &mut Document, is_dep: impl Fn(&str) -> bool) {
    let mut layers = Vec::new();
    let mut shifts = 0usize;
    for (index, name) in doc.layers.names().enumerate() {
        if is_dep(name) {
            layers.push(name.to_owned());
            shifts = shifts.saturating_add(doc.layers.len() - index - 1);
        }
    }
    // Each ordered removal shifts the following records. Rebuilding paid off
    // around 100 table lengths of shifts on large plans. Keep cheap removals
    // near the tail and preserve name lookup for stale or duplicate keys.
    if shifts > doc.layers.len().saturating_mul(100)
        && doc.layers.iter().all(|layer| {
            doc.layers
                .get(&layer.name)
                .is_some_and(|entry| std::ptr::eq(entry, layer))
        })
    {
        let kept: Vec<_> = doc
            .layers
            .iter()
            .filter(|l| !is_dep(&l.name))
            .cloned()
            .collect();
        doc.layers.clear();
        for layer in kept {
            doc.layers.add_or_replace(layer);
        }
    } else {
        for n in layers {
            doc.layers.remove(&n);
        }
    }
}

/// The handles of one xref's `name|*` layers and linetypes, by name. A reload
/// (every open is one) removes these records and merges new ones, but the host
/// names them by handle: a viewport's frozen layers, a layer's extension
/// dictionary with its viewport overrides, a viewport linetype override.
/// Whatever VISRETAIN says, those are the host's own data.
struct DependentHandles {
    layers: Vec<(String, Handle)>,
    linetypes: Vec<(String, Handle)>,
}

impl DependentHandles {
    fn of(doc: &Document, name: &str) -> Self {
        let prefix = format!("{}|", name.to_uppercase());
        let kept = |name: &str, handle: Handle| {
            (!handle.is_null() && name.to_uppercase().starts_with(&prefix))
                .then(|| (name.to_string(), handle))
        };
        Self {
            layers: doc
                .layers
                .iter()
                .filter_map(|l| kept(&l.name, l.handle))
                .collect(),
            linetypes: doc
                .line_types
                .iter()
                .filter_map(|l| kept(&l.name, l.handle))
                .collect(),
        }
    }

    /// Give the merged records of the same names their handles back.
    fn put_back(self, doc: &mut Document) {
        for (name, handle) in self.layers {
            if let Some(layer) = doc.layers.get_mut(&name) {
                layer.handle = handle;
            }
        }
        for (name, handle) in self.linetypes {
            if let Some(linetype) = doc.line_types.get_mut(&name) {
                linetype.handle = handle;
            }
        }
    }
}

/// Snapshot one xref's dependent-layer overrides for VISRETAIN=1 reloads.
///
/// Returns `name|*` layers keyed by uppercased name. The reload path purges
/// these entries and re-merges file defaults; without the snapshot the
/// user's frozen/off/color tweaks would be silently lost on every reload.
fn snapshot_dependent_layers(
    doc: &Document,
    name: &str,
) -> HashMap<String, document::tables::Layer> {
    let prefix = format!("{}|", name.to_uppercase());
    doc.layers
        .names()
        .filter(|n| n.to_uppercase().starts_with(&prefix))
        .filter_map(|n| {
            doc.layers
                .get(n)
                .cloned()
                .map(|l| (l.name.to_uppercase(), l))
        })
        .collect()
}

/// Re-apply a [`snapshot_dependent_layers`] snapshot onto freshly merged
/// layers. Only layers present post-merge are touched (deleted-in-file layers
/// stay deleted); handles and file-structural links (material, plotstyle,
/// xref block-record pointer) stay on the fresh entries — everything a user
/// can tweak in a layer UI is restored.
fn restore_dependent_layers(
    doc: &mut Document,
    name: &str,
    kept: HashMap<String, document::tables::Layer>,
) {
    if kept.is_empty() {
        return;
    }
    let prefix = format!("{}|", name.to_uppercase());
    let targets: Vec<String> = doc
        .layers
        .names()
        .filter(|n| n.to_uppercase().starts_with(&prefix))
        .map(|s| s.to_string())
        .collect();
    for n in targets {
        let Some(old) = kept.get(&n.to_uppercase()) else {
            continue;
        };
        // Older saves name the file's own linetype on `X|L`, which the host
        // may not have: take its dependent copy `X|LT` then.
        let dependent = format!("{prefix}{}", old.line_type);
        let line_type = if is_sentinel_linetype(&old.line_type)
            || doc.line_types.get(&old.line_type).is_some()
        {
            old.line_type.clone()
        } else if let Some(copy) = doc.line_types.get(&dependent) {
            copy.name.clone()
        } else {
            old.line_type.clone()
        };
        let Some(cur) = doc.layers.get_mut(&n) else {
            continue;
        };
        cur.flags = old.flags;
        cur.color = old.color;
        cur.color_name = old.color_name.clone();
        cur.book_name = old.book_name.clone();
        cur.line_type = line_type;
        cur.line_weight = old.line_weight;
        cur.plot_style = old.plot_style.clone();
        cur.is_plottable = old.is_plottable;
        cur.transparency = old.transparency;
    }
}

/// Store `new_raw` verbatim on the definition (no synthesis).
pub fn set_ref_path(doc: &mut Document, key: u64, new_raw: &str) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { name, .. } => {
            if let Some(br) = doc.block_records.get_mut(&name) {
                br.xref_path = new_raw.to_string();
                return Ok(name);
            }
            Err(crate::t!("XREF: no loaded reference with that key.").to_string())
        }
        RefTarget::Image { handle, name } => {
            use document::objects::ObjectType;
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::ImageDefinition(def)) => {
                    def.file_name = new_raw.to_string();
                    // Each image entity carries the file it was resolved to at
                    // open and draws from that, so it follows the new path too
                    // (#3515); otherwise the old picture stays until re-attach.
                    let images: Vec<document::Handle> = doc
                        .entities()
                        .filter_map(|entity| match entity {
                            document::EntityType::RasterImage(image)
                                if image.definition_handle == Some(handle) =>
                            {
                                Some(entity.common().handle)
                            }
                            _ => None,
                        })
                        .collect();
                    for image in images {
                        if let Some(document::EntityType::RasterImage(image)) =
                            doc.get_entity_mut(image)
                        {
                            image.file_path = new_raw.to_string();
                        }
                    }
                    Ok(name)
                }
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
        RefTarget::Pdf { handle, name } => {
            use document::objects::ObjectType;
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::UnderlayDefinition(def)) => {
                    def.file_path = new_raw.to_string();
                    Ok(name)
                }
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
        RefTarget::PointCloud { handle, name } => {
            use document::objects::{ClassObjectData, ObjectType};
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::ClassObject(object)) => match &mut object.data {
                    ClassObjectData::PointCloudDefinitionEx(def) => {
                        def.source_filename = new_raw.to_string();
                        Ok(name)
                    }
                    _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
                },
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
    }
}

#[derive(Debug)]
pub enum ApplyPathtypeError {
    MissingReference,
    Conversion(crate::io::xref_model::PathtypeError),
    Store(String),
}

/// Typed implementation shared by the UI wrapper and automation. Keeping the
/// conversion variant intact prevents stable API errors depending on locale.
pub fn apply_pathtype_typed(
    doc: &mut Document,
    key: u64,
    pathtype: crate::io::xref_model::Pathtype,
    host_path: &Path,
) -> Result<String, ApplyPathtypeError> {
    let saved = match find_target(doc, key) {
        Some(RefTarget::DwgXref { name, .. }) => doc
            .block_records
            .get(&name)
            .map(|b| b.xref_path.clone())
            .unwrap_or_default(),
        Some(RefTarget::Image { handle, .. }) => {
            use document::objects::ObjectType;
            match doc.objects.get(&handle) {
                Some(ObjectType::ImageDefinition(def)) => def.file_name.clone(),
                _ => String::new(),
            }
        }
        Some(RefTarget::Pdf { handle, .. }) => {
            use document::objects::ObjectType;
            match doc.objects.get(&handle) {
                Some(ObjectType::UnderlayDefinition(def)) => def.file_path.clone(),
                _ => String::new(),
            }
        }
        Some(RefTarget::PointCloud { name, .. }) => name,
        None => return Err(ApplyPathtypeError::MissingReference),
    };
    // A stored relative path first has to be resolved against its current host
    // folder.  Passing it straight to `to_pathtype_result` made `Full` a
    // no-op (`refs/a.dwg` stayed relative instead of becoming C:/…/refs/a).
    let effective = if !crate::io::xref_model::is_full_path(&saved) {
        host_path
            .parent()
            .map(|dir| dir.join(&saved).to_string_lossy().into_owned())
            .unwrap_or(saved.clone())
    } else {
        saved
    };
    match crate::io::xref_model::to_pathtype_result(&effective, host_path, pathtype) {
        Ok(next) => {
            set_ref_path(doc, key, &next).map_err(ApplyPathtypeError::Store)?;
            Ok(next)
        }
        Err(error) => Err(ApplyPathtypeError::Conversion(error)),
    }
}

/// Convert one reference's stored path to `pathtype` against `host_path`.
/// Verbatim store on success; localized UI errors otherwise.
pub fn apply_pathtype(
    doc: &mut Document,
    key: u64,
    pathtype: crate::io::xref_model::Pathtype,
    host_path: &Path,
) -> Result<String, String> {
    apply_pathtype_typed(doc, key, pathtype, host_path).map_err(|error| match error {
        ApplyPathtypeError::MissingReference => {
            crate::t!("XREF: no loaded reference with that key.").to_string()
        }
        ApplyPathtypeError::Conversion(crate::io::xref_model::PathtypeError::AcrossDrives) => {
            crate::t!("XREF: cannot make path relative across drives.").to_string()
        }
        ApplyPathtypeError::Conversion(crate::io::xref_model::PathtypeError::UnsavedHost) => {
            crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").to_string()
        }
        ApplyPathtypeError::Store(error) => error,
    })
}

/// Find & Replace: rewrite `old` → `new` as a component-wise prefix replace
/// wherever the normalized saved path has the normalized `old` path as its
/// leading run of `/`-components. Returns rewrites.
///
/// Component-wise (never a raw byte splice): matching happens on normalized
/// forms and the result is rejoined from normalized components, so `..`-laden
/// or case-folded saved paths rewrite correctly and multibyte paths can never
/// panic on a mid-char cut.
pub fn replace_path_prefix(doc: &mut Document, old: &str, new: &str) -> usize {
    use crate::io::xref_model::normalize_lexical;
    let old_n = normalize_lexical(old);
    if old_n.is_empty() {
        return 0;
    }
    let old_comps: Vec<&str> = old_n.split('/').collect();
    let new_n = normalize_lexical(new);
    let splice = |saved: &mut String| -> bool {
        let saved_n = normalize_lexical(saved);
        let saved_comps: Vec<&str> = saved_n.split('/').collect();
        if saved_comps.len() < old_comps.len() {
            return false;
        }
        if saved_comps[..old_comps.len()] != old_comps[..] {
            return false;
        }
        let rest = &saved_comps[old_comps.len()..];
        let mut out = new_n.clone();
        if !rest.is_empty() {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&rest.join("/"));
        }
        *saved = out;
        true
    };
    let mut n = 0usize;
    for br in doc.block_records.iter_mut() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay) || br.xref_path.is_empty() {
            continue;
        }
        if splice(&mut br.xref_path) {
            n += 1;
        }
    }
    {
        use document::objects::ObjectType;
        for obj in doc.objects.values_mut() {
            match obj {
                ObjectType::ImageDefinition(def) if !def.file_name.is_empty() => {
                    if splice(&mut def.file_name) {
                        n += 1;
                    }
                }
                ObjectType::UnderlayDefinition(def) if !def.file_path.is_empty() => {
                    if splice(&mut def.file_path) {
                        n += 1;
                    }
                }
                _ => {}
            }
        }
    }
    n
}

/// Flip Attach ↔ Overlay for one DWG xref. DWG only; images/PDFs error.
///
/// The flip affects future nesting propagation (overlays do not re-export
/// through the host); current geometry is untouched.
pub fn set_ref_type(
    doc: &mut Document,
    key: u64,
    ref_type: crate::io::xref_model::RefType,
) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { name, .. } => {
            if let Some(br) = doc.block_records.get_mut(&name) {
                match ref_type {
                    crate::io::xref_model::RefType::Attach => {
                        br.flags.is_xref = true;
                        br.flags.is_xref_overlay = false;
                    }
                    crate::io::xref_model::RefType::Overlay => {
                        br.flags.is_xref = false;
                        br.flags.is_xref_overlay = true;
                    }
                }
                return Ok(name);
            }
            Err(crate::t!("XREF: no loaded reference with that key.").to_string())
        }
        RefTarget::Image { .. } | RefTarget::Pdf { .. } | RefTarget::PointCloud { .. } => {
            Err(crate::t!("XREF: overlays apply to drawing references only.").to_string())
        }
    }
}

/// Fits the paths of the files that `doc` refers to when its file goes from
/// `old` to `new`. A drawing that had no file yet gets the paths relative that
/// `relative_on_first_save` names.
pub fn move_references(
    doc: &mut Document,
    relative_on_first_save: &rustc_hash::FxHashSet<String>,
    old: Option<&Path>,
    new: &Path,
) {
    match (old, old.and_then(Path::parent), new.parent()) {
        (None, ..) => make_relative(doc, relative_on_first_save, new),
        (_, Some(old), Some(new)) if old != new => {
            rebase_relative_paths_for_save_as(doc, old, new);
        }
        _ => {}
    }
}

/// Save-As rebase helper of [`move_references`].
///
/// Call with the old/new parent dirs before serializing: every relative
/// saved path is made absolute via `old_base` then re-expressed relative to
/// `new_base` (absolute paths and cross-drive targets are left absolute).
/// Returns rewrite count.
///
/// Both the save snapshot and, on Save-As completion (`on_save_finished`),
/// the live document are rebased so the running session agrees with the file
/// just written.
pub fn rebase_relative_paths_for_save_as(
    doc: &mut Document,
    old_base: &Path,
    new_base: &Path,
) -> usize {
    use crate::io::xref_model::{normalize_lexical, to_pathtype_result, Pathtype};
    let is_relative = |s: &str| {
        let n = normalize_lexical(s);
        if n.is_empty() {
            return false;
        }
        let b = n.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return false;
        }
        if n.starts_with("//") || n.starts_with('/') {
            return false;
        }
        true
    };
    // Fake host file inside the new base so `to_pathtype_result` has a parent.
    let new_host = new_base.join("__host__.dwg");
    let mut n = 0usize;
    let mut rebase = |saved: &mut String| {
        if !is_relative(saved) {
            return;
        }
        let abs = old_base.join(saved.clone());
        let abs_s = abs.to_string_lossy().into_owned();
        // On another drive only the full path still finds the file.
        *saved = to_pathtype_result(&abs_s, &new_host, Pathtype::Relative).unwrap_or(abs_s);
        n += 1;
    };
    for br in doc.block_records.iter_mut() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay) || br.xref_path.is_empty() {
            continue;
        }
        rebase(&mut br.xref_path);
    }
    let is_beside = |path: &str| old_base.join(path.replace('\\', "/")).is_file();
    for (held, path) in doc.objects.values_mut().flat_map(held_files::of_object_mut) {
        if held.may_come_with_an_application() && !is_beside(path) {
            continue;
        }
        // A scan is drawn from where its stored path was found, so the new
        // path names that place too.
        let found = (held == HeldFile::PointCloud).then(|| resolve_path(path, old_base)).flatten();
        rebase(path);
        if let Some(found) = found {
            crate::entities::point_cloud::register_source(path, found);
        }
    }
    for (lamp, mut path) in held_files::of_lamps(doc) {
        if is_beside(&path) {
            rebase(&mut path);
            held_files::set_lamp(doc, lamp, path);
        }
    }
    n
}

#[cfg(test)]
mod tests {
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
}

/// A point cloud definition's full path made relative to the drawing
/// (".\rcs\scan.rcs", as the reference writes it); on another drive it
/// stays full.
fn relative_point_cloud_path(doc: &mut Document, handle: Handle, host: &Path) {
    use crate::io::xref_model::{to_pathtype_result, Pathtype};
    let Some(document::objects::ObjectType::ClassObject(object)) = doc.objects.get_mut(&handle)
    else {
        return;
    };
    let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &mut object.data else {
        return;
    };
    if let Ok(relative) = to_pathtype_result(&def.source_filename, host, Pathtype::Relative) {
        let relative = relative.replace('/', "\\");
        if let Some(found) = std::path::Path::new(&def.source_filename)
            .is_file()
            .then(|| def.source_filename.clone())
        {
            crate::entities::point_cloud::register_source(&relative, found.into());
        }
        def.source_filename = relative;
    }
}

#[cfg(test)]
mod web_registry_tests {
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
}

/// Same actual resolver, returning drawing-owned upgrade previews to the UI.
/// Callers without this sink keep the old XREF intact and receive diagnostics.
pub fn resolve_xrefs_for_keys_with_ifc_upgrades(
    doc: &mut Document,
    base: &Path,
    keys: &HashSet<Handle>,
    session: Option<&ocs_save::IfccadSession>,
) -> (
    Vec<XrefInfo>,
    Vec<ifc_slice::continuity::runtime::PendingUpgrade>,
) {
    let mut upgrades = vec![];
    let infos = resolve_xrefs_with_ifc_batch(
        doc,
        base,
        None,
        Some(keys),
        false,
        session,
        ifc_slice::ReadBatch::default(),
        Some(&mut upgrades),
    );
    (infos, upgrades)
}

pub fn resolve_xrefs_with_ifc_upgrades(doc:&mut Document,base:&Path)
    ->(Vec<XrefInfo>,Vec<ifc_slice::continuity::runtime::PendingUpgrade>) {
    let mut upgrades=vec![];
    let infos=resolve_xrefs_with_ifc_batch(doc,base,None,None,false,None,ifc_slice::ReadBatch::default(),Some(&mut upgrades));
    (infos,upgrades)
}
