use document::ifccad::{load_ifccad_drawing, IfccadEncoding, IfccadStorage};
use ocs_save::{external_format, read_ifccad_for_edit, write_external_for_edit, IfccadSession};

#[test]
fn ifccad_storage_roundtrips_through_the_edit_session_and_backup_bytes() {
    let format = external_format("ifccad").unwrap();
    use document::entities::{EntityType, Line};
    use document::types::Vector3;
    let mut doc = document::Document::new();
    doc.add_entity(EntityType::Line(Line::from_coords(
        0., 0., 0., 12., 3., 0.,
    )))
    .unwrap();
    let original = IfccadSession::default();
    for encoding in [IfccadEncoding::Cbor, IfccadEncoding::Json] {
        for compressed in [true, false] {
            let storage = IfccadStorage {
                encoding,
                compressed,
            };
            let mut snapshot = original.clone();
            snapshot.set_storage(storage);
            let bytes = write_external_for_edit(&doc, format, true, Some(&snapshot)).unwrap();
            assert_eq!(original.storage(), None);
            assert_eq!(load_ifccad_drawing(&bytes).unwrap().storage(), storage);
            let (opened, session) = read_ifccad_for_edit(&bytes).unwrap();
            assert!(opened
                .document
                .model_space_entities()
                .any(|e| matches!(e, EntityType::Line(l) if l.end == Vector3::new(12.0, 3.0, 0.0))));
            let session = session.unwrap();
            assert_eq!(session.storage(), Some(storage));
            let saved =
                write_external_for_edit(&opened.document, format, true, Some(&session)).unwrap();
            assert_eq!(load_ifccad_drawing(&saved).unwrap().storage(), storage);
            assert!(read_ifccad_for_edit(&saved[..saved.len() / 2]).is_err());
            assert!(format.read(&bytes).is_ok());
        }
    }
}

/// A reference attached during a save keeps the ids of that save out of the
/// session. The next save then has to come to the same ids by itself.
#[test]
fn new_objects_keep_their_ids_when_the_session_did_not_take_over_a_save() {
    use document::entities::{EntityType, Insert, Line};
    use document::tables::{BlockRecord, Layer};
    let format = external_format("ifcx").unwrap();
    let write = |doc: &document::Document, session: &IfccadSession| {
        let bytes = write_external_for_edit(doc, format, false, Some(session)).unwrap();
        (load_ifccad_drawing(&bytes).unwrap().document().clone(), bytes)
    };
    let mut doc = document::Document::new();
    let line = |x: f64| EntityType::Line(Line::from_coords(0., 0., 0., x, 3., 0.));
    doc.add_entity(line(1.)).unwrap();
    let (_, file) = write(&doc, &IfccadSession::default());
    let open = || read_ifccad_for_edit(&file).unwrap();
    let (opened, takes_over) = open();
    let (_, does_not) = open();

    let mut doc = opened.document;
    let mut layer = Layer::new("New");
    layer.handle = doc.allocate_handle();
    doc.layers.add(layer).unwrap();
    let mut block = BlockRecord::new("New");
    block.handle = doc.allocate_handle();
    doc.block_records.add(block).unwrap();
    let insert = Insert::new("New", document::types::Vector3::ZERO);
    for mut entity in [line(2.), EntityType::Insert(insert)] {
        entity.common_mut().layer = "New".into();
        doc.add_entity(entity).unwrap();
    }
    let (first, _) = write(&doc, &takes_over.unwrap());
    doc.add_entity(line(4.)).unwrap();
    let (second, _) = write(&doc, &does_not.unwrap());

    assert_eq!((first.model.entities.len(), second.model.entities.len()), (3, 4));
    assert!(first.model.entities.iter().all(|entity| second.model.entities.contains(entity)));
    assert_eq!(first.layers, second.layers);
    assert_eq!(first.blocks, second.blocks);
}
