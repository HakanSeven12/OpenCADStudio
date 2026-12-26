// Moved from acadrust (MPL-2.0), tests/civil_linked_wall_diagonal_order.rs; this file stays under MPL-2.0.
//! Linked feature-line order across a narrow wall, from generated walls of the
//! reference application. The fixtures use no external drawing (acadrust#979).
//!
//! The rails share stations, so every quad of the wall is an exact rectangle and its
//! diagonal is a Delaunay tie. The reference application breaks the tie by the order the sources are listed in.
//! The walls sit 1,000 ft from the origin: near zero, rounding in the vertices it inserts
//! at the maximum distance breaks some ties instead, so origin fixtures don't show the order.

use document::acadrust::{
    classes::aec::civil::{
        create::{add_feature_line, add_site, add_tin_surface_with_crossing, SurfaceProperties},
        TinBreaklineType, TinCrossingElevation, TinDefinition, TinLines, TinOperation,
    },
    entities::{EntityType, ExtendedEntityData},
    types::Vector3,
    CadDocument,
};

const MAX_ELEVATION_DELTA: f64 = 1e-6;
const OFFSET: f64 = 1000.0;
const STATIONS: [f64; 5] = [-3.0, -0.05265, 0.0, 7.22, 12.0];

fn toe(x: f64) -> Vector3 {
    Vector3::new(OFFSET + x, OFFSET, 9.5 - 0.2 * x)
}

fn crest(x: f64) -> Vector3 {
    Vector3::new(OFFSET + x, OFFSET + 0.01, 10.0)
}

fn upper(x: f64) -> Vector3 {
    Vector3::new(OFFSET + x, OFFSET + 0.02, 10.5 + 0.1 * x)
}

/// Visible triangles of a TIN built from `rails` as feature lines, one site each,
/// listed in `order` in a single standard breakline definition.
fn build(rails: &[Vec<Vector3>], order: &[usize], weeding_distance: f64) -> Vec<[Vector3; 3]> {
    ocs_model::entities::civil::use_surface_engine();
    let mut drawing = CadDocument::new();
    let ids: Vec<u64> = rails
        .iter()
        .enumerate()
        .map(|(i, rail)| {
            let site = add_site(&mut drawing, &format!("Rail {i} site"), "").unwrap();
            add_feature_line(&mut drawing, site, &format!("Rail {i}"), rail, None)
                .unwrap()
                .value()
        })
        .collect();
    let definition = TinDefinition {
        operation: TinOperation::Breaklines(
            TinBreaklineType::Standard,
            TinLines {
                objects: ids.len() as _,
                polylines: Vec::new(),
                mid_ordinate: 0.1,
                maximum_distance: 5.0,
                weeding_distance,
                weeding_angle: 0.0,
            },
        ),
        id: [0; 16],
        texts: vec!["Generated linked wall rails".to_owned()],
        sources: order.iter().map(|&i| ids[i]).collect(),
    };
    let handle = add_tin_surface_with_crossing(
        &mut drawing,
        &SurfaceProperties::default(),
        &[definition],
        false,
        TinCrossingElevation::UseNone,
    )
    .unwrap();
    let mesh = drawing
        .entities()
        .find_map(|entity| {
            let EntityType::Extended(entity) = entity else {
                return None;
            };
            let ExtendedEntityData::Civil(data) = &entity.data else {
                return None;
            };
            (entity.common.handle == handle)
                .then(|| data.tin_surface())
                .flatten()
        })
        .expect("generated TIN exists");
    mesh.triangles
        .iter()
        .filter(|face| face.is_visible())
        .map(|face| face.vertices.map(|i| mesh.vertices[i as usize].position))
        .collect()
}

fn has_station(triangles: &[[Vector3; 3]], expected: Vector3) -> bool {
    triangles
        .iter()
        .flatten()
        .any(|point| (point.x - expected.x).abs() < 1e-7 && (point.y - expected.y).abs() < 1e-7)
}

fn elevation(triangles: &[[Vector3; 3]], x: f64, y: f64) -> f64 {
    let query = Vector3::new(OFFSET + x, OFFSET + y, 0.0);
    let cross = |a: Vector3, b: Vector3| a.x * b.y - a.y * b.x;
    triangles
        .iter()
        .find_map(|&[a, b, c]| {
            let (u, v, q) = (b - a, c - a, query - a);
            let area = cross(u, v);
            if area == 0.0 {
                return None;
            }
            let (x, y) = (cross(q, v) / area, cross(u, q) / area);
            (x.min(y).min(1.0 - x - y) >= -1e-7).then_some(a.z + x * u.z + y * v.z)
        })
        .expect("query lies in the visible wall strip")
}

/// The toe/crest wall from acadrust#979, sampled between the rails at X = 1.805.
fn two_rail_sample(crest_first: bool, reverse_rails: bool, weeding_distance: f64) -> f64 {
    let mut stations = STATIONS;
    if reverse_rails {
        stations.reverse();
    }
    let rails = [stations.map(toe).to_vec(), stations.map(crest).to_vec()];
    let order = if crest_first { [1, 0] } else { [0, 1] };
    let triangles = build(&rails, &order, weeding_distance);
    assert_eq!(
        has_station(&triangles, crest(0.0)),
        !(reverse_rails && weeding_distance > 0.0)
    );
    for expected in [crest(3.61), toe(0.0), toe(3.61)] {
        assert!(has_station(&triangles, expected));
    }
    elevation(&triangles, 1.805, 0.005)
}

fn assert_elevation(actual: f64, native: f64) {
    assert!(
        (actual - native).abs() <= MAX_ELEVATION_DELTA,
        "expected reference elevation {native:.9} ft, received {actual:.9} ft"
    );
}

#[test]
fn linked_wall_toe_first_matches_native() {
    assert_elevation(two_rail_sample(false, false, 0.0), 9.389);
    assert_elevation(two_rail_sample(false, false, 5.0), 9.389);
    assert_elevation(two_rail_sample(false, true, 0.0), 9.75);
    assert_elevation(two_rail_sample(false, true, 5.0), 9.75);
}

#[test]
fn linked_wall_crest_first_matches_native() {
    assert_elevation(two_rail_sample(true, false, 0.0), 9.75);
    assert_elevation(two_rail_sample(true, false, 5.0), 9.75);
    assert_elevation(two_rail_sample(true, true, 0.0), 9.389);
    assert_elevation(two_rail_sample(true, true, 5.0), 9.75);
}

/// Between the lower and middle rails (Y = 0.005) and the middle and upper rails
/// (Y = 0.015), at X = 1.805 and 5.415.
const THREE_RAIL_SAMPLES: [(f64, f64); 4] = [
    (1.805, 0.005),
    (1.805, 0.015),
    (5.415, 0.005),
    (5.415, 0.015),
];

#[test]
fn three_rail_walls_follow_listed_order() {
    let rails = [
        STATIONS.map(toe).to_vec(),
        STATIONS.map(crest).to_vec(),
        STATIONS.map(upper).to_vec(),
    ];
    // Reference elevations at THREE_RAIL_SAMPLES for each listed order.
    let native = [
        ([0, 1, 2], [9.389, 10.25, 9.028, 10.4305]),
        ([0, 2, 1], [9.389, 10.4305, 9.028, 10.611]),
        ([1, 0, 2], [9.75, 10.25, 9.389, 10.4305]),
        ([1, 2, 0], [9.75, 10.25, 9.389, 10.4305]),
        ([2, 0, 1], [9.389, 10.4305, 9.028, 10.611]),
        ([2, 1, 0], [9.75, 10.4305, 9.389, 10.611]),
    ];
    for (order, expected) in native {
        let triangles = build(&rails, &order, 0.0);
        for ((x, y), native) in THREE_RAIL_SAMPLES.into_iter().zip(expected) {
            assert_elevation(elevation(&triangles, x, y), native);
        }
    }
}
