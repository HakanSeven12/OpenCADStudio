use super::*;
use document::entities::{Insert, Line, PolyfaceFace, PolyfaceMesh, PolyfaceVertex, Viewport};
use document::types::Vector3;

/// A square plate, lower left corner at the origin, at height `z`.
fn plate(side: f64, z: f64) -> EntityType {
    let mut mesh = PolyfaceMesh::new();
    for (x, y) in [(0.0, 0.0), (side, 0.0), (side, side), (0.0, side)] {
        mesh.add_vertex(PolyfaceVertex::new(Vector3::new(x, y, z)));
    }
    mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
    EntityType::PolyfaceMesh(Box::new(mesh))
}

fn insert(block: &str, x: f64, y: f64) -> EntityType {
    EntityType::Insert(Box::new(Insert::new(block, Vector3::new(x, y, 0.0))))
}

/// An assembly of a base, two arms (each a plate with two bolts) and a
/// washer under the base, seen from above in a 100 x 100 viewport at 1:1
/// whose centre looks at the model's (50, 50).
fn sheet() -> (Scene, Handle) {
    let mut scene = Scene::new();
    let mut block = |name: &str, members: Vec<EntityType>| {
        scene.define_block_from_owned_entities(members, name, glam::DVec3::ZERO).unwrap();
    };
    block("BASE", vec![plate(40.0, 5.0)]);
    block("BOLT", vec![plate(2.0, 9.0)]);
    block("ARM PLATE", vec![plate(20.0, 5.0)]);
    block("WASHER", vec![plate(4.0, 0.0)]);
    block("NOTE", vec![EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0)))]);
    block("ARM", vec![insert("ARM PLATE", 0.0, 0.0), insert("BOLT", 4.0, 4.0), insert("BOLT", 14.0, 4.0)]);
    block(
        "TOP",
        vec![insert("BASE", 10.0, 10.0), insert("ARM", 60.0, 10.0), insert("ARM", 60.0, 60.0), insert("WASHER", 20.0, 20.0), insert("NOTE", 0.0, 0.0)],
    );
    scene.add_entity(insert("TOP", 0.0, 0.0));
    // Another assembly, out of the view.
    scene.add_entity(insert("ARM", 5000.0, 0.0));
    let layout = scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name != "Model" => Some(layout.name.clone()),
            _ => None,
        })
        .unwrap();
    scene.session.current_layout = layout.clone();
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(200.0, 100.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_center = Vector3::new(50.0, 50.0, 0.0);
    viewport.view_height = 100.0;
    let handle = scene.session.document.add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &layout).unwrap();
    scene.populate_meshes_from_document();
    (scene, handle)
}

#[test]
fn parts_are_counted_through_the_subassemblies() {
    let (scene, viewport) = sheet();
    let found = scene.viewport_parts(viewport, &Detail::default());
    let list: Vec<(&str, usize)> = found.parts.iter().map(|p| (p.name.as_str(), p.quantity)).collect();
    assert_eq!(list, [("BASE", 1), ("ARM PLATE", 2), ("BOLT", 4), ("WASHER", 1)]);
}

#[test]
fn a_part_is_pointed_at_where_it_shows() {
    let (scene, viewport) = sheet();
    let found = scene.viewport_parts(viewport, &Detail::default());
    // The sheet shows the model's (x, y) at (x + 150, y + 50).
    let points = |name: &str| {
        let part = found.parts.iter().find(|p| p.name == name).unwrap();
        part.points.iter().map(|p| *p - DVec2::new(150.0, 50.0)).collect::<Vec<_>>()
    };
    let base = points("BASE");
    assert!((base[0] - DVec2::new(30.0, 30.0)).length() < 1.0, "{}", base[0]);
    assert!(base.iter().all(|p| p.x > 10.0 && p.x < 50.0 && p.y > 10.0 && p.y < 50.0));
    // Along all its sides, too.
    for side in [DVec2::new(10.0, 30.0), DVec2::new(50.0, 30.0), DVec2::new(30.0, 10.0), DVec2::new(30.0, 50.0)] {
        assert!(base.iter().any(|p| p.distance(side) < 6.0), "none near {side}");
    }
    let arm = points("ARM PLATE");
    assert!(arm.iter().any(|p| p.y < 40.0) && arm.iter().any(|p| p.y > 50.0), "both arms");
    for p in arm {
        // Not on one of the bolts above the plate.
        let local = DVec2::new(p.x - 60.0, (p.y - 10.0).rem_euclid(50.0));
        assert!(!(local.y > 4.0 && local.y < 6.0 && ((local.x - 5.0).abs() < 1.0 || (local.x - 15.0).abs() < 1.0)), "{p}");
    }
    assert!(!points("BOLT").is_empty());
    assert!(points("WASHER").is_empty(), "the base covers the washer");
    let [lo, hi] = found.drawn.unwrap();
    assert!((lo - DVec2::new(160.0, 60.0)).length() < 0.2 && (hi - DVec2::new(230.0, 130.0)).length() < 0.2, "{lo} {hi}");
}

/// A sheet of 300 x 200 showing `solids`, each a part, in cells of 1.
fn drawing(solids: &[[DVec2; 2]]) -> Ink {
    let shows = (0..300 * 200)
        .map(|k| {
            let p = DVec2::new((k % 300) as f64 + 0.5, (k / 300) as f64 + 0.5);
            solids.iter().rposition(|[lo, hi]| p.cmpge(*lo).all() && p.cmple(*hi).all()).map_or(NOTHING, |k| k as u32)
        })
        .collect();
    Ink::new(DVec2::ZERO, 1.0, 300, 200, shows)
}

fn room<'a>(ink: &'a Ink, lines: &'a Ink) -> BalloonRoom<'a> {
    let sheet = [DVec2::ZERO, DVec2::new(300.0, 200.0)];
    BalloonRoom { radius: 4.0, drawn: sheet, ink, lines, sheet: Some(sheet), frame: None, taken: &[], fixed: &[] }
}

/// Pairs of leaders that cross, leaders through another's balloon, and
/// balloons on each other.
fn faults(places: &[(DVec2, DVec2)], radius: f64) -> [usize; 3] {
    let mut faults = [0; 3];
    for (k, &(a, p)) in places.iter().enumerate() {
        for &(b, q) in &places[..k] {
            let (end, far) = (leader_end(a, p, radius), leader_end(b, q, radius));
            faults[0] += usize::from(segments_cross(a, end, b, far));
            faults[1] += usize::from(distance_to_segment(q, a, end) < radius || distance_to_segment(p, b, far) < radius);
            faults[2] += usize::from(p.distance(q) < radius * 2.0);
        }
    }
    faults
}

#[test]
fn balloons_go_to_the_nearest_room_beside_their_parts() {
    // Two solids with a gap of 60 between them.
    let boxes = [[DVec2::new(40.0, 60.0), DVec2::new(120.0, 140.0)], [DVec2::new(180.0, 60.0), DVec2::new(260.0, 140.0)]];
    let (ink, none) = (drawing(&boxes), Ink::default());
    let table = [[DVec2::new(265.0, 0.0), DVec2::new(300.0, 200.0)]];
    let fixed = [(DVec2::new(100.0, 70.0), DVec2::new(100.0, 50.0))];
    let room = BalloonRoom { taken: &table, fixed: &fixed, ..room(&ink, &none) };
    let points = [(115.0, 100.0), (185.0, 90.0), (185.0, 110.0), (45.0, 100.0), (255.0, 100.0), (80.0, 130.0)].map(|p| [DVec2::from(p)]);
    let parts: Vec<(&[DVec2], u32)> = points.iter().map(|p| (p.as_slice(), u32::from(p[0].x > 150.0))).collect();
    let places = place_balloons(&parts, &room);
    let clear = DVec2::splat(4.0);
    for (_, p) in &places {
        assert!(!ink.covers(*p - clear, *p + clear), "{p} covers a solid");
        assert!(p.x + 4.0 < 265.0, "{p} covers the table");
    }
    let all: Vec<_> = places.iter().chain(&fixed).copied().collect();
    assert_eq!(faults(&all, 4.0), [0; 3], "{all:?}");
    // Those facing the gap are in it, not around the outside.
    for k in 0..3 {
        assert!(places[k].1.x > 120.0 && places[k].1.x < 180.0, "{}", places[k].1);
        assert!(places[k].1.distance(places[k].0) < 25.0);
    }
}

#[test]
fn an_arrow_points_at_the_place_its_leader_reaches_freely() {
    // A small part at the left and at the right of a big one that shows
    // between them; a line on the sheet closes the left off.
    let boxes = [
        [DVec2::new(100.0, 60.0), DVec2::new(200.0, 140.0)],
        [DVec2::new(100.0, 95.0), DVec2::new(110.0, 105.0)],
        [DVec2::new(190.0, 95.0), DVec2::new(200.0, 105.0)],
    ];
    let ink = drawing(&boxes);
    let closed = [[DVec2::new(97.0, 0.0), DVec2::new(97.0, 200.0)]];
    let sheet = [DVec2::ZERO, DVec2::new(300.0, 200.0)];
    let lines = Ink::of_lines(closed.into_iter(), sheet, 0.7);
    let points = [DVec2::new(102.0, 100.0), DVec2::new(150.0, 100.0), DVec2::new(198.0, 100.0)];
    let places = place_balloons(&[(&points[..], 2)], &room(&ink, &lines));
    let (tip, middle) = places[0];
    assert_eq!(tip, points[2]);
    let (own, other, entries) = ink.way_over(tip, leader_end(tip, middle, 4.0), 2);
    assert!(own < 4.0 && other == 0.0 && entries == 0, "{own} {other} {entries}");
}

#[test]
fn a_crowd_of_leaders_does_not_cross() {
    // 60 parts in five groups of twelve, on five arms of a mast.
    let mut boxes = vec![[DVec2::new(60.0, 0.0), DVec2::new(70.0, 200.0)]];
    for arm in 0..5 {
        for k in 0..12 {
            let at = DVec2::new(70.0 + f64::from(k) * 6.0, 18.0 + f64::from(arm) * 40.0);
            boxes.push([at, at + DVec2::new(6.0, 4.0)]);
        }
    }
    let (ink, none) = (drawing(&boxes), Ink::default());
    let points: Vec<[DVec2; 2]> =
        boxes[1..].iter().map(|[lo, hi]| [DVec2::new((lo.x + hi.x) * 0.5, lo.y + 0.7), DVec2::new((lo.x + hi.x) * 0.5, hi.y - 0.7)]).collect();
    let parts: Vec<(&[DVec2], u32)> = points.iter().enumerate().map(|(k, p)| (p.as_slice(), k as u32 + 1)).collect();
    let start = std::time::Instant::now();
    let places = place_balloons(&parts, &room(&ink, &none));
    println!("{:?}", start.elapsed());
    assert_eq!(faults(&places, 4.0), [0; 3], "{places:?}");
    let over = places
        .iter()
        .enumerate()
        .filter(|(k, (tip, middle))| ink.way_over(*tip, leader_end(*tip, *middle, 4.0), *k as u32 + 1).1 > 0.0)
        .count();
    assert!(over <= 6, "{over} leaders run over other parts");
}

#[test]
fn a_full_sheet_still_gets_its_balloons() {
    let all = [[DVec2::ZERO, DVec2::new(300.0, 200.0)]];
    let (ink, none) = (drawing(&all), Ink::default());
    let points = [[DVec2::new(100.0, 100.0)], [DVec2::new(200.0, 100.0)]];
    let parts: Vec<(&[DVec2], u32)> = points.iter().map(|p| (p.as_slice(), 0)).collect();
    let places = place_balloons(&parts, &room(&ink, &none));
    assert_eq!(faults(&places, 4.0), [0; 3]);
    assert!(place_balloons(&[], &room(&ink, &none)).is_empty());
}

fn list(parts: &[Part]) -> Vec<(&str, usize, bool)> {
    parts.iter().map(|p| (p.name.as_str(), p.quantity, p.assembly)).collect()
}

/// Level 1: the arm is one item, pointed at on either of its solids, and
/// its bolts do not count.
#[test]
fn a_subassembly_past_the_level_is_one_item() {
    let (scene, viewport) = sheet();
    let detail = Detail { level: Some(1), own: Vec::new() };
    let found = scene.viewport_parts(viewport, &detail);
    assert_eq!(list(&found.parts), [("BASE", 1, false), ("ARM", 2, true), ("WASHER", 1, false)]);
    let arm = &found.parts[1];
    assert!(!arm.points.is_empty());
    for p in arm.points.iter().map(|p| *p - DVec2::new(150.0, 50.0)) {
        assert!(p.x >= 59.5 && p.x <= 80.5 && (p.y - 10.0).rem_euclid(50.0) <= 20.5, "{p}");
    }
    // Counted without the picture it is the same list.
    let (parts, levels) = scene.list_parts(viewport, &found.roots, &detail);
    assert_eq!((list(&parts), levels), (list(&found.parts), 2));
}

#[test]
fn a_subassembly_can_differ_from_the_level() {
    let (scene, viewport) = sheet();
    let roots = scene.viewport_parts(viewport, &Detail::default()).roots;
    let arm = scene.session.document.block_records.get("ARM").unwrap().handle;
    let mut detail = Detail { level: Some(1), own: Vec::new() };
    detail.set(arm, true);
    let (parts, _) = scene.list_parts(viewport, &roots, &detail);
    let all = [("BASE", 1, false), ("ARM PLATE", 2, false), ("BOLT", 4, false), ("WASHER", 1, false)];
    assert_eq!(list(&parts), all);
    assert_eq!((parts[0].inside, parts[2].inside), (None, Some(arm)));
    let mut detail = Detail::default();
    detail.set(arm, false);
    let (parts, _) = scene.list_parts(viewport, &roots, &detail);
    assert_eq!(list(&parts), [("BASE", 1, false), ("ARM", 2, true), ("WASHER", 1, false)]);
}

/// Assemblies side by side in the model are the first level themselves.
#[test]
fn several_assemblies_are_the_first_level() {
    let (mut scene, viewport) = sheet();
    let layout = std::mem::replace(&mut scene.session.current_layout, "Model".into());
    let arm = scene.add_entity(insert("ARM", 10.0, 60.0));
    scene.session.current_layout = layout;
    scene.populate_meshes_from_document();
    let detail = |level| Detail { level: Some(level), own: Vec::new() };
    let found = scene.viewport_parts(viewport, &detail(1));
    assert_eq!(list(&found.parts), [("TOP", 1, true), ("ARM", 1, true)]);
    assert!(found.roots.contains(&arm) && found.parts.iter().all(|part| !part.points.is_empty()));
    let (parts, levels) = scene.list_parts(viewport, &found.roots, &detail(2));
    assert_eq!(levels, 3);
    let wanted = [("BASE", 1, false), ("ARM", 2, true), ("WASHER", 1, false), ("ARM PLATE", 1, false), ("BOLT", 2, false)];
    assert_eq!(list(&parts), wanted);
}
