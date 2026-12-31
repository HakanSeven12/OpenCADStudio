use super::*;

fn h(v: u64) -> Handle {
    Handle::new(v)
}

// Collect replay output into a handle->kind map for order-independent asserts.
fn as_map(v: Option<Vec<(Handle, ChangeKind)>>) -> Option<HashMap<Handle, ChangeKind>> {
    v.map(|list| list.into_iter().collect())
}

#[test]
fn replay_reports_changes_since_a_synced_epoch() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(10), ChangeKind::Added)]);
    let e1 = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(11), ChangeKind::Modified)]);

    // From e0 we see both; from e1 only the second.
    let all = as_map(s.replay_since(e0)).unwrap();
    assert_eq!(all.get(&h(10)), Some(&ChangeKind::Added));
    assert_eq!(all.get(&h(11)), Some(&ChangeKind::Modified));
    let since_e1 = as_map(s.replay_since(e1)).unwrap();
    assert_eq!(since_e1.len(), 1);
    assert_eq!(since_e1.get(&h(11)), Some(&ChangeKind::Modified));
}

#[test]
fn added_then_removed_cancels() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(20), ChangeKind::Added)]);
    s.bump_entities(&[(h(20), ChangeKind::Removed)]);
    let m = as_map(s.replay_since(e0)).unwrap();
    assert!(
        !m.contains_key(&h(20)),
        "add+remove in one window must cancel"
    );
}

#[test]
fn modified_then_removed_is_removed() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(21), ChangeKind::Modified)]);
    s.bump_entities(&[(h(21), ChangeKind::Removed)]);
    assert_eq!(
        as_map(s.replay_since(e0)).unwrap().get(&h(21)),
        Some(&ChangeKind::Removed)
    );
}

#[test]
fn full_bump_forces_rebuild() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(30), ChangeKind::Added)]);
    s.bump_geometry(); // full delta
    assert!(s.replay_since(e0).is_none(), "a spanned full delta ⇒ None");
}

#[test]
fn insert_add_and_update_publish_targeted_deltas() {
    use document::entities::Insert;
    use document::types::Vector3;

    let mut s = Scene::new();
    let before_add = s.epochs.geometry_epoch;
    let handle = s.add_entity(EntityType::Insert(Box::new(Insert::new(
        "EXISTING_BLOCK",
        Vector3::new(0.0, 0.0, 0.0),
    ))));
    assert_eq!(
        as_map(s.replay_since(before_add)).unwrap().get(&handle),
        Some(&ChangeKind::Added),
        "adding an INSERT must not force a whole-drawing rebuild"
    );

    let before_update = s.epochs.geometry_epoch;
    let mut edited = s.session.document.get_entity(handle).cloned().unwrap();
    if let EntityType::Insert(insert) = &mut edited {
        insert.insert_point.x = 25.0;
    }
    assert!(s.update_entity(edited));
    assert_eq!(
        as_map(s.replay_since(before_update)).unwrap().get(&handle),
        Some(&ChangeKind::Modified),
        "retargeting or moving an INSERT changes only its render handle"
    );
}

#[test]
fn dependency_categories_invalidate_only_affected_render_handles() {
    use document::entities::{Line, MText, Point, Text};
    use document::types::Vector3;

    let mut s = Scene::new();
    let line = s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let point = s.add_entity(EntityType::Point(Point::new()));
    let text = s.add_entity(EntityType::Text(Box::new(Text::with_value(
        "plain",
        Vector3::new(0.0, 2.0, 0.0),
    ))));
    let mut annotative = MText::new();
    annotative.value = "annotative".to_string();
    annotative.is_annotative = true;
    let annotative = s.add_entity(EntityType::MText(Box::new(annotative)));

    let before_points = s.epochs.geometry_epoch;
    s.invalidate_point_dependencies();
    let points = as_map(s.replay_since(before_points)).unwrap();
    assert_eq!(points.len(), 1);
    assert_eq!(points.get(&point), Some(&ChangeKind::Modified));

    let before_text = s.epochs.geometry_epoch;
    s.invalidate_text_geometry_dependencies();
    let texts = as_map(s.replay_since(before_text)).unwrap();
    assert_eq!(texts.get(&text), Some(&ChangeKind::Modified));
    assert_eq!(texts.get(&annotative), Some(&ChangeKind::Modified));
    assert!(!texts.contains_key(&line));
    assert!(!texts.contains_key(&point));

    let before_annotation = s.epochs.geometry_epoch;
    s.invalidate_annotation_dependencies();
    let annotation = as_map(s.replay_since(before_annotation)).unwrap();
    assert_eq!(annotation.len(), 1);
    assert_eq!(annotation.get(&annotative), Some(&ChangeKind::Modified));
}

#[test]
fn object_visibility_uses_entity_deltas() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut s = Scene::new();
    let hidden = s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let untouched = s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 1.0, 0.0),
        Vector3::new(1.0, 1.0, 0.0),
    )));

    s.session.selection_set.selected.insert(hidden);
    let before_hide = s.epochs.geometry_epoch;
    s.hide_selected();
    let hide = as_map(s.replay_since(before_hide)).unwrap();
    assert_eq!(hide.len(), 1);
    assert_eq!(hide.get(&hidden), Some(&ChangeKind::Modified));
    assert!(!hide.contains_key(&untouched));

    let before_show = s.epochs.geometry_epoch;
    s.end_isolation();
    let show = as_map(s.replay_since(before_show)).unwrap();
    assert_eq!(show.len(), 1);
    assert_eq!(show.get(&hidden), Some(&ChangeKind::Modified));
}

#[test]
fn ring_overflow_forces_rebuild() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    for i in 0..(GEOMETRY_JOURNAL_CAP as u64 + 5) {
        s.bump_entities(&[(h(1000 + i), ChangeKind::Added)]);
    }
    assert!(
        s.replay_since(e0).is_none(),
        "a consumer older than the ring floor ⇒ None"
    );
    // A recent consumer is still replayable.
    let recent = s.epochs.geometry_epoch;
    s.bump_entities(&[(h(9999), ChangeKind::Added)]);
    assert!(s.replay_since(recent).is_some());
}

// Differential oracle: the incrementally-patched entity index must always
// equal a from-scratch rebuild after any add / move / erase.
/// A line has tangent geometry but does not feed the analytical uploads.
#[test]
fn the_partition_membership_test_separates_lines_from_curves() {
    use crate::scene::pipeline::wire_arena::feeds_analytical_uploads;
    use document::entities::{Circle, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let feeds = |scene: &Scene, handle: Handle| {
        let entity = scene.session.document.get_entity(handle).unwrap().clone();
        scene
            .tessellate_one(&entity)
            .iter()
            .any(feeds_analytical_uploads)
    };

    let line = scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 5.0, 0.0),
    )));
    assert!(
        !feeds(&scene, line),
        "a drawn line must not force the partition walk",
    );

    let mut circle = Circle::new();
    circle.radius = 4.0;
    let circle = scene.add_entity(EntityType::Circle(circle));
    assert!(
        feeds(&scene, circle),
        "a drawn circle feeds the analytical uploads and must force the walk",
    );
}

/// Incremental additions preserve existing depths; full rebuilds invalidate them.
#[test]
fn adding_an_entity_leaves_existing_draw_depths_alone() {
    use document::entities::Line;
    use document::types::Vector3;

    fn add(scene: &mut Scene, x: f64) -> Handle {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x + 1.0, 0.0, 0.0),
        )))
    }
    let mut scene = Scene::new();
    let first = add(&mut scene, 0.0);
    let second = add(&mut scene, 1.0);
    let before = scene.draw_depth_map();
    let generation = scene.draw_depth_generation();

    add(&mut scene, 2.0);
    let after = scene.draw_depth_map();
    assert_eq!(
        scene.draw_depth_generation(),
        generation,
        "an incremental add must not invalidate baked depths",
    );
    for handle in [first, second] {
        assert_eq!(
            after.get(&handle.value()),
            before.get(&handle.value()),
            "an existing entity's depth must not move when another is added",
        );
    }

    // A rebuild from scratch spreads the labels again, so the depths move and
    // it has to say so.
    scene.caches.draw_depth_cache.borrow_mut().take();
    let rebuilt = scene.draw_depth_map();
    assert_ne!(*rebuilt, *after);
    assert_ne!(
        scene.draw_depth_generation(),
        generation,
        "a full rebuild that moves depths must invalidate anything holding a baked one",
    );

    // Another one over the same objects hands out the same depths: nothing
    // holding them has to rebuild.
    let generation = scene.draw_depth_generation();
    scene.caches.draw_depth_cache.borrow_mut().take();
    assert_eq!(*scene.draw_depth_map(), *rebuilt);
    assert_eq!(
        scene.draw_depth_generation(),
        generation,
        "a full rebuild giving the same depths must not invalidate baked ones",
    );
}

/// A batch of additions (a paste, a plugin's import) goes to the end of the
/// draw order one after another, like single additions, and moves no depth.
#[test]
fn a_batch_of_additions_leaves_existing_draw_depths_alone() {
    use document::entities::Line;
    use document::types::Vector3;

    let lines = |count: i32| -> Vec<EntityType> {
        (0..count)
            .map(|x| {
                let x = f64::from(x);
                EntityType::Line(Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x, 1.0, 0.0)))
            })
            .collect()
    };
    for count in [300, 500, 1_000] {
        let mut scene = Scene::new();
        scene.add_entities(lines(4));
        scene.bump_geometry_no_blocks();
        scene.draw_depth_map();
        let generation = scene.draw_depth_generation();

        let added = scene.add_entities(lines(count));
        let depths = scene.draw_depth_map();
        assert_eq!(scene.draw_depth_generation(), generation, "{count} additions spread the order again");
        let depth = |handle: Handle| depths.get(&handle.value()).unwrap()[0];
        assert!(added.windows(2).all(|pair| depth(pair[0]) < depth(pair[1])));
    }
}

/// The objects of a block defined in the session draw in their order within
/// each reference: their depths stay apart in the narrow band of depths a
/// reference has among the objects of the drawing.
#[test]
fn the_objects_of_a_new_block_keep_depths_apart_in_its_references() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut scene = Scene::new();
    // The more the drawing holds, the narrower the band of a reference.
    for x in 0..20_000 {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(f64::from(x), 5.0, 0.0),
            Vector3::new(f64::from(x), 6.0, 0.0),
        )));
    }
    scene.draw_depth_map();
    let lines: Vec<Handle> = (0..12)
        .map(|x| {
            let handle = scene.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(f64::from(x), 0.0, 0.0),
                Vector3::new(f64::from(x), 1.0, 0.0),
            )));
            scene.draw_depth_map();
            handle
        })
        .collect();
    let same = document::types::Transform::identity();
    let reference = scene.create_block_from_entities(&lines[..8], "NEW", &same, &same).unwrap();

    let depths = scene.draw_depth_map();
    let [base, half] = depths[&reference.value()];
    let placed: Vec<f32> = scene
        .session
        .document
        .entities_in_block("NEW")
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .map(|entity| base + depths[&entity.common().handle.value()][0] * half)
        .collect();
    assert_eq!(placed.len(), 8);
    assert!(placed.windows(2).all(|pair| pair[0] < pair[1]), "{placed:?}");
    // The drawing's own objects were not moved for it.
    assert!(depths[&lines[11].value()][0] < base);
}

/// Additions that find no room left at the end of the draw order spread every
/// depth again. The gathered fills, masks and pictures follow, or a picture
/// put under a line covers it from then on.
#[test]
fn fills_masks_and_pictures_follow_a_respread_draw_order() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Line, PolylineEdge, RasterImage, Wipeout};
    use document::types::{Vector2, Vector3};

    let line = |x: f64| {
        EntityType::Line(Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x, 1.0, 0.0)))
    };
    let corners: Vec<Vector2> = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
        .into_iter()
        .map(|p| Vector2::new(p[0], p[1]))
        .collect();
    let folder = std::env::temp_dir().join(format!("ocs-draw-order-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("picture.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 40, 40, 255])).save(&file).unwrap();

    let mut scene = Scene::new();
    let picture = scene.add_entity(EntityType::RasterImage(Box::new(RasterImage::with_size(
        file.to_str().unwrap(),
        Vector3::ZERO,
        16.0,
        16.0,
        10.0,
        10.0,
    ))));
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners.clone(), true)));
    hatch.paths.push(path);
    let fill = scene.add_entity(EntityType::Hatch(Box::new(hatch)));
    let mask = scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(&corners, 0.5))));
    let own_line = scene.add_entity(line(0.0));
    // As DRAWORDER leaves it: a few objects spread over the whole range.
    scene.bump_geometry_no_blocks();

    let drawn = |scene: &Scene| {
        let (pictures, fills, masks) =
            (scene.images_arc(), scene.hatch_models_arc(), scene.wipeout_models_arc());
        assert_eq!((pictures.len(), fills.len(), masks.len()), (1, 1, 1));
        [pictures[0].draw_depth, fills[0].draw_depth, masks[0].draw_depth]
    };
    drawn(&scene);
    let generation = scene.draw_depth_generation();
    scene.add_entities((0..3_000).map(|x| line(f64::from(x))).collect());
    let after = drawn(&scene);
    let _ = std::fs::remove_dir_all(&folder);

    let depths = scene.draw_depth_map();
    let depth = |handle: Handle| depths.get(&handle.value()).unwrap()[0];
    assert_ne!(scene.draw_depth_generation(), generation, "the additions must spread the order again");
    assert_eq!(after, [picture, fill, mask].map(depth), "a gathered list keeps an old depth");
    assert!(after.iter().all(|&held| held < depth(own_line)), "a picture, fill or mask covers the line over it");
}

/// A model-space entity keeps no owner entry in the draw-depth cache (#4429),
/// and an erased one still gets its own depth back on Undo, found from its
/// tombstone in model space's order.
#[test]
fn an_erased_model_entity_gets_its_depth_back_without_an_owner_entry() {
    use document::entities::Line;
    use document::types::Vector3;

    fn add(scene: &mut Scene, x: f64) -> Handle {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x + 1.0, 0.0, 0.0),
        )))
    }
    let mut scene = Scene::new();
    let handles = [add(&mut scene, 0.0), add(&mut scene, 1.0), add(&mut scene, 2.0)];
    scene.caches.draw_depth_cache.borrow_mut().take();
    let before = scene.draw_depth_map();
    assert!(
        scene.caches.draw_depth_cache.borrow().as_ref().unwrap().owners.is_empty(),
        "model-space entities at their own key need no owner entry",
    );

    let middle = handles[1];
    let image = scene.session.document.get_entity_arc(middle).unwrap();
    scene.erase_entities(&[middle]);
    assert_eq!(scene.draw_depth_map().get(&middle.value()), None);

    let restored = scene.apply_entity_delta(&[(middle, Some(image), None)], true);
    for &(handle, _) in &restored {
        scene.reseed_derived_caches(handle);
    }
    scene.bump_entities(&restored);
    let after = scene.draw_depth_map();
    assert_eq!(*after, *before, "Undo must restore the erased entity's own depth");
    assert!(scene.caches.draw_depth_cache.borrow().as_ref().unwrap().owners.is_empty());
}

/// A drawing laid out on a sheet holds nearly all of its entities there: the
/// sheet's entities keep no owner entry then, and the few in model space do
/// (#4429). An erased sheet entity still gets its own depth back on Undo.
#[test]
fn a_sheet_holding_most_entities_keeps_no_owner_entries_for_them() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(x: f64) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x + 1.0, 0.0, 0.0),
        ))
    }
    let mut scene = Scene::new();
    let model = scene.add_entity(line(-1.0));
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let sheet = [0.0, 1.0, 2.0].map(|x| scene.add_entity(line(x)));
    let layout = scene.current_layout_block_handle();
    assert_ne!(layout, scene.model_space_block_handle());
    for handle in sheet {
        let owner = scene.session.document.get_entity(handle).unwrap().common().owner_handle;
        assert_eq!(owner, layout, "the line is on the sheet");
    }

    scene.caches.draw_depth_cache.borrow_mut().take();
    let before = scene.draw_depth_map();
    {
        let cache = scene.caches.draw_depth_cache.borrow();
        let cache = cache.as_ref().unwrap();
        assert_eq!(cache.home, layout, "the sheet holds the most entities");
        assert_eq!(
            cache.owners.keys().collect::<Vec<_>>(),
            [model.value()],
            "only the model-space line needs an owner entry",
        );
    }

    let middle = sheet[1];
    let image = scene.session.document.get_entity_arc(middle).unwrap();
    scene.erase_entities(&[middle]);
    assert_eq!(scene.draw_depth_map().get(&middle.value()), None);

    let restored = scene.apply_entity_delta(&[(middle, Some(image), None)], true);
    for &(handle, _) in &restored {
        scene.reseed_derived_caches(handle);
    }
    scene.bump_entities(&restored);
    assert_eq!(*scene.draw_depth_map(), *before, "Undo must restore the erased entity's own depth");
    assert_eq!(scene.caches.draw_depth_cache.borrow().as_ref().unwrap().owners.len(), 1);
}

/// An entity the sort table files under another key is drawn in that place and
/// is the only one whose key is kept (#4429). Erased, it gets its own depth
/// back on Undo, and an addition meanwhile still goes to the end.
#[test]
fn a_reordered_entity_is_found_by_the_key_the_sort_table_gave_it() {
    use document::entities::Line;
    use document::objects::{ObjectType, SortEntitiesTable};
    use document::types::Vector3;

    fn add(scene: &mut Scene, x: f64) -> Handle {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x + 1.0, 0.0, 0.0),
        )))
    }
    assert_eq!(std::mem::size_of::<super::draw_depth::DrawDepthEntry>(), 16);

    let mut scene = Scene::new();
    let lines: Vec<Handle> = (0..6).map(|x| add(&mut scene, f64::from(x))).collect();
    // The last line goes right over the second, the first right under the fourth.
    let mut table = SortEntitiesTable::for_block(scene.model_space_block_handle());
    table.add_entry(lines[5], lines[1]);
    table.add_entry(lines[0], lines[3]);
    let handle = scene.session.document.allocate_handle();
    table.handle = handle;
    scene.session.document.objects.insert(handle, ObjectType::SortEntitiesTable(table));
    scene.invalidate_draw_depth();

    let before = scene.draw_depth_map();
    let depth = |handle: Handle| before.get(&handle.value()).unwrap()[0];
    let mut drawn = lines.clone();
    drawn.sort_by(|a, b| depth(*a).total_cmp(&depth(*b)));
    // Two entities at one key go by handle.
    assert_eq!(drawn, [1, 5, 2, 0, 3, 4].map(|at| lines[at]));
    {
        let cache = scene.caches.draw_depth_cache.borrow();
        let cache = cache.as_ref().unwrap();
        assert!(cache.owners.is_empty());
        let mut keys: Vec<_> = cache.keys.iter().map(|(handle, key)| (handle, *key)).collect();
        keys.sort_unstable();
        assert_eq!(keys, [(lines[0].value(), lines[3].value()), (lines[5].value(), lines[1].value())]);
    }

    let generation = scene.draw_depth_generation();
    for moved in [lines[5], lines[0]] {
        let image = scene.session.document.get_entity_arc(moved).unwrap();
        scene.erase_entities(&[moved]);
        assert_eq!(scene.draw_depth_map().get(&moved.value()), None);
        let restored = scene.apply_entity_delta(&[(moved, Some(image), None)], true);
        for &(handle, _) in &restored {
            scene.reseed_derived_caches(handle);
        }
        scene.bump_entities(&restored);
        assert_eq!(*scene.draw_depth_map(), *before, "Undo must restore the entity's own depth");
    }
    let last = add(&mut scene, 9.0);
    let after = scene.draw_depth_map();
    assert!(lines.iter().all(|line| after.get(&line.value()) == before.get(&line.value())));
    assert!(after.get(&last.value()).unwrap()[0] > depth(lines[4]));
    assert_eq!(scene.draw_depth_generation(), generation, "every step was a patch");
}

/// A block defined later with a draw order of its own is drawn in it at once,
/// not in the order of its handles until the next REGEN (#5309).
#[test]
fn a_block_added_with_a_sort_table_is_drawn_in_its_order() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = |x: f64| {
        EntityType::Line(Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 1.0, 0.0, 0.0)))
    };
    let first = scene.add_entity(line(0.0));
    let _ = scene.draw_depth_map();

    scene.define_block_raw_unbumped("ORDERED", Vector3::ZERO, vec![line(0.0), line(1.0), line(2.0)]);
    let block = scene.session.document.block_records.get("ORDERED").unwrap().handle;
    let members = block_authoring::members(&scene.session.document, block);
    // The last member goes under the others.
    let pairs = [(first, members[2]), (members[0], members[0]), (members[1], members[1])];
    block_visibility::follow_draw_order(&mut scene.session.document, Handle::NULL, block, &pairs);
    scene.bump_entities(&members.iter().map(|h| (*h, ChangeKind::Added)).collect::<Vec<_>>());

    let depths = scene.draw_depth_map();
    let depth = |handle: Handle| depths.get(&handle.value()).unwrap()[0];
    assert!(depth(members[2]) < depth(members[0]), "the sort table's order");
    assert!(depth(members[0]) < depth(members[1]));
}

/// An entity that renders itself is held once, as a render and a source
/// handle together, whatever order its two roles arrive in (#4429).
#[test]
fn dependency_targets_hold_a_self_rendering_entity_once() {
    let mut targets = DependencyTargets::default();
    targets.insert_render(h(1));
    targets.insert_source(h(1));
    targets.insert_source(h(2));
    targets.insert_own(h(2));
    targets.insert_own(h(3));
    targets.insert_render(h(3));
    targets.insert_render(h(4));
    targets.insert_source(h(5));
    assert_eq!(targets.own.len(), 3);
    assert_eq!((targets.render_only.len(), targets.source_only.len()), (1, 1));

    let mut renders: Vec<_> = targets.renders().collect();
    renders.sort();
    assert_eq!(renders, [h(1), h(2), h(3), h(4)]);
    let mut sources: Vec<_> = targets.sources().collect();
    sources.sort();
    assert_eq!(sources, [h(1), h(2), h(3), h(5)]);
    assert_eq!(targets.render_count(), 4);
    assert!(targets.renders_contain(&h(4)) && !targets.renders_contain(&h(5)));

    let mut combined = DependencyTargets::default();
    combined.insert_source(h(4));
    combined.insert_render(h(5));
    combined.extend_from(&targets);
    assert_eq!(combined.own.len(), 5);
    assert!(combined.render_only.is_empty() && combined.source_only.is_empty());
}

/// A folded addition must match the full document-order scan.
#[test]
fn folding_one_addition_matches_the_full_scan() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut scene = Scene::new();
    fn add(scene: &mut Scene, x: f64) -> Handle {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(x, 0.0, 0.0),
            Vector3::new(x + 1.0, 0.0, 0.0),
        )))
    }
    add(&mut scene, 0.0);
    add(&mut scene, 1.0);
    // Build the index, then add one more so the next call folds.
    let block = scene.model_space_block_handle();
    let before = scene
        .block_members()
        .1
        .get(&block)
        .cloned()
        .unwrap_or_default();
    let third = add(&mut scene, 2.0);
    let folded = scene
        .block_members()
        .1
        .get(&block)
        .cloned()
        .unwrap_or_default();

    scene.caches.block_members_cache.borrow_mut().take();
    let rebuilt = scene
        .block_members()
        .1
        .get(&block)
        .cloned()
        .unwrap_or_default();

    assert_eq!(
        folded, rebuilt,
        "the folded index must equal a full rebuild"
    );
    assert_eq!(
        folded.last(),
        Some(&third),
        "an appended entity belongs at the end of its block's list",
    );
    assert_eq!(folded.len(), before.len() + 1);
}

// Differential oracle: the incrementally-patched entity index must always
// equal a from-scratch rebuild after any add / move / erase.
#[test]
fn block_member_index_matches_the_full_scan() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.0),
            Vector3::new(b.0, b.1, 0.0),
        ))
    }

    // What the membership index reports for `block`, in order.
    fn indexed(s: &Scene, block: Handle) -> Vec<Handle> {
        let members = s.block_members();
        let (_, by_block) = &*members;
        by_block.get(&block).cloned().unwrap_or_default()
    }

    // What testing every entity the old way reports, in document order.
    fn scanned(s: &Scene, block: Handle) -> Vec<Handle> {
        s.session.document
            .entities()
            .filter(|entity| {
                let common = entity.common();
                s.belongs_to_visible_block(common.handle, common.owner_handle, block)
            })
            .map(|entity| entity.common().handle)
            .collect()
    }

    let mut s = Scene::new();
    let block = s.model_space_block_handle();
    let h1 = s.add_entity(line((0.0, 0.0), (10.0, 10.0)));
    let h2 = s.add_entity(line((5.0, 5.0), (20.0, 3.0)));
    let _ = (h1, h2);

    // Order matters: it is the wire pass's draw order.
    assert_eq!(indexed(&s, block), scanned(&s, block), "after adds");

    let h3 = s.add_entity(line((100.0, 100.0), (140.0, 90.0)));
    assert_eq!(indexed(&s, block), scanned(&s, block), "after another add");

    // A modify must not reorder the block's contents either.
    {
        let mut moved = line((900.0, 900.0), (950.0, 970.0));
        moved.common_mut().handle = h3;
        s.update_entity(moved);
    }
    assert_eq!(indexed(&s, block), scanned(&s, block), "after modify");
}

/// Raw layer spellings used as memo keys must resolve through the
/// case-insensitive table.
#[test]
fn the_layer_memo_respects_case_insensitive_layer_names() {
    use document::entities::Line;
    use document::tables::layer::Layer;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let mut hidden = Layer::new("Walls");
    hidden.flags.off = true;
    scene.session.document.layers.add_or_replace(hidden);

    let mut on_layer = |layer: &str| {
        let mut line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        line.common.layer = layer.to_string();
        scene.add_entity(EntityType::Line(line))
    };
    // Spellings of the switched-off layer must all remain hidden.
    on_layer("Walls");
    on_layer("WALLS");
    on_layer("walls");
    on_layer("Doors");

    let block = scene.model_space_block_handle();
    let visible: Vec<_> = scene
        .session.document
        .entities()
        .filter(|e| scene.resident_entity_visible(e, block, None, None, true))
        .map(|e| e.common().layer.clone())
        .collect();
    assert_eq!(
        visible,
        vec!["Doors".to_string()],
        "every spelling of a switched-off layer must be hidden",
    );

    // Each spelling resolves to the same table entry.
    let resolved: Vec<_> = ["Walls", "WALLS", "walls"]
        .iter()
        .map(|name| scene.session.document.layers.get(name).map(|l| l.name.clone()))
        .collect();
    assert_eq!(
        resolved,
        vec![Some("Walls".to_string()); 3],
        "the table is case-insensitive, which is what lets the memo key on \
             the raw name",
    );
}

#[test]
fn imported_model_space_hatch_without_layout_object_is_a_layer_target() {
    use document::entities::Hatch;
    use document::objects::ObjectType;
    use document::tables::layer::Layer;

    let mut scene = Scene::new();
    scene.session.document.layers.add_or_replace(Layer::new("Shadows"));
    let mut hatch = Hatch::new();
    hatch.common.layer = "Shadows".to_string();
    let handle = scene.add_entity(EntityType::Hatch(Box::new(hatch)));
    let model = scene.model_space_block_handle();
    assert_eq!(
        scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .owner_handle,
        model
    );
    scene
        .session.document
        .objects
        .retain(|_, object| !matches!(object, ObjectType::Layout(_)));
    scene.invalidate_dependency_index();

    let targets = scene.dependency_targets(dependencies::DependencyKind::Layer, &["Shadows".to_string()]);
    assert!(targets.renders_contain(&handle));
    assert!(targets.sources_contain(&handle));
    assert!(!targets.touches_block_definition);

    scene.session.document.layers.get_mut("Shadows").unwrap().flags.off = true;
    let epoch = scene.epochs.geometry_epoch;
    scene.invalidate_layer_dependencies(&["Shadows".to_string()]);
    assert_ne!(
        scene.epochs.geometry_epoch, epoch,
        "the cached hatch needs an entity delta"
    );
}

#[test]
fn linetype_dependency_invalidation_stays_incremental_for_direct_and_bylayer_users() {
    use document::entities::Line;
    use document::tables::layer::Layer;
    use document::tables::linetype::{LineType, LineTypeElement};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let mut lt = LineType::new("DASHED");
    lt.elements = vec![
        LineTypeElement {
            length: 0.5,
            complex: None,
        },
        LineTypeElement {
            length: -0.25,
            complex: None,
        },
    ];
    lt.pattern_length = 0.75;
    let _ = scene.session.document.line_types.add(lt);

    let mut layer = Layer::new("DashedLayer");
    layer.line_type = "DASHED".to_string();
    scene.session.document.layers.add_or_replace(layer);

    let mut direct_line =
        Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    direct_line.common.linetype = "dashed".to_string();
    let direct = scene.add_entity(EntityType::Line(direct_line));

    let mut bylayer_line =
        Line::from_points(Vector3::new(0.0, 2.0, 0.0), Vector3::new(10.0, 2.0, 0.0));
    bylayer_line.common.layer = "DashedLayer".to_string();
    let bylayer = scene.add_entity(EntityType::Line(bylayer_line));

    let plain_line = Line::from_points(Vector3::new(0.0, 4.0, 0.0), Vector3::new(10.0, 4.0, 0.0));
    let plain = scene.add_entity(EntityType::Line(plain_line));

    let epoch_before = scene.epochs.geometry_epoch;
    let block_epoch_before = scene.epochs.block_epoch;

    scene.invalidate_linetype_dependencies(&["DASHED".to_string()]);

    assert_ne!(scene.epochs.geometry_epoch, epoch_before);
    assert_eq!(scene.epochs.block_epoch, block_epoch_before);
    let deltas = scene
        .replay_since(epoch_before)
        .expect("linetype invalidation must emit an incremental delta");
    let changed: HashSet<Handle> = deltas.into_iter().map(|(h, _)| h).collect();
    assert!(changed.contains(&direct));
    assert!(changed.contains(&bylayer));
    assert!(!changed.contains(&plain));
}

/// The loader's handed-over draw depths must equal a local rebuild.
#[test]
fn the_handed_over_draw_depth_map_matches_a_recompute() {
    use document::entities::{Circle, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    scene.add_entity(EntityType::Circle(Circle::new()));
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(2.0, 0.0, 0.0),
        Vector3::new(3.0, 0.0, 0.0),
    )));

    // Capture the map the loader would hand over.
    let expected = scene.draw_depth_map();
    let handed_over = scene
        .caches.draw_depth_cache
        .borrow_mut()
        .take()
        .expect("the map was just computed, so it is cached");

    // Install it under the receiving scene's epoch.
    scene.bump_geometry();
    scene.install_prepared_open_geometry(PreparedOpenGeometry {
        dependency_index: None,
        wires: Default::default(),
        interaction_index: None,
        entity_index: None,
        tess_memo: Default::default(),
        tess_memo_backing: MemoBacking::default(),
        tess_guard: 0,
        tess_guard_parts: None,
        tess_atlas: 0,
        block_defns: Vec::new(),
        draw_depths: Some(handed_over),
        resident_layout: None,
        handle_index: None,
        insert_hatches: None,
        tess_complex_lt: 0,
        sheet_ready: None,
    });
    assert_eq!(
        *scene.draw_depth_map(),
        *expected,
        "the handed-over map must be served as-is",
    );

    // A local rebuild must agree.
    *scene.caches.draw_depth_cache.borrow_mut() = None;
    assert_eq!(
        *scene.draw_depth_map(),
        *expected,
        "a recompute must agree with what was handed over",
    );
}

#[test]
fn prepared_open_geometry_keeps_layout_for_the_first_edit_patch() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(y: f64) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        ))
    }

    let mut document = Document::new();
    document.add_entity(line(0.0)).unwrap();
    let mut caches = build_derived_caches_impl(&document, None, None, false);
    let model_bg = [0.0, 0.0, 0.0, 1.0];
    let (document, prepared) = prepare_open_geometry(document, &mut caches, model_bg);
    assert!(prepared.resident_layout.is_some());
    assert!(prepared.entity_index.is_some());

    let mut scene = Scene::new();
    scene.session.document = document;
    scene.display_settings.local_extent_max = caches.local_extent_max;
    scene.display_settings.local_center = caches.local_center;
    scene.view_state.bg_color = model_bg;
    scene.session.current_layout = "Model".to_string();
    scene.sync_annotation_scale_from_header();
    scene.install_prepared_open_geometry(prepared);
    assert_eq!(
        scene
            .caches.entity_index_cache
            .borrow()
            .as_ref()
            .map(|(epoch, _)| *epoch),
        Some(scene.epochs.geometry_epoch),
        "the loader's entity index must be installed under the receiving scene epoch",
    );

    let hits = scene.tessellation.resident_patch_hits.get();
    scene.add_entity(line(1.0));
    let wires = scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0);
    drop(wires);

    assert_eq!(scene.tessellation.resident_patch_hits.get(), hits + 1);
}

/// The layer/style lookup prepared on open matches the scene’s own lookup.
#[test]
fn the_prepared_dependency_index_is_the_scenes() {
    use document::entities::{Insert, Line, Text};
    use document::types::Vector3;

    let line = |layer: &str, y: f64| {
        let mut line = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(10.0, y, 0.0));
        line.common.layer = layer.to_string();
        line.common.linetype = "Dashed".to_string();
        EntityType::Line(line)
    };
    let mut scene = Scene::new();
    scene.add_entity(line("Walls", 0.0));
    let mut text = Text::new();
    text.value = "Parc. 12/3".to_string();
    text.common.layer = "Labels".to_string();
    scene.add_entity(EntityType::Text(Box::new(text)));
    scene
        .define_block_from_owned_entities_unbumped(
            vec![line("Inside", 1.0)],
            "CELL",
            &crate::scene::EntityTransform::Translate(glam::DVec3::ZERO),
        )
        .expect("block");
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("CELL", Vector3::new(5.0, 5.0, 0.0)))));
    let document = scene.session.document.clone();
    let expected = {
        let mut other = Scene::new();
        other.session.document = document.clone();
        other.rebuild_dependency_index()
    };
    assert!(expected.layers.len() >= 3 && !expected.block_roots.is_empty());

    let mut caches = build_derived_caches_impl(&document, None, None, false);
    let (_, prepared) = prepare_open_geometry(document, &mut caches, [0.0, 0.0, 0.0, 1.0]);
    let prepared = prepared.dependency_index.expect("an index");
    assert!(*prepared == expected, "the same index");
}

#[test]
fn a_second_resident_set_still_patches_after_the_first_one_does() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(y: f64) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        ))
    }

    let mut scene = Scene::new();
    scene.add_entity(line(0.0));
    let block = scene.model_space_block_handle();
    // Two resident keys over the same wires: a frozen set naming a layer
    // nothing is on still keys a set of its own (an empty one keys as `None`).
    let unfrozen: HashSet<Handle> = [Handle::new(0xDEAD)].into_iter().collect();
    drop(scene.resident_wires_for(&scene.view_spec(block, None, None, None, None)));
    drop(scene.resident_wires_for(&scene.view_spec(block, None, None, Some(&unfrozen), None)));
    assert_eq!(
        scene.tessellation.resident_wire_sets.borrow().len(),
        2,
        "the two keys must hold separate sets, or this proves nothing"
    );

    let hits = scene.tessellation.resident_patch_hits.get();
    scene.add_entity(line(1.0));
    // The first set patches forward, and must not cost the second its base.
    drop(scene.resident_wires_for(&scene.view_spec(block, None, None, None, None)));
    drop(scene.resident_wires_for(&scene.view_spec(block, None, None, Some(&unfrozen), None)));

    assert_eq!(
        scene.tessellation.resident_patch_hits.get(),
        hits + 2,
        "both sets must patch: pruning stale entries by epoch alone drops \
             the set the next viewport was about to patch, and that viewport \
             then pays a full assembly plus an arena build on every edit"
    );
}

/// A change naming more objects than the resident set holds is built again
/// in full instead of patched one object at a time (a DGN import of 180k
/// objects into a new drawing: 5.4 s patched against 2.4 s built). The set
/// holds every object either way.
#[test]
fn a_bulk_change_rebuilds_the_resident_set_instead_of_patching_it() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(y: f64) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        ))
    }

    let mut scene = Scene::new();
    scene.add_entity(line(0.0));
    let block = scene.model_space_block_handle();
    let before = scene.resident_wires_for(&scene.view_spec(block, None, None, None, None)).len();

    let hits = scene.tessellation.resident_patch_hits.get();
    scene.add_entities((1..=5000).map(|y| line(f64::from(y))).collect());
    let wires = scene.resident_wires_for(&scene.view_spec(block, None, None, None, None));
    assert_eq!(scene.tessellation.resident_patch_hits.get(), hits, "built, not patched");
    assert_eq!(wires.len(), before + 5000, "every new line is in the set");

    // A small change to the set that now holds them still patches.
    scene.add_entity(line(-1.0));
    drop(scene.resident_wires_for(&scene.view_spec(block, None, None, None, None)));
    assert_eq!(scene.tessellation.resident_patch_hits.get(), hits + 1);
}

#[test]
fn entity_index_incremental_matches_full_rebuild() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.0),
            Vector3::new(b.0, b.1, 0.0),
        ))
    }
    // Set of handles the index reports over the whole plane (bounded via the
    // quadtree + always-surfaced unbounded).
    fn indexed(s: &Scene) -> HashSet<Handle> {
        let idx = s.entity_index();
        let mut set: HashSet<Handle> = idx
            .tree
            .query_rect([-1e9, -1e9, 1e9, 1e9])
            .into_iter()
            .collect();
        set.extend(idx.unbounded_handles.iter().copied());
        set
    }
    fn full_rebuild(s: &Scene) -> HashSet<Handle> {
        *s.caches.entity_index_cache.borrow_mut() = None;
        indexed(s)
    }

    let mut s = Scene::new();
    let h1 = s.add_entity(line((0.0, 0.0), (10.0, 10.0)));
    let h2 = s.add_entity(line((5.0, 5.0), (20.0, 3.0)));
    // Prime the index (full build), then each edit must keep it == rebuild.
    let _ = indexed(&s);

    // Add
    let h3 = s.add_entity(line((100.0, 100.0), (140.0, 90.0)));
    assert_eq!(indexed(&s), full_rebuild(&s), "after add");

    // Modify (move h1 far away)
    {
        let e = line((900.0, 900.0), (950.0, 970.0));
        let mut e = e;
        e.common_mut().handle = h1;
        s.update_entity(e);
    }
    assert_eq!(indexed(&s), full_rebuild(&s), "after modify");

    // Erase h2
    s.erase_entities(&[h2]);
    assert_eq!(indexed(&s), full_rebuild(&s), "after erase");
    assert!(indexed(&s).contains(&h3) && indexed(&s).contains(&h1));
    assert!(!indexed(&s).contains(&h2));
}

// Differential oracle for the resident-wire splice: the incrementally
// patched resident set must equal a from-scratch rebuild (same wires in the
// same draw order) after add / move / erase — and the patch path must run.
#[test]
fn resident_set_incremental_matches_full_rebuild() {
    use document::entities::Line;
    use document::types::Vector3;

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
        EntityType::Line(Line::from_points(
            Vector3::new(a.0, a.1, 0.0),
            Vector3::new(b.0, b.1, 0.0),
        ))
    }
    // Visible wire names, in order. Resident erase deliberately retains
    // blank tombstone slots, which are not part of a from-scratch build.
    fn resident_names(s: &Scene) -> Vec<String> {
        let cam = Camera::default();
        let arc = s.model_tile_wires_arc(0, &cam, 1.0, 1.0);
        let names: Vec<String> = arc
            .wires
            .iter()
            .filter(|wire| Scene::handle_from_wire_name(&wire.name).is_some())
            .map(|wire| wire.name.to_string())
            .collect();
        drop(arc); // release so the next patch can move the wires out
        names
    }
    fn from_scratch(s: &Scene) -> Vec<String> {
        s.tessellation.resident_wire_sets.borrow_mut().clear();
        resident_names(s)
    }

    let mut s = Scene::new();
    let _h1 = s.add_entity(line((0.0, 0.0), (10.0, 10.0)));
    let h2 = s.add_entity(line((5.0, 5.0), (20.0, 3.0)));
    let h2_image = s.session.document.get_entity_arc(h2).unwrap();
    let _ = resident_names(&s); // prime the resident cache

    let hits0 = s.tessellation.resident_patch_hits.get();

    let h3 = s.add_entity(line((1.0, 1.0), (2.0, 2.0)));
    assert_eq!(resident_names(&s), from_scratch(&s), "resident after add");

    {
        let mut e = line((100.0, 100.0), (140.0, 90.0));
        e.common_mut().handle = h3;
        s.update_entity(e);
    }
    assert_eq!(
        resident_names(&s),
        from_scratch(&s),
        "resident after modify"
    );

    let original_h2_start = s
        .tessellation.resident_wire_sets
        .borrow()
        .values()
        .find_map(|set| {
            set.layout
                .as_ref()
                .and_then(|layout| layout.ranges.get(&h2).map(|range| range.0))
        })
        .unwrap();
    let before_erase_names = resident_names(&s);
    s.erase_entities(&[h2]);
    let patched = resident_names(&s);
    let erase_gen = s.tessellation.last_model_wire_gen.get();
    assert!(
        s.model_wire_patch_for(erase_gen)
            .is_some_and(|(_, patch)| !patch.face_pass_changed),
        "removing a plain line must keep the unrelated Face3D/fill pass warm"
    );
    assert!(
        s.model_wire_patch_for(erase_gen)
            .is_some_and(|(_, patch)| !patch.text_pass_changed),
        "removing a plain line must keep the unrelated text pass warm"
    );
    assert!(
        s.tessellation.resident_wire_sets.borrow().values().any(|set| {
            set.layout
                .as_ref()
                .is_some_and(|layout| layout.vacant.contains_key(&h2))
        }),
        "erase should retain h2's physical range as a tombstone"
    );
    let expected_erased: Vec<_> = before_erase_names
        .iter()
        .filter(|name| *name != &h2.value().to_string())
        .cloned()
        .collect();
    assert_eq!(patched, expected_erased, "resident after erase");

    // Replay the same Added delta history Undo emits. The entity must return
    // to its original physical range instead of appending/shifting the set.
    let restored = s.apply_entity_delta(&[(h2, Some(Arc::clone(&h2_image)), None)], true);
    for &(handle, _) in &restored {
        s.reseed_derived_caches(handle);
    }
    s.bump_entities(&restored);
    let restored_names = resident_names(&s);
    assert_eq!(restored_names, before_erase_names);
    assert!(s.tessellation.resident_wire_sets.borrow().values().any(|set| {
        set.layout.as_ref().is_some_and(|layout| {
            layout.ranges.get(&h2).map(|range| range.0) == Some(original_h2_start)
                && !layout.vacant.contains_key(&h2)
        })
    }));

    assert_eq!(
        s.tessellation.resident_patch_hits.get(),
        hits0 + 4,
        "every add / modify / erase / restore edit must use the incremental \
             patch, not silently fall back to a full rebuild"
    );
}

/// Entities added one by one, to a drawing that started empty or held a
/// single entity, must get draw depths the depth buffer can tell apart, or
/// draw order, masks and wipeouts have no effect among them.
#[test]
fn added_entities_get_separable_draw_depths() {
    use document::entities::Line;
    use document::types::Vector3;

    fn add(scene: &mut Scene, y: f64) -> Handle {
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        )))
    }
    // `apply_draw_order` moves geometry by up to 0.02 of clip w per unit
    // of depth; a 24-bit depth buffer resolves about 6e-8.
    let separable = |scene: &Scene, below: Handle, above: Handle| {
        let depths = scene.draw_depth_map();
        let gap = depths[&above.value()][0] - depths[&below.value()][0];
        assert!(gap * 0.02 > 1.0e-6, "draw depths only {gap} apart");
    };

    // A new drawing is drawn while still empty, then grows by Add.
    let mut empty = Scene::new();
    let _ = empty.draw_depth_map();
    let first = add(&mut empty, 0.0);
    let _ = empty.draw_depth_map();
    let second = add(&mut empty, 1.0);
    separable(&empty, first, second);
    let third = add(&mut empty, 2.0);
    separable(&empty, second, third);

    // A drawing loaded with one entity, then grown by Add.
    let mut single = Scene::new();
    let only = add(&mut single, 0.0);
    let _ = single.draw_depth_map();
    let next = add(&mut single, 1.0);
    separable(&single, only, next);
}

#[test]
fn draw_depth_add_and_erase_keep_existing_labels_stable() {
    use document::entities::Line;
    use document::types::Vector3;

    let line = |y: f64| {
        EntityType::Line(Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        ))
    };
    let mut s = Scene::new();
    let h1 = s.add_entity(line(1.0));
    let h2 = s.add_entity(line(2.0));
    let initial = s.draw_depth_map();
    let d1 = initial[&h1.value()];
    let d2 = initial[&h2.value()];
    drop(initial);

    let h3 = s.add_entity(line(3.0));
    let after_add = s.draw_depth_map();
    assert_eq!(after_add[&h1.value()], d1);
    assert_eq!(after_add[&h2.value()], d2);
    let d3 = after_add[&h3.value()];
    drop(after_add);

    s.erase_entities(&[h2]);
    let after_erase = s.draw_depth_map();
    assert_eq!(after_erase[&h1.value()], d1);
    assert_eq!(after_erase[&h3.value()], d3);
    assert!(!after_erase.contains_key(&h2.value()));
}

/// Undoing an erase gives each entity back the label its block's order
/// kept for it. Walking the order for every one of them made the undo of an
/// erase of 100,000 objects spend two seconds there. An entity the sort
/// table left alone is at the place of its own handle.
#[test]
fn a_draw_depth_entry_is_found_at_the_place_of_its_own_handle() {
    let order =
        seed_draw_depth_entries((1..=5_000u64).map(|index| (index * 3, index * 3)).collect());
    let keys = slot_table::DrawDepthKeys::new();
    for entry in &order {
        let found = draw_depth::draw_depth_entry(&order, &keys, entry.handle)
            .expect("an entry under its own handle is at that handle's place");
        assert_eq!((found.handle, found.label), (entry.handle, entry.label));
    }
    // A handle the order does not hold gets no entry.
    assert!(draw_depth::draw_depth_entry(&order, &keys, 4).is_none());
}

/// DRAWORDER files an entity under another key than its handle. Its entry is
/// not at the place of its handle, but at that of the key kept for it.
#[test]
fn a_draw_depth_entry_the_sort_table_moved_is_still_found() {
    let mut keyed: Vec<(u64, u64)> = (1..=20u64).map(|index| (index * 3, index * 3)).collect();
    // Handle 30 is drawn first and handle 6 last.
    keyed[9].1 = 1;
    keyed[1].1 = 1_000;
    keyed.sort_unstable_by_key(|(handle, effective)| (*effective, *handle));
    let keys: slot_table::DrawDepthKeys = [(30, 1), (6, 1_000)].into_iter().collect();
    let order = seed_draw_depth_entries(keyed);
    assert_eq!(order.first().map(|entry| entry.handle), Some(30));
    assert_eq!(order.last().map(|entry| entry.handle), Some(6));
    for entry in &order {
        assert_eq!(entry.moved(), [30, 6].contains(&entry.handle));
        let found = draw_depth::draw_depth_entry(&order, &keys, entry.handle).expect("every entry is found");
        assert_eq!((found.handle, found.label), (entry.handle, entry.label));
    }
}

/// The erase of many entities and its undo leave every draw depth as it was,
/// the kept entities' and the restored ones'.
#[test]
fn undoing_an_erase_gives_every_entity_its_draw_depth_back() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let handles: Vec<Handle> = (0..300)
        .map(|row| {
            let y = row as f64;
            scene.add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, y, 0.0),
                Vector3::new(10.0, y, 0.0),
            )))
        })
        .collect();
    let before: crate::scene::slot_table::DrawDepthMap = (*scene.draw_depth_map()).clone();
    assert_eq!(before.len(), handles.len());

    // Every entity but each seventh goes, then comes back.
    let erased: Vec<Handle> = handles
        .iter()
        .enumerate()
        .filter(|(index, _)| index % 7 != 0)
        .map(|(_, handle)| *handle)
        .collect();
    let images: Vec<_> = erased
        .iter()
        .map(|handle| scene.session.document.get_entity_arc(*handle).unwrap())
        .collect();
    scene.erase_entities(&erased);
    let after_erase = scene.draw_depth_map();
    assert_eq!(after_erase.len(), handles.len() - erased.len());
    drop(after_erase);
    let generation = scene.draw_depth_generation();

    assert_eq!(scene.restore_erased_entities(images).len(), erased.len());
    let restored = scene.draw_depth_map();
    assert_eq!(*restored, before);
    assert_eq!(
        scene.draw_depth_generation(),
        generation,
        "the restore patches the labels in place, with no relabelling"
    );
}

#[test]
fn category_gate_keeps_unrelated_caches_warm() {
    let mut s = Scene::new();
    let e0 = s.epochs.geometry_epoch;
    // Editing handles NOT in the (empty) hatch category leaves it valid.
    s.bump_entities(&[(h(40), ChangeKind::Modified)]);
    assert!(
        s.category_cache_valid(e0, CACHE_CATEGORY_HATCH, |hh| {
            s.models.hatches.contains_key(&hh)
        }),
        "an edit outside the category must keep it warm"
    );
    // A caller that bypasses the tracked erase primitive supplies no
    // before-category hint, so removal remains conservatively invalid.
    s.bump_entities(&[(h(41), ChangeKind::Removed)]);
    assert!(
        !s.category_cache_valid(e0, CACHE_CATEGORY_HATCH, |hh| {
            s.models.hatches.contains_key(&hh)
        }),
        "an unclassified removal must invalidate"
    );
}

#[test]
fn plain_geometry_keeps_insert_hatch_cache_warm() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut s = Scene::new();
    let initial = s.insert_hatches_for_click();
    s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let after_line = s.insert_hatches_for_click();
    assert!(
        Arc::ptr_eq(&initial, &after_line),
        "a line edit must not rescan and explode every block insert"
    );

    let insert = s.add_entity(EntityType::Insert(Box::new(Insert::new(
        "EXISTING_BLOCK",
        Vector3::new(0.0, 0.0, 0.0),
    ))));
    let after_insert = s.insert_hatches_for_click();
    assert!(!Arc::ptr_eq(&after_line, &after_insert));

    s.erase_entities(&[insert]);
    let after_erase = s.insert_hatches_for_click();
    assert!(!Arc::ptr_eq(&after_insert, &after_erase));
}

#[test]
fn added_insert_updates_insert_hatches_without_rebuilding_the_others() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge};
    use document::types::{Vector2, Vector3};

    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let mut s = Scene::new();
    s.define_block_raw(
        "FILLED",
        Vector3::new(0.0, 0.0, 0.0),
        vec![EntityType::Hatch(Box::new(hatch))],
    );
    let first = s.add_entity(EntityType::Insert(Box::new(Insert::new(
        "FILLED",
        Vector3::new(0.0, 0.0, 0.0),
    ))));
    let before = s.insert_hatches_for_click();
    assert_eq!(before.get(&first).map(Vec::len), Some(1));

    let second = s.add_entity(EntityType::Insert(Box::new(Insert::new(
        "FILLED",
        Vector3::new(100.0, 0.0, 0.0),
    ))));
    let after = s.insert_hatches_for_click();
    let placed = after
        .get(&second)
        .expect("the new insert's hatch is pickable");
    assert_eq!(placed.len(), 1);
    assert!(
        Arc::ptr_eq(&before[&first][0].boundary, &after[&first][0].boundary),
        "adding one insert must not re-explode every other insert"
    );

    s.erase_entities(&[second]);
    let after_erase = s.insert_hatches_for_click();
    assert!(!after_erase.contains_key(&second));
    assert!(after_erase.contains_key(&first));
}

/// A block's solids take their edge colour from the insert, in contrast with what they are drawn
/// on, as solids outside blocks do.
#[test]
fn the_edges_of_a_blocks_meshes_contrast_with_the_background() {
    use document::entities::{Insert, PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
    use document::types::{Color, Vector3};

    for (color, light, want) in [
        (Color::ByBlock, true, [0.0; 3]),
        (Color::ByBlock, false, [1.0; 3]),
        (Color::Index(7), true, [0.0; 3]),
        (Color::Index(7), false, [1.0; 3]),
    ] {
        let mut mesh = PolyfaceMesh::new();
        for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)] {
            mesh.add_vertex(PolyfaceVertex::new(Vector3::new(x, y, 0.0)));
        }
        mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
        mesh.common.color = color;
        let mut s = Scene::new();
        s.view_state.bg_color = if light { [1.0; 4] } else { [0.0, 0.0, 0.0, 1.0] };
        s.define_block_from_owned_entities(vec![EntityType::PolyfaceMesh(Box::new(mesh))], "MESHED", glam::DVec3::ZERO)
            .unwrap();
        s.add_entity(EntityType::Insert(Box::new(Insert::new("MESHED", Vector3::ZERO))));
        let meshes = s.meshes_arc();
        let edge = meshes[0].edge_color.expect("an edge colour");
        assert_eq!(edge[..3], want, "{color:?}, light: {light}");
    }
}

#[test]
fn patched_mesh_models_match_a_full_rebuild() {
    use document::entities::{Insert, PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
    use document::types::Vector3;

    let mut mesh = PolyfaceMesh::new();
    for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)] {
        mesh.add_vertex(PolyfaceVertex::new(Vector3::new(x, y, 0.0)));
    }
    mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
    let mut s = Scene::new();
    s.define_block_from_owned_entities(
        vec![EntityType::PolyfaceMesh(Box::new(mesh))],
        "MESHED",
        glam::DVec3::ZERO,
    )
    .unwrap();
    let at = |x: f64| EntityType::Insert(Box::new(Insert::new("MESHED", Vector3::new(x, 0.0, 0.0))));
    let first = s.add_entity(at(0.0));
    let second = s.add_entity(at(10.0));
    let before = s.meshes_arc();
    assert_eq!(before.len(), 2, "one mesh placement per insert");
    // Mark the first insert's cached placement; a rebuild would lose the mark.
    {
        let mut cache = s.caches.mesh_cache.borrow_mut();
        let (_, list) = cache.values_mut().next().expect("a cached list");
        let mut marked = list.as_ref().clone();
        for set in marked
            .iter_mut()
            .filter(|set| set.instance_handle == Some(first))
        {
            Arc::make_mut(set).edge_color = Some([9.0, 9.0, 9.0, 9.0]);
        }
        *list = Arc::new(marked);
    }

    // One insert leaves, one arrives: the list is patched, not rebuilt.
    s.erase_entities(&[second]);
    let third = s.add_entity(at(20.0));
    let patched = s.meshes_arc();
    assert_eq!(patched.len(), 2);
    assert!(patched.iter().any(|set| set.instance_handle == Some(first)));
    assert!(patched.iter().any(|set| set.instance_handle == Some(third)));
    assert!(!patched
        .iter()
        .any(|set| set.instance_handle == Some(second)));
    assert!(
        patched
            .iter()
            .any(|set| set.instance_handle == Some(first) && set.edge_color == Some([9.0; 4])),
        "the untouched insert's placement is carried over, not rebuilt"
    );

    // Reference: the same scene rebuilt from nothing.
    s.caches.mesh_cache.borrow_mut().clear();
    let full = s.meshes_arc();
    let signature = |sets: &[Arc<MeshLodSet>]| {
        let mut sig: Vec<_> = sets
            .iter()
            .map(|set| {
                (
                    set.instance_handle.map(|handle| handle.value()),
                    set.instance_aabb.map(|aabb| aabb.map(f64::to_bits)),
                    set.lods.len(),
                )
            })
            .collect();
        sig.sort();
        sig
    };
    assert_eq!(signature(&patched), signature(&full));
}

#[test]
fn patched_hatch_models_match_a_full_rebuild() {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge};
    use document::types::{Vector2, Vector3};

    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let mut s = Scene::new();
    s.define_block_raw(
        "FILLED",
        Vector3::new(0.0, 0.0, 0.0),
        vec![EntityType::Hatch(Box::new(hatch))],
    );
    let at = |x: f64| EntityType::Insert(Box::new(Insert::new("FILLED", Vector3::new(x, 0.0, 0.0))));
    let first = s.add_entity(at(0.0));
    let second = s.add_entity(at(10.0));
    let before = s.hatch_models_arc();
    assert_eq!(before.len(), 2);

    // One insert leaves, one arrives: the list is patched, not rebuilt.
    s.erase_entities(&[second]);
    let third = s.add_entity(at(20.0));
    let patched = s.hatch_models_arc();
    assert_eq!(patched.len(), 2);
    let first_model = before
        .iter()
        .find(|m| m.render_instance.is_some_and(|i| i.translation[0] == 0.0))
        .expect("the first insert's fill");
    let kept = patched
        .iter()
        .find(|m| m.render_instance.is_some_and(|i| i.translation[0] == 0.0))
        .expect("the first insert's fill survives the patch");
    assert!(
        Arc::ptr_eq(&first_model.boundary, &kept.boundary),
        "an untouched insert's fill must be carried over, not rebuilt"
    );

    // Reference: the same scene rebuilt from nothing.
    s.caches.hatch_cache.borrow_mut().clear();
    s.memos.hatch_hosts.borrow_mut().clear();
    let full = s.hatch_models_arc();

    let signature = |models: &[HatchModel]| {
        let mut sig: Vec<_> = models
            .iter()
            .map(|m| {
                (
                    m.world_origin.map(f64::to_bits),
                    m.render_instance.map(|i| i.translation.map(f64::to_bits)),
                    m.boundary
                        .iter()
                        .flat_map(|p| p.map(f32::to_bits))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        sig.sort();
        sig
    };
    assert_eq!(signature(&patched), signature(&full));
    let _ = (first, third);
}

#[test]
fn selecting_plain_geometry_keeps_hatch_models_warm() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut s = Scene::new();
    let line = s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let before = s.hatch_models_arc();
    s.select_entity(line, false);
    let after = s.hatch_models_arc();
    assert!(
        Arc::ptr_eq(&before, &after),
        "selecting a non-hatch must not rebuild every hatch model"
    );
}

#[test]
fn plain_line_erase_keeps_unrelated_category_and_text_caches_warm() {
    use document::entities::Line;
    use document::types::Vector3;

    let mut s = Scene::new();
    let line = s.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
    )));
    let cached_epoch = s.epochs.geometry_epoch;
    s.erase_entities(&[line]);

    assert!(
        s.category_cache_valid(cached_epoch, CACHE_CATEGORY_HATCH, |h| {
            s.models.hatches.contains_key(&h)
        })
    );
    assert!(
        s.category_cache_valid(cached_epoch, CACHE_CATEGORY_IMAGE, |h| {
            s.models.images.contains_key(&h)
        })
    );
    assert!(
        s.category_cache_valid(cached_epoch, CACHE_CATEGORY_MESH, |h| {
            s.models.meshes.contains_key(&h)
        })
    );
    assert!(s.text_unchanged(cached_epoch));
}

/// A raster image whose file cannot be resolved draws the saved path as a
/// glyph run instead of the picture, so erasing it MUST invalidate the SDF
/// text buffer — otherwise `gather_text_verts` reuses the previous vertex
/// list and the path text keeps drawing over the now-empty frame.
#[test]
fn erasing_broken_raster_reference_invalidates_text_cache() {
    let mut s = Scene::new();
    let image = s.add_entity(EntityType::RasterImage(Box::new(broken_raster("erase"))));
    let cached_epoch = s.epochs.geometry_epoch;
    s.erase_entities(&[image]);

    assert!(
        !s.text_unchanged(cached_epoch),
        "erasing a broken raster reference must drop its placeholder glyphs"
    );
}

/// The same classification in the other direction: attaching (and, through
/// the identical Added/Modified path, moving or undoing the erase of) a
/// broken reference must invalidate the text buffer so its path text appears.
#[test]
fn attaching_broken_raster_reference_invalidates_text_cache() {
    let mut s = Scene::new();
    let cached_epoch = s.epochs.geometry_epoch;
    s.add_entity(EntityType::RasterImage(Box::new(broken_raster("attach"))));

    assert!(
        !s.text_unchanged(cached_epoch),
        "attaching a broken raster reference must build its placeholder glyphs"
    );
}

/// The converse perf property: a raster that resolves contributes no glyphs,
/// so editing or erasing it must leave the text buffer warm — a grip-drag of
/// a working image cannot re-walk every glyph in the drawing per mouse move.
/// An empty path counts as resolvable to both the converter and the
/// classifier, so this needs no picture on disk.
#[test]
fn erasing_resolvable_raster_keeps_text_cache_warm() {
    use document::entities::RasterImage;
    use document::types::Vector3;

    let mut s = Scene::new();
    let image = s.add_entity(EntityType::RasterImage(Box::new(RasterImage::with_size(
        "",
        Vector3::new(0.0, 0.0, 0.0),
        16.0,
        16.0,
        10.0,
        10.0,
    ))));
    let cached_epoch = s.epochs.geometry_epoch;
    s.erase_entities(&[image]);

    assert!(s.text_unchanged(cached_epoch));
}

/// End-to-end on the buffer the GPU actually draws: the placeholder's path
/// glyphs must be gone from the gathered SDF vertices after the erase. This
/// is the shape of the reported bug — `gather_text_verts` misses its content-
/// id cache on every geometry edit and then reuses the previous vertex list
/// whenever `text_unchanged` says the text is untouched.
#[test]
fn erasing_broken_raster_reference_drops_its_glyphs_from_the_text_buffer() {
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let mut s = Scene::new();
    let image = s.add_entity(EntityType::RasterImage(Box::new(broken_raster("gather"))));

    let wires = s.entity_wires();
    let before = s.gather_text_verts(&wires, 1, 7, &depth_map);
    assert!(
        !before.is_empty(),
        "a broken raster reference must contribute its path glyphs"
    );

    s.erase_entities(&[image]);
    let wires = s.entity_wires();
    let after = s.gather_text_verts(&wires, 2, 7, &depth_map);
    assert!(
        after.is_empty(),
        "the erased placeholder left {} glyph vertices on screen",
        after.vertices().count()
    );
}

/// A raster pointing at a path that cannot exist. `resolve_image` memoises
/// per path for the life of the process, so each test uses its own path and
/// cannot inherit another's cached answer.
fn broken_raster(tag: &str) -> document::entities::RasterImage {
    use document::entities::RasterImage;
    use document::types::Vector3;

    RasterImage::with_size(
        &format!("/nonexistent-ocs-test/{tag}/missing-reference.png"),
        Vector3::new(0.0, 0.0, 0.0),
        16.0,
        16.0,
        10.0,
        10.0,
    )
}

/// A sheet holds a handful of objects, so its seed labels lie far apart.
/// Objects added at its end must keep fitting, not run out of range after one
/// or two and relabel the whole drawing each time.
#[test]
fn a_sparse_block_takes_many_additions_at_its_end() {
    let mut order = super::seed_draw_depth_entries(vec![(1, 1), (2, 2), (3, 3)]);
    for handle in 4..2_000u64 {
        let position = order.len();
        let (label, half_label) = super::inserted_draw_depth_label(&order, position, 0)
            .unwrap_or_else(|| panic!("addition {handle} found no label"));
        assert!(label > order[position - 1].label, "labels must keep rising");
        order.push(super::draw_depth::DrawDepthEntry::new(handle, label, half_label, false));
    }
}

/// The soft edge of a line keeps what is drawn after it out of its pixels, so
/// the objects of one command reach the graphics card in their draw order.
#[test]
fn objects_added_together_reach_the_gpu_in_draw_order() {
    let line = |x: f64| {
        EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(x, 0.0, 0.0),
            document::types::Vector3::new(x, 10.0, 0.0),
        ))
    };
    let mut scene = Scene::new();
    scene.add_entity(line(0.0));
    let draw = |scene: &Scene| scene.model_tile_wires_arc(0, &Camera::default(), 1.0, 1.0).len();
    assert_eq!(draw(&scene), 1);

    let added: Vec<Handle> = (1..=64).map(|x| scene.add_entity(line(f64::from(x)))).collect();
    assert_eq!(draw(&scene), 65);

    let (_, patch) = scene
        .model_wire_patch_for(scene.tessellation.last_model_wire_gen.get())
        .expect("the lines are patched into the display");
    let uploaded: Vec<Handle> = patch.changes.iter().map(|&(handle, _)| handle).collect();
    assert_eq!(uploaded, added);
}

/// A layer, linetype or block just made is carried by nothing yet, so making
/// one neither redraws an object nor reads the whole drawing for the index.
#[test]
fn a_name_nothing_carries_redraws_nothing() {
    let on = |layer: &str| {
        let mut line = document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(10.0, 0.0, 0.0),
        );
        line.common.layer = layer.to_string();
        EntityType::Line(line)
    };
    let mut scene = Scene::new();
    let wall = scene.add_entity(on("Walls"));
    scene.invalidate_dependency_index();

    let epoch = scene.epochs.geometry_epoch;
    let new = ["New".to_string()];
    scene.invalidate_layer_dependencies(&new);
    scene.invalidate_linetype_dependencies(&new);
    assert!(scene.collect_block_dependent_handles(&new).is_empty());
    assert_eq!(scene.epochs.geometry_epoch, epoch);
    assert!(scene.caches.dependency_index_cache.borrow().is_none());

    // With the index at hand, what was drawn since stays out as well.
    let walls = ["WALLS".to_string()];
    assert!(scene.dependency_targets(dependencies::DependencyKind::Layer, &walls).renders_contain(&wall));
    let door = scene.add_entity(on("Doors"));
    let window = scene.add_entity(on("walls"));
    assert!(scene.caches.dependency_index_cache.borrow().is_some());
    let mut reached: Vec<_> =
        scene.dependency_targets(dependencies::DependencyKind::Layer, &walls).renders().collect();
    reached.sort();
    assert_eq!(reached, [wall, window]);
    let doors = scene.dependency_targets(dependencies::DependencyKind::Layer, &["Doors".to_string()]);
    assert_eq!(doors.renders().collect::<Vec<_>>(), [door]);
}

/// Additions that find no room in the draw order move the depths of the rest.
/// That says nothing about which objects follow the annotation scale.
#[test]
fn moved_draw_depths_leave_what_holds_no_depth() {
    let line = || {
        EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ))
    };
    let mut scene = Scene::new();
    scene.add_entities((0..3).map(|_| line()).collect());
    // As DRAWORDER leaves it: a few objects spread over the whole range.
    scene.bump_geometry_no_blocks();
    scene.draw_depth_map();
    let epoch = scene.epochs.geometry_epoch;
    scene.add_entities((0..3_000).map(|_| line()).collect());
    assert!(!scene.draw_depths_kept_since(epoch), "the additions found no room");
    let unchanged = |scene: &Scene| {
        scene.category_unchanged_since(epoch, CACHE_CATEGORY_ANNOTATIVE, |handle, _| {
            scene.session.document.get_entity(handle).is_some_and(|entity| {
                crate::scene::annotative::is_annotative(&scene.session.document, entity)
            })
        })
    };
    assert!(unchanged(&scene));
    assert!(!scene.category_cache_valid(epoch, CACHE_CATEGORY_TEXT, |_| false));
}


#[test]
fn refedit_reload_keeps_unrelated_geometry_and_updates_every_placement_in_draw_order() {
    // Placements of one block share the points of the one that is ready first.
    // On one thread that is the same placement in both sets compared here.
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    one.install(refedit_reload_matches_a_full_refresh);
}

fn refedit_reload_matches_a_full_refresh() {
    use document::entities::{Insert, Line};
    use document::objects::{ObjectType, SortEntitiesTable};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = |x| EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(x, 0.0, 0.0)));
    let insert = |name, x| EntityType::Insert(Box::new(Insert::new(name, Vector3::new(x, 0.0, 0.0))));
    scene.define_block_raw("Site2", Vector3::ZERO, vec![line(4.0)]);
    scene.define_block_raw("Site|Child", Vector3::ZERO, vec![line(1.0)]);
    scene.define_block_raw("Site", Vector3::ZERO, vec![insert("Site|Child", 0.0)]);
    scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref = true;
    scene.display_settings.display_options.xref = 50;
    let top = scene.add_entity(insert("Site", 0.0));
    let second = scene.add_entity(insert("Site", 20.0));
    scene.add_entity(insert("Site2", 40.0));
    let created = Default::default();
    assert!(block_service::purge_refedit_blocks(&mut scene, &created, Some("Site")).is_none());
    let _ = scene.entity_wires_arc();
    let original = scene.active_block_cache_arc();
    scene.set_refedit_hidden(Some(top));
    scene.begin_refedit_display(HashSet::default(), vec![]);
    let _ = scene.entity_wires_arc();

    // The reload replaces the members and imports their source draw order.
    let doc = &mut scene.session.document;
    let child = doc.block_records.get("Site|Child").unwrap();
    let owner = child.handle;
    let old = child.entity_handles[0];
    doc.remove_entity(old);
    let [a, b] = [12.0, 7.0].map(|x| {
        let mut entity = line(x);
        entity.common_mut().owner_handle = owner;
        doc.add_entity(entity).unwrap()
    });
    let mut order = SortEntitiesTable::for_block(owner);
    order.handle = doc.allocate_handle();
    order.add_entry(a, b);
    order.add_entry(b, a);
    doc.objects.insert(order.handle, ObjectType::SortEntitiesTable(order));
    let redraw = block_service::purge_refedit_blocks(&mut scene, &created, Some("SITE")).unwrap();
    assert_eq!(redraw.roots, std::collections::HashSet::from([top, second]));
    scene.set_refedit_keep(None);
    scene.set_refedit_hidden(None);
    scene.rebuild_after_refedit(Some(redraw));
    let updated = scene.entity_wires_arc().all();
    let depths = scene.draw_depth_map();
    assert!(!depths.contains_key(&old.value()));
    assert!(depths[&b.value()][0] < depths[&a.value()][0]);
    let current = scene.active_block_cache_arc();
    assert!(Arc::ptr_eq(original.defn("Site2").unwrap(), current.defn("Site2").unwrap()));
    assert!(!Arc::ptr_eq(original.defn("Site|Child").unwrap(), current.defn("Site|Child").unwrap()));
    scene.rebuild_derived_caches();
    let full = scene.entity_wires_arc().all();
    assert_eq!(updated.len(), full.len());
    assert!(updated.iter().zip(full.iter()).all(|(a, b)| {
        a.name == b.name && a.geom.same_geometry(&b.geom) && a.color == b.color
    }));
}

#[test]
fn refedit_reload_drops_cached_geometry_when_a_surviving_depth_moves() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    scene.define_block_raw("Site", Vector3::ZERO, vec![line()]);
    let top = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", Vector3::ZERO))));
    let _ = scene.entity_wires_arc();
    let generation = scene.draw_depth_generation();
    let first = scene.draw_depth_map()[&top.value()];
    // A copy left behind by REFSET changes model space, too.
    scene.add_entity(line());
    let redraw = block_service::purge_refedit_blocks(&mut scene, &Default::default(), Some("Site"));
    assert!(redraw.is_some());
    scene.rebuild_after_refedit(redraw);
    assert_ne!(first, scene.draw_depth_map()[&top.value()]);
    assert_ne!(generation, scene.draw_depth_generation());
}

#[test]
fn refedit_reload_uses_full_refresh_for_an_external_parent() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
    scene.define_block_raw("Site", Vector3::ZERO, vec![line]);
    scene.define_block_raw("Parent", Vector3::ZERO, vec![insert("Site")]);
    scene.add_entity(insert("Parent"));
    scene.add_entity(insert("Site"));
    let _ = scene.entity_wires_arc();
    let redraw = block_service::purge_refedit_blocks(&mut scene, &Default::default(), Some("Site"));
    assert!(redraw.is_none());
}

#[test]
fn refedit_checkout_keeps_existing_block_depths_and_admits_new_definitions() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    scene.define_block_raw("Existing", Vector3::ZERO, vec![line()]);
    // As in the host drawing, xref fading already keys the cache by background.
    scene.session.document.block_records.get_mut("Existing").unwrap().flags.is_xref = true;
    scene.display_settings.display_options.xref = 50;
    let insert = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Existing", Vector3::ZERO))));
    scene.add_entities((0..100).map(|_| line()).collect());
    let original = scene.active_block_cache_arc();
    let generation = scene.draw_depth_generation();
    let before = scene.draw_depth_map();
    let existing = original.defn("Existing").unwrap();

    crate::entities::doc_edit::define_block_raw_doc(
        &mut scene.session.document, "$0$Nested", Vector3::ZERO, &[line()],
    );
    let mut entities: Vec<_> = (0..3_999).map(|_| line()).collect();
    entities.push(EntityType::Insert(Box::new(Insert::new("$0$Nested", Vector3::ZERO))));
    let copies = scene.add_entities(entities);
    scene.set_refedit_hidden(Some(insert));
    scene.begin_refedit_display(copies.iter().copied().collect(), vec!["$0$Nested".into()]);

    let after = scene.draw_depth_map();
    assert_eq!(scene.draw_depth_generation(), generation);
    assert_eq!(before[&insert.value()], after[&insert.value()]);
    assert!(copies.windows(2).all(|pair| after[&pair[0].value()][0] < after[&pair[1].value()][0]));
    let nested = scene.session.document.block_records.get("$0$Nested").unwrap();
    assert!(nested.entity_handles.iter().all(|h| after.contains_key(&h.value())));
    assert!(!after.contains_key(&nested.block_entity_handle.value()));
    assert!(!after.contains_key(&nested.block_end_handle.value()));
    let cache = scene.active_block_cache_arc();
    assert!(cache.defn("$0$Nested").is_some());
    assert!(Arc::ptr_eq(existing, cache.defn("Existing").unwrap()));
}

#[test]
fn refedit_model_base_keeps_the_tile_annotation_context() {
    use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
    use document::entities::{Insert, Line, Text};
    use document::objects::Scale;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    scene.define_block_raw("Other", Vector3::ZERO, vec![line()]);
    let other = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Other", Vector3::ZERO))));
    let mut label = Text::new();
    label.value = "Site".into();
    let text = scene.add_entity(EntityType::Text(Box::new(label)));
    let doc = &mut scene.session.document;
    doc.header.current_annotation_scale = "1:50".into();
    let scale = ensure_scale_object(doc, &Scale::new("1:50", 1.0, 50.0));
    assert!(create_annotation_context(doc, text, scale));
    scene.bump_geometry();

    let _ = scene.entity_wires_arc();
    let guard = scene.tessellation.resident_tess_guard.get();
    assert!(scene.has_resident_tess_memo(other));
    let (_, _, excluded) = scene.model_base_wires(None).unwrap();
    assert!(excluded.contains(&text));
    assert_eq!(scene.tessellation.resident_tess_guard.get(), guard);
    // REFEDIT invalidates the dependency index. The next tile must not
    // interpret the base pass as a change of CANNOSCALE and evict Other.
    scene.invalidate_dependency_index();
    scene.discard_refedit_display();
    let _ = scene.entity_wires_arc();
    assert_eq!(scene.tessellation.resident_tess_guard.get(), guard);
}

#[test]
fn refedit_discard_reuses_unedited_blocks_and_removes_working_depths() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
    scene.define_block_raw("Other", Vector3::ZERO, vec![line()]);
    scene.define_block_raw("Site", Vector3::ZERO, vec![line()]);
    scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref = true;
    scene.display_settings.display_options.xref = 50;
    scene.add_entity(insert("Other"));
    let root = scene.add_entity(insert("Site"));
    let before = scene.entity_wires_arc().all();
    let original = scene.active_block_cache_arc();
    let generation = scene.draw_depth_generation();

    crate::entities::doc_edit::define_block_raw_doc(
        &mut scene.session.document, "$0$Tmp", Vector3::ZERO, &[line()],
    );
    let copies = scene.add_entities(vec![line(), insert("$0$Tmp")]);
    scene.set_refedit_hidden(Some(root));
    scene.begin_refedit_display(copies.iter().copied().collect(), vec!["$0$Tmp".into()]);
    let _ = scene.entity_wires_arc();
    let nested = scene.session.document.block_records.get("$0$Tmp").unwrap().entity_handles[0];
    assert!(scene.draw_depth_map().contains_key(&nested.value()));

    scene.erase_entities(&copies);
    block_service::purge_created_blocks(&mut scene, &std::collections::HashSet::from(["$0$Tmp"]));
    scene.set_refedit_hidden(None);
    scene.discard_refedit_display();
    let after = scene.entity_wires_arc().all();
    let current = scene.active_block_cache_arc();
    let depths = scene.draw_depth_map();
    assert_eq!(scene.draw_depth_generation(), generation);
    assert!(copies.iter().all(|h| !depths.contains_key(&h.value())));
    assert!(!depths.contains_key(&nested.value()));
    assert!(Arc::ptr_eq(original.defn("Other").unwrap(), current.defn("Other").unwrap()));
    assert!(current.defn("$0$Tmp").is_none());
    assert_eq!(before.len(), after.len());
    assert!(before.iter().zip(after.iter()).all(|(a, b)| {
        a.name == b.name && a.geom.same_geometry(&b.geom) && a.color == b.color
    }));
}
