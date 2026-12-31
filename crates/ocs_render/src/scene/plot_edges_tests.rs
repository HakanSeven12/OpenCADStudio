use super::*;

/// Looking down -Z at a 20 × 20 model square centred on the origin, laid
/// on paper `[0, 0, 20, 20]` at 10 raster pixels a paper unit (a 200 × 200
/// raster): paper = model + 10, depth = 0.5 − z / 10 (nearer is higher z).
fn projection() -> EdgeProjection {
    let view_proj = DMat4::from_cols(
        DVec4::new(0.1, 0.0, 0.0, 0.0),
        DVec4::new(0.0, 0.1, 0.0, 0.0),
        DVec4::new(0.0, 0.0, -0.1, 0.0),
        DVec4::new(0.0, 0.0, 0.5, 1.0),
    );
    EdgeProjection::from_parts(view_proj, DVec3::ZERO, [0.0, 0.0, 20.0, 20.0], 10.0, 20.0)
}

fn source(segments: &[([f64; 3], [f64; 3])]) -> PlotEdgeSource {
    PlotEdgeSource {
        handle: Handle::new(0x2A),
        points: segments
            .iter()
            .flat_map(|(a, b)| [*a, *b, [f64::NAN; 3]])
            .collect(),
        color: [0.0, 0.0, 0.0, 1.0],
        plot_visible: true,
        effective_layer: None,
    }
}

/// A 200 × 200 depth whose texel `(u, v)` is `depth(u, v)`.
fn depth_of(depth: impl Fn(u32, u32) -> f32) -> Vec<f32> {
    (0..200u32)
        .flat_map(|v| (0..200u32).map(move |u| (u, v)))
        .map(|(u, v)| depth(u, v))
        .collect()
}

fn resolve(sources: &[PlotEdgeSource], depth: &[f32]) -> Vec<Vec<Vec<[f64; 2]>>> {
    let mut visibility = EdgeVisibility::new(projection(), sources);
    visibility.resolve_tile(&DepthTile {
        depth,
        width: 200,
        height: 200,
        stride: 200,
        origin: [0, 0],
    });
    visibility.polylines(sources.len(), 0.001, 0.002)
}

fn close(a: [f64; 2], b: [f64; 2], tolerance: f64) -> bool {
    (a[0] - b[0]).abs() <= tolerance && (a[1] - b[1]).abs() <= tolerance
}

#[test]
fn the_projection_lays_the_model_on_the_paper_rectangle() {
    let at = projection()
        .project(DVec3::new(-5.0, 2.0, 1.0))
        .expect("framed");
    assert!(
        (at.x - 50.0).abs() < 1e-9 && (at.y - 80.0).abs() < 1e-9,
        "{at:?}"
    );
    assert!((at.z - 0.4).abs() < 1e-9, "{at:?}");
    assert_eq!(projection().paper(at.x, at.y), [5.0, 12.0]);
    assert!(
        projection().project(DVec3::new(11.0, 0.0, 0.0)).is_none(),
        "beside the frame"
    );
}

#[test]
fn an_edge_in_front_of_the_faces_is_drawn_whole() {
    // The faces lie at z = -1 (depth 0.6), the edge at z = 1 (depth 0.4).
    let lines = resolve(
        &[source(&[([-5.0, 0.0, 1.0], [5.0, 0.0, 1.0])])],
        &depth_of(|_, _| 0.6),
    );
    assert_eq!(lines[0].len(), 1, "{lines:?}");
    let line = &lines[0][0];
    assert_eq!(line.len(), 2, "a straight edge stays two points: {line:?}");
    assert!(
        close(line[0], [5.0, 10.0], 1e-6) && close(line[1], [15.0, 10.0], 1e-6),
        "{line:?}"
    );
}

#[test]
fn an_edge_behind_a_nearer_face_is_left_out() {
    // A face at z = -1 hides an edge at z = -3, far beyond the tolerance.
    let lines = resolve(
        &[source(&[([-5.0, 0.0, -3.0], [5.0, 0.0, -3.0])])],
        &depth_of(|_, _| 0.6),
    );
    assert!(lines[0].is_empty(), "{lines:?}");
}

#[test]
fn an_edge_on_a_face_shows_however_the_face_slopes() {
    // The face holds the edge: the face's depth at each texel centre is its
    // own, sloping along x, and the edge runs on it.
    let face = |u: u32, _v: u32| {
        let x = (f64::from(u) + 0.5) / 10.0 - 10.0;
        (0.5 - 0.3 * x / 10.0) as f32
    };
    let lines = resolve(
        &[source(&[([-5.0, 0.0, 3.0 * -0.5], [5.0, 0.0, 3.0 * 0.5])])],
        &depth_of(face),
    );
    assert_eq!(lines[0].len(), 1, "{lines:?}");
}

#[test]
fn a_face_covering_part_of_an_edge_cuts_it_where_its_depth_ends() {
    // The left half of the raster is covered by a nearer face.
    let lines = resolve(
        &[source(&[([-5.0, 0.0, -3.0], [5.0, 0.0, -3.0])])],
        &depth_of(|u, _| if u < 100 { 0.6 } else { 1.0 }),
    );
    assert_eq!(lines[0].len(), 1, "{lines:?}");
    let line = &lines[0][0];
    assert!(
        (line[0][0] - 10.0).abs() <= 0.15,
        "cut at the face's side: {line:?}"
    );
    assert!(close(line[1], [15.0, 10.0], 1e-6), "{line:?}");
}

#[test]
fn tiles_resolve_their_own_samples_and_the_pieces_join() {
    let sources = [source(&[
        ([-5.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        ([0.0, 0.0, 0.0], [5.0, 5.0, 0.0]),
    ])];
    let mut visibility = EdgeVisibility::new(projection(), &sources);
    // Two tiles side by side, 100 texels wide each, nothing in front.
    let half = vec![1.0f32; 100 * 200];
    for origin in [[0, 0], [100, 0]] {
        visibility.resolve_tile(&DepthTile {
            depth: &half,
            width: 100,
            height: 200,
            stride: 100,
            origin,
        });
    }
    let lines = visibility.polylines(1, 0.001, 0.002);
    assert_eq!(
        lines[0].len(),
        1,
        "the two segments are one polyline: {lines:?}"
    );
    let line = &lines[0][0];
    assert_eq!(line.len(), 3, "{line:?}");
    assert!(
        close(line[0], [5.0, 10.0], 1e-6) || close(line[0], [15.0, 15.0], 1e-6),
        "{line:?}"
    );
    assert!(
        line.iter().any(|p| close(*p, [10.0, 10.0], 1e-6)),
        "{line:?}"
    );
}

#[test]
fn samples_outside_a_clip_boundary_or_in_the_border_band_are_left_out() {
    let sources = [source(&[([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0])])];
    let mut visibility = EdgeVisibility::new(projection(), &sources);
    visibility.inset(200.0, 200.0, 4.0);
    // Paper x from 5 to 20 only.
    visibility.clip_to(&[[5.0, 0.0], [20.0, 0.0], [20.0, 20.0], [5.0, 20.0]]);
    let depth = depth_of(|_, _| 1.0);
    visibility.resolve_tile(&DepthTile {
        depth: &depth,
        width: 200,
        height: 200,
        stride: 200,
        origin: [0, 0],
    });
    let lines = visibility.polylines(1, 0.001, 0.002);
    let line = &lines[0][0];
    assert!((line[0][0] - 5.0).abs() <= 0.1, "{line:?}");
    assert!(
        (line[1][0] - 19.6).abs() <= 0.1,
        "stops at the 4 px band: {line:?}"
    );
}

#[test]
fn simplify_keeps_the_corners_and_drops_the_points_on_a_chord() {
    let line = [[0.0, 0.0], [1.0, 0.0005], [2.0, 0.0], [2.0, 1.0]];
    assert_eq!(
        simplify(&line, 0.001),
        vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0]]
    );
    assert_eq!(simplify(&line, 0.0001), line.to_vec());
}

/// An open 24-sided tube seen side-on, each triangle with vertices of its
/// own: its two rims (open borders) and the two sides of its outline, not
/// the edges between its smooth faces nor the diagonals of its quads.
#[test]
fn a_mesh_without_edges_plots_its_borders_and_outline_not_its_triangles() {
    const SIDES: usize = 24;
    let ring = |k: usize, z: f64| {
        let a = (k % SIDES) as f64 * std::f64::consts::TAU / SIDES as f64;
        [a.cos(), a.sin(), z]
    };
    let mut placed = Vec::new();
    let mut indices = Vec::new();
    for k in 0..SIDES {
        let quad = [
            ring(k, 0.0),
            ring(k + 1, 0.0),
            ring(k + 1, 1.0),
            ring(k, 1.0),
        ];
        for tri in [[0, 1, 2], [0, 2, 3]] {
            for corner in tri {
                indices.push(placed.len() as u32);
                placed.push(quad[corner]);
            }
        }
    }
    let edges =
        crate::scene::project::mesh_feature_edges(&placed, &[], &indices, [0.0, 1.0, 0.0], None);
    let (mut rims, mut sides) = (0, Vec::new());
    for [a, b] in edges {
        let (p, q) = (placed[a], placed[b]);
        if (p[2] - q[2]).abs() < 1e-9 {
            rims += 1;
        } else {
            assert!(
                (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9,
                "a diagonal: {p:?} {q:?}"
            );
            sides.push(p[0].round());
        }
    }
    sides.sort_by(f64::total_cmp);
    assert_eq!(rims, 2 * SIDES);
    assert_eq!(sides, vec![-1.0, 1.0], "the outline seen along y");
    // Seen from an eye on the far side of x, the outline moves to where
    // the eye's lines graze the tube: x = 1/4 for an eye at x = 4.
    let edges = crate::scene::project::mesh_feature_edges(
        &placed,
        &[],
        &indices,
        [0.0, 1.0, 0.0],
        Some([4.0, 0.0, 0.5]),
    );
    let near: Vec<f64> = edges
        .iter()
        .map(|&[a, b]| (placed[a], placed[b]))
        .filter(|(p, q)| (p[2] - q[2]).abs() > 1e-9)
        .map(|(p, _)| p[0])
        .collect();
    assert_eq!(near.len(), 2);
    assert!(near.iter().all(|x| (x - 0.25).abs() < 0.1), "{near:?}");
}

/// A box's folds are creases.
#[test]
fn a_folded_mesh_without_edges_plots_its_fold() {
    // Two squares meeting at x = 0 at a right angle.
    let placed = vec![
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 5, 4, 0, 4, 1];
    let edges =
        crate::scene::project::mesh_feature_edges(&placed, &[], &indices, [1.0, -1.0, 1.0], None);
    assert!(edges.contains(&[0, 1]), "the fold: {edges:?}");
    assert!(
        !edges.contains(&[0, 2]) && !edges.contains(&[0, 4]),
        "no diagonal: {edges:?}"
    );
}

/// A tube tessellated as two halves, the way a solid's faces are: the
/// second half's seam vertices miss the first's by a hair and it splits its
/// seams at mid height where the first does not. The seams are smooth and
/// draw nothing; the rims and the outline still draw.
#[test]
fn the_seams_between_separately_tessellated_faces_draw_nothing_when_smooth() {
    const SIDES: usize = 24;
    let ring = |k: usize, z: f64| {
        let a = k as f64 * std::f64::consts::TAU / SIDES as f64;
        let nudge = if k == SIDES { 1e-9 } else { 0.0 };
        [a.cos() + nudge, a.sin(), z]
    };
    let mut placed = Vec::new();
    let mut indices = Vec::new();
    let mut quad = |q: [[f64; 3]; 4]| {
        for tri in [[0, 1, 2], [0, 2, 3]] {
            for corner in tri {
                indices.push(placed.len() as u32);
                placed.push(q[corner]);
            }
        }
    };
    for k in 0..SIDES / 2 {
        quad([
            ring(k, 0.0),
            ring(k + 1, 0.0),
            ring(k + 1, 1.0),
            ring(k, 1.0),
        ]);
    }
    for k in SIDES / 2..SIDES {
        for (z0, z1) in [(0.0, 0.5), (0.5, 1.0)] {
            quad([ring(k, z0), ring(k + 1, z0), ring(k + 1, z1), ring(k, z1)]);
        }
    }
    let edges =
        crate::scene::project::mesh_feature_edges(&placed, &[], &indices, [1.0, 0.0, 0.0], None);
    let (mut rims, mut sides) = (0, Vec::new());
    for [a, b] in edges {
        let (p, q) = (placed[a], placed[b]);
        if (p[2] - q[2]).abs() < 1e-9 {
            if p[2].abs() < 1e-9 || (p[2] - 1.0).abs() < 1e-9 {
                rims += 1;
            } else {
                panic!("an edge across the faces at {p:?}");
            }
        } else {
            sides.push(p[1]);
        }
    }
    assert_eq!(rims, 2 * SIDES);
    assert_eq!(sides.len(), 3, "the outline only, no seam: {sides:?}");
    assert!(
        sides.iter().all(|y| (y.abs() - 1.0).abs() < 1e-9),
        "{sides:?}"
    );
}

/// A ten-sided tube, its faces 36 degrees apart, whose vertex normals
/// say it is round: no edge between its faces is a crease, only its rims
/// and its outline draw. The same tube with a vertex normal per face (a
/// prism) draws every side.
#[test]
fn vertex_normals_tell_a_coarse_round_tube_from_a_prism() {
    const SIDES: usize = 10;
    let angle = |k: usize| k as f64 * std::f64::consts::TAU / SIDES as f64;
    let ring = |k: usize, z: f64| [angle(k).cos(), angle(k).sin(), z];
    let mut placed = Vec::new();
    let mut round = Vec::new();
    let mut prism = Vec::new();
    let mut indices = Vec::new();
    for k in 0..SIDES {
        let quad = [
            ring(k, 0.0),
            ring(k + 1, 0.0),
            ring(k + 1, 1.0),
            ring(k, 1.0),
        ];
        let mid = (angle(k) + angle(k + 1)) / 2.0;
        for tri in [[0, 1, 2], [0, 2, 3]] {
            for corner in tri {
                indices.push(placed.len() as u32);
                let p: [f64; 3] = quad[corner];
                placed.push(p);
                round.push([p[0], p[1], 0.0]);
                prism.push([mid.cos(), mid.sin(), 0.0]);
            }
        }
    }
    // Seen along the bisector of a face, so no vertex sits on the outline.
    let view = [
        angle(0).cos() + angle(1).cos(),
        angle(0).sin() + angle(1).sin(),
        0.0,
    ];
    let sides = |normals: &[[f64; 3]]| {
        crate::scene::project::mesh_feature_edges(&placed, normals, &indices, view, None)
            .into_iter()
            .filter(|&[a, b]| (placed[a][2] - placed[b][2]).abs() > 1e-9)
            .count()
    };
    assert_eq!(sides(&round), 2, "the outline only");
    assert_eq!(sides(&prism), SIDES, "every side of a prism");
}

/// A flat strip seen almost edge-on, its points off the plane by rounding,
/// so its faces' own normals turn both ways from the eye: its vertex normals
/// say it is flat, and nothing across it draws, only its border.
#[test]
fn a_flat_face_seen_edge_on_has_no_outline_across_it() {
    let mut placed = Vec::new();
    let mut indices = Vec::new();
    let wobble = |i: usize, j: usize| if (i + 2 * j).is_multiple_of(3) { 1e-7 } else { -1e-7 };
    for i in 0..10 {
        for j in 0..2 {
            let p = |di: usize, dj: usize| {
                let (x, y) = (i + di, j + dj);
                [x as f64, y as f64, wobble(x, y)]
            };
            let quad = [p(0, 0), p(1, 0), p(1, 1), p(0, 1)];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                for corner in tri {
                    indices.push(placed.len() as u32);
                    placed.push(quad[corner]);
                }
            }
        }
    }
    let normals = vec![[0.0, 0.0, 1.0]; placed.len()];
    // Grazing: the eye's direction 1e-8 off the plane.
    let edges = crate::scene::project::mesh_feature_edges(
        &placed,
        &normals,
        &indices,
        [1.0, 0.3, 1e-8],
        None,
    );
    for [a, b] in edges {
        let (p, q) = (placed[a], placed[b]);
        let on_border = |p: [f64; 3]| p[0] == 0.0 || p[0] == 10.0 || p[1] == 0.0 || p[1] == 2.0;
        let along = (p[0] == q[0] && (p[0] == 0.0 || p[0] == 10.0))
            || (p[1] == q[1] && (p[1] == 0.0 || p[1] == 2.0));
        assert!(
            on_border(p) && on_border(q) && along,
            "an edge across the face: {p:?} {q:?}"
        );
    }
}

/// Some meshes average their vertex normals across sharp rims: a right
/// angle fold whose two faces share one normal at the fold still draws.
#[test]
fn a_sharp_fold_draws_though_its_vertex_normals_are_averaged() {
    let placed = vec![
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let normals = vec![
        [half, 0.0, half],
        [half, 0.0, half],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 5, 4, 0, 4, 1];
    let edges = crate::scene::project::mesh_feature_edges(
        &placed,
        &normals,
        &indices,
        [1.0, -1.0, 1.0],
        None,
    );
    assert!(edges.contains(&[0, 1]), "the fold: {edges:?}");
}
