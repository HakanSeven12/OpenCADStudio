//! A wide line is cut along the boundary, over all of its width.

use super::*;

/// A wide line through `points`, as wide at each as `widths` says, at a height.
fn wide(points: &[[f32; 2]], widths: &[f32], height: f32) -> WireModel {
    let points: Vec<[f32; 3]> = points.iter().map(|[x, y]| [*x, *y, height]).collect();
    let mut wire = WireModel::solid("1".to_string(), points, [1.0; 4], false);
    wire.world_width = widths.iter().copied().fold(0.0, f32::max);
    if widths.windows(2).any(|pair| pair[0] != pair[1]) {
        wire.taper_widths = widths.to_vec();
    }
    wire
}

fn cut(wire: WireModel, outline: &[[f64; 2]]) -> Option<WireModel> {
    let mut wires = vec![wire];
    clip_wires(&mut wires, outline);
    wires.pop()
}

/// The area of a fill on the plan.
fn area(wire: &WireModel) -> f32 {
    let triangles = wire.fill_tris.as_chunks::<3>().0.iter();
    let area = |[a, b, c]: &[[f32; 3]; 3]| {
        0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
    };
    triangles.map(area).sum()
}

/// The lines a wire is left with, each by its points on the plan.
fn stretches(wire: &WireModel) -> Vec<Vec<[f32; 2]>> {
    let lines = wire.points.split(|at| !at[0].is_finite());
    let rounded = |at: &[f32; 3]| [at[0], at[1]].map(|v| (v * 1e3).round() / 1e3);
    let lines = lines.map(|line| line.iter().map(rounded).collect::<Vec<_>>());
    lines.filter(|line| !line.is_empty()).collect()
}

/// Whether a fill has a corner at each of these places.
fn has_corners(wire: &WireModel, places: &[[f32; 2]]) -> bool {
    let near = |at: &[f32; 3], [x, y]: [f32; 2]| (at[0] - x).hypot(at[1] - y) < 1e-3;
    let has = |place: &[f32; 2]| wire.fill_tris.iter().any(|at| near(at, *place));
    places.iter().all(has)
}

/// The boundary goes across it aslant: the end of the line goes along the boundary, and
/// its middle stays to be snapped to.
#[test]
fn a_wide_line_ends_along_a_slanting_side() {
    // The slanting side goes from (10, 0) to (0, 10).
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let line = cut(wide(&[[1.0, 4.0], [20.0, 4.0]], &[2.0; 2], 0.0), &outline).expect("a part");
    assert!((area(&line) - 10.0).abs() < 1e-3, "{}", area(&line));
    assert!(has_corners(&line, &[[1.0, 3.0], [7.0, 3.0], [1.0, 5.0], [5.0, 5.0]]));
    assert!((line.points[1][0] - 6.0).abs() < 1e-4, "{:?}", line.points[1]);
    assert_eq!((line.world_width, line.taper_widths.len()), (2e-3, 0), "too thin to show");
}

/// One wire may draw many lines, as those of a sheet from a file do: the others stay as
/// they are, and so does the one that is cut as far as all of its width shows, since a line
/// is never thinner than the screen can show. And nothing is drawn twice where it is seen
/// through.
#[test]
fn only_what_the_boundary_cuts_aslant_becomes_an_area() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let (aslant, within) = ([[1.0, 4.0], [20.0, 4.0]], [[1.0, 1.0], [5.0, 1.0], [5.0, 2.0]]);
    let mut both = wide(&aslant, &[1.0; 2], 0.0);
    let points = [&aslant[..], &[[f32::NAN; 2]], &within[..]].concat();
    both.points = points.iter().map(|[x, y]| [*x, *y, 0.0]).collect::<Vec<_>>().into();
    let both = cut(both, &outline).expect("a part");
    assert!((area(&both) - 5.0).abs() < 1e-3, "{}", area(&both));
    // The upper edge of the line, half a unit above its middle, meets the side at x = 5.5,
    // and the line ends a hair before.
    assert_eq!(stretches(&both), [&[[1.0, 4.0], [5.499, 4.0]][..], &within[..]]);
    assert_eq!((both.world_width, both.taper_widths.len()), (1.0, 0));
    let mut glass = wide(&aslant, &[1.0; 2], 0.0);
    glass.color[3] = 0.5;
    let glass = cut(glass, &outline).expect("a part");
    assert!(glass.points.is_empty() && (area(&glass) - 5.0).abs() < 1e-3);
}

/// An area is not drawn where it is less than a pixel wide, and a line always is. The pens of
/// a sheet that is seen through, as an attached one is, faded along all of their lines.
#[test]
fn a_thin_line_that_is_seen_through_stays_a_line() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let mut pen = wide(&[[1.0, 4.0], [20.0, 4.0]], &[0.03; 2], 0.0);
    pen.color[3] = 0.5;
    let pen = cut(pen, &outline).expect("a part");
    assert_eq!((stretches(&pen), pen.world_width), (vec![vec![[1.0, 4.0], [6.0, 4.0]]], 0.03));
    assert!(pen.fill_tris.is_empty());
}

/// The shaft of an arrow has no width, so its area is nothing and it stays a line, as far
/// as its middle shows.
#[test]
fn a_stretch_without_width_stays_a_line() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let apart = [f32::NAN; 2];
    let arrow = [[1.0, 1.0], [7.0, 1.0], apart, [7.0, 1.0], [11.0, 1.0]];
    let widths = [0.0, 0.0, 0.0, 2.0, 0.0];
    let mut glass = wide(&arrow, &widths, 0.0);
    glass.color[3] = 0.5;
    // Another line in the same wire, and another shaft that the boundary cuts.
    let more = [&arrow[..], &[apart, [1.0, 2.0], [1.0, 3.0], apart, [6.0, 6.0], [1.0, 6.0]]].concat();
    let more_widths = [&widths[..], &[0.0, 1.0, 1.0, 0.0, 0.0, 0.0]].concat();
    for (line, others) in [(glass, false), (wide(&more, &more_widths, 0.0), true)] {
        let line = cut(line, &outline).expect("a part");
        // The head, from (7, 0) and (7, 2) to a point at (11, 1), and the side cuts it at
        // (8, 2), out of it, and at x = 9: its upper edge at (9 - 1/3, 4/3).
        assert!(has_corners(&line, &[[7.0, 0.0], [7.0, 2.0], [9.4, 0.6]]), "{:?}", line.fill_tris);
        let left = stretches(&line);
        assert_eq!(left[0], [[1.0, 1.0], [7.0, 1.0]], "the shaft");
        if others {
            assert!(left.contains(&vec![[1.0, 2.0], [1.0, 3.0]]), "{left:?}");
            assert!(left.contains(&vec![[4.0, 6.0], [1.0, 6.0]]), "{left:?}");
        } else {
            assert_eq!(left.len(), 1);
        }
    }
}

/// Half in and half out along its length, the half within shows, also where the middle of
/// the line is out.
#[test]
fn a_wide_line_along_a_side_shows_as_far_as_the_side() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    for (y, shown) in [(9.8, 1.2), (10.2, 0.8)] {
        let line = wide(&[[2.0, y], [8.0, y]], &[2.0; 2], 0.0);
        let line = cut(line, &outline).expect("a part");
        assert!((area(&line) - 6.0 * shown).abs() < 1e-3, "at {y}: {}", area(&line));
        assert!(line.fill_tris.iter().all(|at| at[1] < 10.0 + 1e-4), "at {y}");
        assert_eq!(line.points.is_empty(), y > 10.0, "at {y}");
    }
    let beyond = wide(&[[2.0, 11.2], [8.0, 11.2]], &[2.0; 2], 0.0);
    assert!(cut(beyond, &outline).is_none());
}

/// Square across it, the boundary leaves a line as wide as it was, and so it does of one
/// that it does not touch or that has dashes.
#[test]
fn a_wide_line_cut_square_stays_a_line() {
    let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let slanting = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let mut dashed = wide(&[[1.0, 4.0], [20.0, 4.0]], &[2.0; 2], 0.0);
    dashed.set_dash_pattern(2.0, [1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    for (line, outline, end, widths) in [
        (wide(&[[1.0, 4.0], [20.0, 4.0]], &[2.0; 2], 0.0), &square[..], 10.0, vec![]),
        (wide(&[[0.0, 4.0], [20.0, 4.0]], &[2.0, 6.0], 0.0), &square[..], 10.0, vec![2.0, 4.0]),
        (wide(&[[1.0, 2.0], [4.0, 2.0]], &[2.0; 2], 0.0), &slanting[..], 4.0, vec![]),
        (dashed, &slanting[..], 6.0, vec![]),
    ] {
        let width = line.world_width;
        let line = cut(line, outline).expect("a part");
        assert_eq!((line.world_width, line.fill_tris.len()), (width, 0));
        assert!((line.points[1][0] - end).abs() < 1e-4, "{:?}", line.points[1]);
        assert_eq!(line.taper_widths, widths);
    }
}

/// The corners of a line are mitred as the screen has them, and a tapered one is as wide
/// at the cut as it was there.
#[test]
fn a_wide_line_keeps_its_shape_at_a_slanting_cut() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    // Up from (2, 1) to (2, 4) and to the right: 2 by 2 as far as the corner, whose outer
    // end is at (1, 5), and from there to the slanting side.
    let turns = [[2.0, 1.0], [2.0, 4.0], [20.0, 4.0]];
    // Its segments may come apart, as those of a polyline do.
    let apart = [turns[0], turns[1], [f32::NAN; 2], turns[1], turns[2]];
    for points in [&turns[..], &apart[..]] {
        let corner = wide(points, &vec![2.0; points.len()], 0.0);
        let corner = cut(corner, &outline).expect("a part");
        assert!((area(&corner) - (4.0 + 10.0)).abs() < 1e-3, "{}", area(&corner));
        assert!(has_corners(&corner, &[[1.0, 5.0], [3.0, 3.0], [7.0, 3.0], [5.0, 5.0]]));
    }
    // From nothing at x = 0.5 to 4 wide at x = 8.5. Its sides meet the slanting one at
    // x + y = 10: the upper, y = 4 + (x - 0.5) / 4, at x = 4.9, and the lower at x = 7.8333.
    let taper = wide(&[[0.5, 4.0], [8.5, 4.0]], &[0.0, 4.0], 0.0);
    let taper = cut(taper, &outline).expect("a part");
    assert!(has_corners(&taper, &[[0.5, 4.0], [4.9, 5.1], [7.8333, 2.1667]]));
}

/// In a block that stands upright a line that turns lies in the plane of the boundary, and
/// a front plane hides it all or not at all. A straight one does not tell: a road of the
/// plan, seen from the front, would stand up as a wall. It stays a line.
#[test]
fn a_wide_line_of_an_upright_block_is_cut_in_its_plane() {
    // x stays, y goes up and z to the south.
    let up = |[x, y, z]: [f64; 3]| DVec3::new(x, -z, y);
    let ring = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]].map(|[x, y]| up([x, y, 0.0]));
    for (front, shows) in [(3.0, true), (1.0, false)] {
        let mut clip = Clip::new(ring.to_vec(), DVec3::NEG_Y);
        clip.depth.push(Wall::through(up([0.0, 0.0, front]), DVec3::Y));
        let standing = |points: &[[f32; 2]]| {
            let mut line = wide(points, &vec![2.0; points.len()], 2.0);
            let points = line.points.iter().map(|at| up(at.map(f64::from)).as_vec3().to_array());
            line.points = points.collect::<Vec<[f32; 3]>>().into();
            let mut wires = vec![line];
            clip.clip_wires(&mut wires);
            assert_eq!(wires.is_empty(), !shows, "a front plane at {front}");
            wires.pop()
        };
        if let Some(turns) = standing(&[[1.0, 9.0], [1.0, 4.0], [20.0, 4.0]]) {
            let lowest = turns.fill_tris.iter().filter(|at| (at[2] - 3.0).abs() < 1e-3);
            let furthest = lowest.fold(0.0f32, |far, at| far.max(at[0]));
            assert!((furthest - 7.0).abs() < 1e-3, "{furthest}");
            assert!(turns.fill_tris.iter().all(|at| (at[1] + 2.0).abs() < 1e-3));
        }
        if let Some(straight) = standing(&[[1.0, 4.0], [20.0, 4.0]]) {
            assert_eq!((straight.world_width, straight.fill_tris.len()), (2.0, 0));
            assert!((straight.points[1][0] - 6.0).abs() < 1e-4);
        }
    }
}

/// Numbers from 0 to 1 that look drawn by lot, the same every time.
struct Lot(u64);

impl Lot {
    fn next(&mut self) -> f32 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f32 / (1u64 << 31) as f32
    }

    /// One to three lines of one to five segments, with the width at each point, and
    /// whether that is the same all along. Otherwise a segment goes from one to another and
    /// may have none. A point that is not finite parts them.
    fn lines(&mut self) -> (Vec<Vec<[f32; 2]>>, Vec<f32>, bool) {
        let (count, even) = (1 + (self.next() * 3.0) as usize, self.next() < 0.5);
        let widest = 0.3 + 1.2 * self.next();
        let mut widths = Vec::new();
        let lines = (0..count).map(|_| {
            let mut at = glam::Vec2::new(self.next(), self.next()) * 10.0;
            let mut turn = self.next() * std::f32::consts::TAU;
            let mut line = vec![at.to_array()];
            widths.push(widest);
            for segment in 0..1 + (self.next() * 5.0) as usize {
                let next = at + glam::Vec2::from_angle(turn) * (2.5 * widest + 4.0 * self.next());
                turn += (self.next() - 0.5) * 3.4;
                if !even {
                    // Each on its own: from one width to another.
                    if segment > 0 {
                        line.extend([[f32::NAN; 2], at.to_array()]);
                        widths.extend([0.0; 2]);
                    }
                    let mut width = || if self.next() < 0.3 { 0.0 } else { widest * self.next() };
                    *widths.last_mut().expect("a point") = width();
                    widths.push(width());
                } else {
                    widths.push(widest);
                }
                line.push(next.to_array());
                at = next;
            }
            // What parts it from the next.
            widths.push(0.0);
            line
        });
        let lines = lines.collect();
        widths.pop();
        (lines, widths, even)
    }
}

/// How far within a ring a point lies, or how far out of it when that is less than nothing.
fn depth(ring: &[[f32; 2]], at: glam::Vec2) -> f32 {
    let sides = || ring.iter().zip(ring.iter().cycle().skip(1));
    let off = |(a, b): (&[f32; 2], &[f32; 2])| {
        let (from, way) = (glam::Vec2::from(*a), glam::Vec2::from(*b) - glam::Vec2::from(*a));
        let share = (at - from).dot(way) / way.length_squared().max(1e-12);
        at.distance(from + way * share.clamp(0.0, 1.0))
    };
    let nearest = sides().map(off).fold(f32::MAX, f32::min);
    let passes = |(a, b): &(&[f32; 2], &[f32; 2])| {
        (a[1] > at.y) != (b[1] > at.y)
            && at.x < (b[0] - a[0]) * (at.y - a[1]) / (b[1] - a[1]) + a[0]
    };
    if sides().filter(passes).count() % 2 == 1 { nearest } else { -nearest }
}

/// Lines, with the width at each point, and what they are clipped by.
struct Case<'a> {
    outline: &'a [[f32; 2]],
    lines: Vec<Vec<[f32; 2]>>,
    widths: Vec<f32>,
    even: bool,
    glass: bool,
    /// How the drawing is turned, and where in it all of this lies.
    turn: f32,
    out: glam::DVec2,
}

impl Case<'_> {
    /// What is drawn is what lies both on the lines and within the outline. Gives how many
    /// of the points looked at show nothing and something.
    fn draws_what_lies_within(self, name: &str, lot: &mut Lot) -> [usize; 2] {
        let turned = |[x, y]: [f32; 2]| {
            glam::Vec2::from_angle(self.turn).rotate(glam::Vec2::new(x, y)).to_array()
        };
        let bands = |points: &[[f32; 2]], widths: &[f32]| -> Vec<Vec<[f32; 2]>> {
            let bands = crate::entities::common::wide_line_bands(points, |i| 0.5 * widths[i]);
            bands.into_iter().map(|(_, band)| band).collect()
        };
        let outline: Vec<[f32; 2]> = self.outline.iter().copied().map(turned).collect();
        let lines = self.lines.iter().map(|line| line.iter().copied().map(turned).collect());
        let lines: Vec<Vec<[f32; 2]>> = lines.collect();
        let mut whole = Vec::new();
        let mut first = 0;
        for line in &lines {
            whole.extend(bands(line, &self.widths[first..]));
            first += line.len() + 1;
        }
        let place = |[x, y]: [f32; 2]| glam::DVec2::new(x.into(), y.into()) + self.out;
        let points = lines.join(&[f32::NAN; 2]).into_iter().map(|at| place(at).extend(0.0).to_array());
        let mut wire = WireModel::solid_f64("1".to_string(), points.collect(), [1.0; 4], false);
        wire.world_width = self.widths.iter().copied().fold(0.0, f32::max);
        wire.taper_widths = if self.even { Vec::new() } else { self.widths.clone() };
        wire.color[3] = if self.glass { 0.5 } else { 1.0 };
        let ring: Vec<[f64; 2]> = outline.iter().map(|at| place(*at).to_array()).collect();
        let mut drawn = Vec::new();
        if let Some(left) = cut(wire, &ring) {
            let near = |at: DVec3| (at.truncate() - self.out).as_vec2().to_array();
            let points = (0..left.points.len()).map(|i| near(left.point_world(i, 0.0)));
            let mut points: Vec<[f32; 2]> = points.collect();
            // Two points as near as this are one on the screen, and have a corner there.
            let one = (1e-9 * (1.0 + self.out.length())) as f32;
            for i in 2..points.len() {
                let [before, after] = [points[i - 2], points[i]].map(glam::Vec2::from);
                if !points[i - 1][0].is_finite() && before.distance(after) <= one {
                    points[i] = points[i - 2];
                }
            }
            let width = |i: usize| left.taper_widths.get(i).copied().unwrap_or(left.world_width);
            let widths: Vec<f32> = (0..points.len()).map(width).collect();
            drawn = bands(&points, &widths);
            for triangle in left.fill_tris.as_chunks::<3>().0.iter().zip(left.fill_tris_low.as_chunks::<3>().0) {
                let corner = |i: usize| near(joined(triangle.0[i], triangle.1[i]));
                drawn.push([0, 1, 2].map(corner).to_vec());
            }
        }
        let within = |at: glam::Vec2| {
            let lines = whole.iter().map(|band| depth(band, at)).fold(f32::MIN, f32::max);
            lines.min(depth(&outline, at))
        };
        // Nothing sticks out, however thin.
        for corner in drawn.iter().flatten().copied().map(glam::Vec2::from) {
            let out = -within(corner);
            assert!(out < 0.03, "{name}: {corner} is {out} out of {:?}, {:?}", self.lines, self.widths);
        }
        let mut seen = [0; 2];
        for sample in 0..300 {
            // All over, and on the lines or beside them.
            let rings = if sample % 3 == 0 { &drawn } else { &whole };
            let at = match rings.len() {
                0 => glam::Vec2::new(lot.next(), lot.next()) * 14.0 - 2.0,
                count => {
                    let ring = &rings[(lot.next() * count as f32) as usize];
                    let [a, b, c, d] = [0, 1, 2, 3].map(|i| glam::Vec2::from(ring[i.min(ring.len() - 1)]));
                    let [along, over] = [lot.next(), lot.next()].map(|share| 1.4 * share - 0.2);
                    a.lerp(b, along).lerp(d.lerp(c, along), over)
                }
            };
            let shows = within(at);
            let shown = drawn.iter().map(|ring| depth(ring, at)).fold(f32::MIN, f32::max);
            // A hair beside an edge either is right.
            assert!(shows < 0.02 || shown > -2e-3, "{name}: nothing at {at}");
            assert!(shows > -0.02 || shown < 1e-2, "{name}: too much at {at}, by {shown}");
            seen[usize::from(shows > 0.02)] += 1;
        }
        seen
    }
}

fn joined(high: [f32; 3], low: [f32; 3]) -> DVec3 {
    DVec3::from(high.map(f64::from)) + DVec3::from(low.map(f64::from))
}

const TRIANGLE: &[[f32; 2]] = &[[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
const SQUARE: &[[f32; 2]] = &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

/// Whatever the lines and the boundary, what is drawn is what lies on both: the lines that
/// are left, with their corners as the screen has them, and the areas. Also in a drawing
/// that is turned and in one of a survey, whose places are millions.
#[test]
fn wide_lines_show_as_far_as_the_boundary() {
    let outlines = [
        TRIANGLE,
        &[[5.0, -1.0], [11.0, 5.0], [5.0, 11.0], [-1.0, 5.0]],
        &[[1.0, 1.0], [9.0, 2.0], [8.0, 9.0], [5.0, 4.0], [2.0, 8.0]],
        SQUARE,
    ];
    let mut lot = Lot(7);
    let mut seen = [0; 2];
    for case in 0..360 {
        let (lines, widths, even) = lot.lines();
        let survey = glam::DVec2::new(345_678.9, 6_300_123.4);
        let checked = Case {
            outline: outlines[case % outlines.len()],
            lines,
            widths,
            even,
            glass: case % 3 == 0,
            turn: if case % 2 == 0 { 0.0 } else { lot.next() * std::f32::consts::TAU },
            out: if case % 5 == 0 { survey } else { glam::DVec2::ZERO },
        }
        .draws_what_lies_within(&format!("case {case}"), &mut lot);
        (seen[0], seen[1]) = (seen[0] + checked[0], seen[1] + checked[1]);
    }
    assert!(seen[0] > 10_000 && seen[1] > 5_000, "{seen:?}");
}

/// Corners at a boundary, where a line is cut in the mitre of one, beside it or at its tip,
/// and lines that end square in a drawing that is turned.
#[test]
fn the_corners_of_wide_lines_end_at_the_boundary() {
    let other = vec![[1.0, 1.0], [2.0, 1.0]];
    let mut lot = Lot(11);
    for (name, outline, corner, widths) in [
        ("a corner by the top", SQUARE, vec![[-3.0, 9.8], [3.0, 9.8], [3.0, -3.0]], vec![1.0; 3]),
        ("a cut in the mitre", TRIANGLE, vec![[6.0, 8.4], [0.9, 8.4], [0.9, 13.0]], vec![1.0; 3]),
        ("a tip past the top", SQUARE, vec![[4.0, 5.9], [5.0, 9.3], [6.0, 5.9]], vec![1.0; 3]),
        ("a square end", SQUARE, vec![[4.0, 5.0], [14.0, 5.0]], vec![1.0; 2]),
        ("one that widens", SQUARE, vec![[1.0, 8.3], [8.0, 8.3], [8.0, 13.0]], vec![0.0, 4.0, 4.0]),
    ] {
        let even = widths.iter().all(|width| *width == widths[0]);
        for turn in 0..24 {
            // Alone in its wire, and with another line.
            for lines in [vec![corner.clone()], vec![corner.clone(), other.clone()]] {
                let widths = match lines.len() {
                    1 => widths.clone(),
                    _ => [&widths[..], &[0.0, 1.0, 1.0]].concat(),
                };
                let survey = glam::DVec2::new(345_678.9, 6_300_123.4);
                Case {
                    outline,
                    lines,
                    widths,
                    even,
                    glass: turn % 4 == 3,
                    turn: turn as f32 * 0.2617,
                    out: if turn % 3 == 2 { survey } else { glam::DVec2::ZERO },
                }
                .draws_what_lies_within(&format!("{name}, turned {turn}"), &mut lot);
            }
        }
    }
}

/// The legs of a corner may be shorter than its mitre reaches, and cross. Its tip is cut
/// all the same.
#[test]
fn a_corner_of_short_legs_is_cut() {
    let outline = SQUARE.iter().map(|at| at.map(f64::from)).collect::<Vec<_>>();
    let corner = [[4.6, 7.5], [5.0, 9.0], [5.4, 7.5]];
    let apart = [[f32::NAN; 2], [1.0, 1.0], [2.0, 1.0]];
    for points in [corner.to_vec(), [&corner[..], &apart[..]].concat()] {
        let line = cut(wide(&points, &vec![1.0; points.len()], 0.0), &outline).expect("a part");
        let left: Vec<[f32; 2]> = line.points.iter().map(|at| [at[0], at[1]]).collect();
        let bands = crate::entities::common::wide_line_bands(&left, |_| 0.5 * line.world_width);
        let corners = bands.into_iter().flat_map(|(_, band)| band);
        let corners = corners.chain(line.fill_tris.iter().map(|at| [at[0], at[1]]));
        let highest = corners.map(|[_, y]| y).fold(f32::MIN, f32::max);
        assert!((highest - 10.0).abs() < 1e-2, "{highest}");
    }
}

/// The path of a line whose linetype has letters is kept for snaps and is not drawn. As an
/// area it showed, over the gaps and the letters.
#[test]
fn a_path_that_only_snaps_find_is_no_area() {
    let outline = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]];
    let mut path = wide(&[[1.0, 4.0], [20.0, 4.0]], &[2.0; 2], 0.0);
    path.display_visible = false;
    let path = cut(path, &outline).expect("a part");
    assert_eq!((stretches(&path), path.world_width), (vec![vec![[1.0, 4.0], [6.0, 4.0]]], 2.0));
    assert!(path.fill_tris.is_empty());
}
