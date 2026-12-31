//! The plain points of a drawing are rows of a table and no wires. Whatever
//! reads them (drawing, picks, snaps, plots) has to give what it gave when
//! each point was a wire.
//!
//! The comparisons draw the same points twice. A point with a thickness is
//! none a table can hold and stays a wire, so [`Kind::Wire`] gives every point
//! a thickness far too small to be seen.

use document::entities::{Line, Point, Viewport};
use document::types::{Color, Vector3};
use document::{EntityType, Handle};
use iced::Rectangle;

use super::*;
use crate::entities::transform::EntityTransform;
use crate::scene::base_walk_tests::{add_fence_linetype, add_layer};
use crate::scene::pick::hit_test;
use crate::scene::point_table::PointTable;
use crate::snap::{SnapType, Snapper};

const BOUNDS: Rectangle = Rectangle {
    x: 0.0,
    y: 0.0,
    width: 400.0,
    height: 300.0,
};

/// Every shape `PDMODE` can give: the figure in the low bits, a circle (32)
/// and a square (64) around it.
fn modes() -> impl Iterator<Item = i16> {
    [0, 32, 64, 96]
        .into_iter()
        .flat_map(|frame| (0..5).map(move |figure| frame + figure))
}

/// An absolute size, a share of the view's height, and the default share.
const SIZES: [f64; 3] = [2.5, -6.0, 0.0];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Row,
    Wire,
}

fn point(kind: Kind, x: f64, y: f64, z: f64) -> Point {
    let mut point = Point::new();
    point.location = Vector3::new(x, y, z);
    if kind == Kind::Wire {
        point.thickness = 1e-11;
    }
    point
}

/// A 7 x 7 field of points 10 apart, some of them definition points, some
/// coloured, some above the plane.
fn field(kind: Kind, mode: i16, size: f64) -> Scene {
    let mut scene = Scene::new();
    add_layer(&mut scene, "DEFPOINTS");
    add_layer(&mut scene, "SURVEY");
    scene.session.document.header.point_display_mode = mode;
    scene.session.document.header.point_display_size = size;
    for at in 0..49 {
        let mut point = point(
            kind,
            f64::from(at % 7) * 10.0,
            f64::from(at / 7) * 10.0,
            f64::from(at % 3) * 4.0,
        );
        match at % 5 {
            0 => point.common.layer = "DEFPOINTS".into(),
            1 | 2 => point.common.layer = "SURVEY".into(),
            _ => point.common.color = Color::from_index(1 + at % 2),
        }
        scene.add_entity(EntityType::Point(point));
    }
    look_at_the_field(&scene, Seen::Flat);
    scene
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Flat,
    Tilted,
    Perspective,
}

fn look_at_the_field(scene: &Scene, seen: Seen) {
    let mut camera = scene.view_state.camera.borrow_mut();
    camera.fit_to_bounds(
        glam::Vec3::new(-10.0, -10.0, 0.0),
        glam::Vec3::new(70.0, 70.0, 8.0),
        BOUNDS.width / BOUNDS.height,
    );
    if seen != Seen::Flat {
        camera.orbit(60.0, 45.0, None);
    }
    if seen == Seen::Perspective {
        camera.projection = crate::scene::view::camera::Projection::Perspective;
    }
}

fn view(scene: &Scene) -> (glam::Mat4, glam::DVec3) {
    let camera = scene.view_state.camera.borrow();
    (camera.view_proj_rte(BOUNDS), camera.eye())
}

fn cursor(scene: &Scene, at: iced::Point) -> glam::DVec3 {
    scene
        .view_state
        .camera
        .borrow()
        .pick_on_target_plane(at, BOUNDS)
}

/// All a reader takes from the wire of a point. A wire may hold its snap point
/// or say that it follows from its lines, and keep or leave out zeros.
fn told(wire: &WireModel) -> String {
    let residuals: Vec<[f32; 3]> = (0..wire.points.len())
        .map(|at| wire.points_low.get(at).unwrap_or_default())
        .map(|low| low.map(|v| if v.is_finite() { v + 0.0 } else { 0.0 }))
        .collect();
    let snaps: Vec<_> = wire.iter_snap_points().collect();
    format!(
        "{:?}",
        (
            (
                &wire.name,
                wire.color,
                wire.aci,
                wire.line_weight_px,
                wire.aabb
            ),
            (&wire.points[..], residuals, wire.point_marker.as_deref()),
            (snaps, wire.effective_layer_str()),
            (
                wire.plot_visible,
                wire.display_visible,
                wire.reference_only,
                wire.pattern_length()
            ),
        )
    )
}

fn sorted<T: Ord>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut items: Vec<T> = items.into_iter().collect();
    items.sort();
    items
}

fn all_told(scene: &Scene) -> Vec<String> {
    sorted(scene.entity_wires_arc().all().iter().map(told))
}

/// Runs `test` on both kinds of every field.
fn both_kinds<T: PartialEq + std::fmt::Debug>(seen: Seen, test: impl Fn(&Scene) -> T) {
    for mode in modes() {
        for size in SIZES {
            let [rows, wires] = [Kind::Row, Kind::Wire].map(|kind| field(kind, mode, size));
            let set = rows.entity_wires_arc();
            assert_eq!(
                (set.wires.len(), set.points.len()),
                (0, 49),
                "all points are rows"
            );
            assert!(
                wires.entity_wires_arc().points.is_empty(),
                "no point is a row"
            );
            for scene in [&rows, &wires] {
                look_at_the_field(scene, seen);
            }
            assert_eq!(
                test(&rows),
                test(&wires),
                "PDMODE {mode} PDSIZE {size} {seen:?}"
            );
        }
    }
}

#[test]
fn a_row_gives_the_wire_the_point_had() {
    both_kinds(Seen::Flat, all_told);
}

/// Cursors over the points, on and beside their glyphs.
fn cursors(scene: &Scene) -> Vec<iced::Point> {
    let (view_rot, eye) = view(scene);
    let mut out = Vec::new();
    for handle in [0usize, 8, 17, 24, 31, 48] {
        let world = glam::DVec3::new(
            (handle % 7) as f64 * 10.0,
            (handle / 7) as f64 * 10.0,
            (handle % 3) as f64 * 4.0,
        );
        let at = hit_test::world_to_screen(world, view_rot, eye, BOUNDS);
        for (dx, dy) in [
            (0.0, 0.0),
            (4.0, 0.0),
            (6.5, 6.5),
            (0.0, -9.0),
            (-11.0, 3.0),
            (17.0, 17.0),
        ] {
            out.push(iced::Point::new(at.x + dx, at.y + dy));
        }
    }
    out
}

fn clicked(scene: &Scene) -> Vec<Vec<String>> {
    let (view_rot, eye) = view(scene);
    let depths = scene.draw_depth_map();
    cursors(scene)
        .into_iter()
        .map(|at| {
            let world = cursor(scene, at);
            let picked = scene.interaction_pick_candidates_near(
                scene.hit_test_wires(),
                world,
                view_rot,
                eye,
                BOUNDS,
                6.0,
            );
            let unindexed = scene
                .hit_test_wires()
                .near(world, 6.0, view_rot, eye, BOUNDS);
            let front = |wires: &InteractionCandidates| {
                hit_test::click_hit(
                    at,
                    wires,
                    hit_test::PaneView { bounds: BOUNDS, view_rot, eye },
                    false,
                    3.0,
                    &depths,
                )
                    .map(str::to_string)
            };
            assert_eq!(front(&picked), front(&unindexed));
            let mut hits: Vec<String> =
                hit_test::click_hits_all(at, &picked, view_rot, eye, BOUNDS, false, 3.0)
                    .into_iter()
                    .map(str::to_string)
                    .collect();
            hits.sort();
            hits.extend(front(&picked));
            hits
        })
        .collect()
}

#[test]
fn a_click_finds_the_same_points() {
    both_kinds(Seen::Flat, clicked);
    both_kinds(Seen::Tilted, clicked);
    both_kinds(Seen::Perspective, clicked);
}

fn snapped(scene: &Scene) -> Vec<Option<(SnapType, [i64; 3])>> {
    let (view_rot, eye) = view(scene);
    let mut snapper = Snapper::default();
    snapper.snap_enabled = true;
    let mut out = Vec::new();
    for only in [
        None,
        Some(SnapType::Node),
        Some(SnapType::Nearest),
        Some(SnapType::Endpoint),
    ] {
        if let Some(only) = only {
            snapper.enabled = [only].into_iter().collect();
        }
        for at in cursors(scene) {
            let world = cursor(scene, at);
            let wires = scene.interaction_candidates_near(
                scene.hit_test_wires(),
                world,
                view_rot,
                eye,
                BOUNDS,
                snapper.osnap_radius_px,
            );
            let hit = snapper.snap(
                crate::snap::SnapView {
                    cursor_world: world,
                    cursor_screen: at,
                    view_rot,
                    eye,
                    bounds: BOUNDS,
                },
                &wires,
                glam::Vec3::ZERO,
                (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z),
                None,
            );
            out.push(hit.map(|hit| {
                (
                    hit.snap_type,
                    hit.world.to_array().map(|v| (v * 1e4).round() as i64),
                )
            }));
        }
    }
    out
}

#[test]
fn a_snap_lands_on_the_same_spot() {
    both_kinds(Seen::Flat, snapped);
    both_kinds(Seen::Tilted, snapped);
    both_kinds(Seen::Perspective, snapped);
}

/// The points windows, crossings, lassos and fences catch, small ones that cut
/// glyphs and one over the whole field.
fn caught(scene: &Scene) -> Vec<Vec<Handle>> {
    let (view_rot, eye) = view(scene);
    let mut out = Vec::new();
    for ([ax, ay], [bx, by]) in [
        ([100.0, 80.0], [260.0, 210.0]),
        ([150.0, 100.0], [171.0, 260.0]),
        ([-50.0, -50.0], [450.0, 350.0]),
        ([201.0, 140.0], [204.0, 143.0]),
    ] {
        let (a, b) = (iced::Point::new(ax, ay), iced::Point::new(bx, by));
        let corners = [a, iced::Point::new(bx, ay), b, iced::Point::new(ax, by)];
        for crossing in [false, true] {
            for open_fence in [false, true] {
                out.push(sorted(scene.path_hit_handles(
                    &corners,
                    crossing,
                    open_fence,
                    scene.whole_hit_test_wires(),
                    view_rot,
                    eye,
                    BOUNDS,
                    |at| cursor(scene, at),
                )));
            }
            let WireSet { wires, points } = scene.whole_hit_test_wires();
            let named = |wires: &Vec<WireModel>| -> Vec<Handle> {
                hit_test::box_hit(a, b, crossing, wires, view_rot, eye, BOUNDS)
                    .into_iter()
                    .filter_map(Scene::handle_from_wire_name)
                    .collect()
            };
            let mut hits = named(&wires);
            let world = corners.map(|at| cursor(scene, at));
            let area = PointArea {
                aabb: world.iter().fold(
                    [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ],
                    |[x0, y0, x1, y1], at| [x0.min(at.x), y0.min(at.y), x1.max(at.x), y1.max(at.y)],
                ),
                rect: [ax, ay, bx, by],
                view_rot,
                eye,
                bounds: BOUNDS,
            };
            let mut near = points.handles_near(&area);
            hits.extend(points.handles_hit(&area, true, None, named));
            near.sort();
            assert!(
                points.is_empty() || hits.iter().all(|hit| near.binary_search(hit).is_ok()),
                "what a box catches is near it"
            );
            out.push(sorted(hits));
        }
    }
    out
}

#[test]
fn a_box_a_lasso_and_a_fence_catch_the_same_points() {
    both_kinds(Seen::Flat, caught);
    both_kinds(Seen::Tilted, caught);
    both_kinds(Seen::Perspective, caught);
}

/// While the index of the lines is still being built, a hover finds the points
/// and still counts as unanswered, so the lines are asked for again.
#[test]
fn a_hover_that_waits_for_the_index_has_the_points_already() {
    use crate::scene::pick::interaction_index::InteractionCandidates;
    let scene = field(Kind::Row, 3, 2.5);
    let WireSet { wires, points } = scene.whole_hit_test_wires();
    let waiting = InteractionCandidates::pending(wires);
    assert!(waiting.is_pending() && waiting.is_empty());
    let waiting = waiting.with_points(points.wires());
    assert!(waiting.is_pending());
    assert_eq!(waiting.len(), 49);
}

#[test]
fn a_point_a_row_cannot_describe_stays_a_wire() {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    scene.session.document.header.point_display_mode = 3;
    let mut stays = Vec::new();
    let add = |scene: &mut Scene, change: &dyn Fn(&mut Point)| {
        let mut point = point(Kind::Row, 1.0, 2.0, 0.0);
        change(&mut point);
        scene.add_entity(EntityType::Point(point))
    };
    stays.push(add(&mut scene, &|point| point.thickness = 3.0));
    stays.push(add(&mut scene, &|point| {
        point.normal = Vector3::new(0.0, 0.0, -1.0)
    }));
    stays.push(add(&mut scene, &|point| {
        point.normal = Vector3::new(0.0, 1.0, 0.0)
    }));
    stays.push(add(&mut scene, &|point| point.x_axis_angle = 0.5));
    stays.push(add(&mut scene, &|point| {
        point.common.linetype = "FENCE".into()
    }));
    let row = add(&mut scene, &|_| {});
    let set = scene.entity_wires_arc();
    for handle in stays {
        assert!(!set.points.contains(&handle) && !set.wires_of(handle).is_empty());
    }
    assert_eq!(
        set.points.rows().map(|row| row.handle).collect::<Vec<_>>(),
        [row]
    );
}

#[test]
fn the_points_of_a_block_definition_stay_on_wires() {
    let mut scene = Scene::new();
    scene
        .define_block_from_owned_entities(
            vec![EntityType::Point(point(Kind::Row, 0.0, 0.0, 0.0))],
            "MARK",
            glam::DVec3::ZERO,
        )
        .expect("the definition is created");
    let placed = scene.add_entity(EntityType::Insert(Box::new(document::entities::Insert::new(
        "MARK",
        Vector3::ZERO,
    ))));
    let set = scene.entity_wires_arc();
    assert!(set.points.is_empty());
    assert!(!set.wires_of(placed).is_empty());
}

fn line(y: f64) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(0.0, y, 0.0),
        Vector3::new(60.0, y, 0.0),
    ))
}

/// Checks that the set the scene brought up to date by patches says what a
/// newly built one does.
fn assert_as_built_anew(scene: &mut Scene, patches: &mut u64, step: &str) {
    let hits = scene.tessellation.resident_patch_hits.get();
    let patched = all_told(scene);
    if scene.tessellation.resident_patch_hits.get() > hits {
        *patches += 1;
    }
    scene.tessellation.resident_wire_sets.borrow_mut().clear();
    scene.tessellation.resident_tess_memo.borrow_mut().clear();
    *scene.tessellation.wire_cache.borrow_mut() = None;
    assert_eq!(patched, all_told(scene), "{step}");
}

#[test]
fn edits_of_points_are_patched_into_the_table() {
    let mut scene = field(Kind::Row, 34, 2.0);
    for y in 0..4 {
        scene.add_entity(line(f64::from(y)));
    }
    let handles: Vec<Handle> = sorted(scene.entity_wires_arc().points.rows().map(|row| row.handle));
    let mut patches = 0;

    let added = scene.add_entity(EntityType::Point(point(Kind::Row, 100.0, 100.0, 0.0)));
    assert_as_built_anew(&mut scene, &mut patches, "a point added");
    assert!(scene.entity_wires_arc().points.contains(&added));

    scene.transform_entities(
        &handles[3..9],
        &EntityTransform::Translate(glam::DVec3::new(5.0, 1.0, 0.0)),
    );
    assert_as_built_anew(&mut scene, &mut patches, "points moved");

    let erased = &handles[10..15];
    let images: Vec<_> = erased
        .iter()
        .map(|handle| scene.session.document.get_entity_arc(*handle).unwrap())
        .collect();
    scene.erase_entities(erased);
    assert_as_built_anew(&mut scene, &mut patches, "points erased");
    assert_eq!(scene.entity_wires_arc().points.len(), 45);
    assert_eq!(scene.restore_erased_entities(images).len(), 5);
    assert_as_built_anew(&mut scene, &mut patches, "points brought back");
    assert_eq!(scene.entity_wires_arc().points.len(), 50);

    // The originals of a drag make room for its preview.
    scene.set_command_preview_hidden(&handles[20..23]);
    assert_as_built_anew(&mut scene, &mut patches, "originals hidden");
    assert_eq!(scene.entity_wires_arc().points.len(), 47);
    scene.set_command_preview_hidden(&[]);
    assert_as_built_anew(&mut scene, &mut patches, "originals back");
    assert_eq!(scene.entity_wires_arc().points.len(), 50);

    let mut scene_layer = |color: Option<i16>, on: Option<bool>| {
        let layer = scene.session.document.layers.get_mut("SURVEY").unwrap();
        if let Some(color) = color {
            layer.color = Color::from_index(color);
        }
        if let Some(on) = on {
            layer.flags.off = !on;
        }
        if color.is_some() {
            scene.invalidate_layer_dependencies(&["SURVEY".to_string()]);
        } else {
            scene.invalidate_layer_visibility(&["SURVEY".to_string()]);
        }
        assert_as_built_anew(&mut scene, &mut patches, "a layer changed");
        scene.entity_wires_arc().points.len()
    };
    assert_eq!(scene_layer(Some(3), None), 50);
    let hidden = scene_layer(None, Some(false));
    assert_eq!(
        hidden,
        50 - 20,
        "the 20 points on the layer are gone with it"
    );
    assert_eq!(scene_layer(None, Some(true)), 50);
    assert!(
        patches >= 8,
        "edits are patched in, not built anew ({patches} were)"
    );
}

#[test]
fn a_new_glyph_changes_no_row() {
    let mut scene = field(Kind::Row, 0, 0.0);
    let before = scene.entity_wires_arc();
    scene.session.document.header.point_display_mode = 35;
    scene.session.document.header.point_display_size = 4.0;
    scene.bump_geometry();
    let after = scene.entity_wires_arc();
    assert_ne!(before.points.content_gen(), after.points.content_gen());
    let place = |set: &WireSet| {
        sorted(
            set.points
                .rows()
                .map(|row| (row.handle, format!("{:?}", row.location))),
        )
    };
    assert_eq!(place(&before), place(&after));
    let wanted = field(Kind::Row, 35, 4.0);
    assert_eq!(all_told(&scene), all_told(&wanted));
}

/// A sheet of viewports onto a field of points, `(centre, view height, frozen
/// layers)` each. The viewports draw the model from one shared base: a fence
/// is in it, whose pattern each of them walks at a scale of its own.
fn sheet(kind: Kind, mode: i16, size: f64, views: &[(f64, f64, &[&str])]) -> (Scene, Vec<Handle>) {
    let mut scene = field(kind, mode, size);
    add_fence_linetype(&mut scene);
    let mut fence = line(75.0);
    fence.common_mut().linetype = "FENCE".into();
    scene.add_entity(fence);
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let handles = views
        .iter()
        .map(|&(x, view_height, frozen)| {
            let mut viewport = Viewport::new();
            viewport.center = Vector3::new(x, 0.0, 0.0);
            viewport.width = 40.0;
            viewport.height = 40.0;
            viewport.view_target = Vector3::new(30.0, 30.0, 0.0);
            viewport.view_height = view_height;
            viewport.frozen_layers = frozen
                .iter()
                .map(|name| scene.session.document.layers.get(name).unwrap().handle)
                .collect();
            scene.add_entity(EntityType::Viewport(Box::new(viewport)))
        })
        .collect();
    (scene, handles)
}

/// The layers of the points a frame of the sheet draws in each viewport over
/// the shared base, and the table each draws.
fn drawn_over_the_base(scene: &Scene) -> Vec<(Vec<String>, Arc<PointTable>)> {
    let frame = crate::scene::base_walk_tests::frame(scene);
    frame
        .viewports
        .iter()
        .filter(|viewport| viewport.arena_base.is_some())
        .map(|viewport| {
            let points = &viewport.points;
            let mut layers = sorted(
                points
                    .rows()
                    .map(|row| points.styles()[row.style as usize].layer().to_string()),
            );
            layers.dedup();
            (layers, Arc::clone(points))
        })
        .collect()
}

/// A viewport draws the base of the model and hides from it what it freezes.
/// The points are no wires of that base, so the point pass has to hide them.
#[test]
fn a_viewport_freezing_the_points_layer_shows_none_of_them_over_the_shared_base() {
    let (scene, handles) = sheet(
        Kind::Row,
        3,
        1.0,
        &[
            (-20.0, 90.0, &[]),
            (30.0, 90.0, &["SURVEY"]),
            (80.0, 45.0, &["SURVEY"]),
        ],
    );
    let drawn = drawn_over_the_base(&scene);
    assert_eq!(drawn.len(), 3, "all three viewports draw from the base");
    assert_eq!(drawn[0].0, ["0", "DEFPOINTS", "SURVEY"]);
    assert_eq!(
        drawn[1].0,
        ["0", "DEFPOINTS"],
        "SURVEY is frozen in the second viewport"
    );
    assert_eq!(drawn[2].0, ["0", "DEFPOINTS"]);
    assert!(
        Arc::ptr_eq(&drawn[1].1, &drawn[2].1),
        "viewports freezing the same layers draw one table"
    );
    // Picks and snaps through the viewport miss them as well.
    let seen = |viewport| {
        scene
            .model_wires_for_viewport_arc(viewport, 0.0)
            .points
            .len()
    };
    assert_eq!(
        handles.iter().map(|&at| seen(at)).collect::<Vec<_>>(),
        [49, 29, 29]
    );
}

/// Freezing the layer later, with the base drawn already.
#[test]
fn freezing_the_points_layer_in_a_viewport_hides_them_in_that_viewport_only() {
    let (mut scene, handles) = sheet(Kind::Row, 3, 1.0, &[(-20.0, 90.0, &[]), (30.0, 90.0, &[])]);
    let count = |scene: &Scene| {
        drawn_over_the_base(scene)
            .iter()
            .map(|(_, points)| points.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(count(&scene), [49, 49]);
    let survey = scene.session.document.layers.get("SURVEY").unwrap().handle;
    let Some(EntityType::Viewport(viewport)) = scene.session.document.get_entity_mut(handles[1])
    else {
        panic!("a viewport");
    };
    viewport.frozen_layers = vec![survey];
    scene.bump_geometry();
    assert_eq!(count(&scene), [49, 29]);
}

/// The size stays relative in the table, which every view shares, and each view
/// makes of it a share of the height it shows: on a sheet the glyphs of two
/// viewports at different scales have one size.
#[test]
fn a_relative_size_is_a_share_of_each_views_own_height() {
    let views: &[(f64, f64, &[&str])] = &[(-20.0, 90.0, &[]), (30.0, 900.0, &[])];
    let plotted = [Kind::Row, Kind::Wire].map(|kind| {
        let (scene, _) = sheet(kind, 3, -10.0, views);
        if kind == Kind::Row {
            let drawn = drawn_over_the_base(&scene);
            assert!(
                Arc::ptr_eq(&drawn[0].1, &drawn[1].1),
                "both views draw one table"
            );
            assert_eq!(drawn[0].1.glyph().size, -10.0);
            assert!(drawn[0].1.glyph_is_relative());
            let grown = drawn[0].1.reach(900.0) / drawn[0].1.reach(90.0);
            assert!((grown - 10.0).abs() < 1e-6, "{grown}");
        }
        let (_, projected) = scene.plot_wire_groups(None);
        projected
    });
    let glyphs = |wires: &[WireModel]| {
        sorted(
            wires
                .iter()
                .map(|wire| format!("{} {:?} {:?}", wire.name, wire.points, wire.color)),
        )
    };
    assert_eq!(
        glyphs(&plotted[0]),
        glyphs(&plotted[1]),
        "the plot draws the points as before"
    );
    // The arms of the diagonal cross are 10% of the 40 units each viewport is
    // high, so the cross is that times the sine of 45 degrees high.
    let high = 4.0 * std::f32::consts::FRAC_1_SQRT_2;
    let spans = |centre: f32| {
        let mut spans: Vec<f32> = plotted[0]
            .iter()
            .filter(|wire| wire.points.iter().any(|at| (at[0] - centre).abs() < 20.0))
            .map(|wire| {
                let ys = || wire.points.iter().map(|at| at[1]).filter(|y| y.is_finite());
                ys().fold(f32::MIN, f32::max) - ys().fold(f32::MAX, f32::min)
            })
            .collect();
        spans.sort_by(f32::total_cmp);
        spans
    };
    for centre in [-20.0, 30.0] {
        let spans = spans(centre);
        let middle = spans[spans.len() / 2];
        assert!(
            (middle - high).abs() < 1e-3,
            "{middle} high in the viewport at {centre}"
        );
    }
}

#[test]
fn a_plot_draws_the_points_of_the_model_and_of_a_viewport_as_before() {
    let views: &[(f64, f64, &[&str])] = &[(-20.0, 90.0, &[]), (30.0, 45.0, &["SURVEY"])];
    for mode in [0, 2, 35, 98] {
        for size in SIZES {
            let plots = [Kind::Row, Kind::Wire].map(|kind| {
                let (scene, _) = sheet(kind, mode, size, views);
                let (_, through) = scene.plot_wire_groups(None);
                let (model, _) = field(kind, mode, size).plot_wire_groups(None);
                [through, model].map(|wires| sorted(wires.iter().map(told)))
            });
            assert!(!plots[0][0].is_empty() && !plots[0][1].is_empty());
            assert_eq!(plots[0], plots[1], "PDMODE {mode} PDSIZE {size}");
        }
    }
}

/// The bounds a zoom to the extents goes to.
#[test]
fn the_extents_hold_the_points_as_before() {
    both_kinds(Seen::Flat, |scene| {
        // The wire of a point holds a corner in single precision.
        let extents = scene.model_space_extents();
        format!("{:?}", extents.map(|(lo, hi)| (lo.as_vec3(), hi.as_vec3())))
    });
}

/// A marker is a thin line whatever lineweight its point, its layer or the
/// block reference holding it has.
#[test]
fn a_point_marker_has_no_lineweight() {
    use document::entities::Insert;
    use document::tables::BlockRecord;
    use document::types::LineWeight;

    for kind in [Kind::Row, Kind::Wire] {
        let mut scene = Scene::new();
        add_layer(&mut scene, "BOLD");
        let document = &mut scene.session.document;
        document.header.point_display_mode = 35;
        document.header.point_display_size = 2.0;
        document.layers.get_mut("BOLD").unwrap().line_weight = LineWeight::Value(100);
        let mut block = BlockRecord::new("MARK");
        block.handle = document.allocate_handle();
        let owner = block.handle;
        document.block_records.add(block).unwrap();

        let weights = [LineWeight::Value(100), LineWeight::ByLayer, LineWeight::ByBlock];
        for (at, weight) in weights.into_iter().enumerate() {
            let mut own = point(kind, at as f64 * 10.0, 0.0, 0.0);
            own.common.layer = "BOLD".into();
            own.common.line_weight = weight;
            let mut member = own.clone();
            scene.add_entity(EntityType::Point(own));
            // On layer 0 a member takes the layer of the reference.
            member.common.layer = "0".into();
            member.common.owner_handle = owner;
            scene.session.document.add_entity(EntityType::Point(member)).unwrap();
        }
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0));
        line.common.layer = "0".into();
        line.common.owner_handle = owner;
        scene.session.document.add_entity(EntityType::Line(line)).unwrap();
        let mut insert = Insert::new("MARK", Vector3::new(0.0, 20.0, 0.0));
        insert.common.layer = "BOLD".into();
        insert.common.line_weight = LineWeight::Value(100);
        scene.add_entity(EntityType::Insert(Box::new(insert)));

        let (wires, _) = scene.plot_wire_groups(None);
        let (thin, bold): (Vec<_>, Vec<_>) = wires
            .iter()
            .filter(|wire| !wire.points.is_empty())
            .partition(|wire| wire.line_weight_px == 0.0);
        let what: Vec<_> = wires
            .iter()
            .map(|wire| (wire.line_weight_px, wire.points.len()))
            .collect();
        assert!(thin.len() >= 4, "{what:?}");
        // Only the block's line is bold.
        assert_eq!(bold.len(), 1, "{what:?}");
        assert!(bold[0].line_weight_px > 3.0 && bold[0].points.len() == 2, "{what:?}");
    }
}
