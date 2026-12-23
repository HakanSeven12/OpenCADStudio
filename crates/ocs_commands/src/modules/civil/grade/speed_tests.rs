//! How long a big job takes, and how much memory it takes.
//!
//! The job: a road of ten kilometres worked at every metre, against
//! strings of twenty thousand points and a surface of a hundred thousand
//! triangles.

use super::test_common as common;

use common::Straight;
use super::alignment::Alignment;
use super::*;
use ocs_survey::conform::string::Vertex;
use ocs_tin::{Tin, Vector3};
use std::mem::size_of;
use std::time::Instant;

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// The length of the road.
const LENGTH: f64 = 10_000.0;

/// A string that follows the alignment, a distance to the right of it,
/// with a vertex every `step` metres.
fn follow(alignment: &dyn Alignment, name: &str, offset: f64, step: f64, level: f64) -> String3d {
    let mut vertices = Vec::new();
    let mut chainage = 0.0;
    while chainage <= LENGTH + 1e-9 {
        let p = alignment.at(chainage).expect("the alignment is there");
        vertices.push(Vertex {
            east: p.east + offset * p.direction[1],
            north: p.north - offset * p.direction[0],
            level,
            bulge: 0.0,
        });
        chainage += step;
    }
    String3d::new(name, vertices).expect("the test string is made")
}

/// The ground: a hundred thousand triangles, twenty metres wide and ten
/// kilometres long, at a step of two metres.
fn ground() -> Tin {
    let mut tin = Tin {
        vertices: Vec::new(),
        triangles: Vec::new(),
        drawn: Vec::new(),
    };
    let columns = 10;
    let rows = (LENGTH + 20.0) as usize / 2;
    for r in 0..=rows {
        for c in 0..=columns {
            tin.vertices.push(Vector3::new(
                E - 2.0 + 2.0 * c as f64,
                N - 10.0 + 2.0 * r as f64,
                99.70,
            ));
        }
    }
    let at = |c: usize, r: usize| r * (columns + 1) + c;
    for r in 0..rows {
        for c in 0..columns {
            tin.triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            tin.triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            tin.drawn.push(true);
            tin.drawn.push(true);
        }
    }
    tin
}

/// The road of ten kilometres, with the strings and the ground.
///
/// The job is big, so the test is left out of the usual run: it is run
/// with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn a_ten_kilometre_road() {
    let road = Straight::new(0.0, LENGTH);
    // The design edge: a vertex every metre.
    let edge = follow(&road, "edge", 8.0, 1.0, 99.76);
    // Two more strings of twenty thousand points each.
    let inner = follow(&road, "inner", 3.5, 0.5, 99.80);
    let outer = follow(&road, "outer", 12.0, 0.5, 99.70);
    let strings = vec![edge.clone(), inner.clone(), outer.clone()];
    let ground = ground();
    println!(
        "the strings: {} {} {} points; the ground: {} triangles",
        edge.vertices.len(),
        inner.vertices.len(),
        outer.vertices.len(),
        ground.triangles.len()
    );
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::ToSurface {
            max_distance: 10.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: LENGTH,
            spacing: Some(1.0),
            smallest_gap: 1.0,
            max_stations: 40000,
            checking_step: Some(1.0),
        },
        direction: Direction::Normal,
        surface: Some(&ground),
        side: Side::Right,
        left_name: Some("left".into()),
        right_name: Some("right".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let started = Instant::now();
    let result = extend(&job).expect("the work is done");
    let elapsed = started.elapsed();
    let line = &result.lines[0];
    let points = line.pieces.iter().map(|p| p.points.len()).sum::<usize>();
    let band = strip(&line.pieces);
    println!(
        "{} chainages, {points} points, {} gaps, {} triangles, in {:?}",
        points,
        line.gaps.len(),
        band.triangles.len(),
        elapsed
    );
    // The memory the job holds: the ground, the strings and the result.
    let ground_bytes = ground.vertices.len() * size_of::<Vector3>()
        + ground.triangles.len() * size_of::<[usize; 3]>()
        + ground.drawn.len() * size_of::<bool>();
    let string_bytes = [&edge, &inner, &outer]
        .iter()
        .map(|s| s.vertices.len() * size_of::<Vertex>())
        .sum::<usize>();
    let result_bytes = points * size_of::<GradePoint>()
        + band.triangles.len() * size_of::<super::Triangle>()
        + line.gaps.len() * size_of::<super::Gap>();
    println!(
        "memory: ground {:.1} MB, strings {:.1} MB, result {:.1} MB",
        ground_bytes as f64 / 1e6,
        string_bytes as f64 / 1e6,
        result_bytes as f64 / 1e6
    );
    // The work was done at every metre of the road.
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    assert_eq!(points, 10_001, "{points}");
}

/// The same job, but with a checking step of half a metre: the work is
/// tried between the chainages to work at, and there is a try between
/// every two of them.
#[test]
#[ignore]
fn a_ten_kilometre_road_with_a_checking_step() {
    let road = Straight::new(0.0, LENGTH);
    let edge = follow(&road, "edge", 8.0, 1.0, 99.76);
    let inner = follow(&road, "inner", 3.5, 0.5, 99.80);
    let outer = follow(&road, "outer", 12.0, 0.5, 99.70);
    let strings = vec![edge.clone(), inner.clone(), outer.clone()];
    let ground = ground();
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::ToSurface {
            max_distance: 10.0,
        },
        stations: StationSettings {
            from: 0.0,
            to: LENGTH,
            spacing: Some(1.0),
            smallest_gap: 1.0,
            max_stations: 40000,
            checking_step: Some(0.5),
        },
        direction: Direction::Normal,
        surface: Some(&ground),
        side: Side::Right,
        left_name: Some("left".into()),
        right_name: Some("right".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let started = Instant::now();
    let result = extend(&job).expect("the work is done");
    let elapsed = started.elapsed();
    let line = &result.lines[0];
    let points = line.pieces.iter().map(|p| p.points.len()).sum::<usize>();
    println!(
        "with a checking step of 0.5 m: {points} points, {} gaps, in {:?}",
        line.gaps.len(),
        elapsed
    );
    assert!(line.gaps.is_empty(), "{:?}", line.gaps);
    assert_eq!(points, 10_001, "{points}");
}

/// The same job, but with a target that does not cut the ground: the
/// difference is the time the ground takes.
#[test]
#[ignore]
fn a_ten_kilometre_road_without_the_ground() {
    let road = Straight::new(0.0, LENGTH);
    let edge = follow(&road, "edge", 8.0, 1.0, 99.76);
    let inner = follow(&road, "inner", 3.5, 0.5, 99.80);
    let outer = follow(&road, "outer", 12.0, 0.5, 99.70);
    let strings = vec![edge.clone(), inner.clone(), outer.clone()];
    let job = Job {
        alignment: &road,
        start: &edge,
        strings: &strings,
        grade: Grade::Percent(-3.0),
        target: Target::Distance { distance: 10.0 },
        stations: StationSettings {
            from: 0.0,
            to: LENGTH,
            spacing: Some(1.0),
            smallest_gap: 1.0,
            max_stations: 40000,
            checking_step: None,
        },
        direction: Direction::Normal,
        surface: None,
        side: Side::Right,
        left_name: Some("left".into()),
        right_name: Some("right".into()),
        grade_settings: GradeSettings {
            min_offset_gap: 0.01,
        },
    };
    let started = Instant::now();
    let result = extend(&job).expect("the work is done");
    println!("without the ground: {:?}", started.elapsed());
    assert_eq!(result.lines[0].pieces.len(), 1);
}
