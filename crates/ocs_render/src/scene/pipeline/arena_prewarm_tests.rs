//! The GPU copy of a sheet's model, built ahead after a drawing opens, is
//! filed under the content its viewport draws, and under no other.

use super::*;
use crate::scene::{build_derived_caches_impl, prepare_open_geometry_with_sheet, Scene};
use document::entities::{Line, Viewport};
use document::types::Vector3;
use document::{Document, EntityType};

#[test]
fn a_prewarmed_arena_is_filed_under_the_content_its_viewport_draws() {
    let mut document = Document::new();
    document
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )))
        .unwrap();
    document.add_layout("Sheet").unwrap();
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 100.0;
    viewport.view_center = Vector3::new(5.0, 0.0, 0.0);
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Sheet")
        .unwrap();
    crate::entities::drawing_vars::set_saved_active_layout(&mut document, "Sheet");

    // Opened as the loader does: the drawing reopens on its sheet, which is
    // prepared off the UI thread.
    let (model_bg, paper_bg) = ([0.0, 0.0, 0.0, 1.0], [1.0; 4]);
    let mut caches = build_derived_caches_impl(&document, None, None, false);
    let (document, mut prepared) =
        prepare_open_geometry_with_sheet(document, &mut caches, model_bg, Some(paper_bg), None);
    let sheet = prepared
        .sheet_ready
        .take()
        .expect("the saved sheet is prepared");
    let mut scene = Scene::new();
    scene.session.document = document;
    scene.display_settings.local_extent_max = caches.local_extent_max;
    scene.display_settings.local_center = caches.local_center;
    scene.view_state.bg_color = model_bg;
    scene.view_state.paper_bg_color = paper_bg;
    scene.session.current_layout = "Model".to_string();
    scene.sync_annotation_scale_from_header();
    scene.install_prepared_open_geometry(prepared);
    ARENA_PREWARM_REQUESTS.lock().unwrap().clear();
    let (epoch, block_epoch) = (scene.epochs.geometry_epoch, scene.epochs.block_epoch);
    scene.install_prepared_sheet(*sheet, epoch, block_epoch);
    let requested: Vec<u64> = std::mem::take(&mut *ARENA_PREWARM_REQUESTS.lock().unwrap())
        .into_iter()
        .map(|request| request.content_id)
        .collect();
    assert!(!requested.is_empty(), "the sheet's model is built ahead");

    scene.set_current_layout("Sheet".to_string());
    let _ = scene.model_wires_for_viewport_arc(viewport, 0.0);
    let drawn = scene.tessellation.last_model_wire_gen.get();
    // A slot takes a built-ahead arena by content id alone: one filed under
    // any other id is taken by whatever content gets that id later (another
    // sheet's model, at another viewport scale).
    assert_eq!(
        requested,
        vec![drawn],
        "built ahead for content {requested:?}, the viewport draws content {drawn}"
    );
}
