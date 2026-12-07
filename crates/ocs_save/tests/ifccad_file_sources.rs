use document::{ifccad::*, objects::ObjectType, Document, Ifccad};

#[test]
fn selected_plot_bytes_keep_native_source_identity_across_session_saves() {
    for native_context in [false, true] {
        let mut cad = Document::new();
        let layout = cad
            .objects
            .values_mut()
            .find_map(|o| match o {
                ObjectType::Layout(l) if l.name == "Layout1" => Some(l),
                _ => None,
            })
            .unwrap();
        layout.plot_style_sheet = "proof.ctb".into();
        let native = Ifccad.export_ifccad(&cad).unwrap().drawing;
        let original_id = native.plot_styles.layout_sources[&native.paper_layouts[0].id];
        let selected = IfccadExternalSource {
            id: IfccadExternalSourceId(0),
            name: "proof.ctb".into(),
            location: IfccadExternalSourceLocation::SearchFileName {
                file_name: "proof.ctb".into(),
            },
            cad_path_spelling: Some("proof.ctb".into()),
            source: IfccadExternalSourceContent::Ctb {
                sha256: Some("ab".repeat(32)),
            },
        };
        let (cad, mut session) = if native_context {
            let bytes = encode_ifccad_document(&native).unwrap();
            let (read, session) = ocs_save::read_ifccad_for_edit(bytes.bytes()).unwrap();
            (read.document, session.unwrap())
        } else {
            (cad, ocs_save::IfccadSession::default())
        };
        let handle = cad
            .objects
            .values()
            .find_map(|o| match o {
                ObjectType::Layout(l) if l.name == "Layout1" => Some(l.handle),
                _ => None,
            })
            .unwrap();
        session.bind_plot_style(handle, selected);
        let mut prior = None;
        for _ in 0..2 {
            let bytes =
                ocs_save::write_external_for_edit(&cad, &Ifccad, true, Some(&session)).unwrap();
            let drawing = load_ifccad_bytes(&bytes, Default::default())
                .unwrap()
                .into_document();
            let id = drawing.plot_styles.layout_sources[&drawing.paper_layouts[0].id];
            assert_eq!(id, original_id);
            let source = drawing
                .external_sources
                .iter()
                .find(|s| s.id == id)
                .unwrap();
            assert_eq!(source.source.sha256(), Some("ab".repeat(32).as_str()));
            if let Some(prior) = prior {
                assert_eq!(drawing.external_sources, prior);
            }
            prior = Some(drawing.external_sources);
        }
    }
}
