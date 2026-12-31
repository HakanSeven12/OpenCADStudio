//! At every point of a page the last face painted there is the one the eye meets first.

use super::*;

type Triangle = [DVec3; 3];

/// Numbers from 0 to 1 that look drawn by lot, the same every time.
struct Lot(u64);

impl Lot {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }

    fn within(&mut self, size: f64) -> DVec3 {
        (DVec3::new(self.next(), self.next(), self.next()) - 0.5) * size
    }

    /// Triangles all over a cube of 10, that go through each other.
    fn triangles(&mut self, count: usize) -> Vec<Triangle> {
        let triangle = |_| {
            let at = self.within(10.0);
            [at + self.within(6.0), at + self.within(6.0), at + self.within(6.0)]
        };
        (0..count).map(triangle).collect()
    }
}

/// The twelve triangles of a box.
fn block(from: [f64; 3], to: [f64; 3]) -> Vec<Triangle> {
    let corner = |i: usize| {
        DVec3::from_array(std::array::from_fn(|axis| {
            if i >> axis & 1 == 0 { from[axis] } else { to[axis] }
        }))
    };
    let sides = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    sides
        .into_iter()
        .flat_map(|side| {
            let [a, b, c, d] = side.map(corner);
            [[a, b, c], [a, c, d]]
        })
        .collect()
}

/// Three bars, each over the next as seen from `[1, 1, 1]`.
fn bars() -> Vec<Vec<Triangle>> {
    let bar = |axis: usize| {
        let turned = |along: f64, a: f64, b: f64| {
            let mut at = [0.0; 3];
            (at[axis], at[(axis + 1) % 3], at[(axis + 2) % 3]) = (along, a, b);
            at
        };
        block(turned(-14.0, -5.0, 3.0), turned(14.0, -3.0, 5.0))
    };
    [0, 1, 2].map(bar).to_vec()
}

/// Every way a view goes: from above, from the corners, from the side, between a front and
/// a back plane, and as an eye among the objects sees them.
fn sights() -> Vec<Sight> {
    let mut sights: Vec<Sight> = [
        [0.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [1.0, -1.0, 1.0],
        [-0.3, -1.0, 0.4],
        [0.2, 0.1, -1.0],
        [0.0, -1.0, 0.0],
    ]
    .map(Sight::along)
    .to_vec();
    let mut slice = Sight::along([1.0, -0.7, 0.9]);
    slice.depths = [-3.0, 2.0];
    sights.push(slice);
    let mut near = Sight::along([-1.0, -0.8, 0.5]);
    (near.eye, near.depths[1]) = (Some(9.0), 8.99);
    sights.push(near);
    sights
}

/// What a view shows of a triangle, as triangles.
fn seen(sight: &Sight, triangle: &Triangle) -> Vec<Triangle> {
    let [back, front] = sight.depths;
    let deep = triangle.map(|at| (at, sight.depth(at)));
    let ring = clip_polygon_to_depth(&deep, back, front);
    (2..ring.len()).map(|k| [ring[0], ring[k - 1], ring[k]]).collect()
}

/// How near the eye each of the triangles shows at a point of the page. `None` too close to
/// the border of one to tell.
fn depths_at(sight: &Sight, triangles: &[Triangle], at: DVec2) -> Option<Vec<(usize, f64)>> {
    let mut depths = Vec::new();
    for (index, triangle) in triangles.iter().enumerate() {
        for corners in seen(sight, triangle) {
            let [a, b, c] = corners.map(|corner| sight.place(corner));
            let Some(flat) = Flat::through([a, b, c]) else {
                continue;
            };
            let turn = (b - a).truncate().perp_dot((c - a).truncate()).signum();
            let inside = [(a, b), (b, c), (c, a)].map(|(from, to)| {
                let side = (to - from).truncate();
                turn * side.perp_dot(at - from.truncate()) / side.length()
            });
            if inside.iter().any(|inside| inside.abs() < 1e-3) {
                return None;
            }
            if inside.iter().all(|inside| *inside > 0.0) {
                depths.push((index, flat.depth_at(at)));
            }
        }
    }
    Some(depths)
}

/// Looks at points all over the page: how many tell, and at how many of them the last
/// painted is not what the eye meets first.
fn look(sight: &Sight, triangles: &[Triangle], painted: &[Painted]) -> (usize, usize) {
    let fills: Vec<Triangle> = painted
        .iter()
        .flat_map(|painted| painted.corners.as_chunks::<3>().0.iter().copied())
        .collect();
    let shown = triangles
        .iter()
        .flat_map(|triangle| seen(sight, triangle))
        .flatten()
        .map(|corner| sight.place(corner).truncate());
    let (lo, hi) = box_of(shown).expect("something in sight");
    let mut lot = Lot(7);
    let (mut told, mut wrong) = (0, 0);
    for _ in 0..600 {
        let at = lo + (hi - lo) * DVec2::new(lot.next(), lot.next());
        let Some(mut depths) = depths_at(sight, triangles, at) else {
            continue;
        };
        depths.sort_by(|a, b| b.1.total_cmp(&a.1));
        let depth = |of: Option<&(usize, f64)>| of.map(|(_, depth)| *depth);
        let nearest = depth(depths.first());
        // Two that lie together there: either may show.
        if nearest.zip(depth(depths.get(1))).is_some_and(|(a, b)| a - b < 1e-2) {
            continue;
        }
        let Some(drawn) = depths_at(sight, &fills, at) else {
            continue;
        };
        told += 1;
        let last = depth(drawn.last());
        let right = match (nearest, last) {
            // Near the eye of a perspective a length shows larger, and rounding with it.
            (Some(nearest), Some(last)) => {
                let larger = sight.eye.map_or(1.0, |eye| 1.0 + nearest / eye);
                (nearest - last).abs() < 1e-6 * larger * larger
            }
            (nearest, last) => nearest.is_none() && last.is_none(),
        };
        wrong += usize::from(!right);
    }
    (told, wrong)
}

fn paint(triangles: &[Triangle], look: impl Fn(usize) -> usize) -> Vec<Paint> {
    let paint = |(index, corners): (usize, &Triangle)| Paint {
        corners: *corners,
        look: look(index),
        opaque: true,
    };
    triangles.iter().enumerate().map(paint).collect()
}

/// By the middle of each triangle alone, as it was: what shows how hard a drawing is.
fn by_their_middle(sight: &Sight, triangles: &[Triangle]) -> Vec<Painted> {
    let depth = |triangle: &Triangle| sight.depth((triangle[0] + triangle[1] + triangle[2]) / 3.0);
    let mut sorted = triangles.to_vec();
    sorted.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
    let painted = |corners: Triangle| Painted {
        look: 0,
        normal: DVec3::Z,
        corners: corners.to_vec(),
    };
    sorted.into_iter().map(painted).collect()
}

#[test]
fn the_last_face_painted_is_the_nearest() {
    let mut lot = Lot(1);
    let mut drawings: Vec<(&str, Vec<Triangle>)> = vec![
        ("a box", block([0.0; 3], [24.0, 16.0, 10.0])),
        ("three bars", bars().concat()),
        (
            "a column through a slab",
            [block([0.0; 3], [26.0, 20.0, 1.0]), block([11.0, 8.0, -4.0], [15.0, 12.0, 20.0])].concat(),
        ),
    ];
    drawings.extend((0..3).map(|_| ("triangles", lot.triangles(40))));
    let mut hard = 0;
    for (name, triangles) in &drawings {
        for sight in sights() {
            let painted = painted(sight, paint(triangles, |index| index / 12));
            let (told, wrong) = look(&sight, triangles, &painted);
            assert!(told > 100, "{name} {sight:?}: {told} points tell");
            assert_eq!(wrong, 0, "{name} {sight:?}: of {told} points");
            // All one way round: two that lie together would leave each other out.
            let mut fills = painted.iter().flat_map(|painted| painted.corners.as_chunks::<3>().0);
            assert!(fills.all(|fill| {
                let [a, b, c] = fill.map(|corner| sight.place(corner).truncate());
                (b - a).perp_dot(c - a) > -1e-9
            }));
            hard += usize::from(look(&sight, triangles, &by_their_middle(&sight, triangles)).1 > 0);
        }
    }
    assert!(hard > 20, "only {hard} views need more than the middle of a triangle");
}

/// Far from the origin, as a survey is, and small there.
#[test]
fn the_faces_of_a_survey_are_painted_as_well() {
    let away = DVec3::new(350_000.0, 6_250_000.0, 800.0);
    let near: Vec<Triangle> = Lot(3)
        .triangles(40)
        .iter()
        .chain(&bars().concat())
        .copied()
        .collect();
    let far: Vec<Triangle> = near
        .iter()
        .map(|triangle| triangle.map(|corner| corner + away))
        .collect();
    for mut sight in sights() {
        sight.target += away;
        let painted = painted(sight, paint(&far, |_| 0));
        let (told, wrong) = look(&sight, &far, &painted);
        assert!(told > 100, "{sight:?}: {told} points tell");
        assert_eq!(wrong, 0, "{sight:?}: of {told} points");
    }
}

/// Faces that are seen through, among others that are not and through them. At each point,
/// all of those before the nearest of the others are painted over it, and no more.
#[test]
fn what_is_seen_through_shows_what_is_behind_it_and_no_more() {
    let faces = Lot(11).triangles(36);
    let glass = |index: &usize| !index.is_multiple_of(3);
    for sight in sights() {
        let paint = |(look, corners): (usize, &Triangle)| Paint {
            corners: *corners,
            look,
            opaque: !glass(&look),
        };
        let painted = painted(sight, faces.iter().enumerate().map(paint).collect());
        let fills = painted.iter().flat_map(|painted| {
            let fills = painted.corners.as_chunks::<3>().0.iter();
            fills.map(|fill| (painted.look, *fill))
        });
        let (looks, fills): (Vec<usize>, Vec<Triangle>) = fills.unzip();
        let shown = faces.iter().flat_map(|face| seen(&sight, face)).flatten();
        let (lo, hi) = box_of(shown.map(|at| sight.place(at).truncate())).expect("faces");
        let mut lot = Lot(5);
        let mut told = 0;
        for _ in 0..500 {
            let at = lo + (hi - lo) * DVec2::new(lot.next(), lot.next());
            let there = depths_at(&sight, &faces, at).zip(depths_at(&sight, &fills, at));
            let Some((mut there, drawn)) = there else {
                continue;
            };
            there.sort_by(|a, b| a.1.total_cmp(&b.1));
            if there.windows(2).any(|pair| pair[1].1 - pair[0].1 < 1e-2) {
                continue;
            }
            told += usize::from(!there.is_empty());
            let nearest = there.iter().rposition(|(face, _)| !glass(face)).unwrap_or(0);
            let mut want: Vec<usize> = there[nearest..].iter().map(|(face, _)| *face).collect();
            let drawn: Vec<usize> = drawn.iter().map(|(fill, _)| looks[*fill]).collect();
            let last = drawn.iter().rposition(|face| !glass(face)).unwrap_or(0);
            let mut got = drawn[last..].to_vec();
            want.sort_unstable();
            got.sort_unstable();
            assert_eq!(got, want, "at {at} {sight:?}");
        }
        assert!(told > 50, "{sight:?}: {told} points tell");
    }
}

/// Marks 5 mm over a road that slopes, on a sheet at 1:1000: less than what shows there,
/// but the marks are over the road all the same.
#[test]
fn faces_a_hair_apart_keep_their_order() {
    let strip = |from: f64, to: f64, wide: f64, over: f64| {
        let corner = |x: f64, y: f64| DVec3::new(x, y, 0.1 * x + over);
        let [a, b, c, d] =
            [corner(from, -wide), corner(to, -wide), corner(to, wide), corner(from, wide)];
        [[a, b, c], [a, c, d]]
    };
    let mut triangles = strip(0.0, 200.0, 5.0, 0.0).to_vec();
    for mark in 0..20 {
        let from = 10.0 * f64::from(mark);
        triangles.extend(strip(from + 2.0, from + 6.0, 0.1, 0.005));
    }
    for view in [[0.0, 0.0, 1.0], [1.0, -1.0, 1.0], [-1.0, 0.2, 0.7]] {
        let mut sight = Sight::along(view);
        sight.reach = Some(600.0);
        let painted = painted(sight, paint(&triangles, |index| index / 2));
        assert_eq!((painted.len(), painted[0].look), (21, 0), "{view:?}: the road first");
    }
}

/// The two triangles of a side of a box are one fill, whole wherever it is painted.
#[test]
fn a_flat_side_is_one_fill() {
    let triangles = block([0.0; 3], [24.0, 16.0, 10.0]);
    let painted = painted(Sight::along([1.0, -1.0, 1.0]), paint(&triangles, |_| 0));
    let corners: Vec<usize> = painted.iter().map(|painted| painted.corners.len()).collect();
    assert_eq!(corners, [6; 6]);
    for painted in &painted[3..] {
        assert!(painted.normal.dot(DVec3::new(1.0, -1.0, 1.0)) > 0.0, "{painted:?}");
    }
}

/// A solid inside another that is seen through is painted first. The sides behind it come
/// after it without what it hides of them, and then the sides before it, whole.
#[test]
fn what_is_seen_through_a_face_is_painted_before_it() {
    let glass = block([0.0; 3], [10.0, 10.0, 10.0]);
    let inside = block([4.0; 3], [6.0; 3]);
    let sight = Sight::along([1.0, -1.0, 1.0]);
    // In either order of the drawing.
    for first in [0, 1] {
        let mut faces = Vec::new();
        for look in [first, 1 - first] {
            let of = if look == 0 { &glass } else { &inside };
            faces.extend(of.iter().map(|corners| Paint {
                corners: *corners,
                look,
                opaque: look == 1,
            }));
        }
        let painted = painted(sight, faces);
        let looks: Vec<usize> = painted.iter().map(|painted| painted.look).collect();
        assert_eq!(looks, [1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0]);
        let area = |painted: &Painted| -> f64 {
            let triangles = painted.corners.as_chunks::<3>().0.iter();
            triangles.map(|[a, b, c]| 0.5 * (*b - *a).cross(*c - *a).length()).sum()
        };
        let sides: Vec<f64> = painted[6..].iter().map(area).collect();
        assert!(sides[..3].iter().all(|side| *side < 99.0), "cut: {sides:?}");
        assert!(sides[3..].iter().all(|side| (side - 100.0).abs() < 1e-6), "whole: {sides:?}");
    }
}
