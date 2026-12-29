//! Existing XCLIP actions must affect geometry/history and native saving together.
use super::OpenCADStudio;
use crate::modules::insert::xclip::XclipAction;
use document::{
    entities::{Insert, Line},
    types::Vector3,
    EntityType,
};

fn max_x(app: &OpenCADStudio) -> f32 {
    let (model, _) = app.tabs[app.active_tab].scene.plot_wire_groups(None);
    model
        .iter()
        .flat_map(|w| &w.points)
        .filter(|p| p[0].is_finite())
        .map(|p| p[0])
        .fold(f32::NEG_INFINITY, f32::max)
}

#[test]
fn clip_action_undo_redo_and_native_save_agree_with_dependent_wires() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "CLIP_LINE",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(0., 0., 0., 10., 0., 0.))],
    );
    app.tabs[i]
        .scene
        .add_entity(EntityType::Insert(Box::new(Insert::new("CLIP_LINE", Vector3::ZERO))));
    let native = document::Ifccad
        .export_ifccad(&app.tabs[i].scene.session.document)
        .unwrap()
        .drawing;
    let encoded = document::ifccad::encode_ifccad_document(&native).unwrap();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(encoded.bytes()).unwrap();
    app.tabs[i].scene.session.document = loaded.document;
    app.tabs[i].note_document_loaded(session);
    app.tabs[i].scene.rebuild_derived_caches();
    app.tabs[i].scene.session.document.header.xclip_frame = 0;
    let handle = app.tabs[i]
        .scene
        .session
        .document
        .model_space_entities()
        .find_map(|e| match e {
            EntityType::Insert(insert) => Some(insert.common.handle),
            _ => None,
        })
        .unwrap();
    assert!((max_x(&app) - 10.).abs() < 1e-5);
    app.apply_xclip(
        i,
        vec![handle],
        XclipAction::New {
            plane: Default::default(),
            boundary: vec![[0., -1.], [2., 1.]],
            inverted: false,
        },
    );
    assert!((max_x(&app) - 2.).abs() < 1e-5);
    app.undo_active_tab();
    assert!((max_x(&app) - 10.).abs() < 1e-5);
    app.redo_active_tab();
    assert!((max_x(&app) - 2.).abs() < 1e-5);
    let bytes = ocs_save::write_external_for_edit(
        &app.tabs[i].scene.session.document,
        ocs_save::external_format("ifccad").unwrap(),
        true,
        app.tabs[i].ifccad_session.as_ref(),
    )
    .unwrap();
    let native = document::ifccad::load_ifccad_bytes(&bytes, Default::default()).unwrap();
    let clip = native
        .document()
        .model
        .entities
        .iter()
        .filter_map(document::ifccad::IfccadEntity::as_native)
        .find_map(|e| match &e.kind {
            document::ifccad::IfccadEntityKind::BlockInstance { clip, .. } => clip.as_deref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        clip.boundary,
        document::ifccad::IfccadClipBoundary::Regular(
            document::ifccad::IfccadClipOutline::Rectangle {
                corners: [[0., -1.], [2., 1.]]
            }
        )
    );
}
