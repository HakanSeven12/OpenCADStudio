use super::*;

fn line(start: [f64; 2], end: [f64; 2]) -> Line {
    Line { start, end }
}

/// Each path is one object: lines from point to point.
fn drawing(paths: &[&[[f64; 2]]]) -> Sources {
    paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let segments = path.windows(2).map(|p| line(p[0], p[1])).collect();
            let source = BoundarySource {
                segments,
                curves: Vec::new(),
            };
            (Handle::new(index as u64 + 1), source)
        })
        .collect()
}

fn handles(sources: &Sources) -> Vec<Handle> {
    sources.keys().copied().collect()
}

/// The two points of each gap, in a fixed order, to a thousandth.
fn ends(gaps: &[Line]) -> Vec<[[i64; 2]; 2]> {
    gaps.iter()
        .map(|gap| {
            let mut ends = [gap.start, gap.end].map(|p| p.map(|v| (v * 1000.0).round() as i64));
            ends.sort();
            ends
        })
        .collect()
}

/// A 100 x 50 room of four lines; the left wall stops 0.4 above the floor.
const ROOM: [&[[f64; 2]]; 4] = [
    &[[0.0, 0.0], [100.0, 0.0]],
    &[[100.0, 0.0], [100.0, 50.0]],
    &[[100.0, 50.0], [0.0, 50.0]],
    &[[0.0, 50.0], [0.0, 0.4]],
];

#[test]
fn a_gap_at_a_corner_is_found() {
    let gaps = boundary_gaps_around(&drawing(&ROOM), [50.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
}

/// The floor goes on past the wall, so the wall's end has no end to pair with.
#[test]
fn an_end_that_stops_short_of_the_middle_of_an_object_is_found() {
    let mut room = ROOM;
    room[0] = &[[-30.0, 0.0], [100.0, 0.0]];
    let gaps = boundary_gaps_around(&drawing(&room), [50.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
}

#[test]
fn the_two_ends_of_one_open_polyline_are_a_gap() {
    let room = drawing(&[&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0], [0.0, 0.5]]]);
    let gaps = boundary_gaps_around(&room, [4.0, 4.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 500]]]);
}

/// The nearest gap comes first, whatever its size.
#[test]
fn every_gap_of_the_area_is_found_nearest_first() {
    let room = drawing(&[
        &[[0.0, 0.0], [99.0, 0.0]],
        &[[100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.4]],
    ]);
    let left = [[0, 0], [0, 400]];
    let right = [[99_000, 0], [100_000, 0]];
    let near_left = boundary_gaps_around(&room, [10.0, 10.0], 0.0);
    assert_eq!(ends(&near_left), [left, right]);
    let near_right = boundary_gaps_around(&room, [90.0, 10.0], 0.0);
    assert_eq!(ends(&near_right), [right, left]);
}

/// A smaller gap that does not open the picked area says nothing about it.
#[test]
fn a_gap_elsewhere_is_left_out() {
    let mut paths = ROOM.to_vec();
    paths.extend([
        // Next to the room, a box with a smaller gap.
        &[
            [200.0, 0.0],
            [220.0, 0.0],
            [220.0, 20.0],
            [200.0, 20.0],
            [200.0, 0.1],
        ][..],
        // In the room, two loose lines that almost meet.
        &[[60.0, 10.0], [70.0, 10.0]][..],
        &[[70.2, 10.0], [80.0, 10.0]][..],
    ]);
    let gaps = boundary_gaps_around(&drawing(&paths), [50.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
}

/// The uncapped ends of a wall are nearer to each other than to the ends
/// across the opening.
#[test]
fn an_opening_between_open_wall_ends_is_found() {
    let room = drawing(&[
        &[
            [0.0, 20.0],
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 50.0],
            [0.0, 50.0],
            [0.0, 29.0],
        ],
        &[
            [-1.0, 20.0],
            [-1.0, -1.0],
            [101.0, -1.0],
            [101.0, 51.0],
            [-1.0, 51.0],
            [-1.0, 29.0],
        ],
    ]);
    let gaps = boundary_gaps_around(&room, [50.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 20_000], [0, 29_000]]]);
}

/// The gap tolerance closes a gap between two ends, but not one between an end
/// and the middle of an object.
#[test]
fn a_gap_that_the_tolerance_closes_is_left_out() {
    let ends_only = drawing(&[
        &[[0.0, 0.0], [99.0, 0.0]],
        &[[100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.4]],
    ]);
    let gaps = boundary_gaps_around(&ends_only, [50.0, 25.0], 0.5);
    assert_eq!(ends(&gaps), [[[99_000, 0], [100_000, 0]]]);

    let short = drawing(&[
        &[[-30.0, 0.0], [100.0, 0.0]],
        &[[100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.4]],
    ]);
    let gaps = boundary_gaps_around(&short, [50.0, 25.0], 0.5);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
}

#[test]
fn an_open_side_is_not_a_gap() {
    let sides = drawing(&[&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0]]]);
    assert!(boundary_gaps_around(&sides, [4.0, 4.0], 0.0).is_empty());
    assert!(boundary_gaps_among(&sides, &handles(&sides)).is_empty());
}

#[test]
fn a_pick_outside_or_in_an_empty_drawing_has_no_gaps() {
    assert!(boundary_gaps_around(&drawing(&ROOM), [300.0, 25.0], 0.0).is_empty());
    assert!(boundary_gaps_around(&drawing(&[]), [0.0, 0.0], 0.0).is_empty());
    assert!(boundary_gaps_among(&drawing(&[]), &[]).is_empty());
}

/// At survey coordinates.
#[test]
fn a_gap_far_from_the_origin_is_found() {
    let [x, y] = [500_000.0, 4_500_000.0];
    let at = |p: [f64; 2]| [p[0] + x, p[1] + y];
    let room = ROOM.map(|wall| wall.iter().map(|&p| at(p)).collect::<Vec<_>>());
    let walls: Vec<&[[f64; 2]]> = room.iter().map(Vec::as_slice).collect();
    let gaps = boundary_gaps_around(&drawing(&walls), at([50.0, 25.0]), 0.0);
    assert_eq!(gaps.len(), 1);
    assert!((distance(gaps[0].start, gaps[0].end) - 0.4).abs() < 1e-6);
}

#[test]
fn the_gaps_of_a_selection_are_found() {
    let room = drawing(&ROOM);
    let gaps = boundary_gaps_among(&room, &handles(&room));
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
    // Only the selected objects count: without the floor a side is open.
    let walls: Vec<Handle> = (2..=4).map(Handle::new).collect();
    assert!(boundary_gaps_among(&room, &walls).is_empty());
}

/// The floor stops short of a wall that runs on past it, and something small
/// that is no part of the boundary is nearer: only straight ahead closes it.
#[test]
fn a_gap_is_found_straight_ahead_past_a_nearer_object() {
    // The floor rises 1 in 4, the wall leans 2 in 60; they meet at (100, 25).
    let room = drawing(&[
        &[[0.0, 0.0], [98.0, 24.5]],
        &[[99.0, -5.0], [101.0, 55.0]],
        &[[101.0, 55.0], [0.0, 55.0], [0.0, 0.0]],
        &[
            [98.0, 23.5],
            [98.4, 23.5],
            [98.4, 24.2],
            [98.0, 24.2],
            [98.0, 23.5],
        ],
    ]);
    let gaps = boundary_gaps_around(&room, [50.0, 40.0], 0.0);
    assert_eq!(ends(&gaps), [[[98_000, 24_500], [100_000, 25_000]]]);
}

/// More loose ends than are looked at: the nearest to the pick count.
#[test]
fn a_gap_is_found_among_many_loose_ends_farther_away() {
    let dashes: Vec<[[f64; 2]; 2]> = (0..600)
        .map(|k| {
            let [x, y] = [150.0 + f64::from(k % 30) * 3.0, f64::from(k / 30) * 3.0];
            [[x, y], [x + 1.0, y + 0.5]]
        })
        .collect();
    let mut paths = ROOM.to_vec();
    paths.extend(dashes.iter().map(|dash| &dash[..]));
    let gaps = boundary_gaps_around(&drawing(&paths), [20.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[0, 0], [0, 400]]]);
}

#[test]
fn a_ray_meets_a_segment_ahead_of_it_only() {
    let direction = [0.6, 0.8];
    let across = line([6.0, 7.0], [9.0, 15.0]);
    let t = ray_hit([1.0, 2.0], direction, &across).unwrap();
    let at = [1.0 + 0.6 * t, 2.0 + 0.8 * t];
    assert!(distance(at, closest(&across, at)) < 1e-9);
    assert!((t - 125.0 / 12.0).abs() < 1e-9, "{t}");
    // Behind it, past either end of the segment, along it, and at its start.
    assert_eq!(ray_hit([1.0, 2.0], [-0.6, -0.8], &across), None);
    let past = [
        line([9.0, 15.0], [12.0, 23.0]),
        line([3.0, -1.0], [6.0, 7.0]),
    ];
    assert_eq!(past.map(|l| ray_hit([1.0, 2.0], direction, &l)), [None; 2]);
    let along = line([4.0, 6.0], [7.0, 10.0]);
    assert_eq!(ray_hit([1.0, 2.0], [3.0, 4.0], &along), None);
    assert_eq!(ray_hit([6.0, 7.0], direction, &across), None);
}

#[test]
fn boxes_and_their_distances() {
    let (min, max) = ([2.0, 3.0], [5.0, 9.0]);
    assert_eq!(box_distance([3.0, 4.0], min, max), 0.0);
    assert_eq!(box_distance([-2.0, 0.0], min, max), 5.0);
    assert_eq!(box_distance([8.0, 13.0], min, max), 5.0);
    assert!(boxes_meet(&(min, max), &([5.0, 9.0], [6.0, 10.0])));
    assert!(!boxes_meet(&(min, max), &([6.0, 4.0], [7.0, 5.0])));
    assert!(!boxes_meet(&(min, max), &([3.0, 10.0], [4.0, 11.0])));
    assert!(!boxes_meet(&(min, max), &([0.0, 4.0], [1.0, 5.0])));
}

/// Away from the origin, with a second wall behind the one that is met.
#[test]
fn a_gap_ahead_ends_at_the_first_object_in_the_way() {
    let at = |[x, y]: [f64; 2]| [x + 700.0, y - 300.0];
    let paths = [
        vec![[0.0, 0.0], [98.0, 24.5]],
        vec![[99.0, -5.0], [101.0, 55.0]],
        vec![[103.0, -5.0], [105.0, 55.0]],
        vec![[107.0, -5.0], [109.0, 55.0]],
        vec![[120.0, 55.0], [0.0, 55.0], [0.0, 0.0]],
        // Nearer than the wall, and no part of the boundary.
        vec![
            [98.0, 23.5],
            [98.4, 23.5],
            [98.4, 24.2],
            [98.0, 24.2],
            [98.0, 23.5],
        ],
    ]
    .map(|path| path.into_iter().map(at).collect::<Vec<_>>());
    let paths: Vec<&[[f64; 2]]> = paths.iter().map(Vec::as_slice).collect();
    let gaps = boundary_gaps_around(&drawing(&paths), at([50.0, 40.0]), 0.0);
    assert_eq!(ends(&gaps), [[[798_000, -275_500], [800_000, -275_000]]]);
}

/// The end runs beside the wall and meets nothing near ahead of it: the gap
/// goes across to the nearest of the wall's segments, not to another object.
#[test]
fn a_gap_beside_an_end_goes_to_the_nearest_segment() {
    let room = drawing(&[
        &[
            [100.0, 50.0],
            [0.0, 50.0],
            [0.0, 0.0],
            [99.0, 0.0],
            [99.0, 5.0],
        ],
        &[
            [140.0, -5.0],
            [100.0, -5.0],
            [100.0, 20.0],
            [100.0, 55.0],
            [140.0, 55.0],
        ],
        &[[103.0, -20.0], [103.0, 80.0]],
        &[
            [90.0, 5.0],
            [90.0, 8.0],
            [92.0, 8.0],
            [92.0, 5.0],
            [90.0, 5.0],
        ],
    ]);
    let gaps = boundary_gaps_around(&room, [50.0, 25.0], 0.0);
    assert_eq!(ends(&gaps), [[[99_000, 5_000], [100_000, 5_000]]]);
}

/// The size of the area counts, not where it is.
#[test]
fn an_open_side_far_from_the_origin_is_not_a_gap() {
    let sides = drawing(&[&[
        [500.0, 700.0],
        [509.0, 700.0],
        [509.0, 709.0],
        [500.0, 709.0],
    ]]);
    assert!(boundary_gaps_around(&sides, [504.0, 704.0], 0.0).is_empty());
}
