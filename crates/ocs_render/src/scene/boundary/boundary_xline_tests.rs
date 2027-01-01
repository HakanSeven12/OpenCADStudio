use super::*;

fn rect_edge(scene: &mut Scene, start: [f64; 3], end: [f64; 3]) -> document::Handle {
    scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(start[0], start[1], start[2]),
        document::types::Vector3::new(end[0], end[1], end[2]),
    )))
}

#[test]
fn hatch_seed_stays_in_a_region_bounded_by_a_clockwise_arc() {
    use document::entities::{BoundaryEdge, BoundaryPath, CircularArcEdge, LineEdge};
    use document::types::Vector2;
    // The part of a 50 x 30 rectangle right of a radius-20 circle at
    // (25, 15), as HATCH stores it: three lines and a clockwise arc.
    let x = 25.0 + 175f64.sqrt();
    let line = |a: [f64; 2], b: [f64; 2]| {
        BoundaryEdge::Line(LineEdge {
            start: Vector2::new(a[0], a[1]),
            end: Vector2::new(b[0], b[1]),
        })
    };
    let angle = (15f64).atan2(x - 25.0);
    let mut path = BoundaryPath::new();
    path.edges = vec![
        line([x, 0.0], [50.0, 0.0]),
        line([50.0, 0.0], [50.0, 30.0]),
        line([50.0, 30.0], [x, 30.0]),
        BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(25.0, 15.0),
            radius: 20.0,
            start_angle: std::f64::consts::TAU - angle,
            end_angle: std::f64::consts::TAU + angle,
            counter_clockwise: false,
        }),
    ];
    let [sx, sy] = hatch_path_seed(&path).expect("a seed");
    assert!(sx < 50.0 && (0.0..30.0).contains(&sy));
    assert!(
        (sx - 25.0).hypot(sy - 15.0) > 20.0,
        "seed {sx},{sy} is inside the circle"
    );
}

#[test]
fn xline_splits_rectangle_into_two_faces() {
    let mut scene = Scene::new();
    rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
    rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
    rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
    // Infinite vertical construction line through x=5.
    scene.add_entity(EntityType::XLine(document::entities::XLine::new(
        document::types::Vector3::new(5.0, 0.0, 0.0),
        document::types::Vector3::new(0.0, 1.0, 0.0),
    )));

    let sources = scene
        .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
    let faces = boundary_faces(&sources, 1.0e-6);
    assert_eq!(
        faces.len(),
        2,
        "vertical xline must split the 10x10 rectangle into two faces"
    );
}

#[test]
fn ray_splits_rectangle_into_two_faces() {
    let mut scene = Scene::new();
    rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
    rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
    rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
    // Ray starting below the rectangle, pointing up through x=5.
    scene.add_entity(EntityType::Ray(document::entities::Ray::new(
        document::types::Vector3::new(5.0, -5.0, 0.0),
        document::types::Vector3::new(0.0, 1.0, 0.0),
    )));

    let sources = scene
        .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
    let faces = boundary_faces(&sources, 1.0e-6);
    assert_eq!(
        faces.len(),
        2,
        "upward ray must split the 10x10 rectangle into two faces"
    );
}

/// A line on the drawing plane cuts the raised outline in two; an object
/// drawn at that height, or moved since it was raised, bounds nothing.
#[test]
fn an_object_raised_to_show_it_in_3d_still_bounds_on_the_drawing_plane() {
    let faces = |said: Option<f64>, moved: f64| {
        let mut scene = Scene::new();
        let mut outline = document::entities::LwPolyline::new();
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
            outline.add_point(document::types::Vector2::new(x, y));
        }
        outline.is_closed = true;
        outline.elevation = 2.5;
        let outline = scene.add_entity(EntityType::LwPolyline(outline));
        rect_edge(&mut scene, [5.0, -1.0, 0.0], [5.0, 11.0, 0.0]);
        if let Some(by) = said {
            let entity = scene.session.document.get_entity(outline).expect("outline");
            scene.session.visibility.raised.set("map", entity, by);
        }
        if let Some(EntityType::LwPolyline(line)) = scene.session.document.get_entity_mut(outline) {
            line.elevation += moved;
        }
        scene.bump_geometry();
        let plane = crate::entities::transform::WorkingPlane::default();
        let drawn = scene.boundary_sources_on_plane(plane, 1.0e-6);
        let picked = scene.boundary_sources_for_selection(plane, 1.0e-6, &[outline]);
        (boundary_faces(&drawn, 1.0e-6).len(), boundary_faces(&picked, 1.0e-6).len())
    };
    assert_eq!(faces(Some(2.5), 0.0), (2, 1));
    assert_eq!(faces(Some(2.5), 1.0), (0, 0), "moved up since it was raised");
    assert_eq!(faces(Some(1.0), 0.0), (0, 0), "drawn above the plane and raised from there");
    assert_eq!(faces(None, 0.0), (0, 0), "drawn at that height");
    assert_eq!(faces(Some(2.5), -2.5), (2, 1), "back where it was drawn");
}

#[test]
fn xline_source_clips_to_given_bounds() {
    let xline = EntityType::XLine(document::entities::XLine::new(
        document::types::Vector3::new(5.0, 0.0, 0.0),
        document::types::Vector3::new(0.0, 1.0, 0.0),
    ));
    let source = entity_boundary_source_on_plane(
        &xline,
        crate::entities::transform::WorkingPlane::default(),
        1.0e-6,
        Some(([0.0, 0.0], [10.0, 10.0])),
    )
    .expect("xline crossing the box must produce a source");
    assert_eq!(source.segments.len(), 1);
    let segment = &source.segments[0];
    assert!(
        (segment.start[0] - 5.0).abs() < 1e-6,
        "got {:?}",
        segment.start
    );
    assert!(
        (segment.start[1] - 0.0).abs() < 1e-6,
        "got {:?}",
        segment.start
    );
    assert!((segment.end[0] - 5.0).abs() < 1e-6, "got {:?}", segment.end);
    assert!(
        (segment.end[1] - 10.0).abs() < 1e-6,
        "got {:?}",
        segment.end
    );
}

#[test]
fn finite_boundary_curves_skip_scene_scan_but_xlines_require_it() {
    let plane = crate::entities::transform::WorkingPlane::default();
    let line = EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    ));
    let xline = EntityType::XLine(document::entities::XLine::new(
        document::types::Vector3::new(5.0, 0.0, 0.0),
        document::types::Vector3::new(0.0, 1.0, 0.0),
    ));

    assert!(!needs_scene_boundary_sources(&line, plane, WELD_TOLERANCE));
    assert!(needs_scene_boundary_sources(&xline, plane, WELD_TOLERANCE));
}

#[test]
fn xline_missing_the_geometry_contributes_no_face() {
    let mut scene = Scene::new();
    rect_edge(&mut scene, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
    rect_edge(&mut scene, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]);
    rect_edge(&mut scene, [10.0, 10.0, 0.0], [0.0, 10.0, 0.0]);
    rect_edge(&mut scene, [0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
    // Far-away vertical construction line: never touches the rectangle.
    scene.add_entity(EntityType::XLine(document::entities::XLine::new(
        document::types::Vector3::new(50.0, 0.0, 0.0),
        document::types::Vector3::new(0.0, 1.0, 0.0),
    )));

    let sources = scene
        .boundary_sources_on_plane(crate::entities::transform::WorkingPlane::default(), 1.0e-6);
    let faces = boundary_faces(&sources, 1.0e-6);
    assert_eq!(
        faces.len(),
        1,
        "a distant xline must leave the single rectangle face alone"
    );
}

#[test]
fn faces_around_a_pick_match_the_whole_drawing() {
    // A 12×12 grid of rooms, one holding an island. Every wall runs the
    // full grid, so each search box pulls in walls reaching far beyond it.
    let mut segments = Vec::new();
    for k in 0..=12 {
        let k = k as f64 * 10.0;
        segments.push(Line {
            start: [0.0, k],
            end: [120.0, k],
        });
        segments.push(Line {
            start: [k, 0.0],
            end: [k, 120.0],
        });
    }
    let island = [[53.0, 53.0], [57.0, 53.0], [57.0, 57.0], [53.0, 57.0]];
    for k in 0..4 {
        segments.push(Line {
            start: island[k],
            end: island[(k + 1) % 4],
        });
    }
    let sources: rustc_hash::FxHashMap<_, _> = segments
        .into_iter()
        .enumerate()
        .map(|(k, line)| {
            let source = BoundarySource {
                segments: vec![line],
                curves: vec![Curve::Line(line)],
            };
            (Handle::new(k as u64 + 1), source)
        })
        .collect();
    let tolerance = 1.0e-6;
    let innermost = |faces: &[Vec<[f64; 2]>], point: [f64; 2]| {
        let mut found: Vec<_> = faces
            .iter()
            .filter(|face| contains(&face_curves(face), point, Tolerance::new(tolerance)))
            .map(|face| (signed_area(face).abs(), face.clone()))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.first().map(|(area, _)| *area)
    };
    let islands = |faces: &[Vec<[f64; 2]>]| {
        faces
            .iter()
            .filter(|face| (signed_area(face).abs() - 16.0).abs() < 1e-9)
            .count()
    };
    let all = boundary_faces(&sources, tolerance);
    for point in [
        [51.0, 51.0],
        [55.0, 55.0],
        [5.0, 115.0],
        [119.0, 1.0],
        [200.0, 5.0],
    ] {
        let near = boundary_faces_around(&sources, point, tolerance);
        assert_eq!(innermost(&near, point), innermost(&all, point), "{point:?}");
        assert!(near.len() <= all.len());
    }
    let room = boundary_faces_around(&sources, [51.0, 51.0], tolerance);
    assert_eq!(islands(&room), 1, "the island in the picked room is kept");
    assert!(
        room.len() < all.len() / 4,
        "only the neighbourhood is built"
    );
}

#[test]
fn a_line_into_a_circle_leaves_its_outline_whole() {
    use std::f64::consts::PI;
    let circle = |radius| {
        let mut circle = document::entities::Circle::new();
        circle.radius = radius;
        EntityType::Circle(circle)
    };
    let line = |start: [f64; 2], end: [f64; 2]| {
        EntityType::Line(document::entities::Line::from_points(
            document::types::Vector3::new(start[0], start[1], 0.0),
            document::types::Vector3::new(end[0], end[1], 0.0),
        ))
    };
    let cases = [
        // A line that ends inside, one that starts on the circle, two of them.
        (vec![circle(5.0), line([0.0, 1.0], [0.0, 8.0])], 25.0 * PI),
        (vec![circle(5.0), line([5.0, 0.0], [1.0, 1.0])], 25.0 * PI),
        (
            vec![circle(5.0), line([0.3, 1.0], [0.3, 8.0]), line([-8.0, -3.0], [0.0, -3.0])],
            25.0 * PI,
        ),
        // A line that joins the circle to an island in it.
        (vec![circle(5.0), circle(2.0), line([2.0, 0.0], [5.0, 0.0])], 21.0 * PI),
    ];
    for (index, (entities, expected)) in cases.into_iter().enumerate() {
        let mut scene = Scene::new();
        for entity in entities {
            scene.add_entity(entity);
        }
        let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
        let faces = boundary_faces_around(&sources, [-3.0, -0.5], 0.0);
        let face = faces
            .into_iter()
            .filter(|face| {
                contains(&face_curves(face), [-3.0, -0.5], Tolerance::new(WELD_TOLERANCE))
            })
            .min_by(|a, b| signed_area(a).total_cmp(&signed_area(b)))
            .unwrap();
        let rings = [face];
        let picked = |_| HatchLoopSource::Picked;
        let selected = |_| HatchLoopSource::Selected;
        let mut hatch = document::entities::Hatch::new();
        for paths in [
            new_hatch_paths(&rings, picked, &[], &sources, 1e-6),
            new_hatch_paths(&rings, selected, &[], &sources, 1e-6),
        ] {
            assert_eq!(paths.len(), 1, "case {index}");
            hatch.paths = paths;
            let area = hatch.area().unwrap_or(0.0);
            assert!((area - expected).abs() < 1e-6, "case {index}: {area} {:?}", hatch.paths);
        }
        let outline =
            boundary_entities_from_sources(&rings, WorkingPlane::default(), &sources, 1e-6);
        let [EntityType::LwPolyline(polyline)] = outline.as_slice() else {
            panic!("case {index}: {outline:?}");
        };
        // The area between the corners, and that between each arc and its chord.
        let vertices = &polyline.vertices;
        let area = (0..vertices.len())
            .map(|i| {
                let (a, b) = (&vertices[i], &vertices[(i + 1) % vertices.len()]);
                let (p, q) = (a.location, b.location);
                let sweep = 4.0 * a.bulge.atan();
                let segment = if sweep == 0.0 {
                    0.0
                } else {
                    let radius = (q.x - p.x).hypot(q.y - p.y) / (2.0 * (sweep / 2.0).sin());
                    radius * radius * (sweep - sweep.sin())
                };
                (p.x * q.y - q.x * p.y + segment) / 2.0
            })
            .sum::<f64>()
            .abs();
        assert!((area - expected).abs() < 1e-6, "case {index}: {area} {outline:?}");
    }
}

#[test]
fn a_half_disc_keeps_its_flat_side_from_either_start() {
    use document::entities::{BoundaryEdge, LwPolyline, LwVertex};
    use document::types::Vector2;
    // The flat side ends on the arc, so its ends are on both.
    let arc_first = [([4.0, 0.0], 1.0), ([0.0, 0.0], 0.0)];
    let flat_first = [([0.0, 0.0], 0.0), ([4.0, 0.0], 1.0)];
    for vertices in [arc_first, flat_first] {
        let mut polyline = LwPolyline::new();
        polyline.is_closed = true;
        polyline.vertices = vertices
            .iter()
            .map(|&([x, y], bulge)| {
                let mut vertex = LwVertex::new(Vector2::new(x, y));
                vertex.bulge = bulge;
                vertex
            })
            .collect();
        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::LwPolyline(polyline));
        let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
        assert!(sources.contains_key(&handle));
        let faces = boundary_faces_around(&sources, [2.0, 1.0], 0.0);
        let paths = exact_hatch_paths(&faces, &[true], &sources, 1e-6);
        let [path] = paths.as_slice() else {
            panic!("{vertices:?}: {paths:?}");
        };
        let [lines, arcs] = path.edges.iter().fold([0, 0], |[l, a], edge| match edge {
            BoundaryEdge::Line(_) => [l + 1, a],
            BoundaryEdge::CircularArc(arc) => {
                let sweep = (arc.end_angle - arc.start_angle).abs();
                assert!(
                    (sweep - std::f64::consts::PI).abs() < 1e-9,
                    "{vertices:?}: {arc:?}"
                );
                [l, a + 1]
            }
            other => panic!("{vertices:?}: {other:?}"),
        });
        assert_eq!([lines, arcs], [1, 1], "{vertices:?}: {:?}", path.edges);
    }
}

#[test]
fn a_line_cuts_a_closed_spline_into_its_two_sides() {
    use document::types::Vector3;
    let mut spline = document::entities::Spline::new();
    spline.degree = 3;
    spline.fit_points = [
        [10.0, 0.0],
        [7.0, 7.0],
        [0.0, 8.0],
        [-7.0, 6.0],
        [-9.0, 0.0],
        [-6.0, -7.0],
        [0.0, -8.0],
        [7.0, -6.0],
    ]
    .map(|[x, y]| Vector3::new(x, y, 0.0))
    .to_vec();
    spline.flags.closed = true;
    spline.flags.periodic = true;
    let mut scene = Scene::new();
    scene.add_entity(EntityType::Spline(Box::new(spline)));
    scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(0.0, -20.0, 0.0),
        Vector3::new(0.0, 20.0, 0.0),
    )));
    let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
    let faces = boundary_faces_around(&sources, [5.0, 0.0], 0.0);
    assert_eq!(faces.len(), 2);
    let mut hatch = document::entities::Hatch::new();
    for face in &faces {
        // The spline starts at 10,0: only the right side holds its start.
        hatch.paths =
            exact_hatch_paths(std::slice::from_ref(face), &[true], &sources, 1e-6);
        let [path] = hatch.paths.as_slice() else {
            panic!("{:?}", hatch.paths);
        };
        assert_eq!(path.edges.len(), 2, "{:?}", path.edges);
        let (area, drawn) = (hatch.area().unwrap(), signed_area(face));
        assert!((area - drawn).abs() < 0.2, "{area}, drawn {drawn}");
    }
}

#[test]
fn gap_tolerance_closes_a_corner_gap_that_fits() {
    // A square whose right side stops 0.5 short of the bottom one.
    let corners = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 0.5],
        [10.0, 10.0],
        [0.0, 10.0],
    ];
    let sources: rustc_hash::FxHashMap<_, _> = [(0, 1), (2, 3), (3, 4), (4, 0)]
        .into_iter()
        .enumerate()
        .map(|(k, (a, b))| {
            let line = Line {
                start: corners[a],
                end: corners[b],
            };
            let source = BoundarySource {
                segments: vec![line],
                curves: vec![Curve::Line(line)],
            };
            (Handle::new(k as u64 + 1), source)
        })
        .collect();
    assert!(boundary_faces(&sources, 0.0).is_empty());
    assert!(boundary_faces_around(&sources, [5.0, 5.0], 0.4).is_empty());
    let faces = boundary_faces_around(&sources, [5.0, 5.0], 0.6);
    assert_eq!(faces.len(), 1);
    assert!((signed_area(&faces[0]).abs() - 100.0).abs() < 1e-9);
}

/// One source for each outline: its points joined in order, and closed
/// when `closed`.
fn outlines(
    shapes: impl IntoIterator<Item = (Vec<[f64; 2]>, bool)>,
) -> rustc_hash::FxHashMap<Handle, BoundarySource> {
    shapes
        .into_iter()
        .enumerate()
        .map(|(k, (points, closed))| {
            let count = points.len() - usize::from(!closed);
            let segments: Vec<Line> = (0..count)
                .map(|i| Line {
                    start: points[i],
                    end: points[(i + 1) % points.len()],
                })
                .collect();
            let curves = segments.iter().copied().map(Curve::Line).collect();
            (
                Handle::new(k as u64 + 1),
                BoundarySource { segments, curves },
            )
        })
        .collect()
}

fn square(x: f64, y: f64, size: f64) -> (Vec<[f64; 2]>, bool) {
    let (r, t) = (x + size, y + size);
    (vec![[x, y], [r, y], [r, t], [x, t]], true)
}

#[test]
fn a_pick_in_open_space_builds_no_faces() {
    let mut shapes: Vec<_> = (0..400)
        .map(|k| square((k % 20) as f64 * 10.0, (k / 20) as f64 * 10.0, 7.0))
        .collect();
    // A room open on its right side, around the squares' own size.
    shapes.push((
        vec![
            [230.0, 0.0],
            [300.0, 0.0],
            [300.0, 10.0],
            [230.0, 10.0],
            [230.0, 60.0],
            [300.0, 60.0],
        ],
        false,
    ));
    let sources = outlines(shapes);
    for point in [[98.5, 98.5], [8.5, 103.0], [250.0, 30.0], [-5.0, 400.0]] {
        assert_eq!(
            boundary_faces_around(&sources, point, 0.0),
            Vec::<Vec<[f64; 2]>>::new(),
            "{point:?}"
        );
    }
    for point in [[103.0, 103.0], [250.0, 5.0]] {
        let faces = boundary_faces_around(&sources, point, 0.0);
        let inside = faces
            .iter()
            .any(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)));
        assert_eq!(inside, point[0] < 200.0, "{point:?}");
    }
}

#[test]
fn a_pick_finds_the_same_area_as_the_whole_drawing() {
    let turned = |x: f64, y: f64, size: f64, turn: f64| {
        let points = (0..4)
            .map(|k| {
                let (sin, cos) = (turn + k as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
                [x + size * cos, y + size * sin]
            })
            .collect::<Vec<_>>();
        (points, true)
    };
    // Each corner a gap of 0.3; a narrow channel into a room; overlapping
    // and nested squares; loose lines.
    let shapes = vec![
        (
            vec![
                [0.0, 0.0],
                [20.0, 0.0],
                [20.0, 20.0],
                [0.0, 20.0],
                [0.0, 0.3],
            ],
            false,
        ),
        (
            vec![
                [30.0, 9.95],
                [30.0, 0.0],
                [50.0, 0.0],
                [50.0, 20.0],
                [30.0, 20.0],
                [30.0, 10.05],
            ],
            false,
        ),
        (vec![[30.0, 9.95], [22.0, 9.95]], false),
        (vec![[30.0, 10.05], [22.0, 10.05]], false),
        turned(70.0, 10.0, 12.0, 0.4),
        turned(74.0, 12.0, 9.0, 1.1),
        turned(70.0, 10.0, 2.0, 0.2),
        (vec![[-10.0, -10.0], [90.0, 35.0]], false),
        (vec![[10.0, 40.0], [60.0, -8.0]], false),
    ];
    let sources = outlines(shapes);
    let innermost = |faces: &[Vec<[f64; 2]>], point: [f64; 2]| {
        faces
            .iter()
            .filter(|face| contains(&face_curves(face), point, Tolerance::new(WELD_TOLERANCE)))
            .map(|face| signed_area(face).abs())
            .min_by(f64::total_cmp)
    };
    for gap in [0.0, 0.05, 0.2, 0.5] {
        let all = boundary_faces(&sources, gap);
        let mut found = 0;
        for k in 0..900 {
            let point = [
                -12.0 + (k % 30) as f64 * 3.571,
                -11.0 + (k / 30) as f64 * 1.713,
            ];
            let near = innermost(&boundary_faces_around(&sources, point, gap), point);
            let expected = innermost(&all, point);
            let same = match (near, expected) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-6 * b,
                (a, b) => a == b,
            };
            assert!(same, "gap {gap}, {point:?}: {near:?}, not {expected:?}");
            found += usize::from(expected.is_some());
        }
        assert!(found > 50 && found < 850, "gap {gap}: {found}");
    }
}
