use crate::scene::model::hatch_model::HatchModel;
use crate::scene::Scene;
use document::entities::hatch::{
    BoundaryEdge, BoundaryPath, BoundaryPathFlags, Hatch, LineEdge, PolylineEdge, SplineEdge,
};
use document::types::{Vector2, Vector3};
use ocs_geom::geom2d::{refine_spline_boundary, Curve, NurbsCurve};
use ocs_geom::tessellation::DEFAULT_ANGLE;

#[test]
fn gradient_stops_keep_entity_transparency() {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch
        .paths
        .push(rectangle([0.0, 0.0], [10.0, 10.0], [0.0; 2]));
    hatch.gradient_color.enabled = true;
    hatch.gradient_color.name = "LINEAR".into();
    hatch.gradient_color.colors = vec![
        document::entities::hatch::GradientColorEntry {
            value: 0.0,
            color: document::types::Color::Rgb { r: 255, g: 0, b: 0 },
            ..Default::default()
        },
        document::entities::hatch::GradientColorEntry {
            value: 1.0,
            color: document::types::Color::Rgb { r: 0, g: 0, b: 255 },
            ..Default::default()
        },
    ];

    let mut model = Scene::hatch_model_from_dxf(&hatch, [0.2, 0.3, 0.4, 0.35]).unwrap();
    assert!((model.color[3] - 0.35).abs() < f32::EPSILON);
    let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } = &model.pattern
    else {
        panic!("gradient hatch must produce a gradient render pattern");
    };
    assert!((color2[3] - 0.35).abs() < f32::EPSILON);

    model.set_alpha(0.6);
    assert!((model.color[3] - 0.6).abs() < f32::EPSILON);
    let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } = &model.pattern
    else {
        unreachable!();
    };
    assert!((color2[3] - 0.6).abs() < f32::EPSILON);
}

/// A file can store a one-colour gradient with a second colour that is not
/// what its tint gives. The stored one is drawn; the tint only stands in for
/// a second colour that is missing.
#[test]
fn a_one_colour_gradient_draws_its_stored_second_colour() {
    let second_colour = |stored: &[i16], tint: f64| {
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch
            .paths
            .push(rectangle([0.0, 0.0], [10.0, 10.0], [0.0; 2]));
        hatch.gradient_color.enabled = true;
        hatch.gradient_color.name = "LINEAR".into();
        hatch.gradient_color.is_single_color = true;
        hatch.gradient_color.color_tint = tint;
        hatch.gradient_color.colors = stored
            .iter()
            .enumerate()
            .map(|(n, index)| document::entities::hatch::GradientColorEntry {
                value: n as f64,
                color: document::types::Color::from_index(*index),
                ..Default::default()
            })
            .collect();
        let model = Scene::hatch_model_from_dxf(&hatch, [0.2, 0.3, 0.4, 1.0]).unwrap();
        let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } = model.pattern
        else {
            panic!("gradient hatch must produce a gradient render pattern");
        };
        color2
    };
    let (black, white) = ([0.0, 0.0, 0.0, 1.0], [1.0; 4]);
    assert_eq!(second_colour(&[5, 7], 0.0), white);
    assert_eq!(second_colour(&[5, 1], 1.0), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(second_colour(&[5], 0.0), black);
    assert_eq!(second_colour(&[5], 1.0), white);
}

fn narrow(clearance: f64, offset: [f64; 2]) -> NurbsCurve {
    let line = |a: [f64; 2], b: [f64; 2]| {
        [
            a,
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) / 3.0),
            std::array::from_fn(|i| a[i] + 2.0 * (b[i] - a[i]) / 3.0),
            b,
        ]
    };
    let [a, b, c, d, e, f] = [
        [-1.0, -1.0],
        [0.0, -1.0],
        [0.0, 1.0],
        [clearance, 0.999],
        [-0.5, 1.5],
        [-1.0, 1.5],
    ];
    // The returning cubic passes close to the vertical side b--c.
    let spans = [
        line(a, b),
        line(b, c),
        line(c, d),
        [d, [clearance, 1.1], [-0.3, 1.5], e],
        line(e, f),
        line(f, a),
    ];
    let mut controls = vec![a];
    for span in spans {
        controls.extend_from_slice(&span[1..]);
    }
    for p in &mut controls {
        for i in 0..2 {
            p[i] += offset[i];
        }
    }
    let mut knots = vec![0.0; 4];
    for i in 1..6 {
        knots.extend([i as f64; 3]);
    }
    knots.extend([6.0; 4]);
    NurbsCurve::new(3, controls, knots, None).unwrap()
}

fn edge(spline: NurbsCurve) -> BoundaryEdge {
    BoundaryEdge::Spline(SplineEdge {
        degree: spline.degree() as i32,
        rational: false,
        periodic: false,
        knots: spline.knots().to_vec(),
        control_points: spline
            .control_points()
            .iter()
            .map(|p| Vector3::new(p[0], p[1], 0.0))
            .collect(),
        fit_points: Vec::new(),
        start_tangent: Vector2::new(0.0, 0.0),
        end_tangent: Vector2::new(0.0, 0.0),
    })
}

fn rectangle(a: [f64; 2], b: [f64; 2], offset: [f64; 2]) -> BoundaryPath {
    let points = [a, [b[0], a[1]], b, [a[0], b[1]]]
        .map(|p| Vector2::new(p[0] + offset[0], p[1] + offset[1]));
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        points.to_vec(),
        true,
    )));
    path
}

#[test]
fn narrow_fill_preserves_corners_holes_and_shared_origin() {
    let curve = narrow(0.00001, [0.0; 2]);
    let area: f64 = (0..6)
        .map(|i| {
            Curve::Nurbs(curve.trimmed(i as f64 / 6.0, (i + 1) as f64 / 6.0).unwrap())
                .enclosed_area()
        })
        .sum();
    for (offset, shuffled, multiple) in [
        ([0.0; 2], false, false),
        ([1e6, -1e6], false, false),
        ([0.0; 2], true, true),
        ([1e6, -1e6], true, true),
    ] {
        let spline = narrow(0.00001, offset);
        let mut path = BoundaryPath::new();
        path.edges = if shuffled {
            let (a, b) = spline.split_at(0.5).unwrap();
            vec![edge(b), edge(a.reversed())]
        } else {
            vec![edge(spline.clone())]
        };
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        if multiple {
            hatch.paths.extend([
                rectangle([-0.8, -0.8], [-0.2, -0.2], offset),
                rectangle([-0.6, -0.6], [-0.4, -0.4], offset),
                rectangle([1.0, -1.0], [2.0, 2.5], offset),
            ]);
        }
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
        if multiple {
            assert_eq!(model.world_origin, [offset[0] + 0.5, offset[1] + 0.75]);
        }
        let project = |p: [f64; 2]| {
            [
                (p[0] - model.world_origin[0]) as f32,
                (p[1] - model.world_origin[1]) as f32,
            ]
        };
        let original = Curve::Nurbs(spline.clone()).tessellate_angle(DEFAULT_ANGLE);
        let original: Vec<_> = original
            .into_iter()
            .map(|p| project(p).map(f64::from))
            .collect();
        // The plain sampling crosses itself: as one polygon it has no inside.
        assert!(ocs_geom::geom2d::triangulate(&original, &[]).1.is_empty());
        for i in 0..=6 {
            assert!(model
                .boundary
                .contains(&project(spline.point_at(i as f64 / 6.0))));
        }
        assert_eq!(model.boundary_paths.as_deref().unwrap(), &hatch.paths);
        let (vertices, indices) = model.fill_mesh();
        assert!(!indices.is_empty());
        let mut filled_area = 0.0;
        for triangle in indices.as_chunks::<3>().0 {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]]
                .map(|i| vertices[i as usize].map(f64::from));
            let twice_area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(twice_area > 0.0);
            filled_area += twice_area * 0.5;
            if multiple {
                let p =
                    [0, 1].map(|i| (a[i] + b[i] + c[i]) / 3.0 + model.world_origin[i] - offset[i]);
                let inside = |lo, hi| p.iter().all(|&v| v > lo && v < hi);
                assert!(!inside(-0.8, -0.2) || inside(-0.6, -0.4));
            }
        }
        let expected = area + if multiple { 3.5 - 0.36 + 0.04 } else { 0.0 };
        assert!(
            (filled_area - expected).abs() < 0.001,
            "{filled_area} vs {expected}"
        );
    }
}

#[test]
fn valid_samples_are_unchanged_and_invalid_samples_stay_rejected() {
    for clearance in [0.01, 0.000001, 0.000002, 0.000005] {
        let spline = narrow(clearance, [0.0; 2]);
        let original = Curve::Nurbs(spline.clone()).tessellate_angle(DEFAULT_ANGLE);
        let mut path = BoundaryPath::new();
        path.edges.push(edge(spline));
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
        let expected: Vec<_> = original
            .iter()
            .map(|p| {
                [
                    (p[0] - model.world_origin[0]) as f32,
                    (p[1] - model.world_origin[1]) as f32,
                ]
            })
            .collect();
        assert_eq!(model.boundary.as_ref(), &expected);
        // A sample that crosses itself is kept as it is and fills by the
        // even-odd rule, its lobes (kernel #106), like a crossing loop.
        assert!(!model.fill_mesh().1.is_empty(), "clearance {clearance}");
    }
    let curve = Curve::Nurbs(narrow(0.01, [0.0; 2]));
    assert!(refine_spline_boundary(
        &curve.tessellate_angle(DEFAULT_ANGLE),
        || panic!("valid path resampled"),
        |p| p
    )
    .is_none());
    assert!(
        refine_spline_boundary(&vec![[0.0; 2]; 513], || panic!("size cap ignored"), |p| p)
            .is_none()
    );
}

#[test]
fn recovery_respects_the_total_hatch_vertex_cap() {
    let curve = Curve::Nurbs(narrow(0.00001, [0.0; 2]));
    let original = curve.tessellate_angle(DEFAULT_ANGLE);
    let Curve::Nurbs(spline) = curve.clone() else {
        unreachable!()
    };
    let mut path = BoundaryPath::new();
    path.edges.push(edge(spline));
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(path);
    let count = 16_384 - original.len() - 2;
    let points = (0..count)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / count as f64;
            Vector2::new(1.5 + 0.5 * angle.cos(), 0.75 + 1.75 * angle.sin())
        })
        .collect();
    let mut other = BoundaryPath::new();
    other.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(points, true)));
    hatch.paths.push(other);
    let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
    let project = |p: [f64; 2]| {
        [
            (p[0] - model.world_origin[0]) as f32 as f64,
            (p[1] - model.world_origin[1]) as f32 as f64,
        ]
    };
    assert!(
        refine_spline_boundary(&original, || vec![curve], project)
            .unwrap()
            .len()
            > original.len()
    );
    assert_eq!(model.boundary.len(), 16_384);
    let expected: Vec<_> = original
        .into_iter()
        .map(|p| project(p).map(|v| v as f32))
        .collect();
    assert_eq!(&model.boundary[..expected.len()], expected.as_slice());
}

fn filled_area(model: &HatchModel) -> f64 {
    let (vertices, indices) = model.fill_mesh();
    indices
        .as_chunks::<3>().0.iter()
        .map(|triangle| {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]]
                .map(|i| vertices[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5
        })
        .sum()
}

/// Square from line edges whose last edge stops `gap` short of the start.
fn square_with_gap(gap: f64) -> BoundaryPath {
    let points = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 10.0],
        [0.0, 10.0],
        [0.0, gap],
    ];
    let mut path = BoundaryPath::new();
    for pair in points.windows(2) {
        path.add_edge(BoundaryEdge::Line(LineEdge {
            start: Vector2::new(pair[0][0], pair[0][1]),
            end: Vector2::new(pair[1][0], pair[1][1]),
        }));
    }
    path
}

// Same cases as a test sheet checked in DWG TrueView: AutoCAD skips each loop
// flagged not closed (bit 5), closed or not, and still fills the hatch's other
// loops; a loop with a real gap but no flag fills.
#[test]
fn loops_flagged_not_closed_are_skipped_like_autocad() {
    let flagged = |mut path: BoundaryPath| {
        path.flags = BoundaryPathFlags::from_bits(1 | 32);
        path
    };
    let square = |a: [f64; 2], b: [f64; 2]| rectangle(a, b, [0.0; 2]);
    let area = |paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map(|model| filled_area(&model))
    };
    let close_to =
        |area: Option<f64>, expected: f64| area.is_some_and(|area| (area - expected).abs() < 1e-3);

    assert!(area(vec![flagged(square([0.0, 0.0], [10.0, 10.0]))]).is_none());
    assert!(area(vec![flagged(square_with_gap(0.02))]).is_none());
    assert!(close_to(area(vec![square_with_gap(0.02)]), 100.0));
    // Flagged island: no hole.
    assert!(close_to(
        area(vec![
            square([0.0, 0.0], [10.0, 10.0]),
            flagged(square([3.0, 3.0], [7.0, 7.0])),
        ]),
        100.0
    ));
    // Flagged outer loop: only the island fills.
    assert!(close_to(
        area(vec![
            flagged(square([0.0, 0.0], [10.0, 10.0])),
            square([3.0, 3.0], [7.0, 7.0]),
        ]),
        16.0
    ));
    // Side by side: only the unflagged loop fills.
    assert!(close_to(
        area(vec![
            square([0.0, 0.0], [4.5, 10.0]),
            flagged(square([5.5, 0.0], [10.0, 10.0])),
        ]),
        45.0
    ));
}

// AutoCAD leaves these loops out of the drawing extents too: DWG TrueView's
// ZOOM Extents frames a drawing without them.
#[test]
fn loops_flagged_not_closed_stay_out_of_the_extents() {
    let mut scene = Scene::new();
    let mut line = document::entities::Line::new();
    line.end = Vector3::new(10.0, 10.0, 0.0);
    scene.add_entity(document::EntityType::Line(line));
    let mut path = rectangle([100.0, 100.0], [110.0, 110.0], [0.0; 2]);
    path.flags = BoundaryPathFlags::from_bits(1 | 32);
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(path);
    scene.add_entity(document::EntityType::Hatch(Box::new(hatch)));

    let (_, max) = scene.model_space_extents().unwrap();
    assert!(max.x < 10.5 && max.y < 10.5, "{max:?}");
}

// Normal keeps every loop. Outer and Ignore honour path flags, falling back
// to depth when no relevant flag is present. The kept loops fill even-odd.
// Squares of 40, 24 and 10 (two loops: 40 and 20), each centred in the last.
#[test]
fn island_style_filters_nested_loops() {
    use document::entities::HatchStyleType::{Ignore, Normal, Outer};
    let square = |half: f64, flags: u32| {
        let mut path = rectangle(
            [20.0 - half, 20.0 - half],
            [20.0 + half, 20.0 + half],
            [0.0; 2],
        );
        path.flags = BoundaryPathFlags::from_bits(flags);
        path
    };
    let two = |f0, f1| vec![square(20.0, f0), square(10.0, f1)];
    let three = |f0, f1, f2| vec![square(20.0, f0), square(12.0, f1), square(5.0, f2)];
    let area = |style, paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.style = style;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map_or(0.0, |model| filled_area(&model))
    };
    let cases = [
        // A letter's counter stored as an external loop is a hole.
        ("ignore 1 1", area(Ignore, two(1, 1)), 1200.0),
        ("ignore 1 0", area(Ignore, two(1, 0)), 1600.0),
        ("ignore 1 1 1", area(Ignore, three(1, 1, 1)), 1124.0),
        ("ignore 1 1 0", area(Ignore, three(1, 1, 0)), 1024.0),
        ("ignore 1 16 0", area(Ignore, three(1, 16, 0)), 1600.0),
        ("ignore 0 1", area(Ignore, two(0, 1)), 400.0),
        ("ignore 0 0 0", area(Ignore, three(0, 0, 0)), 1600.0),
        ("ignore 7 22 6", area(Ignore, three(7, 22, 6)), 1600.0),
        ("outer 1 0 0", area(Outer, three(1, 0, 0)), 1024.0),
        ("outer 1 1 1", area(Outer, three(1, 1, 1)), 1124.0),
        ("outer 1 16 0", area(Outer, three(1, 16, 0)), 1024.0),
        ("outer 17 16 0", area(Outer, three(17, 16, 0)), 1024.0),
        ("outer 1 0 1", area(Outer, three(1, 0, 1)), 1124.0),
        ("outer 0 0 0", area(Outer, three(0, 0, 0)), 1024.0),
        ("outer 7 22 6", area(Outer, three(7, 22, 6)), 1024.0),
        ("normal 1 0 0", area(Normal, three(1, 0, 0)), 1124.0),
        ("normal 1 16 0", area(Normal, three(1, 16, 0)), 1124.0),
        ("normal 1 16 4", area(Normal, three(1, 16, 4)), 1124.0),
        ("normal 0 0", area(Normal, two(0, 0)), 1200.0),
    ];
    for (name, area, expected) in cases {
        assert!(
            (area - expected).abs() < 1e-3,
            "{name}: {area}, expected {expected}"
        );
    }
}

#[test]
fn normal_hatch_alternates_fill_for_both_selected_and_picked_boundaries() {
    use crate::entities::transform::WorkingPlane;
    use crate::scene::{new_hatch_paths, HatchLoopSource};
    use document::entities::{HatchStyleType, LwPolyline, LwVertex};

    // Four nested squares in selection order, innermost hole inside an island.
    let rings = [5.0_f64, 20.0, 2.0, 12.0].map(|r| vec![[-r, -r], [r, -r], [r, r], [-r, r]]);
    let mut scene = Scene::new();
    let handles = rings.each_ref().map(|ring| {
        let mut outline = LwPolyline::new();
        outline.is_closed = true;
        outline.vertices = ring
            .iter()
            .map(|&[x, y]| LwVertex::from_coords(x, y))
            .collect();
        scene.add_entity(document::EntityType::LwPolyline(outline))
    });
    let sources = scene.boundary_sources_on_plane(WorkingPlane::default(), 1e-6);
    for source in [HatchLoopSource::Selected, HatchLoopSource::Picked] {
        let mut hatch = Hatch::new();
        hatch.style = HatchStyleType::Normal;
        hatch.is_associative = true;
        hatch.pattern.name = "ANSI31".into();
        hatch.paths = new_hatch_paths(&rings, |_| source, &handles, &sources, 1e-6);
        for solid in [false, true] {
            hatch.is_solid = solid;
            let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
            let area = filled_area(&model);
            // 40² − 24² + 10² − 4²
            assert!(
                (area - 1108.0).abs() < 1e-3,
                "{source:?}, solid={solid}: {area}"
            );
            assert_eq!(
                model.boundary_sources.as_deref().unwrap(),
                &handles.map(|h| vec![h])
            );
            // HATCHMERGE must see the same boundaries as the renderer.
            let merge_sources: Vec<_> = crate::scene::filled_hatch_paths(&hatch)
                .into_iter()
                .map(|path| path.boundary_handles)
                .collect();
            assert_eq!(merge_sources, handles.map(|h| vec![h]));
        }
    }
}

// A text box (path flag bit 3, stored as four lines) inside the hatch leaves
// its text clear, as an island does. One across the boundary, outside it,
// around an island or over an earlier box cuts nothing and never fills on
// its own; the Ignore style hatches over text too. Outer 100 x 20 = 2000.
#[test]
fn a_text_box_inside_the_area_is_a_hole() {
    use document::entities::HatchStyleType::{Ignore, Outer};
    let text = |a: [f64; 2], b: [f64; 2]| {
        let corners = [a, [b[0], a[1]], b, [a[0], b[1]]];
        let mut path = BoundaryPath::new();
        for i in 0..4 {
            let (p, q) = (corners[i], corners[(i + 1) % 4]);
            path.add_edge(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(p[0], p[1]),
                end: Vector2::new(q[0], q[1]),
            }));
        }
        path.flags = BoundaryPathFlags::from_bits(8 | 16);
        path
    };
    let outer = || {
        let mut path = rectangle([0.0, 0.0], [100.0, 20.0], [0.0; 2]);
        path.flags = BoundaryPathFlags::from_bits(7);
        path
    };
    let island = || {
        let mut path = rectangle([15.0, 8.0], [20.0, 12.0], [0.0; 2]);
        path.flags = BoundaryPathFlags::from_bits(16);
        path
    };
    let area = |style, solid: bool, paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = solid;
        hatch.style = style;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map_or(0.0, |model| filled_area(&model))
    };
    let box_a = || text([10.0, 5.0], [30.0, 15.0]);
    let cases = [
        ("inside", area(Outer, true, vec![outer(), box_a()]), 1800.0),
        (
            "two inside",
            area(Outer, true, vec![outer(), box_a(), text([50.0, 5.0], [60.0, 15.0])]),
            1700.0,
        ),
        ("pattern hatch", area(Outer, false, vec![outer(), box_a()]), 1800.0),
        ("across the edge", area(Outer, true, vec![outer(), text([90.0, 5.0], [110.0, 15.0])]), 2000.0),
        ("outside", area(Outer, true, vec![outer(), text([200.0, 5.0], [220.0, 15.0])]), 2000.0),
        ("around an island", area(Outer, true, vec![outer(), island(), box_a()]), 1980.0),
        (
            "over an earlier box",
            area(Outer, true, vec![outer(), box_a(), text([20.0, 5.0], [40.0, 15.0])]),
            1800.0,
        ),
        ("ignore style", area(Ignore, true, vec![outer(), box_a()]), 2000.0),
    ];
    for (name, area, expected) in cases {
        assert!(
            (area - expected).abs() < 1e-3,
            "{name}: {area}, expected {expected}"
        );
    }
}

// A loop flagged not closed whose edges do not run end to end (a jump back,
// a zero-length edge) is left out of a pattern hatch, as of a fill: closing
// it by force cut a sliver out of the fill. A loop with the flag whose edges
// do close still counts (#2549). Outer 100 x 20 = 2000.
#[test]
fn a_pattern_hatch_leaves_out_a_loop_flagged_not_closed_that_is_open() {
    use document::entities::HatchStyleType::Outer;
    let lines = |segments: &[([f64; 2], [f64; 2])], bits: u32| {
        let mut path = BoundaryPath::new();
        for &(p, q) in segments {
            path.add_edge(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(p[0], p[1]),
                end: Vector2::new(q[0], q[1]),
            }));
        }
        path.flags = BoundaryPathFlags::from_bits(bits);
        path
    };
    let outer = || {
        let mut path = rectangle([0.0, 0.0], [100.0, 20.0], [0.0; 2]);
        path.flags = BoundaryPathFlags::from_bits(1);
        path
    };
    let area = |paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "ANSI31".into();
        hatch.style = Outer;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map_or(0.0, |model| filled_area(&model))
    };
    // Out along the top and back, then down the left side: closed by force
    // it is the triangle (40, 21), (-1, 21), (-1, 5) over the top-left corner.
    let (p, q, r) = ([-1.0, 21.0], [40.0, 21.0], [-1.0, 5.0]);
    let remnant = lines(&[(p, q), (q, q), (q, p), (p, r)], 33);
    let square = lines(
        &[
            ([10.0, 5.0], [20.0, 5.0]),
            ([20.0, 5.0], [20.0, 15.0]),
            ([20.0, 15.0], [10.0, 15.0]),
            ([10.0, 15.0], [10.0, 5.0]),
        ],
        33,
    );
    let cases = [
        ("open remnant", area(vec![outer(), remnant]), 2000.0),
        ("closed lines", area(vec![outer(), square]), 1900.0),
    ];
    for (name, area, expected) in cases {
        assert!(
            (area - expected).abs() < 1e-3,
            "{name}: {area}, expected {expected}"
        );
    }
}

// A stored pattern far from its base point keeps its lines where the base
// point and the offset put them, at any angle: ANSI31 at scale 1500 (45°,
// 4762.5 apart) and a dashed family at 30°, on a fill near (-800000, 640000).
#[test]
fn a_far_pattern_keeps_its_lines_in_place() {
    use crate::scene::model::hatch_model::HatchPattern;
    use document::entities::hatch::HatchPatternLine;
    let check = |angle_deg: f64, along: f64, across: f64, dashes: Vec<f64>| {
        let angle = angle_deg.to_radians();
        let (dir, normal) = ([angle.cos(), angle.sin()], [-angle.sin(), angle.cos()]);
        let offset = [
            along * dir[0] + across * normal[0],
            along * dir[1] + across * normal[1],
        ];
        let period: f64 = dashes.iter().map(|d| d.abs()).sum();
        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "STORED".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle,
            base_point: Vector2::new(0.0, 0.0),
            offset: Vector2::new(offset[0], offset[1]),
            dash_lengths: dashes,
        }];
        let mut path = rectangle([-800000.0, 640000.0], [-760000.0, 642000.0], [0.0; 2]);
        path.flags = BoundaryPathFlags::from_bits(1);
        hatch.paths = vec![path];
        let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
        let anchor = model.pattern_anchor();
        let HatchPattern::Pattern(families) = &model.pattern else {
            panic!("a pattern");
        };
        let q = [
            anchor[0] + families[0].x0 as f64,
            anchor[1] + families[0].y0 as f64,
        ];
        // Whole lines across from the base point.
        let n = (q[0] * normal[0] + q[1] * normal[1]) / across;
        assert!((n - n.round()).abs() < 1e-3, "{angle_deg}°: {n} lines across");
        if period > 0.0 {
            // And whole dash periods along that line.
            let on_line = [q[0] - n.round() * offset[0], q[1] - n.round() * offset[1]];
            let t = (on_line[0] * dir[0] + on_line[1] * dir[1]) / period;
            assert!((t - t.round()).abs() < 1e-3, "{angle_deg}°: {t} periods along");
        }
    };
    check(45.0, 0.0, 4762.5, vec![]);
    check(30.0, 10.0, 40.0, vec![30.0, -20.0]);
    check(0.0, 0.0, 3.175, vec![]);
}

// With no loop flagged the way the style needs, nesting depth picks the loops
// as before: Ignore the outermost, Outer the outermost and the next.
#[test]
fn island_style_without_flags_falls_back_to_nesting_depth() {
    use document::entities::HatchStyleType::{Ignore, Outer};
    let square = |half: f64| {
        rectangle(
            [20.0 - half, 20.0 - half],
            [20.0 + half, 20.0 + half],
            [0.0; 2],
        )
    };
    let area = |style, paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.style = style;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map_or(0.0, |model| filled_area(&model))
    };
    let ignore = area(Ignore, vec![square(20.0), square(10.0)]);
    let outer = area(Outer, vec![square(20.0), square(12.0), square(5.0)]);
    assert!((ignore - 1600.0).abs() < 1e-3, "{ignore}");
    assert!((outer - 1024.0).abs() < 1e-3, "{outer}");
}

#[test]
fn a_pattern_hatch_keeps_loops_flagged_not_closed() {
    let flagged = |mut path: BoundaryPath, bits: u32| {
        path.flags = BoundaryPathFlags::from_bits(bits);
        path
    };
    let square = |a: [f64; 2], b: [f64; 2]| rectangle(a, b, [0.0; 2]);
    let area = |solid: bool, style, paths: Vec<BoundaryPath>| {
        let mut hatch = Hatch::new();
        hatch.is_solid = solid;
        hatch.pattern.name = if solid { "SOLID" } else { "ANSI31" }.into();
        hatch.style = style;
        hatch.paths = paths;
        Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).map_or(0.0, |model| filled_area(&model))
    };
    use document::entities::HatchStyleType::{Normal, Outer};
    let outer = || square([0.0, 0.0], [10.0, 10.0]);
    let island = || square([3.0, 3.0], [7.0, 7.0]);
    let cases = [
        (
            "pattern, outer 33",
            area(false, Normal, vec![flagged(outer(), 33)]),
            100.0,
        ),
        (
            "pattern, outer 33 round an island 16",
            area(
                false,
                Outer,
                vec![flagged(island(), 16), flagged(outer(), 33)],
            ),
            84.0,
        ),
        (
            "pattern, outer 33, island 0",
            area(
                false,
                Normal,
                vec![flagged(outer(), 33), flagged(island(), 0)],
            ),
            84.0,
        ),
        (
            "pattern, island 32",
            area(
                false,
                Normal,
                vec![flagged(outer(), 1), flagged(island(), 32)],
            ),
            84.0,
        ),
        // A solid fill still leaves them out.
        (
            "solid, outer 33",
            area(true, Normal, vec![flagged(outer(), 33)]),
            0.0,
        ),
        (
            "solid, outer 33 round an island 16",
            area(
                true,
                Outer,
                vec![flagged(island(), 16), flagged(outer(), 33)],
            ),
            16.0,
        ),
    ];
    for (name, area, expected) in cases {
        assert!(
            (area - expected).abs() < 1e-3,
            "{name}: {area}, expected {expected}"
        );
    }
}

#[test]
fn associative_refresh_keeps_the_format_flag_with_the_rederived_contents() {
    // A DWG/DGN-imported associative hatch stores its derived loop as ONE
    // closed polyline edge and carries the path's POLYLINE format flag.
    // Refreshing the fill after an edit of its boundary source re-derives
    // the loop as plain Line edges; the format flag must follow the
    // contents, because the DWG writer takes its polyline branch on the
    // flag alone and, finding no polyline edge in the path, writes an empty
    // loop and silently loses the fill on the next save.
    let mut scene = Scene::new();

    let mut outline = document::entities::LwPolyline::new();
    outline.is_closed = true;
    outline.vertices = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]]
        .iter()
        .map(|p| document::entities::LwVertex::from_coords(p[0], p[1]))
        .collect();
    let source = scene
        .session.document
        .add_entity(document::EntityType::LwPolyline(outline))
        .expect("the boundary polyline must be added");

    let mut fill = Hatch::new();
    fill.is_solid = true;
    fill.is_associative = true;
    let mut path =
        BoundaryPath::with_flags(BoundaryPathFlags::from_bits(
            BoundaryPathFlags::EXTERNAL.bits() | BoundaryPathFlags::POLYLINE.bits(),
        ));
    path.flags.set_polyline(true);
    path.flags.set_derived(true);
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]]
            .iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    path.boundary_handles.push(source);
    fill.paths.push(path);
    let hatch_handle = scene
        .session.document
        .add_entity(document::EntityType::Hatch(Box::new(fill)))
        .expect("the associative hatch must be added");

    // A boundary-source edit refreshes the fill; the loop geometry stays a
    // rectangle either way, and the format flag keeps meaning what the
    // contents are on both sides.
    let changes = vec![(source, crate::scene::ChangeKind::Modified)];
    assert!(!scene.refresh_associative_hatches(&changes).is_empty());

    let Some(document::EntityType::Hatch(stored)) = scene.session.document.get_entity(hatch_handle)
    else {
        panic!("the refreshed hatch must stay at its handle");
    };
    let path = &stored.paths[0];
    assert!(
        !path.edges.is_empty(),
        "an associative refresh must not leave an empty loop behind"
    );
    assert_eq!(
        path.flags.is_polyline(),
        path.is_polyline(),
        "the POLYLINE format flag must agree with the stored contents"
    );
    if let Some(BoundaryEdge::Polyline(polyline)) = path.edges.first() {
        assert!(polyline.vertices.len() >= 3, "the loop must keep its shape");
        assert!(polyline.is_closed, "re-derived rectangles close their loops");
    }
}

/// A disc of radius 10 whose outline is `count` small arcs, each bulging out
/// over a sixth of a turn, as traced outlines such as signatures store them.
fn scalloped_disc(center: [f64; 2], count: usize) -> BoundaryPath {
    use document::entities::hatch::CircularArcEdge;
    let sweep = std::f64::consts::FRAC_PI_3;
    let mut path = BoundaryPath::new();
    path.flags = BoundaryPathFlags::from_bits(1);
    for k in 0..count {
        let turn = |k: usize| std::f64::consts::TAU * k as f64 / count as f64;
        let [a, b] = [turn(k), turn(k + 1)].map(|t| [10.0 * t.cos(), 10.0 * t.sin()]);
        let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
        let radius = chord / (2.0 * (sweep / 2.0).sin());
        let inward = radius * (sweep / 2.0).cos() / 10.0 / (turn(1) / 2.0).cos();
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let arc_center = [mid[0] * (1.0 - inward), mid[1] * (1.0 - inward)];
        let start = (a[1] - arc_center[1]).atan2(a[0] - arc_center[0]);
        path.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(center[0] + arc_center[0], center[1] + arc_center[1]),
            radius,
            start_angle: start,
            end_angle: start + sweep,
            counter_clockwise: true,
        }));
    }
    path
}

// Two discs of 1 500 arcs each tessellate past the hatch vertex cap: the
// second disc's outline began past the cap and was dropped, so only the
// first filled.
#[test]
fn a_hatch_past_the_vertex_cap_keeps_every_loop() {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.paths.push(scalloped_disc([0.0, 0.0], 1_500));
    hatch.paths.push(scalloped_disc([25.0, 0.0], 1_500));
    let model = Scene::hatch_model_from_dxf(&hatch, [1.0; 4]).unwrap();
    assert!(model.boundary.len() <= 16_384, "{}", model.boundary.len());
    let breaks = model.boundary.iter().filter(|p| p[0].is_nan()).count();
    assert_eq!(breaks, 1);
    assert_eq!(model.fill_plane_boundary.as_ref().unwrap().len(), model.boundary.len());
    let disc = std::f64::consts::PI * 100.0;
    let area = filled_area(&model);
    assert!((area - 2.0 * disc).abs() < 0.02 * disc, "filled {area}, two discs {}", 2.0 * disc);
}
