use document::{
    entities::{Polyline2D, Vertex2D},
    ifccad::*,
    Document, EntityType, Ifccad, Vector3,
};

fn drawing() -> IfccadDocument {
    let mut doc = Document::new();
    let mut p = Polyline2D::new();
    p.vertices = [(0., 0.), (12., 0.), (12., 7.), (0., 7.)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| {
            let mut v = Vertex2D::new(Vector3::new(x, y, 0.));
            v.id = [17, 0, 23, 31][i];
            v
        })
        .collect();
    doc.add_entity(EntityType::Polyline2D(Box::new(p))).unwrap();
    Ifccad.export_ifccad(&doc).unwrap().drawing
}
fn open(input: &IfccadDocument) -> (document::ReadOutcome, ocs_save::IfccadSession) {
    let bytes = encode_ifccad_document(input).unwrap();
    let (read, session) = ocs_save::read_ifccad_for_edit(bytes.bytes()).unwrap();
    (read, session.unwrap())
}
#[test]
fn ifccad_polyline_supplement_destinations_and_snapshots() {
    for unknown in [false, true] {
        let mut input = drawing();
        if unknown {
            input.preservation.as_mut().unwrap().records[0]
                .payload
                .as_mut()
                .unwrap()
                .version = 2;
        } else {
            let IfccadEntityKind::PlanarPolyline { vertices, .. } =
                &mut input.model.entities[0].as_native_mut().unwrap().kind
            else {
                panic!()
            };
            vertices.swap(0, 1);
        }
        let expected = input.preservation.clone();
        let (read, session) = open(&input);
        assert!(
            session.blocked_entities().is_empty(),
            "B still has usable CAD geometry"
        );
        for extension in ["dwg", "dxf", "dwt", "dws"] {
            assert!(session
                .check_destination(&read.document, extension)
                .is_err());
        }
        // Even a general conversion-loss waiver must not drop session state.
        assert!(ocs_save::write_external_for_edit(
            &read.document,
            &document::Dwg,
            true,
            Some(&session)
        )
        .is_err());
        let saved =
            ocs_save::write_external_for_edit(&read.document, &Ifccad, true, Some(&session))
                .unwrap();
        let saved = load_ifccad_bytes(&saved, Default::default()).unwrap();
        assert_eq!(saved.document().preservation, expected);
    }
}
#[test]
fn ifccad_polyline_supplement_destination_after_delete_and_undo() {
    let input = drawing();
    let (mut read, session) = open(&input);
    assert!(session.check_destination(&read.document, "dwg").is_ok());
    let root = read
        .document
        .entities()
        .find(|e| matches!(e, EntityType::Polyline2D(_)))
        .unwrap()
        .common()
        .handle;
    let before = read.document.clone();
    read.document.remove_entity(root).unwrap();
    assert!(session.check_destination(&read.document, "dwg").is_err());
    read.document = before;
    assert!(session.check_destination(&read.document, "dwg").is_ok());
}
