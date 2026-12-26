//! Exercise the actual OCS save, open and XREF routes, including the byte
//! serializer shared with the web worker.
use super::{load_bytes, load_file, load_file_with_progress, save_as_version, save_to_bytes};
use super::{set_dxf_save_options, xref, DxfSaveOptions};
use document::tables::{BlockRecord, Layer};
use document::{Document, DxfReader, DxfVersion, DxfWriter, Handle};
use std::io::Cursor;

const KEY: &str = "ACADRUST_XREF_LAYER_LINKS_V1";

fn host() -> Document {
    let mut doc = Document::with_version(DxfVersion::AC1032);
    for name in ["Plan", "Survey"] {
        let mut block = BlockRecord::new(name);
        block.handle = doc.allocate_handle();
        block.block_entity_handle = doc.allocate_handle();
        block.block_end_handle = doc.allocate_handle();
        block.flags.is_xref = true;
        block.flags.is_xref_overlay = name == "Survey";
        block.xref_path = format!("./source-{name}.dwg");
        doc.block_records.add(block).unwrap();
    }
    let survey = doc.block_records.get("Survey").unwrap().handle;
    for name in ["ROAD", "Inner|EDGE", "OVERRIDE", "EMPTY"] {
        doc.add_xref_layer("Plan", name, &Layer::new("source"))
            .unwrap();
    }
    doc.layers
        .get_mut("Plan|OVERRIDE")
        .unwrap()
        .xref_block_record_handle = survey;
    doc.layers
        .get_mut("Plan|EMPTY")
        .unwrap()
        .xref_block_record_handle = Handle::NULL;
    doc
}

fn verify(doc: &Document) {
    let plan = doc.block_records.get("Plan").unwrap().handle;
    let survey = doc.block_records.get("Survey").unwrap().handle;
    assert!(!plan.is_null() && !survey.is_null() && plan != survey);
    for (name, expected) in [
        ("Plan|ROAD", plan),
        ("Plan|Inner|EDGE", plan),
        ("Plan|OVERRIDE", survey),
        ("Plan|EMPTY", Handle::NULL),
    ] {
        let layer = doc.layers.get(name).unwrap();
        assert!(layer.flags.xref_dependent);
        assert_eq!(layer.xref_block_record_handle, expected, "{name}");
    }
    assert!(doc.get_subdictionary(KEY).is_none());
}

fn plain_read(bytes: Vec<u8>) -> Document {
    DxfReader::from_reader(Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap()
}

#[test]
fn desktop_ascii_and_binary_keep_links_through_dwg_resave() {
    let temp = tempfile::tempdir().unwrap();
    for binary in [false, true] {
        let path = temp
            .path()
            .join(if binary { "binary.dxf" } else { "text.dxf" });
        let doc = host();
        set_dxf_save_options(
            &path,
            DxfSaveOptions {
                binary,
                precision: Some(5),
                ..Default::default()
            },
        );
        save_as_version(&doc, &path, doc.version).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.starts_with(b"AutoCAD Binary DXF"), binary);
        assert!(plain_read(data.clone()).get_subdictionary(KEY).is_some());
        verify(&doc);
        let opened = load_file(&path).unwrap();
        verify(&opened);
        verify(&load_bytes("drawing.bak", data).unwrap());
        let dwg = temp.path().join("resaved.dwg");
        save_as_version(&opened, &dwg, doc.version).unwrap();
        verify(&load_file(&dwg).unwrap());
    }
}

#[test]
fn memory_and_reference_reads_keep_the_same_links() {
    let doc = host();
    let bytes = save_to_bytes(&doc, "DXF", DxfVersion::AC1015).unwrap();
    verify(&load_bytes("host.dxf", bytes.clone()).unwrap());
    let source = xref::read_source_bytes("host.dxf", &bytes);
    verify(&source.outcome.unwrap().unwrap().document);
    let bytes = ocs_save::serialize_document(&doc, "dxf").unwrap();
    verify(&load_bytes("host.sv$", bytes).unwrap());
}

#[test]
fn unmarked_dxf_and_legacy_exports_keep_their_previous_behavior() {
    let doc = host();
    let plain = DxfWriter::new(&doc).write_to_vec().unwrap();
    let opened = load_bytes("legacy.dxf", plain).unwrap();
    assert!(opened
        .layers
        .get("Plan|ROAD")
        .unwrap()
        .xref_block_record_handle
        .is_null());
    let dir = tempfile::tempdir().unwrap();
    for v in [DxfVersion::AC1009, DxfVersion::AC1014] {
        let path = dir.path().join("legacy.dxf");
        set_dxf_save_options(
            &path,
            DxfSaveOptions {
                version: Some(v),
                ..Default::default()
            },
        );
        save_as_version(&doc, &path, v).unwrap();
        let data = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains(v.as_str()));
        assert!(!text.contains(KEY));
    }
    let old = save_to_bytes(&doc, "dxf", DxfVersion::AC1014).unwrap();
    assert!(plain_read(old).get_subdictionary(KEY).is_none());
}

#[test]
fn stale_links_are_reported_without_replacing_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stale.dxf");
    let doc = host();
    let mut edited = plain_read(save_to_bytes(&doc, "dxf", doc.version).unwrap());
    edited.layers.get_mut("Plan|ROAD").unwrap().name = "Plan|RENAMED".into();
    let original = DxfWriter::new(&edited).write_to_vec().unwrap();
    std::fs::write(&path, &original).unwrap();
    let out = load_file_with_progress(&path, None).unwrap();
    assert!(out
        .stats
        .diagnostics
        .iter()
        .any(|d| d.code == "xref-layer-links-ignored"));
    assert!(out
        .document
        .layers
        .iter()
        .all(|l| l.xref_block_record_handle.is_null()));
    assert!(out.document.get_subdictionary(KEY).is_some());
    let error = save_as_version(&out.document, &path, doc.version).unwrap_err();
    assert!(error.contains(KEY), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn failsafe_parsing_never_restores_a_cleared_dependency_flag() {
    let mut doc = host();
    let mut special = Layer::new("*ACMAPDMGISENTITIES");
    special.handle = doc.allocate_handle();
    special.flags.xref_dependent = true;
    special.xref_block_record_handle = doc.block_records.get("Plan").unwrap().handle;
    doc.layers.add(special).unwrap();
    let bytes = ocs_save::serialize_document(&doc, "dxf").unwrap();
    for failsafe in [false, true] {
        let read = ocs_save::read_dxf_bytes(bytes.clone(), failsafe).unwrap();
        verify(&read.document);
    }

    // Some converters clear this flag. An intentional edit looks the same.
    let mut edited = plain_read(bytes);
    edited
        .layers
        .get_mut("*ACMAPDMGISENTITIES")
        .unwrap()
        .flags
        .xref_dependent = false;
    let bytes = DxfWriter::new(&edited).write_to_vec().unwrap();
    for failsafe in [false, true] {
        let read = ocs_save::read_dxf_bytes(bytes.clone(), failsafe).unwrap();
        assert!(read
            .stats
            .diagnostics
            .iter()
            .any(|d| d.code == "xref-layer-links-ignored"));
        assert!(
            !read
                .document
                .layers
                .get("*ACMAPDMGISENTITIES")
                .unwrap()
                .flags
                .xref_dependent
        );
        assert!(read
            .document
            .layers
            .iter()
            .all(|l| l.xref_block_record_handle.is_null()));
    }
}

#[test]
fn a_dangling_xref_target_cannot_replace_a_good_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("drawing.dxf");
    let mut doc = host();
    save_as_version(&doc, &path, doc.version).unwrap();
    let good = std::fs::read(&path).unwrap();
    doc.layers
        .get_mut("Plan|ROAD")
        .unwrap()
        .xref_block_record_handle = Handle::new(0xdead);
    let error = save_as_version(&doc, &path, doc.version).unwrap_err();
    assert!(error.contains(KEY), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), good);
    assert!(ocs_save::serialize_document(&doc, "dxf")
        .unwrap_err()
        .contains(KEY));
}
