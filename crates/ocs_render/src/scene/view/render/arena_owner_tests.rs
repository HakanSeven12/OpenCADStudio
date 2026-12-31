use super::{earlier_arena_owner, physical_viewport, render_signature};
use iced::{Rectangle, Size};

/// A view over the shared base draws again when the base or its overlay
/// changes, even if its own set (left unstyled under a plot style) does
/// not: another plot style recolours only the base and the overlay.
#[test]
fn a_view_over_a_new_base_or_overlay_draws_again() {
    let (scene, _, _) = crate::scene::plot_style_base_tests::sheet(true);
    let primitive = crate::scene::base_walk_tests::frame(&scene);
    let view = primitive
        .viewports
        .iter()
        .find(|view| view.arena_base.is_some())
        .expect("a viewport over the base")
        .clone();
    let placement = physical_viewport(
        Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 },
        Size::new(100, 100),
    );
    let signature = |view: &super::ViewportData| render_signature(view, &placement, false, false);
    let before = signature(&view);
    let mut new_base = view.clone();
    new_base.arena_base.as_mut().unwrap().content_id ^= 1;
    assert_ne!(signature(&new_base), before, "a new base draws the view again");
    let mut new_overlay = view.clone();
    new_overlay.arena_base.as_mut().unwrap().overlay_id ^= 2;
    assert_ne!(signature(&new_overlay), before, "a new overlay draws the view again");
    assert_eq!(signature(&view.clone()), before, "the same view keeps its frame");
}

#[test]
fn moving_one_view_keeps_the_other_model_frames_until_a_real_edit() {
    let (mut scene, _, views) = crate::scene::plot_style_base_tests::sheet(false);
    scene.session.active_viewport = Some(views[0]);
    let bounds = Rectangle::with_size(Size::new(1000.0, 400.0));
    let signatures = |scene: &crate::scene::Scene| {
        let frame = crate::scene::base_walk_tests::frame(scene);
        frame.frame_signatures(bounds)
            .into_iter()
            .zip(&frame.viewports)
            .filter_map(|(sig, view)| view.content_viewport.then_some(sig))
            .collect::<Vec<_>>()
    };
    let before = signatures(&scene);
    assert_eq!(before.len(), views.len());
    scene.pan_active_viewport(10.0, 2.0, bounds);
    scene.zoom_active_viewport(1.0, None);
    let after = signatures(&scene);
    assert_eq!(before.iter().zip(&after).filter(|(a, b)| a != b).count(), 1);
    scene.bump_geometry();
    let edited = signatures(&scene);
    assert!(after.iter().zip(edited).all(|(a, b)| *a != b));
}

#[test]
fn a_viewport_borrows_from_the_first_that_holds_the_arena() {
    // Slot 1 shows content 28 but kept its frame, holding the arena of 20;
    // slot 4 built 28.
    let earlier = [(28, 1), (28, 4)];
    let owns = |slot: usize| slot == 4;
    assert_eq!(earlier_arena_owner(earlier.into_iter(), 28, owns), Some(4));
}

#[test]
fn no_viewport_holding_the_arena_leaves_none_to_borrow_from() {
    let earlier = [(28, 1), (20, 2)];
    assert_eq!(earlier_arena_owner(earlier.into_iter(), 28, |slot| slot == 2), None);
}
