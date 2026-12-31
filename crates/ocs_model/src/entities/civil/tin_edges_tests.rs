use document::classes::aec::civil::{TinSurface, TinTriangle, TinVertex};
use document::types::Vector3;

/// A triangulated `quads × quads` grid (2 triangles per quad, shared
/// edges wired to the lower triangle as the renderer assumes), with every
/// seventh triangle hidden and every eleventh deleted so visibility and
/// the shared-edge rule both bite.
fn grid(quads: usize) -> TinSurface {
    let at = |i: usize, j: usize| Vector3::new(i as f64, j as f64, ((i * 7 + j * 13) % 11) as f64);
    let mut vertices = Vec::new();
    for j in 0..=quads {
        for i in 0..=quads {
            let p = at(i, j);
            vertices.push(TinVertex { position: p, flags: 0, triangle: -1 });
        }
    }
    let v = |i: usize, j: usize| (j * (quads + 1) + i) as u32;
    let mut triangles = Vec::new();
    for j in 0..quads {
        for i in 0..quads {
            // A = [p0, p1, p3], B = [p0, p3, p2]; A.2 / B.0 share the
            // quad diagonal, A.1 / right B.2 and B.1 / upper A.0 the
            // quad sides.
            let hidden = (j * quads + i) % 7 == 3;
            let deleted = (j * quads + i) % 11 == 5;
            let flags = if hidden { 0x1 } else if deleted { 0x4 } else { 0 };
            triangles.push(TinTriangle { vertices: [v(i, j), v(i + 1, j), v(i + 1, j + 1)], neighbors: [-1, -1, -1], flags });
            triangles.push(TinTriangle { vertices: [v(i, j), v(i + 1, j + 1), v(i, j + 1)], neighbors: [-1, -1, -1], flags });
            let a = triangles.len() - 2;
            let b = triangles.len() - 1;
            triangles[a].neighbors[2] = b as i32;
            triangles[b].neighbors[0] = a as i32;
        }
    }
    // The quad sides: triangle `2 * (j * quads + i)` is A, `+1` B.
    let a = |i: usize, j: usize| 2 * (j * quads + i);
    let b = |i: usize, j: usize| 2 * (j * quads + i) + 1;
    for j in 0..quads {
        for i in 0..quads {
            if i + 1 < quads {
                triangles[a(i, j)].neighbors[1] = b(i + 1, j) as i32;
                triangles[b(i + 1, j)].neighbors[2] = a(i, j) as i32;
            }
            if j + 1 < quads {
                triangles[b(i, j)].neighbors[1] = a(i, j + 1) as i32;
                triangles[a(i, j + 1)].neighbors[0] = b(i, j) as i32;
            }
        }
    }
    TinSurface { vertices, triangles, corners: [0, quads as u32, v(quads, quads), v(0, quads)] }
}

#[test]
fn parallel_walk_matches_the_sequential_walk_bit_for_bit() {
    let surface = grid(280); // 156,800 triangles: several parallel chunks
    let sequential = super::tin_edges_sequential(&surface);
    let parallel = super::tin_edges(&surface);
    assert_eq!(parallel.len(), sequential.len());
    let bits = |p: &[[f64; 3]]| p.iter().map(|q| q.map(f64::to_bits)).collect::<Vec<_>>();
    assert_eq!(bits(&parallel), bits(&sequential));
}

#[test]
fn edges_are_emitted_once_with_nan_separators() {
    // One quad, both triangles visible: five distinct edges (the diagonal
    // is shared), each drawn once, NaN between, none before the first.
    let surface = grid(1);
    let points = super::tin_edges(&surface);
    assert_eq!(points.len(), 5 * 3 - 1);
    assert_eq!(points[0], [0.0, 0.0, 0.0]);
    let separators = points.iter().filter(|p| p[0].is_nan()).count();
    assert_eq!(separators, 4);
    // Hiding the second triangle drops its two exclusive hull edges (the
    // diagonal stays: the shared one belonged to the first); hiding both
    // drops everything.
    let mut surface = grid(1);
    surface.triangles[1].flags = 0x1;
    assert_eq!(super::tin_edges(&surface).len(), 3 * 3 - 1);
    let mut surface = grid(1);
    surface.triangles[0].flags = 0x1;
    surface.triangles[1].flags = 0x4;
    assert!(super::tin_edges(&surface).is_empty());
}
