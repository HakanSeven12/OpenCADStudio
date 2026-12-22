//! The memo of tessellated runs follows the annotation scale it was built at.
//! A viewport's set of one scale is derived from the set of another viewport
//! of the sheet, and the memo then backs onto that set: a set of the first
//! scale built after it must not take the other scale's runs of annotative
//! objects back from the memo.

use std::sync::Arc;

use document::entities::{Insert, Line, Viewport};
use document::objects::Scale;
use document::types::Vector3;
use document::{Document, EntityType, Handle};

use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
use crate::scene::Scene;

fn scale_insert(document: &mut Document, insert: Handle, factor: f64) {
    if let Some(EntityType::Insert(reference)) = document.get_entity_mut(insert) {
        reference.set_x_scale(factor);
        reference.set_y_scale(factor);
        reference.set_z_scale(factor);
    }
}

fn viewport_at(
    document: &mut Document,
    layout: &str,
    second: bool,
    scale: Handle,
    factor: f64,
) -> Handle {
    let mut viewport = Viewport::new();
    viewport.id = if second { 3 } else { 2 };
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 100.0 * factor;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), layout)
        .unwrap();
    document.set_viewport_annotation_scale(viewport, scale);
    viewport
}

/// A sheet with a viewport at 1:1 and one at 1:50 onto a model holding one
/// reference to an annotative block: a line 2 long at 1:1, 100 long at 1:50.
fn sheet_at_two_scales() -> (Scene, Handle, Handle, Handle) {
    let mut scene = Scene::new();
    scene.session.document = Document::new();
    scene.add_layout("P1").unwrap();
    scene.session.current_layout = "P1".to_string();
    scene.define_block_raw(
        "MARK",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_coords(0., 0., 0., 2., 0., 0.))],
    );
    let document = &mut scene.session.document;
    let definition = document.block_records.get("MARK").unwrap().handle;
    super::block_metadata::set_annotation_flags(document, definition, true, false);
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let insert = document
        .add_entity(EntityType::Insert(Insert::new("MARK", Vector3::ZERO)))
        .unwrap();
    assert!(create_annotation_context(document, insert, at_1));
    scale_insert(document, insert, 50.0);
    assert!(create_annotation_context(document, insert, at_50));
    scale_insert(document, insert, 1.0);
    let one = viewport_at(document, "P1", false, at_1, 1.0);
    let fifty = viewport_at(document, "P1", true, at_50, 50.0);
    scene.bump_geometry();
    // As an open leaves it: a set of a new scale is derived from its family.
    *scene.caches.dependency_index_cache.borrow_mut() =
        Some(Arc::new(scene.rebuild_dependency_index()));
    (scene, one, fifty, insert)
}

/// How far along X the viewport draws the block reference.
fn drawn_length(wires: &[crate::scene::WireModel], insert: Handle) -> f64 {
    crate::scene::model::instance_model::expand_stubs(wires)
        .iter()
        .filter(|wire| Scene::handle_from_wire_name(&wire.name) == Some(insert))
        .flat_map(|wire| {
            wire.points
                .iter()
                .filter(|point| point[0].is_finite())
                .map(|point| f64::from(point[0]))
        })
        .fold(0.0, f64::max)
}

fn length_in(scene: &Scene, viewport: Handle, insert: Handle) -> f64 {
    drawn_length(&scene.model_wires_for_viewport_arc(viewport, 0.0).wires, insert)
}

fn assert_length(got: f64, expected: f64, what: &str) {
    assert!(
        (got - expected).abs() < 1e-3,
        "{what}: drawn {got} long, expected {expected}"
    );
}

#[test]
fn a_viewport_set_built_after_one_of_another_scale_draws_an_annotative_block_at_its_scale() {
    let (scene, one, fifty, insert) = sheet_at_two_scales();
    assert_length(length_in(&scene, one, insert), 2.0, "at 1:1");
    // Derived from the 1:1 set, and still drawn while the 1:1 set is built again.
    let held = scene.model_wires_for_viewport_arc(fifty, 0.0);
    assert_length(drawn_length(&held.wires, insert), 100.0, "at 1:50");

    scene.tessellation.resident_wire_sets.borrow_mut().clear();
    assert_length(length_in(&scene, one, insert), 2.0, "at 1:1, built again");
    drop(held);
}

#[test]
fn a_viewport_set_derived_again_from_another_scale_draws_an_annotative_block_at_its_scale() {
    let (scene, one, fifty, insert) = sheet_at_two_scales();
    let first = scene.model_wires_for_viewport_arc(one, 0.0);
    assert_length(drawn_length(&first.wires, insert), 2.0, "at 1:1");
    assert_length(length_in(&scene, fifty, insert), 100.0, "at 1:50");

    // The 1:1 set leaves the cache; the 1:50 one is its family's last.
    scene
        .tessellation
        .resident_wire_sets
        .borrow_mut()
        .retain(|_, set| !Arc::ptr_eq(&set.wires, &first.wires));
    drop(first);
    assert_length(length_in(&scene, one, insert), 2.0, "at 1:1, derived again");
}
