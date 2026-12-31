//! What an outline lets show that goes in at a corner, or around a part cut out of it, as
//! the one of an inverted clip does: whichever way round it was drawn.

use super::tests::circle_wire;
use super::*;

/// The ring of an inverted clip as versions before kept it, whichever way round the
/// boundary was drawn: the slit may run along it, or across.
fn ring_kept_before(inner: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let [x, y] = *inner.last().expect("a corner");
    let around = [
        [-1.0, y],
        [-1.0, 11.0],
        [21.0, 11.0],
        [21.0, -1.0],
        [-1.0, -1.0],
        [-1.0, y - 8e-5],
        [x, y - 8e-5],
    ];
    [inner, &around[..]].concat()
}

/// The corners of a closed outline.
type Ring = Vec<[f64; 2]>;

/// The outlines of inverted clips, drawn every way round, with the part each cuts out of
/// a block of 20 by 10.
fn inside_out() -> Vec<(Ring, Ring)> {
    let corners = [[5.0, 2.0], [15.0, 2.0], [15.0, 8.0], [5.0, 8.0]];
    let mut drawn: Vec<Vec<[f64; 2]>> = Vec::new();
    for k in 0..4 {
        drawn.push(rectangle_corners(corners[k], corners[(k + 2) % 4]));
    }
    drawn.push(vec![[5.0, 2.0], [15.0, 2.0], [10.0, 8.0]]);
    drawn.push(vec![[10.0, 8.0], [15.0, 2.0], [5.0, 2.0]]);
    // It goes in at a corner, and it ends on the far side of that.
    let corner = [
        [5.0, 2.0],
        [8.0, 2.0],
        [8.0, 6.0],
        [12.0, 6.0],
        [12.0, 2.0],
        [15.0, 2.0],
        [15.0, 8.0],
        [5.0, 8.0],
    ];
    for k in 0..8 {
        let mut turned = corner.to_vec();
        turned.rotate_left(k);
        drawn.push(turned.clone());
        turned.reverse();
        drawn.push(turned);
    }
    let ring = |inner: Vec<[f64; 2]>| (ring_kept_before(&inner), inner);
    drawn.into_iter().map(ring).collect()
}

fn area(ring: &[[f64; 2]]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// The convex parts of an outline hold together what it holds, also when it goes in at a
/// corner or around a part cut out of it, and the lines between them end nothing.
#[test]
fn the_parts_of_a_clip_hold_what_its_outline_holds() {
    let corner = vec![
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 5.0],
        [10.0, 5.0],
        [10.0, 10.0],
        [0.0, 10.0],
    ];
    for (outline, hole) in [(corner, Vec::new())].into_iter().chain(inside_out()) {
        let parts = Clip::on_plan(&outline).parts();
        let single = |ring: &[[f64; 2]]| {
            ring.iter()
                .map(|at| at.map(|v| v as f32))
                .collect::<Vec<_>>()
        };
        let (whole, cut_out) = (single(&outline), single(&hole));
        for i in 0..50 {
            for j in 0..30 {
                let (x, y) = (-2.0 + 0.4871 * f64::from(i), -2.0 + 0.4873 * f64::from(j));
                let at = DVec3::new(x, y, 3.0);
                let holds = |walls: &Vec<Wall>| walls.iter().all(|wall| wall.depth(at) >= 0.0);
                let want = if hole.is_empty() {
                    point_in_poly(x as f32, y as f32, &whole)
                } else {
                    let around = (-1.0..=21.0).contains(&x) && (-1.0..=11.0).contains(&y);
                    around && !point_in_poly(x as f32, y as f32, &cut_out)
                };
                assert_eq!(parts.iter().any(holds), want, "{at} {hole:?}");
            }
        }
        // The lines that things end at, each once: those of a part cut out of it and
        // of the box around the block.
        let ends = parts.iter().flatten().filter(|wall| wall.ends);
        let line = |wall: &Wall| (wall.inward * 100.0, wall.from * 100.0);
        let line = |wall: &Wall| {
            (
                line(wall).0.round().as_i64vec3(),
                line(wall).1.round() as i64,
            )
        };
        let lines: std::collections::HashSet<_> = ends.map(line).collect();
        let sides = if hole.is_empty() { &outline } else { &hole };
        let own: std::collections::HashSet<_> = sides_of(std::slice::from_ref(sides))
            .iter()
            .map(|[a, b]| {
                let inward = (*b - *a).perp().normalize()
                    * area(sides).signum()
                    * if hole.is_empty() { 1.0 } else { -1.0 };
                line(&Wall::through(a.extend(0.0), inward.extend(0.0)))
            })
            .collect();
        let around = if hole.is_empty() { 0 } else { 4 };
        assert!(own.is_subset(&lines), "{hole:?}: {lines:?}");
        assert_eq!(lines.len(), own.len() + around, "{hole:?}: {lines:?}");
    }
}

/// An inverted clip takes the same out of fills and faces however it was drawn. Some
/// ways round it took all of them, or nothing.
#[test]
fn an_inverted_clip_cuts_fills_the_same_however_it_was_drawn() {
    let block = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let corners = block.map(|[x, y]: [f32; 2]| [x, y, 1.0]);
    for (outline, hole) in inside_out() {
        let want = 200.0 - area(&hole).abs();
        let left = clip_hatch_boundary(&block, [0.0, 0.0], &outline);
        let rings = left.split(|at| at[0].is_nan());
        let of_ring =
            |ring: &[[f32; 2]]| area(&ring.iter().map(|at| at.map(f64::from)).collect::<Vec<_>>());
        let fill: f64 = rings.map(of_ring).sum();
        assert!(
            (fill.abs() - want).abs() < 0.01,
            "a fill, {hole:?}: {fill}, not {want}"
        );

        let mut wire = WireModel::solid_f64("1".into(), Vec::new(), [1.0; 4], false);
        wire.fill_tris = [0, 1, 2, 0, 2, 3].map(|k| corners[k]).to_vec();
        wire.fill_tris_low = vec![[0.0; 3]; 6];
        let mut wires = vec![wire];
        clip_wires(&mut wires, &outline);
        let of_triangle = |[a, b, c]: &[[f32; 3]; 3]| {
            area(&[a, b, c].map(|at| [f64::from(at[0]), f64::from(at[1])])).abs()
        };
        let face: f64 = wires[0]
            .fill_tris
            .as_chunks::<3>()
            .0
            .iter()
            .map(of_triangle)
            .sum();
        assert!(
            (face - want).abs() < 0.01,
            "a face, {hole:?}: {face}, not {want}"
        );
    }
}

/// The slit of an inverted clip is no side of it: what runs along it shows.
#[test]
fn what_runs_along_the_slit_of_an_inverted_clip_shows() {
    let filter = |inner: Vec<[f64; 2]>| {
        let mut filter = SpatialFilter::new();
        let ring = ring_kept_before(&inner);
        filter.boundary_points = ring
            .iter()
            .map(|p| document::types::Vector2::new(p[0], p[1]))
            .collect();
        Clip::of(&filter, &Transform::identity())
    };
    for (first, second) in [
        ([5.0, 2.0], [15.0, 8.0]),
        ([15.0, 2.0], [5.0, 8.0]),
        ([15.0, 8.0], [5.0, 2.0]),
        ([5.0, 8.0], [15.0, 2.0]),
    ] {
        let clip = filter(rectangle_corners(first, second));
        // Along the level sides of the part cut out, and past them on both sides.
        for y in [2.0, 8.0] {
            let ends = vec![[0.0, y, 0.0], [20.0, y, 0.0]];
            let mut wires = vec![WireModel::solid_f64("1".into(), ends, [1.0; 4], false)];
            clip.clip_wires(&mut wires);
            let points: Vec<f64> = (0..wires[0].points.len())
                .map(|i| wires[0].point_world(i, 0.0).x)
                .collect();
            let points: Vec<f64> = points.into_iter().filter(|x| x.is_finite()).collect();
            assert_eq!(
                points,
                [0.0, 5.0, 15.0, 20.0],
                "{first:?} {second:?}, at {y}"
            );
        }
        // A circle that crosses the slit alone stays one.
        let circle = circle_wire([2.5, second[1]], 1.0);
        let mut wires = vec![circle.clone()];
        clip.clip_wires(&mut wires);
        assert_eq!(wires[0].points.len(), circle.points.len());
        assert_eq!(wires[0].tangent_geoms.len(), circle.tangent_geoms.len());
    }
}

/// An inverted clip hides what its boundary goes around and nothing else, also in a block
/// that grew since, wherever that is placed. Without its record it is what its ring says.
#[test]
fn an_inverted_clip_shows_all_around_it_however_far() {
    use document::EntityType;
    let mut doc = Document::new();
    let mut insert = Insert::new("GROWN", Vector3::new(7.0, -3.0, 0.0));
    insert.rotation = 0.5;
    let handle = doc
        .add_entity(EntityType::Insert(Box::new(insert.clone())))
        .expect("a block");
    insert.common.handle = handle;
    let place = crate::scene::render_graph::insert_transform(&doc, &insert);
    // Boundary and block are 10 by 6 and 20 by 10 as the drawing sees them.
    let extents = ([0.0; 2], [20.0, 10.0]);
    assert!(set_insert_clip(
        &mut doc,
        handle,
        &[[15.0, 8.0], [5.0, 2.0]],
        true,
        extents
    ));
    let insert = match doc.get_entity(handle) {
        Some(EntityType::Insert(insert)) => insert.as_ref().clone(),
        _ => panic!("the block"),
    };
    let clip = Clip::of_reference(&doc, &insert, &place).expect("a clip");
    // How far along the way what shows of it begins and ends.
    let shown = |clip: &Clip, from: [f64; 2], to: [f64; 2]| -> Vec<f64> {
        let ends = [from, to].map(|[x, y]| [x, y, 0.0]).to_vec();
        let mut wires = vec![WireModel::solid_f64("1".into(), ends, [1.0; 4], false)];
        clip.clip_wires(&mut wires);
        let Some(wire) = wires.first() else {
            return Vec::new();
        };
        let from = DVec3::new(from[0], from[1], 0.0);
        let points = (0..wire.points.len()).map(|i| wire.point_world(i, 0.0).distance(from));
        points.filter(|at| at.is_finite()).collect()
    };
    let near = |got: &[f64], want: &[f64]| {
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 5e-3)
    };
    for (from, to, want) in [
        ([-500.0, 5.0], [500.0, 5.0], vec![0.0, 505.0, 515.0, 1000.0]),
        ([-500.0, 40.0], [500.0, 40.0], vec![0.0, 1000.0]),
        ([6.0, 5.0], [14.0, 5.0], vec![]),
        // One that stands on end, far off and in the part cut out.
        ([90.0, 70.0], [90.0, 70.0], vec![0.0, 0.0]),
        ([10.0, 5.0], [10.0, 5.0], vec![]),
    ] {
        let got = shown(&clip, from, to);
        assert!(near(&got, &want), "{from:?}: {got:?}");
    }
    // It goes along with the block.
    let moved = clip.moved(DVec3::new(100.0, 0.0, 0.0));
    let got = shown(&moved, [-500.0, 5.0], [500.0, 5.0]);
    assert!(near(&got, &[0.0, 605.0, 615.0, 1000.0]), "{got:?}");
    let half = 0.5_f64.sqrt();
    let turned = clip.transformed(&Transform::from_matrix(document::types::Matrix4 {
        m: [
            [half, -half, 0.0, 0.0],
            [half, half, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }));
    let turn = |x: f64, y: f64| [half * (x - y), half * (x + y)];
    for reach in [8.0, 500.0] {
        let got = shown(&turned, turn(10.0 - reach, 5.0), turn(10.0 + reach, 5.0));
        assert!(
            near(&got, &[0.0, reach - 5.0, reach + 5.0, 2.0 * reach]),
            "{reach}: {got:?}"
        );
    }

    // A fill, whole and in two rings around what is hidden.
    let block = [
        [-90.0, -90.0],
        [90.0, -90.0],
        [90.0, 90.0],
        [-90.0, 90.0_f32],
    ];
    let held = clip.holding(fill_points(&block, [0.0; 2], None));
    let left = clip_hatch_boundary(&block, [0.0; 2], held.outline());
    let double = |ring: &[[f32; 2]]| ring.iter().map(|at| at.map(f64::from)).collect::<Vec<_>>();
    let fill: f64 = left
        .split(|at| at[0].is_nan())
        .map(|ring| area(&double(ring)))
        .sum();
    assert!((fill.abs() - (180.0 * 180.0 - 60.0)).abs() < 1.0, "{fill}");

    let filter = filter_handle(&doc, handle).expect("a filter");
    doc.clear_inverted_clip(filter);
    let clip = Clip::of_reference(&doc, &insert, &place).expect("a clip");
    let got = shown(&clip, [-500.0, 5.0], [500.0, 5.0]);
    assert!(near(&got, &[499.0, 505.0, 515.0, 521.0]), "{got:?}");
}
