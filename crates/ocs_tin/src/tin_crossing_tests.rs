// Ported from acadrust (MPL-2.0), classes/civil/create/tin_crossing_tests.rs; this file stays under MPL-2.0.
use super::{build, orient};
use crate::definition::{TinBreaklineType, TinDefinition, TinLines, TinOperation};
use crate::{Vector2, Vector3};

// The reference application's FindElevationAtXY at the generated crossing in #1020.
// Loop order matches the capture, including the short/long road pair.
const BREAKLINE_ELEVATIONS: [f64; 64] = [
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.559999999962,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.559999999962,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.559999999964,
    0.325306625578,
    0.325306625578,
    0.325306625578,
    0.559999999964,
    0.325306625578,
    0.325306625578,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
    0.325306625579,
];

// (Far X, elevations for seed Y = 18 and 18.99), in the two generated captures.
const POINT_ELEVATIONS: [(f64, [f64; 2]); 20] = [
    (150.0, [0.325306625578, 0.325306625578]),
    (190.0, [0.325306625578, 0.325306625578]),
    (194.0, [0.325306625578, 0.325306625578]),
    (195.0, [0.325306625578, 0.325306625578]),
    (196.0, [0.325306625578, 0.325306625578]),
    (215.0, [0.325306625578, 0.325306625578]),
    (250.0, [0.325306625578, 0.325306625578]),
    (275.0, [0.325306625578, 0.325306625578]),
    (300.0, [0.325306625578, 0.325306625578]),
    (325.0, [0.325306625578, 0.325306625578]),
    (350.0, [0.325306625578, 0.325306625578]),
    (375.0, [0.325306625578, 0.325306625578]),
    (400.0, [0.325306625578, 0.325306625578]),
    (425.0, [0.325306625578, 0.325306625578]),
    (450.0, [0.559999999962, 0.325306625578]),
    (475.0, [0.559999999962, 0.325306625578]),
    (490.0, [0.559999999962, 0.325306625578]),
    (500.0, [0.559999999962, 0.325306625578]),
    (550.0, [0.559999999962, 0.325306625578]),
    (650.0, [0.559999999962, 0.325306625578]),
];

fn definition(operation: TinOperation, _sources: Vec<u64>) -> TinDefinition {
    TinDefinition { operation }
}

fn breakline(points: Vec<Vector3>, sources: Vec<u64>) -> TinDefinition {
    definition(
        TinOperation::Breaklines(
            TinBreaklineType::Standard,
            TinLines {
                polylines: if points.is_empty() {
                    Vec::new()
                } else {
                    vec![points]
                },
                mid_ordinate: 0.1,
                maximum_distance: 5.0,
                weeding_distance: 5.0,
                weeding_angle: 0.0,
            },
        ),
        sources,
    )
}

fn road(point: impl Fn(f64, f64, f64) -> Vector3, offset: f64, long: bool) -> TinDefinition {
    let mut points = Vec::new();
    if long {
        points.extend([point(-75.0, 3.0, 0.49), point(-60.0, 0.0, 0.31)]);
    }
    points.extend([
        point(-5.0, 0.04, 0.0),
        point(-1.0, offset, 0.317),
        point(-0.998, 0.0, 0.317),
        point(0.3, 0.0, 0.326),
        point(0.302, offset, 0.32602),
        point(1.4, 0.0, 0.334),
        point(5.0, 0.0, 0.35),
    ]);
    if long {
        points.extend([
            point(40.0, 0.0, 0.55),
            point(75.0, 3.0, 0.65),
            point(90.0, 15.0, 0.72),
        ]);
    }
    breakline(points, Vec::new())
}

fn crossing_elevations(
    mut definitions: Vec<TinDefinition>,
    point: impl Fn(f64, f64, f64) -> Vector3,
) -> Vec<f64> {
    // The grade breakline, as a site feature line resolves to.
    definitions.push(breakline(
        vec![
            point(0.2, 120.0, 0.0),
            point(0.2, 110.0, 0.32),
            point(0.2, 43.0, 0.99),
            point(0.2, -1.0, 0.55),
        ],
        Vec::new(),
    ));
    let (tin, hidden) = build(&definitions).unwrap();
    let sample = point(0.2, 0.0, 0.0);
    tin.triangles
        .iter()
        .zip(hidden)
        .filter(|(_, hidden)| !hidden)
        .filter_map(|(face, _)| {
            let [a, b, c] = face.map(|i| tin.vertices[i]);
            let area = orient(a, b, c);
            let weights = [
                orient(b, c, sample) / area,
                orient(c, a, sample) / area,
                orient(a, b, sample) / area,
            ];
            weights
                .iter()
                .all(|&weight| weight >= -1e-8)
                .then_some(a.z * weights[0] + b.z * weights[1] + c.z * weights[2])
        })
        .collect()
}

#[test]
fn distant_breakline_crossings_match_reference() {
    let mut mismatches = Vec::new();
    let mut expected = BREAKLINE_ELEVATIONS.into_iter();
    for translation in [0.0, 500_000.0] {
        for rotation in [0.0_f64, 0.35] {
            let (sin, cos) = rotation.sin_cos();
            let point = |x, y, z| {
                Vector3::new(
                    translation + x * cos - y * sin,
                    3.0 * translation + x * sin + y * cos,
                    z,
                )
            };
            for far in [0.0, 50.0, 500.0, 1200.0] {
                for offset in [0.0, 0.001] {
                    for long in [false, true] {
                        let mut definitions = vec![road(point, offset, long)];
                        if far > 0.0 {
                            definitions.push(breakline(
                                vec![
                                    point(far, 0.0, -4.0),
                                    point(far + 8.0, -9.0, -3.8),
                                    point(far + 30.0, -10.0, -3.7),
                                ],
                                Vec::new(),
                            ));
                        }
                        let z = expected.next().unwrap();
                        let actual = crossing_elevations(definitions, point);
                        if actual.is_empty() || actual.iter().any(|a| (a - z).abs() > 1e-8) {
                            mismatches.push(format!(
                                "translation={translation}, rotation={rotation}, far={far}, offset={offset}, long={long}, expected={z}, got {actual:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(expected.next().is_none());
    assert!(
        mismatches.is_empty(),
        "{} / 64 mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

#[test]
fn expanding_point_operation_crossings_match_reference() {
    let mut mismatches = Vec::new();
    let point = Vector3::new;
    for (far, expected) in POINT_ELEVATIONS {
        for (seed_y, z) in [18.0, 18.99].into_iter().zip(expected) {
            let add = |p| definition(TinOperation::AddPoints(vec![p]), Vec::new());
            let definitions = vec![
                road(point, 0.0, true),
                add(point(95.0, seed_y, -4.0)),
                add(point(far, 0.0, -4.0)),
            ];
            let actual = crossing_elevations(definitions, point);
            if actual.is_empty() || actual.iter().any(|a| (a - z).abs() > 1e-8) {
                mismatches.push(format!(
                    "seed_y={seed_y}, far={far}, expected={z}, got {actual:?}"
                ));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} / 40 mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

#[test]
fn move_vertex_expands_bounds_before_a_later_point_operation() {
    let point = Vector3::new;
    let from = point(0.0, 0.0, 1.0);
    let to = point(200.0, 0.0, from.z);
    let (tin, _) = build(&[
        definition(
            TinOperation::AddPoints(vec![from, point(5.0, 5.0, 2.0), point(0.0, 10.0, 3.0)]),
            Vec::new(),
        ),
        definition(
            TinOperation::MoveVertex {
                from: Vector2::new(from.x, from.y),
                to: Vector2::new(to.x, to.y),
            },
            Vec::new(),
        ),
        definition(
            TinOperation::AddPoints(vec![point(300.0, 0.0, 4.0)]),
            Vec::new(),
        ),
    ])
    .unwrap();
    assert!(tin.vertices[4..].contains(&to));
    assert!(!tin.vertices[4..].contains(&from));
}
