//! Exercise the actual OCS save, open and XREF routes, including the byte
//! serializer shared with the web worker.
use super::{load_bytes, load_file, save_as_version, save_to_bytes};
use super::{set_dxf_save_options, xref, DxfSaveOptions};
use document::tables::{BlockRecord, Layer};
use document::{Document, DxfVersion};

const ALIASES: [&str; 3] = ["Plan", "Survey", "Plan|Inner"];

fn host() -> Document {
    let mut doc = Document::with_version(DxfVersion::AC1032);
    for alias in ALIASES {
        let mut block = BlockRecord::new(alias);
        block.handle = doc.allocate_handle();
        block.block_entity_handle = doc.allocate_handle();
        block.block_end_handle = doc.allocate_handle();
        block.flags.is_xref = true;
        block.flags.is_xref_overlay = alias == "Survey";
        block.xref_path = format!("./source-{}.dwg", block.handle.value());
        doc.block_records.add(block).unwrap();
        doc.add_xref_layer(alias, "ROAD", &Layer::new("source"))
            .unwrap();
    }
    doc
}

fn verify(doc: &Document) {
    for alias in ALIASES {
        let block = doc.block_records.get(alias).unwrap();
        assert!(!block.handle.is_null());
        let layer = doc.layers.get(&format!("{alias}|ROAD")).unwrap();
        assert!(layer.flags.xref_dependent);
        assert_eq!(
            layer.xref_block_record_handle, block.handle,
            "{}",
            layer.name
        );
    }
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
