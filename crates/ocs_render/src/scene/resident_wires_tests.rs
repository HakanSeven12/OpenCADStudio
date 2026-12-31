use super::*;

#[test]
fn idle_wire_count_follows_roles_replacements_and_in_place_edits() {
    let mut last = None;
    let mut list = Arc::new(vec![WireModel::default()]);
    let mut cost = |list: &Arc<Vec<WireModel>>, base, value| {
        IdleWireCharge::get(&mut last, || std::iter::once((base, list)), || value)
    };
    assert_eq!(cost(&list, true, 0), 0);
    assert_eq!(cost(&list, false, 10), 10);
    assert_eq!(cost(&list, false, 20), 10);
    Arc::make_mut(&mut list)[0].name = "edited".into();
    assert_eq!(cost(&list, false, 30), 30);
    let weak = Arc::downgrade(&list);
    drop(list);
    assert!(weak.upgrade().is_none());
    let replacement = Arc::new(vec![WireModel::default()]);
    assert_eq!(cost(&replacement, false, 40), 40);
    assert_eq!(IdleWireCharge::get(&mut last, std::iter::empty, || 0), 0);
}

#[test]
fn shared_model_headroom_is_bounded_and_requires_free_memory() {
    const GB: u64 = 1 << 30;
    assert_eq!(shared_model_headroom(0, Some(GB)), 0);
    assert_eq!(shared_model_headroom(32 * GB, None), 0);
    assert_eq!(shared_model_headroom(32 * GB, Some(2 * GB)), 0);
    assert_eq!(shared_model_headroom(32 * GB, Some(5 * GB / 2)), 128 << 20);
    assert_eq!(
        shared_model_headroom(32 * GB, Some(7 * GB)),
        IDLE_CPU_VIEW_BUDGET
    );
}

#[test]
fn idle_views_stay_only_while_a_quarter_of_the_memory_is_free() {
    const GB: u64 = 1 << 30;
    assert_eq!(roomy_view_budget(30 * GB, Some(15 * GB)) as u64, 5 * GB);
    assert_eq!(roomy_view_budget(30 * GB, Some(7 * GB)), 0);
    assert_eq!(roomy_view_budget(30 * GB, None), 0);
    assert_eq!(roomy_view_budget(0, Some(GB)), 0);
}

#[test]
fn resident_budget_retires_only_unusable_primary_pick_indices() {
    use crate::scene::pick::interaction_index::InteractionIndex;

    let mut scene = Scene::new();
    let wires = Arc::new(vec![WireModel::solid(
        "1".into(),
        vec![[0., 0., 0.], [1., 0., 0.]],
        [1.; 4],
        false,
    )]);
    let index = Arc::new(InteractionIndex::build(&wires));
    let epoch = scene.epochs.geometry_epoch;
    scene.cache_interaction_index(epoch, Arc::clone(&wires), Arc::clone(&index));
    assert!(index.estimated_bytes() > 0);
    assert_eq!(scene.current_pick_index_bytes(), index.estimated_bytes());
    assert!(Arc::ptr_eq(
        &scene.cached_interaction_index(&wires).unwrap(),
        &index
    ));

    scene.epochs.geometry_epoch += 1;
    assert_eq!(scene.current_pick_index_bytes(), 0);
    assert!(scene.caches.interaction_index_cache.borrow().is_empty());
    let base = scene.caches.interaction_base_index_cache.borrow();
    assert!(Arc::ptr_eq(&base.as_ref().unwrap().2, &index));
    drop(base);

    scene.cache_interaction_index(scene.epochs.geometry_epoch, wires, index);
    assert_eq!(scene.current_pick_index_bytes(), 0);
    assert!(scene.caches.interaction_index_cache.borrow().is_empty());
}
