use document::types::Vector3;

/// An OLE2FRAME as read from a file, with a synthetic (non-image) payload.
fn read_frame() -> document::entities::Ole2Frame {
    let image = super::ole_embed::EmbeddedImage {
        bytes: vec![7; 600],
        pixel_width: 1,
        pixel_height: 1,
        name: "synthetic.png".into(),
        source: None,
    };
    let built = super::ole_embed::build_embedded_ole(
        &image,
        Vector3::new(0.0, 10.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    );
    let mut frame = document::entities::Ole2Frame::new();
    frame.set_payload(&built.encoded_payload());
    frame
}

fn dropped(frame: document::entities::Ole2Frame) -> usize {
    let mut doc = document::Document::new();
    doc.dwg_source_version = Some(document::DxfVersion::AC1032);
    doc.add_entity(document::EntityType::Ole2Frame(Box::new(frame)))
        .unwrap();
    super::dropped_on_save_count(&doc, document::DxfVersion::AC1032, false)
}

// #2862: a rebuilt compound file is dropped by other DWG readers, so a
// read frame whose storage changed must be reported even on a same-version save.
#[test]
fn rebuilt_ole_storage_is_reported_as_a_save_loss() {
    assert_eq!(dropped(read_frame()), 0);
    let mut edited = read_frame();
    edited.storage.trailing_records =
        document::compound_file::BinaryRecord::split(&[1, 2, 3], 4096);
    assert_eq!(dropped(edited), 1);
}
