use document::{ifccad::*, objects::ObjectType};

fn native() -> IfccadDocument {
    let mut drawing = load_ifccad_bytes(include_bytes!("fixtures/xref.ifcx"), Default::default())
        .unwrap()
        .into_document();
    for entity in &mut drawing.model.entities {
        if let Some(entity) = entity.as_native_mut() {
            if let IfccadEntityKind::Xref(xref) = &mut entity.kind {
                xref.clip = Some(Box::new(IfccadInstanceClip {
                    boundary: IfccadClipBoundary::Regular(IfccadClipOutline::Rectangle {
                        corners: [[0., 0.], [5., 5.]],
                    }),
                    placement: IfccadClipPlacement::Rigid(IfccadPlacement {
                        origin: [0.; 3],
                        x_axis: [1., 0., 0.],
                        y_axis: [0., 1., 0.],
                    }),
                    enabled: true,
                    front_clip: None,
                    back_clip: None,
                }));
            }
        }
    }
    drawing
}
fn first_clip(document: &IfccadDocument) -> &IfccadInstanceClip {
    document
        .model
        .entities
        .iter()
        .filter_map(IfccadEntity::as_native)
        .find_map(|e| match &e.kind {
            IfccadEntityKind::Xref(x) => x.clip.as_deref(),
            _ => None,
        })
        .unwrap()
}

#[test]
fn editing_session_save_keeps_clip_parameters_and_current_filter_edits() {
    let original = native();
    let encoded = encode_ifccad_document(&original).unwrap();
    let (mut loaded, session) = ocs_save::read_ifccad_for_edit(encoded.bytes()).unwrap();
    let format = ocs_save::external_format("ifccad").unwrap();
    let bytes = ocs_save::write_external_for_edit(&loaded.document, format, true, session.as_ref())
        .unwrap();
    let native = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert_eq!(first_clip(native.document()), first_clip(&original));
    assert_eq!(
        native.document().external_sources,
        original.external_sources
    );
    let filter = loaded
        .document
        .objects
        .values_mut()
        .find_map(|o| match o {
            ObjectType::SpatialFilter(f) => Some(f),
            _ => None,
        })
        .unwrap();
    filter.boundary_points[1].x = 8.;
    filter.display_enabled = false;
    let bytes = ocs_save::write_external_for_edit(&loaded.document, format, true, session.as_ref())
        .unwrap();
    let saved = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert!(!first_clip(saved.document()).enabled);
    assert_eq!(
        first_clip(saved.document()).boundary,
        IfccadClipBoundary::Regular(IfccadClipOutline::Rectangle {
            corners: [[0., 0.], [8., 5.]]
        })
    );
    let (reopened, session) = ocs_save::read_ifccad_for_edit(&bytes).unwrap();
    let bytes =
        ocs_save::write_external_for_edit(&reopened.document, format, true, session.as_ref())
            .unwrap();
    let saved_again = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert_eq!(
        first_clip(saved.document()),
        first_clip(saved_again.document())
    );
}
