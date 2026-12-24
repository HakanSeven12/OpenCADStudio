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
