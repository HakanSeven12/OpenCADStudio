//! A shaded mesh's view-dependent outline: the sides between two of its flat triangles that
//! face opposite ways from the eye, and the contour through its smooth triangles, where their
//! vertex normals turn from facing the eye to facing away.

use std::collections::HashMap;

/// What a mesh's outline is found from, for any view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SilhouetteSource {
    sides: Vec<Side>,
    triangles: Vec<Smooth>,
    /// One for each [`CONE_TRIANGLES`] of `triangles`.
    cones: Vec<Cone>,
    precision: f64,
}

/// How many smooth triangles in a row one [`Cone`] covers.
const CONE_TRIANGLES: usize = 32;

/// Holds the vertex normals of a run of triangles: where all face the eye, or all face away, no
/// contour runs through the run and its triangles are not read.
#[derive(Debug, Clone, PartialEq)]
struct Cone {
    axis: [f64; 3],
    /// The sine of the widest angle a normal makes with the axis; infinite when none bounds it.
    spread: f64,
}

/// Where a source is placed: the images of its axes, and of its origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub vectors: [[f64; 3]; 3],
    pub origin: [f64; 3],
}

impl Placement {
    /// How much a rigid placement scales.
    pub fn scale(&self) -> f64 {
        dot(self.vectors[0], self.vectors[0]).sqrt()
    }

    /// Whether it only turns, mirrors, moves and scales alike in every direction, which leaves
    /// every angle, so every outline, as it is.
    pub fn rigid(&self) -> bool {
        let [x, y, z] = self.vectors;
        let size = dot(x, x);
        let square = |a, b| dot(a, b).abs() <= 1e-9 * size;
        let alike = |a| (dot(a, a) - size).abs() <= 1e-9 * size;
        size.is_normal() && alike(y) && alike(z) && square(x, y) && square(y, z) && square(z, x)
            && self.origin.iter().all(|v| v.is_finite())
    }
}

impl Cone {
    fn of(run: &[Smooth]) -> Cone {
        let normals = || run.iter().flat_map(|t| t.normals);
        let sum = normals().fold([0.0; 3], |a, n| [a[0] + n[0], a[1] + n[1], a[2] + n[2]]);
        let axis = unit(sum).unwrap_or([0.0; 3]);
        let least = normals().map(|n| dot(axis, n)).fold(1.0, f64::min);
        let spread = if least > 0.0 { (1.0 - least * least).max(0.0).sqrt() + 1e-9 } else { f64::INFINITY };
        Cone { axis, spread }
    }

    fn faces_one_way(&self, view: [f64; 3]) -> bool {
        dot(self.axis, view).abs() > self.spread
    }
}

fn cones_of(triangles: &[Smooth]) -> Vec<Cone> {
    triangles.chunks(CONE_TRIANGLES).map(Cone::of).collect()
}

#[derive(Debug, Clone, PartialEq)]
struct Side {
    positions: [[f64; 3]; 2],
    normals: [[f64; 3]; 2],
}

#[derive(Debug, Clone, PartialEq)]
struct Smooth {
    positions: [[f64; 3]; 3],
    normals: [[f64; 3]; 3],
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-300).then(|| a.map(|x| x / l))
}

/// `points` (segment end pairs) with one segment of those that join the same two cells of a grid
/// of `cell`, and none of those within one cell: what a view that shows a cell as half a pixel
/// can tell apart. A chain of short segments stays joined to within a cell.
pub fn thin_outline(points: Vec<[f64; 3]>, cell: f64) -> Vec<[f64; 3]> {
    let at = |p: [f64; 3]| p.map(|v| (v / cell).round() as i64);
    let mut seen = rustc_hash::FxHashSet::default();
    let mut out = Vec::new();
    for ends in points.as_chunks::<2>().0 {
        let (a, b) = (at(ends[0]), at(ends[1]));
        if a != b && seen.insert(if a < b { (a, b) } else { (b, a) }) {
            out.extend_from_slice(ends);
        }
    }
    out
}

/// A side between two flat triangles: its group and its rounded ends.
type SideKey = (u32, [i64; 3], [i64; 3]);

/// A segment of the outline and the smooth triangle it runs through.
pub type OutlinePiece = ([[f64; 3]; 2], Option<[[f64; 3]; 3]>);

impl SilhouetteSource {
    /// The outline source of a mesh whose triangle `t` lies on face `groups[t]`: a side is only
    /// an outline between two triangles of one face (a face's own edges are drawn anyway).
    pub fn of_mesh(positions: &[[f64; 3]], normals: &[[f64; 3]], triangles: &[[usize; 3]], groups: &[u32]) -> Self {
        let scale = positions.iter().flatten().map(|v| v.abs()).fold(1.0, f64::max);
        let precision = (scale * f64::EPSILON * 1024.0).max(1e-12);
        let origin = positions.first().copied().unwrap_or([0.0; 3]);
        let key = |p: [f64; 3]| [0, 1, 2].map(|k| ((p[k] - origin[k]) / precision).round() as i64);
        // The normal and the ends of each side met once.
        let mut open: HashMap<SideKey, ([f64; 3], [[f64; 3]; 2])> = HashMap::new();
        let mut out = SilhouetteSource {
            precision,
            ..Self::default()
        };
        for (index, triangle) in triangles.iter().enumerate() {
            let Some(group) = groups.get(index).copied() else { continue };
            let corners = triangle.map(|v| positions[v]);
            let Some(flat) = unit(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]))) else {
                continue;
            };
            let vertex_normals = triangle.map(|v| normals.get(v).and_then(|n| unit(*n)).unwrap_or(flat));
            let smooth = [[0, 1], [1, 2], [2, 0]].into_iter().any(|[a, b]| {
                let d = sub(vertex_normals[a], vertex_normals[b]);
                dot(d, d).sqrt() > 1e-10
            });
            if smooth {
                out.triangles.push(Smooth {
                    positions: corners,
                    normals: vertex_normals,
                });
                continue;
            }
            for [from, to] in [[0, 1], [1, 2], [2, 0]] {
                let (mut a, mut b) = (key(corners[from]), key(corners[to]));
                let mut segment = [corners[from], corners[to]];
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                    segment.swap(0, 1);
                }
                if let Some((other, previous)) = open.remove(&(group, a, b)) {
                    out.sides.push(Side {
                        positions: previous,
                        normals: [other, flat],
                    });
                } else {
                    open.insert((group, a, b), (flat, segment));
                }
            }
        }
        out.cones = cones_of(&out.triangles);
        out
    }

    /// How many sides and triangles the outline is looked for in.
    pub fn len(&self) -> usize {
        self.sides.len() + self.triangles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// This source with the corners that share a cell of a grid of `cell` and face much the same
    /// way made one, and what that leaves of no size or twice taken out: its outline is this
    /// one's to within a cell.
    pub fn coarser(&self, cell: f64) -> SilhouetteSource {
        type Corner = ([i64; 3], [i8; 3]);
        let mut corners: rustc_hash::FxHashMap<Corner, (u32, [f64; 3], [f64; 3])> = Default::default();
        let mut merged = |p: [f64; 3], n: [f64; 3]| {
            let key = (p.map(|v| (v / cell).round() as i64), n.map(|v| (v * 1.5).round() as i8));
            let next = corners.len() as u32;
            *corners.entry(key).or_insert((next, p, n))
        };
        let mut seen = rustc_hash::FxHashSet::default();
        let mut triangles = Vec::new();
        for triangle in &self.triangles {
            let c = [0, 1, 2].map(|k| merged(triangle.positions[k], triangle.normals[k]));
            let mut ids = c.map(|(id, ..)| id);
            ids.sort_unstable();
            if ids[0] != ids[1] && ids[1] != ids[2] && seen.insert(ids) {
                triangles.push(Smooth { positions: c.map(|(_, p, _)| p), normals: c.map(|(.., n)| n) });
            }
        }
        let at = |p: [f64; 3]| p.map(|v| (v / cell).round() as i64);
        let sides = self.sides.iter().filter(|side| at(side.positions[0]) != at(side.positions[1])).cloned().collect();
        SilhouetteSource { sides, cones: cones_of(&triangles), triangles, precision: self.precision }
    }

    /// What is left of this source where a cut takes parts of the mesh away: `sides` gives what
    /// it leaves of a segment, and `faces` of a triangle, each corner with its normal.
    pub fn cut(
        &self,
        sides: impl Fn([[f64; 3]; 2]) -> Vec<[[f64; 3]; 2]>,
        faces: impl Fn([([f64; 3], [f64; 3]); 3]) -> Vec<[([f64; 3], [f64; 3]); 3]>,
    ) -> SilhouetteSource {
        let left = |side: &Side| {
            let normals = side.normals;
            sides(side.positions).into_iter().map(move |positions| Side { positions, normals })
        };
        let parts = |t: &Smooth| {
            let parts = faces([0, 1, 2].map(|k| (t.positions[k], t.normals[k])));
            parts.into_iter().map(|part| Smooth { positions: part.map(|c| c.0), normals: part.map(|c| c.1) })
        };
        let triangles: Vec<Smooth> = self.triangles.iter().flat_map(parts).collect();
        SilhouetteSource {
            sides: self.sides.iter().flat_map(left).collect(),
            cones: cones_of(&triangles),
            triangles,
            precision: self.precision,
        }
    }

    /// The outline seen along `view`, as segment end pairs.
    pub fn outline(&self, view: [f64; 3]) -> Vec<[f64; 3]> {
        self.outline_pieces(view).into_iter().flat_map(|(ends, _)| ends).collect()
    }

    /// The outline seen along `view`, each segment with the smooth triangle
    /// it runs through (`None` for a side between two flat triangles).
    pub fn outline_pieces(&self, view: [f64; 3]) -> Vec<OutlinePiece> {
        let Some(view) = unit(view) else {
            return Vec::new();
        };
        let seed = if view[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let tangent = unit(cross(view, seed)).unwrap_or(seed);
        let bitangent = cross(view, tangent);
        // Keep a contour from landing exactly on a mesh vertex.
        let contour = unit([0, 1, 2].map(|k| view[k] + tangent[k] * 1e-7 + bitangent[k] * 6.180_339_887e-8)).unwrap_or(view);
        let mut out = Vec::new();
        for side in &self.sides {
            let signs = side.normals.map(|n| dot(n, contour).signum());
            if signs[0] != signs[1] {
                out.push((side.positions, None));
            }
        }
        let runs = self.triangles.chunks(CONE_TRIANGLES).zip(&self.cones);
        for triangle in runs.filter(|(_, cone)| !cone.faces_one_way(contour)).flat_map(|(run, _)| run) {
            let values = triangle.normals.map(|n| dot(n, contour));
            let mut crossings = Vec::with_capacity(2);
            for [from, to] in [[0, 1], [1, 2], [2, 0]] {
                if values[from].is_sign_positive() == values[to].is_sign_positive() {
                    continue;
                }
                let t = values[from] / (values[from] - values[to]);
                let (a, b) = (triangle.positions[from], triangle.positions[to]);
                crossings.push([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t));
            }
            if let [a, b] = crossings.as_slice() {
                out.push(([*a, *b], Some(triangle.positions)));
            }
        }
        out
    }

    /// The outline along `view` of this source moved by `placement` ([`Placement::rigid`]): the
    /// view is taken to the source, so its many placements share the one source.
    pub fn outline_placed(&self, view: [f64; 3], placement: &Placement) -> Vec<[f64; 3]> {
        let mut out = self.outline(placement.vectors.map(|v| dot(v, view)));
        for p in &mut out {
            *p = [0, 1, 2].map(|k| placement.origin[k] + (0..3).map(|a| placement.vectors[a][k] * p[a]).sum::<f64>());
        }
        out
    }

    /// This source moved by the affine map whose columns are `vectors`, then by `origin`.
    pub fn transformed(&self, vectors: [[f64; 3]; 3], origin: [f64; 3]) -> Option<SilhouetteSource> {
        if origin.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let lengths = vectors.map(|v| dot(v, v).sqrt());
        if lengths.iter().any(|l| !l.is_finite() || *l <= 0.0) {
            return None;
        }
        let units = [0, 1, 2].map(|k| vectors[k].map(|x| x / lengths[k]));
        let determinant = dot(units[0], cross(units[1], units[2]));
        if !determinant.is_finite() || determinant.abs() <= 1e-12 {
            return None;
        }
        let normal_vectors = [
            cross(units[1], units[2]).map(|x| x / (determinant * lengths[0])),
            cross(units[2], units[0]).map(|x| x / (determinant * lengths[1])),
            cross(units[0], units[1]).map(|x| x / (determinant * lengths[2])),
        ];
        let point = |p: [f64; 3]| [0, 1, 2].map(|k| origin[k] + vectors[0][k] * p[0] + vectors[1][k] * p[1] + vectors[2][k] * p[2]);
        let normal = |n: [f64; 3]| unit([0, 1, 2].map(|k| normal_vectors[0][k] * n[0] + normal_vectors[1][k] * n[1] + normal_vectors[2][k] * n[2]));
        let mut out = self.clone();
        for side in &mut out.sides {
            side.positions = side.positions.map(point);
            side.normals = [normal(side.normals[0])?, normal(side.normals[1])?];
        }
        for triangle in &mut out.triangles {
            triangle.positions = triangle.positions.map(point);
            triangle.normals = [normal(triangle.normals[0])?, normal(triangle.normals[1])?, normal(triangle.normals[2])?];
        }
        out.cones = cones_of(&out.triangles);
        out.precision *= vectors.iter().map(|v| dot(*v, *v)).sum::<f64>().sqrt();
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The runs passed over whole hold none of the outline.
    #[test]
    fn a_curved_mesh_has_the_outline_every_triangle_gives() {
        let (around, up) = (96usize, 48usize);
        let mut points = Vec::new();
        for j in 0..=up {
            for i in 0..=around {
                let (u, v) = (std::f64::consts::TAU * i as f64 / around as f64, std::f64::consts::PI * j as f64 / up as f64);
                points.push([v.sin() * u.cos(), v.sin() * u.sin(), v.cos()]);
            }
        }
        let mut triangles = Vec::new();
        for j in 0..up {
            for i in 0..around {
                let a = j * (around + 1) + i;
                triangles.extend([[a, a + around + 1, a + 1], [a + 1, a + around + 1, a + around + 2]]);
            }
        }
        let source = SilhouetteSource::of_mesh(&points, &points, &triangles, &vec![0; triangles.len()]);
        let moved = source.transformed([[0.0, 2.0, 0.0], [-2.0, 0.0, 0.0], [0.0, 0.0, 5.0]], [7.0, 8.0, 9.0]).unwrap();
        for source in [source, moved] {
            let mut every = source.clone();
            every.cones.iter_mut().for_each(|cone| cone.spread = f64::INFINITY);
            for view in [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.3, -0.7, 0.2], [-0.5, 0.5, 0.7]] {
                let direction = unit(view).unwrap();
                let read = source.cones.iter().filter(|cone| !cone.faces_one_way(direction)).count();
                assert!(read < source.cones.len(), "every run read");
                assert!(!source.outline(view).is_empty());
                assert_eq!(source.outline(view), every.outline(view), "{view:?}");
            }
        }

        // Turned, mirrored and scaled: the shared source gives what a moved copy gives.
        let source = SilhouetteSource::of_mesh(&points, &points, &triangles, &vec![0; triangles.len()]);
        let placement = Placement { vectors: [[0.0, 1.2, 1.6], [-2.0, 0.0, 0.0], [0.0, 1.6, -1.2]], origin: [7.0, 8.0, 9.0] };
        assert!(placement.rigid());
        assert!(!Placement { vectors: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 2.0]], ..placement }.rigid());
        let copy = source.transformed(placement.vectors, placement.origin).unwrap();
        for view in [[0.3, -0.7, 0.2], [-0.5, 0.5, 0.7]] {
            let (shared, copied) = (source.outline_placed(view, &placement), copy.outline(view));
            assert_eq!(shared.len(), copied.len());
            for (p, q) in shared.iter().zip(&copied) {
                // `outline` turns the view by about 1e-7, not the same way in both.
                assert!(dot(sub(*p, *q), sub(*p, *q)).sqrt() < 1e-4, "{p:?} {q:?}");
            }
        }
    }

    /// A finely meshed ball a few cells across: far fewer triangles, the same circle.
    #[test]
    fn a_coarser_source_keeps_its_outline_to_a_cell() {
        let (around, up) = (400usize, 200usize);
        let mut points = Vec::new();
        for j in 0..=up {
            for i in 0..=around {
                let (u, v) = (std::f64::consts::TAU * i as f64 / around as f64, std::f64::consts::PI * j as f64 / up as f64);
                points.push([v.sin() * u.cos(), v.sin() * u.sin(), v.cos()]);
            }
        }
        let mut triangles = Vec::new();
        for j in 0..up {
            for i in 0..around {
                let a = j * (around + 1) + i;
                triangles.extend([[a, a + around + 1, a + 1], [a + 1, a + around + 1, a + around + 2]]);
            }
        }
        let source = SilhouetteSource::of_mesh(&points, &points, &triangles, &vec![0; triangles.len()]);
        let cell = 0.1;
        let coarse = source.coarser(cell);
        assert!(coarse.len() * 20 < source.len(), "{} of {}", coarse.len(), source.len());
        for view in [[0.0, 0.0, 1.0], [0.3, -0.7, 0.2]] {
            let (fine, thin) = (source.outline(view), coarse.outline(view));
            let far = |from: &[[f64; 3]], to: &[[f64; 3]]| {
                from.iter()
                    .map(|p| {
                        to.as_chunks::<2>()
                            .0
                            .iter()
                            .map(|s| {
                                let d = sub(s[1], s[0]);
                                let t = (dot(sub(*p, s[0]), d) / dot(d, d).max(1e-30)).clamp(0.0, 1.0);
                                let q = sub(*p, [0, 1, 2].map(|k| s[0][k] + d[k] * t));
                                dot(q, q).sqrt()
                            })
                            .fold(f64::INFINITY, f64::min)
                    })
                    .fold(0.0, f64::max)
            };
            assert!(far(&fine, &thin) < cell, "{view:?}: a gap of {}", far(&fine, &thin));
            assert!(far(&thin, &fine) < cell, "{view:?}: strays {}", far(&thin, &fine));
        }
    }

    #[test]
    fn a_thinned_outline_keeps_what_a_pixel_can_show() {
        // A circle of 20 cells in 4000 short segments, drawn twice.
        let at = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / 4000.0;
            [100.3 + 20.0 * a.cos(), -7.1 + 20.0 * a.sin(), 3.0]
        };
        let circle: Vec<[f64; 3]> = (0..4000).flat_map(|k| [at(k), at(k + 1)]).collect();
        let thin = thin_outline([circle.clone(), circle.clone()].concat(), 1.0);
        assert!(thin.len() < 500, "{} points", thin.len());
        assert!(thin.iter().all(|p| circle.contains(p)), "no point is moved");
        for p in &circle {
            let near = thin.iter().map(|q| dot(sub(*p, *q), sub(*p, *q)).sqrt()).fold(f64::INFINITY, f64::min);
            assert!(near < 2.0, "a gap of {near} cells");
        }
        // Long segments are all kept.
        let square = [[0.0; 3], [9.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 9.0, 0.0]].to_vec();
        assert_eq!(thin_outline(square.clone(), 1.0), square);
    }
}
