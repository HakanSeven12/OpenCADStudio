use super::*;

fn h(v: u64) -> Handle {
    Handle::new(v)
}

/// A dynamic dimension keeps its text at one size on screen: the view's
/// zoom rewrites its size overrides. A picture stored for it (creating a
/// dimensional constraint and a save both store one) was drawn at the
/// earlier size, so it must not draw the dimension after the zoom, or the
/// text keeps the old size while the lock mark is placed for the new one.
#[test]
fn a_zoom_drops_the_picture_of_a_dynamic_dimension() {
    use crate::entities::dim_override as ov;
    let mut scene = super::super::Scene::new();
    let mut line = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(100.0, 0.0, 0.0),
    );
    line.common.handle = h(1);
    scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let dimension = crate::entities::dimension::build::linear::linear_dimension_entity(
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(100.0, 0.0, 0.0),
        glam::DVec3::new(50.0, 20.0, 0.0),
        glam::DVec3::X,
        None,
    );
    let mut dimension = match dimension {
        document::EntityType::Dimension(dimension) => dimension,
        _ => panic!("the builder must return a dimension"),
    };
    dimension.base_mut().common.handle = h(2);
    dimension.base_mut().common.layer = DYNAMIC_DIMENSION_LAYER.to_string();
    scene
        .session.document
        .add_entity(document::EntityType::Dimension(dimension))
        .unwrap();
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    let id = set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
        Some(DrivingValue::Named("d1".to_string())),
    );
    set.dimensions.insert(id, h(2));
    scene.refresh_dynamic_dimension_texts();

    // (override scale, drawn from a picture, the picture's text height)
    let state = |scene: &super::super::Scene| {
        let entity = scene.session.document.get_entity(h(2)).expect("the dimension");
        let base = crate::entities::dimension::as_dimension(entity)
            .expect("a dimension")
            .base();
        let scale = ov::real(&base.common.extended_data, ov::DIMSCALE).expect("a scale");
        let from_picture =
            crate::entities::block_ref::entity_render_block_uses(&scene.session.document, entity, 1.0)
                .iter()
                .any(|block_use| block_use.active);
        let picture_text = scene
            .session.document
            .block_records
            .get(base.block_name.trim())
            .and_then(|record| {
                record.entity_handles.iter().find_map(|handle| {
                    match scene.session.document.get_entity(*handle) {
                        Some(document::EntityType::Text(text)) => Some(text.height),
                        Some(document::EntityType::MText(text)) => Some(text.height),
                        _ => None,
                    }
                })
            });
        (scale, from_picture, picture_text)
    };
    let zoom = |scene: &mut super::super::Scene, world_per_pixel: f32| {
        scene.view_state.last_world_per_pixel.set(world_per_pixel);
        scene.epochs.camera_generation += 1;
        scene.refresh_dynamic_dimension_scales(false);
    };

    zoom(&mut scene, 0.1);
    crate::scene::explode::bake_dimension_blocks(&mut scene.session.document);
    let (scale, from_picture, picture_text) = state(&scene);
    assert!(from_picture, "a stored picture draws the dimension");
    let picture_text = picture_text.expect("the picture holds the text");
    // 12 px at 0.1 units per pixel.
    assert!(
        (picture_text - 1.2).abs() < 1e-6,
        "picture text {picture_text}"
    );

    // The same view again: nothing changed, the picture stays.
    zoom(&mut scene, 0.1);
    let (same_scale, from_picture, _) = state(&scene);
    assert!((same_scale - scale).abs() < 1e-9);
    assert!(from_picture, "an unchanged view keeps the picture");

    // Zoomed out five times: the override follows, the picture does not.
    zoom(&mut scene, 0.5);
    let (zoomed_scale, from_picture, _) = state(&scene);
    assert!(
        (zoomed_scale / scale - 5.0).abs() < 1e-6,
        "scale {scale} -> {zoomed_scale}"
    );
    assert!(
        !from_picture,
        "the picture drawn for the earlier view must not draw the dimension"
    );

    // A picture stored now is drawn at the size of this view.
    crate::scene::explode::bake_dimension_blocks(&mut scene.session.document);
    let (_, from_picture, picture_text) = state(&scene);
    assert!(from_picture);
    let picture_text = picture_text.expect("the picture holds the text");
    assert!(
        (picture_text - 6.0).abs() < 1e-5,
        "picture text {picture_text}"
    );
}

/// The label a dynamic constraint shows is this function's output, and
/// nothing else in the suite reads it: pin every form the name-format
/// variable and the constraint's own state can select.
#[test]
fn the_dynamic_label_shows_the_name_and_value_the_format_variable_selects() {
    // Name and value, with the value's trailing zeros dropped.
    assert_eq!(
        dynamic_dimension_text("d9", 80.0, 2, false, None, false, None),
        "d9=80"
    );
    assert_eq!(
        dynamic_dimension_text("d1", 111.80339887498948, 2, false, None, false, None),
        "d1=111.8034"
    );
    // A whole hundred keeps its digits: trimming zeros stops at the point.
    assert_eq!(
        dynamic_dimension_text("d1", 100.0, 2, false, None, false, None),
        "d1=100"
    );
    // A zero span shows a zero.
    assert_eq!(
        dynamic_dimension_text("d1", 0.0, 2, false, None, false, None),
        "d1=0"
    );
    // An angle shows at angular precision, within one turn.
    assert_eq!(
        dynamic_dimension_text("ang1", 370.0, 2, false, None, false, Some(0)),
        "ang1=10"
    );
    // The name alone, and the value alone.
    assert_eq!(
        dynamic_dimension_text("d1", 40.0, 0, false, None, false, None),
        "d1"
    );
    assert_eq!(
        dynamic_dimension_text("d1", 40.0, 1, false, None, false, None),
        "40"
    );
}

/// A reference constraint, a formula and an annotational dimension each
/// wear their own form of the same label.
#[test]
fn the_dynamic_label_marks_a_reference_a_formula_and_an_annotational_dimension() {
    // A reference (driven) constraint's label sits in parentheses.
    assert_eq!(
        dynamic_dimension_text("d1", 40.0, 2, true, None, false, None),
        "(d1=40)"
    );
    // A parameter defined by a formula shows the formula.
    assert_eq!(
        dynamic_dimension_text("len", 200.0, 2, false, Some("d1*2"), false, None),
        "fx: len=d1*2"
    );
    // A number typed as the expression is a value, not a formula.
    assert_eq!(
        dynamic_dimension_text("d1", 40.0, 2, false, Some("40.5"), false, None),
        "d1=40"
    );
    // An annotational dimension keeps four decimals.
    assert_eq!(
        dynamic_dimension_text("d1", 100.0, 2, false, None, true, None),
        "d1=100.0000"
    );
}

/// A reference constraint's label is the span its geometry has now, and
/// the post-edit path rebuilds it from the constraint's own references
/// rather than from the dimension entity's stored points.
#[test]
fn a_reference_label_shows_the_span_the_geometry_now_has() {
    let mut scene = super::super::Scene::new();
    scene.parametrics.constraint_name_format = 2;
    // Off-axis, so the span after the move reads 100 only vertically;
    // across X it is 60.
    let mut line = document::entities::Line::from_points(
        Vector3::new(700.0, 200.0, 0.0),
        Vector3::new(740.0, 240.0, 0.0),
    );
    line.common.handle = h(1);
    scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let dimension = crate::entities::dimension::build::linear::linear_dimension_entity(
        glam::DVec3::new(700.0, 200.0, 0.0),
        glam::DVec3::new(740.0, 240.0, 0.0),
        glam::DVec3::new(740.0, 260.0, 0.0),
        glam::DVec3::Y,
        None,
    );
    let mut dimension = match dimension {
        document::EntityType::Dimension(dimension) => dimension,
        _ => panic!("the builder must return a dimension"),
    };
    dimension.base_mut().common.handle = h(2);
    // The layer the editor puts a dynamic dimension on; anywhere else it
    // reads as annotational and prints four decimals.
    dimension.base_mut().common.layer = DYNAMIC_DIMENSION_LAYER.to_string();
    scene
        .session.document
        .add_entity(document::EntityType::Dimension(dimension))
        .unwrap();
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    let id = set.add(
        ConstraintKind::DistanceY,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
        Some(DrivingValue::Named("d1".to_string())),
    );
    // A reference (driven) constraint follows the geometry it measures.
    set.constraints
        .iter_mut()
        .find(|constraint| constraint.id == id)
        .expect("the constraint was just added")
        .enabled = false;
    set.dimensions.insert(id, h(2));

    scene.refresh_dynamic_dimension_texts();
    let label = |scene: &super::super::Scene| {
        scene
            .session.document
            .get_entity(h(2))
            .and_then(crate::entities::dimension::as_dimension)
            .expect("the dimension is still there")
            .base()
            .user_text
            .clone()
            .expect("the routine writes the label")
    };
    let before = label(&scene);
    assert_eq!(before, "(d1=40)");

    let mut moved = scene
        .session.document
        .get_entity(h(1))
        .cloned()
        .expect("the line is there");
    match &mut moved {
        document::EntityType::Line(line) => line.end = Vector3::new(760.0, 300.0, 0.0),
        other => panic!("the entity under the drag must be the line, found {other:?}"),
    }
    // The edit path itself rewrites the label; no second call needed.
    scene.update_entity(moved);
    let after = label(&scene);
    assert_eq!(after, "(d1=100)");
}

#[test]
fn glyph_placement_points_away_from_its_geometry() {
    let mut document = document::Document::new();
    let mut line = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    );
    line.common.handle = h(1);
    document
        .add_entity(document::EntityType::Line(line))
        .unwrap();
    let mut circle = document::entities::Circle::from_center_radius(Vector3::ZERO, 5.0);
    circle.common.handle = h(2);
    document
        .add_entity(document::EntityType::Circle(circle))
        .unwrap();
    let mut polyline = document::entities::LwPolyline::from_points(vec![
        document::types::Vector2::new(0.0, 0.0),
        document::types::Vector2::new(10.0, 0.0),
    ]);
    polyline.common.handle = h(3);
    document
        .add_entity(document::EntityType::LwPolyline(polyline))
        .unwrap();

    let constraint = |reference| ParametricConstraint {
        id: 0,
        kind: ConstraintKind::Fixed,
        refs: vec![reference],
        driving_param: None,
        enabled: true,
        native_origin: None,
        rigid_points: Vec::new(),
        distance_direction_type: 0,
        distance_direction: None,
        axis_direction: None,
        angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
    };
    let (anchor, direction) =
        glyph_placement(&document, &constraint(ParametricRef::whole(h(1)))).unwrap();
    assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
    assert_eq!(direction, Vector3::new(0.0, 10.0, 0.0));
    let (anchor, direction) =
        glyph_placement(&document, &constraint(ParametricRef::point(h(1), 0))).unwrap();
    assert_eq!(anchor, Vector3::ZERO);
    assert_eq!(direction, Vector3::new(-5.0, 0.0, 0.0));
    let (anchor, direction) =
        glyph_placement(&document, &constraint(ParametricRef::center(h(2)))).unwrap();
    assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
    assert_eq!(direction, Vector3::new(5.0, 0.0, 0.0));
    let (anchor, direction) =
        glyph_placement(&document, &constraint(ParametricRef::segment(h(3), 0))).unwrap();
    assert_eq!(anchor, Vector3::new(5.0, 0.0, 0.0));
    assert_eq!(direction, Vector3::new(0.0, 10.0, 0.0));

    let mut tangent_line = document::entities::Line::from_points(
        Vector3::new(-10.0, 5.0, 0.0),
        Vector3::new(10.0, 5.0, 0.0),
    );
    tangent_line.common.handle = h(4);
    document
        .add_entity(document::EntityType::Line(tangent_line))
        .unwrap();
    let relation = |id, kind, refs| ParametricConstraint {
        id,
        kind,
        refs,
        driving_param: None,
        enabled: true,
        native_origin: None,
        rigid_points: Vec::new(),
        distance_direction_type: 0,
        distance_direction: None,
        axis_direction: None,
        angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
    };
    let tangent = relation(
        1,
        ConstraintKind::Tangent,
        vec![ParametricRef::whole(h(4)), ParametricRef::whole(h(2))],
    );
    assert_eq!(
        glyph_placement(&document, &tangent).unwrap().0,
        Vector3::new(0.0, 5.0, 0.0)
    );

    let mut rectangle = document::entities::LwPolyline::from_points(vec![
        document::types::Vector2::new(0.0, 0.0),
        document::types::Vector2::new(4.0, 0.0),
        document::types::Vector2::new(4.0, 2.0),
        document::types::Vector2::new(0.0, 2.0),
    ]);
    rectangle.common.handle = h(5);
    rectangle.is_closed = true;
    document
        .add_entity(document::EntityType::LwPolyline(rectangle))
        .unwrap();
    let parallel = glyph_placements(
        &document,
        &relation(
            2,
            ConstraintKind::Parallel,
            vec![
                ParametricRef::segment(h(5), 0),
                ParametricRef::segment(h(5), 2),
            ],
        ),
    );
    assert_eq!(parallel.len(), 2);
    assert_eq!(parallel[0].0, Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(parallel[1].0, Vector3::new(2.0, 2.0, 0.0));
    let perpendicular = relation(
        3,
        ConstraintKind::Perpendicular,
        vec![
            ParametricRef::segment(h(5), 3),
            ParametricRef::segment(h(5), 2),
        ],
    );
    assert_eq!(
        glyph_placement(&document, &perpendicular).unwrap().0,
        Vector3::new(0.0, 2.0, 0.0)
    );
}

#[test]
fn polyline_constraint_hover_builds_only_the_referenced_segment() {
    let mut scene = super::super::Scene::new();
    let handle = scene.add_entity(document::EntityType::LwPolyline(
        document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(4.0, 0.0),
            document::types::Vector2::new(4.0, 2.0),
        ]),
    ));

    scene.set_constraint_hover_highlights(&[ParametricRef::segment(handle, 1)]);

    assert!(scene.highlights.constraint_hover_highlights.is_empty());
    assert_eq!(scene.highlights.constraint_hover_wires.len(), 1);
    let wire = &scene.highlights.constraint_hover_wires[0];
    let points: Vec<_> = wire
        .points
        .iter()
        .zip(wire.points_low.iter())
        .map(|(high, low)| {
            [
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ]
        })
        .collect();
    assert_eq!(points, vec![[4.0, 0.0, 0.0], [4.0, 2.0, 0.0]]);
}

#[test]
fn add_assigns_increasing_ids_and_get_finds_them() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let a = set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(1))],
        None,
    );
    let b = set.add(
        ConstraintKind::Distance,
        vec![ParametricRef::whole(h(1))],
        Some(DrivingValue::Literal(25.0)),
    );
    assert_ne!(a, b);
    assert_eq!(set.get(a).unwrap().kind, ConstraintKind::Horizontal);
    assert_eq!(
        set.get(b).unwrap().driving_param,
        Some(DrivingValue::Literal(25.0))
    );
}

#[test]
fn remove_drops_only_the_matching_id() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let a = set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(1))],
        None,
    );
    let b = set.add(
        ConstraintKind::Vertical,
        vec![ParametricRef::whole(h(2))],
        None,
    );
    assert!(set.remove(a));
    assert!(
        !set.remove(a),
        "removing twice should report nothing removed the second time"
    );
    assert!(set.get(a).is_none());
    assert!(set.get(b).is_some());
}

#[test]
fn constraints_touching_finds_entity_regardless_of_marker() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
        None,
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(3))],
        None,
    );

    let touching_1: Vec<_> = set.constraints_touching(h(1)).collect();
    assert_eq!(touching_1.len(), 1);
    let touching_3: Vec<_> = set.constraints_touching(h(3)).collect();
    assert_eq!(touching_3.len(), 1);
    assert_eq!(set.constraints_touching(h(99)).count(), 0);
}

#[test]
fn constraints_touching_skips_disabled() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let id = set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(1))],
        None,
    );
    set.constraints
        .iter_mut()
        .find(|c| c.id == id)
        .unwrap()
        .enabled = false;
    assert_eq!(set.constraints_touching(h(1)).count(), 0);
}

#[test]
fn constraints_referencing_counts_disabled_and_each_constraint_once() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let id = set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::whole(h(1)), ParametricRef::whole(h(1))],
        None,
    );
    set.constraints
        .iter_mut()
        .find(|c| c.id == id)
        .unwrap()
        .enabled = false;
    // One constraint may name an entity on both sides of a third ref.
    set.add(
        ConstraintKind::DistanceDirected,
        vec![
            ParametricRef::whole(h(1)),
            ParametricRef::whole(h(2)),
            ParametricRef::whole(h(1)),
        ],
        None,
    );
    let kinds: Vec<_> = set
        .constraints_referencing(h(1))
        .map(|constraint| constraint.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![ConstraintKind::Coincident, ConstraintKind::DistanceDirected]
    );
    assert_eq!(set.constraints_touching(h(1)).count(), 1);
}

#[test]
fn cloned_set_rebuilds_touch_index_after_refs_rewrite() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
        None,
    );
    // Populate the reverse index on the original.
    assert_eq!(set.constraints_touching(h(2)).count(), 1);

    // Save Block As (app/block_editor.rs) clones live sets, rewrites
    // refs[].entity in place (constraint count unchanged), then installs
    // the clone as the live set.
    let mut clone = set.clone();
    for constraint in &mut clone.constraints {
        for reference in &mut constraint.refs {
            if reference.entity == h(2) {
                reference.entity = h(9);
            }
        }
    }

    assert_eq!(clone.constraints_touching(h(9)).count(), 1);
    assert_eq!(
        clone.constraints_touching(h(2)).count(),
        0,
        "the clone must not answer for the pre-rewrite handle"
    );
    // The original's index is untouched by the clone's rewrite.
    assert_eq!(set.constraints_touching(h(2)).count(), 1);
    assert_eq!(set.constraints_touching(h(9)).count(), 0);
}

#[test]
fn connected_handles_cache_misses_on_enabled_swap_of_equal_count() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let a = set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 0)],
        None,
    );
    let b = set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(3), 0), ParametricRef::point(h(4), 0)],
        None,
    );
    set.constraints
        .iter_mut()
        .find(|c| c.id == b)
        .unwrap()
        .enabled = false;

    assert_eq!(
        set.connected_handles(&[h(1)], true),
        vec![h(1), h(2)],
        "baseline: only constraint A reaches from the seed"
    );

    // Properties-panel toggles between drags: disable A, enable B — same
    // enabled count, different reachable component. The memo must miss.
    set.constraints
        .iter_mut()
        .find(|c| c.id == a)
        .unwrap()
        .enabled = false;
    set.constraints
        .iter_mut()
        .find(|c| c.id == b)
        .unwrap()
        .enabled = true;

    assert_eq!(
        set.connected_handles(&[h(1)], true),
        vec![h(1)],
        "equal-count enable swap must recompute, not serve the stale component"
    );
}

#[test]
fn remove_all_touching_drops_every_constraint_referencing_the_entity() {
    let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
    let coincident = set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 1)],
        None,
    );
    let horizontal_other = set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(3))],
        None,
    );

    let removed = set.remove_all_touching(h(1));
    assert_eq!(removed, vec![coincident]);
    assert!(set.get(coincident).is_none());
    assert!(
        set.get(horizontal_other).is_some(),
        "unrelated entity's constraint must survive"
    );
}

#[test]
fn glyph_hit_test_entries_matches_precomputed_boxes() {
    let mut scene = super::super::Scene::new();
    let scope = ParametricScope::ModelSpace;
    let line = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(-1.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        ),
    ));
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let id = scene.parametric_constraint_set_mut(scope).add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line)],
        None,
    );
    scene.note_parametric_constraint_applied(scope, id, 3);
    let vp = (800.0_f32, 600.0_f32);
    let entries = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(!entries.is_empty(), "fixture must yield glyphs");
    // A click at the centre of the precomputed box must hit that entry,
    // using the cached layout only (no offset recompute).
    let centre = iced::Point::new(
        entries[0].top_left.x + entries[0].size.width * 0.5,
        entries[0].top_left.y + entries[0].size.height * 0.5,
    );
    assert_eq!(super::glyph_hit_test_entries(&entries, centre), Some(0));
    // Far away from every box must miss.
    assert_eq!(
        super::glyph_hit_test_entries(&entries, iced::Point::new(-5000.0, -5000.0)),
        None
    );
    // `constraint_glyph_hit` must agree with the cached entries (it reuses
    // the cache rather than recomputing placements).
    assert_eq!(
        scene.constraint_glyph_hit(scope, vp, true, 3, 4095, centre),
        Some(entries[0].id)
    );
}

#[test]
fn cached_glyph_placements_hit_returns_same_arc() {
    let mut scene = super::super::Scene::new();
    let scope = ParametricScope::ModelSpace;
    let line = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(-1.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        ),
    ));
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let id = scene.parametric_constraint_set_mut(scope).add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line)],
        None,
    );
    scene.note_parametric_constraint_applied(scope, id, 3);
    let vp = (800.0_f32, 600.0_f32);
    let first = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    let second = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        !first.is_empty(),
        "fixture must yield at least one glyph placement"
    );
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "identical key inputs must return the same cached Arc"
    );
}

#[test]
fn cached_glyph_placements_invalidated_by_metadata_edit() {
    let mut scene = super::super::Scene::new();
    let scope = ParametricScope::ModelSpace;
    let line = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(-1.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        ),
    ));
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let id = scene.parametric_constraint_set_mut(scope).add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line)],
        None,
    );
    scene.note_parametric_constraint_applied(scope, id, 3);
    let vp = (800.0_f32, 600.0_f32);
    let before = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        !before.is_empty(),
        "fixture must yield at least one glyph placement"
    );
    // NOTE: no production set_enabled/toggle_enabled method exists (grep:
    // `enabled` is only written in `add()`, DWG import, and tests), so the
    // metadata edit goes through the REAL production Scene-level toggle
    // used by draw/update paths — hiding the geometric constraint — which
    // Task 2 must wire to an epoch bump. Not a direct field write.
    scene.set_parametric_constraint_visibility(scope, None, false, false);
    let after = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        !std::sync::Arc::ptr_eq(&before, &after),
        "metadata edit must invalidate the cache (new Arc)"
    );
    assert!(
        after.is_empty(),
        "output must reflect the edit: hidden constraint yields no glyphs"
    );
    // A selection change must also miss when `display_mode & 2 != 0`
    // (sel_sig is part of the key): restore, warm, then reselect.
    scene.set_parametric_constraint_visibility(scope, None, false, true);
    let restored = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        !restored.is_empty(),
        "restored constraint must yield glyphs again"
    );
    let reselected_warm = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        std::sync::Arc::ptr_eq(&restored, &reselected_warm),
        "identical key inputs must return the same cached Arc"
    );
    scene.session.selection_set.selected.insert(line);
    let reselected = scene.cached_glyph_placements(scope, vp, true, 3, 4095);
    assert!(
        !std::sync::Arc::ptr_eq(&reselected_warm, &reselected),
        "selection change must invalidate the cache (new Arc)"
    );
}

#[test]
/// The center grip drives the center; the start, end and midpoint grips
/// reshape the arc, so they drive the whole curve and a paired Equal or
/// Symmetric follows the new radius and sweep.
fn arc_grips_drive_center_or_the_whole_arc() {
    let handle = h(8);
    let arc = document::EntityType::Arc(document::entities::Arc::from_coords(
        0.0,
        0.0,
        0.0,
        5.0,
        0.0,
        std::f64::consts::PI,
    ));

    assert_eq!(
        grip_solve_anchor_refs(&arc, handle, 0),
        vec![ParametricRef::center(handle)]
    );
    for grip in 1..=3 {
        assert_eq!(
            grip_solve_anchor_refs(&arc, handle, grip),
            vec![ParametricRef::whole(handle)],
            "grip {grip}"
        );
    }
    assert_eq!(grip_solve_anchor_refs(&arc, handle, 4), Vec::new());
}

#[test]
fn parameter_usage_finds_every_constraint_driven_by_the_named_parameter() {
    let mut scene = super::super::Scene::new();
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
            Some(DrivingValue::Named("gap".to_string())),
        );
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Radius,
            vec![ParametricRef::whole(h(2))],
            Some(DrivingValue::Named("gap".to_string())),
        );
    // Unrelated: a literal-driven constraint and one driven by a
    // different name must not show up.
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Radius,
            vec![ParametricRef::whole(h(3))],
            Some(DrivingValue::Literal(5.0)),
        );
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(h(4), 0), ParametricRef::point(h(4), 1)],
            Some(DrivingValue::Named("other".to_string())),
        );

    let usage = scene.parameter_usage("gap");
    assert_eq!(
        usage.len(),
        2,
        "exactly the two constraints driven by 'gap', got {usage:?}"
    );
    assert!(usage
        .iter()
        .any(|u| u.kind == ConstraintKind::Distance && u.entities == vec![h(1)]));
    assert!(usage
        .iter()
        .any(|u| u.kind == ConstraintKind::Radius && u.entities == vec![h(2)]));

    assert_eq!(scene.parameter_usage("nonexistent").len(), 0);
}

#[test]
fn parameter_usage_searches_every_scope_not_just_model_space() {
    let mut scene = super::super::Scene::new();
    let block = h(99);
    scene
        .parametric_constraint_set_mut(ParametricScope::Block(block))
        .add(
            ConstraintKind::Radius,
            vec![ParametricRef::whole(h(1))],
            Some(DrivingValue::Named("r".to_string())),
        );
    let usage = scene.parameter_usage("r");
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].scope, ParametricScope::Block(block));
}

#[test]
fn parameter_usage_deduplicates_an_entity_referenced_by_two_markers() {
    let mut scene = super::super::Scene::new();
    // A Distance constraint whose two points are both on the same
    // entity (e.g. a line's own start and end) must list that entity
    // once, not twice.
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(1), 1)],
            Some(DrivingValue::Named("len".to_string())),
        );
    let usage = scene.parameter_usage("len");
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].entities, vec![h(1)]);
}

#[test]
fn automatic_inference_maps_relations_and_skips_existing_constraints() {
    let mut scene = super::super::Scene::new();
    let first = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 0.0, 0.0),
        ),
    ));
    let second = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(5.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ),
    ));
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(first)],
            None,
        );

    let inferred = scene.inferred_parametric_constraints(
        ParametricScope::ModelSpace,
        &[first, second],
        &crate::scene::auto_constrain::AutoConstrainSettings::default(),
    );

    assert!(!inferred.iter().any(|(kind, refs)| {
        *kind == ConstraintKind::Horizontal && *refs == [ParametricRef::whole(first)]
    }));
    assert!(inferred.iter().any(|(kind, refs)| {
        *kind == ConstraintKind::Horizontal && *refs == [ParametricRef::whole(second)]
    }));
    assert!(inferred
        .iter()
        .any(|(kind, _)| *kind == ConstraintKind::Coincident));
    assert!(!inferred
        .iter()
        .any(|(kind, _)| *kind == ConstraintKind::Colinear));
}

#[test]
fn visibility_toggles_geometric_and_dimensional_independently() {
    let mut scene = super::super::Scene::new();
    let line = scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 0.0, 0.0),
        ),
    ));
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    let geometric = set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(line)],
        None,
    );
    let dimensional = set.add(
        ConstraintKind::Distance,
        vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
        Some(DrivingValue::Literal(5.0)),
    );

    assert_eq!(
        scene.set_parametric_constraint_visibility(
            ParametricScope::ModelSpace,
            None,
            false,
            false,
        ),
        1
    );
    assert!(!scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, geometric));
    assert!(scene.is_parametric_constraint_visible(ParametricScope::ModelSpace, dimensional));
}

#[test]
fn constraint_display_distinguishes_loaded_created_and_explicit_visibility() {
    let mut scene = super::super::Scene::new();
    let scope = ParametricScope::ModelSpace;
    let id = scene.parametric_constraint_set_mut(scope).add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(1))],
        None,
    );
    assert!(!scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        false,
        3,
        4095
    ));
    assert!(scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        true,
        2,
        4095
    ));
    assert!(!scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        true,
        1,
        4095
    ));
    scene.note_parametric_constraint_applied(scope, id, 1);
    assert!(scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        false,
        0,
        4095
    ));
    scene.set_parametric_constraint_visibility(scope, None, false, false);
    assert!(!scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        true,
        3,
        4095
    ));
    scene.set_parametric_constraint_visibility(scope, None, false, true);
    assert!(scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        false,
        0,
        4095
    ));
    scene.note_parametric_constraint_applied(scope, id, 0);
    assert!(!scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        false,
        3,
        4095
    ));
    assert!(scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        true,
        2,
        4095
    ));
}

#[test]
fn hidden_constraint_stays_hidden_when_related_entity_is_selected() {
    let mut scene = super::super::Scene::new();
    let scope = ParametricScope::ModelSpace;
    let id = scene.parametric_constraint_set_mut(scope).add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(h(1))],
        None,
    );
    scene.parametrics.hidden_parametric_constraints.insert((scope, id));

    assert!(!scene.should_display_parametric_constraint(
        scope,
        id,
        ConstraintKind::Horizontal,
        true,
        2,
        4095
    ));
}

#[test]
fn hover_geometry_keeps_a_bulged_polyline_segment_curved() {
    let mut document = document::Document::new();
    let mut polyline = document::entities::LwPolyline::new();
    polyline.common.handle = h(1);
    polyline.vertices = vec![
        document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
        document::entities::LwVertex::from_coords(10.0, 0.0),
    ];
    document
        .add_entity(document::EntityType::LwPolyline(polyline))
        .unwrap();

    assert!(matches!(
        constraint_reference_curve_xy(&document, ParametricRef::segment(h(1), 0)),
        Some(ocs_geom::geom2d::Curve::Arc(_))
    ));
}

#[test]
fn curve_pick_uses_the_bulged_segment_instead_of_its_chord() {
    let mut scene = super::super::Scene::new();
    let mut polyline = document::entities::LwPolyline::new();
    polyline.vertices = vec![
        document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
        document::entities::LwVertex::from_coords(10.0, 0.0),
        document::entities::LwVertex::from_coords(0.0, -4.0),
    ];
    let handle = scene.add_entity(document::EntityType::LwPolyline(polyline));

    assert_eq!(
        parametric_curve_ref_for_pick(
            &scene.session.document,
            ParametricScope::ModelSpace,
            handle,
            Vector3::new(5.0, -5.0, 0.0),
        ),
        Some(ParametricRef::segment(handle, 0))
    );
}

#[test]
fn move_expansion_follows_only_coincident_relations() {
    let mut scene = super::super::Scene::new();
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Coincident,
        vec![ParametricRef::point(h(1), 0), ParametricRef::point(h(2), 0)],
        None,
    );
    set.add(
        ConstraintKind::PointOnCurve,
        vec![ParametricRef::point(h(2), 0), ParametricRef::whole(h(3))],
        None,
    );
    set.add(
        ConstraintKind::Parallel,
        vec![ParametricRef::whole(h(3)), ParametricRef::whole(h(4))],
        None,
    );

    assert_eq!(
        scene.parametric_connected_handles(ParametricScope::ModelSpace, &[h(1)], false),
        vec![h(1), h(2), h(3)]
    );
}

#[test]
fn duplicating_an_axis_constraint_keeps_its_direction() {
    let mut scene = super::super::Scene::new();
    let line = |y| {
        document::EntityType::Line(document::entities::Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(4.0, y + 1.0, 0.0),
        ))
    };
    let source = scene.add_entity(line(0.0));
    let copied = scene.add_entity(line(10.0));
    let direction = Vector3::new(3.0, 4.0, 0.0);
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add_axis_constraint(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(source)],
            direction,
        );
    let mut handle_map = rustc_hash::FxHashMap::default();
    handle_map.insert(source, copied);

    scene.duplicate_parametric_constraints_for(&handle_map);

    let constraints = &scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .unwrap()
        .constraints;
    assert_eq!(constraints.len(), 2);
    assert_eq!(constraints[1].refs, vec![ParametricRef::whole(copied)]);
    assert_eq!(constraints[1].axis_direction, Some(direction.normalize()));
}
