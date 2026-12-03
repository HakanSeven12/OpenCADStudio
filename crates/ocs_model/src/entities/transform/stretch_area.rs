use glam::DVec3;

use super::WorkingPlane;

/// Maximum number of vertices accepted for a STRETCH polygon or fence path.
pub const MAX_STRETCH_POLYGON_POINTS: usize = 10_000;

/// Rejection reasons when building a [`StretchArea`] or selection path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StretchAreaError {
    TooFewPoints { count: usize, min: usize },
    TooManyPoints { count: usize, max: usize },
    NonFinitePoint,
}

impl StretchAreaError {
    /// Localized message suitable for pushing to the command line.
    pub fn message(&self) -> String {
        match *self {
            Self::TooFewPoints { min, .. } => {
                crate::tf!("Selection path needs at least {min} points.").into_owned()
            }
            Self::TooManyPoints { count, max } => {
                crate::tf!("Selection path has {count} points (maximum {max}).").into_owned()
            }
            Self::NonFinitePoint => {
                crate::t!("Selection point must have finite coordinates.").into_owned()
            }
        }
    }
}

/// The single enforcement point for user-drawn STRETCH selection paths.
///
/// Call this before building any area (typed polygon, drag lasso, or imported
/// fence). Oversize or non-finite paths are rejected with a localized message
/// rather than silently truncated — truncation changes the polygon the user
/// actually drew.
pub fn validate_stretch_path(points: &[DVec3]) -> Result<(), StretchAreaError> {
    if points.len() < 3 {
        return Err(StretchAreaError::TooFewPoints {
            count: points.len(),
            min: 3,
        });
    }
    if points.len() > MAX_STRETCH_POLYGON_POINTS {
        return Err(StretchAreaError::TooManyPoints {
            count: points.len(),
            max: MAX_STRETCH_POLYGON_POINTS,
        });
    }
    if points.iter().any(|point| !point.is_finite()) {
        return Err(StretchAreaError::NonFinitePoint);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
struct BoxArea {
    min: [f64; 2],
    max: [f64; 2],
}

#[derive(Clone, Debug, PartialEq)]
struct PolygonArea {
    pts: Vec<[f64; 2]>,
    aabb: [f64; 4],
}

#[derive(Clone, Debug, PartialEq)]
enum StretchAreaKind {
    Box(BoxArea),
    Polygon(PolygonArea),
}

/// Plane-aware area whose enclosed vertices STRETCH moves: a normalized 2D box
/// or closed polygon stored in `plane`-local coordinates.
///
/// Both `Box` and `Polygon` evaluate containment strictly in `plane`'s local
/// XY coordinates (infinite extrusion along `plane.z_axis`), with inclusive
/// edges scaled to coordinate magnitude.
#[derive(Clone, Debug, PartialEq)]
pub struct StretchArea {
    plane: WorkingPlane,
    kind: StretchAreaKind,
}

impl StretchArea {
    /// Axis-aligned box in world XY (`WorkingPlane::default()`).
    pub fn box_world(a: DVec3, b: DVec3) -> Self {
        Self::box_on_plane(a, b, WorkingPlane::default())
    }

    /// Finite-checked box spanning `a` and `b` in the given working `plane`.
    pub fn try_box_on_plane(
        a: DVec3,
        b: DVec3,
        plane: WorkingPlane,
    ) -> Result<Self, StretchAreaError> {
        if !a.is_finite() || !b.is_finite() {
            return Err(StretchAreaError::NonFinitePoint);
        }
        let la = plane.to_local(a);
        let lb = plane.to_local(b);
        if !la.x.is_finite() || !la.y.is_finite() || !lb.x.is_finite() || !lb.y.is_finite() {
            return Err(StretchAreaError::NonFinitePoint);
        }
        Ok(Self {
            plane,
            kind: StretchAreaKind::Box(BoxArea {
                min: [la.x.min(lb.x), la.y.min(lb.y)],
                max: [la.x.max(lb.x), la.y.max(lb.y)],
            }),
        })
    }

    /// Box spanning `a` and `b` in `plane`. Callers must supply finite points;
    /// falls back to an empty box if non-finite.
    pub fn box_on_plane(a: DVec3, b: DVec3, plane: WorkingPlane) -> Self {
        Self::try_box_on_plane(a, b, plane).unwrap_or(Self {
            plane,
            kind: StretchAreaKind::Box(BoxArea {
                min: [f64::INFINITY, f64::INFINITY],
                max: [f64::NEG_INFINITY, f64::NEG_INFINITY],
            }),
        })
    }

    /// Validate a closed polygon path in `plane`, rejecting non-finite points,
    /// `< 3` vertices, or paths exceeding [`MAX_STRETCH_POLYGON_POINTS`].
    pub fn try_polygon_on_plane(
        points: &[DVec3],
        plane: WorkingPlane,
    ) -> Result<Self, StretchAreaError> {
        validate_stretch_path(points)?;
        let mut pts = Vec::with_capacity(points.len());
        let mut aabb = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for &wp in points {
            if !wp.is_finite() {
                return Err(StretchAreaError::NonFinitePoint);
            }
            let lp = plane.to_local(wp);
            if !lp.x.is_finite() || !lp.y.is_finite() {
                return Err(StretchAreaError::NonFinitePoint);
            }
            aabb[0] = aabb[0].min(lp.x);
            aabb[1] = aabb[1].min(lp.y);
            aabb[2] = aabb[2].max(lp.x);
            aabb[3] = aabb[3].max(lp.y);
            pts.push([lp.x, lp.y]);
        }
        Ok(Self {
            plane,
            kind: StretchAreaKind::Polygon(PolygonArea { pts, aabb }),
        })
    }

    /// Closed polygon in world XY (`WorkingPlane::default()`).
    pub fn polygon_world(points: &[DVec3]) -> Result<Self, StretchAreaError> {
        Self::try_polygon_on_plane(points, WorkingPlane::default())
    }

    /// Working plane in which this area's 2D bounds live.
    pub fn plane(&self) -> WorkingPlane {
        self.plane
    }

    /// World-space corners `(min, max)` when this is a box, else `None`.
    /// Box bounds are stored in `plane`-local XY and lifted back here.
    pub fn box_corners(&self) -> Option<(DVec3, DVec3)> {
        match &self.kind {
            StretchAreaKind::Box(b) if b.min.iter().all(|v| v.is_finite()) => Some((
                self.plane.to_world(DVec3::new(b.min[0], b.min[1], 0.0)),
                self.plane.to_world(DVec3::new(b.max[0], b.max[1], 0.0)),
            )),
            _ => None,
        }
    }

    /// World-space polygon vertices when this is a polygon, else `None`.
    pub fn polygon_points_world(&self) -> Option<Vec<DVec3>> {
        match &self.kind {
            StretchAreaKind::Polygon(p) => Some(
                p.pts
                    .iter()
                    .map(|&[x, y]| self.plane.to_world(DVec3::new(x, y, 0.0)))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// Whether this area is a box.
    pub fn is_box(&self) -> bool {
        matches!(self.kind, StretchAreaKind::Box(_))
    }

    /// Whether this area is a polygon.
    pub fn is_polygon(&self) -> bool {
        matches!(self.kind, StretchAreaKind::Polygon(_))
    }

    /// Vertex count (`2` corners for a box, `N` vertices for a polygon).
    pub fn point_count(&self) -> usize {
        match &self.kind {
            StretchAreaKind::Box(_) => 2,
            StretchAreaKind::Polygon(p) => p.pts.len(),
        }
    }

    /// Containment test against `world_pt` (intended for unit tests and single
    /// subtraction probes; batch stretch loops must use [`CompiledStretchAreas`]).
    pub fn contains(&self, world_pt: DVec3) -> bool {
        self.contains_with_tol(world_pt, 1.0e-9)
    }

    fn contains_with_tol(&self, world_pt: DVec3, base_tol: f64) -> bool {
        if !world_pt.is_finite() {
            return false;
        }
        let lp = self.plane.to_local(world_pt);
        if !lp.x.is_finite() || !lp.y.is_finite() {
            return false;
        }
        match &self.kind {
            StretchAreaKind::Box(b) => {
                if !b.min[0].is_finite() || !b.max[0].is_finite() {
                    return false;
                }
                let eps = scaled_eps(
                    lp.x,
                    lp.y,
                    [b.min[0], b.min[1], b.max[0], b.max[1]],
                    base_tol,
                );
                lp.x >= b.min[0] - eps
                    && lp.x <= b.max[0] + eps
                    && lp.y >= b.min[1] - eps
                    && lp.y <= b.max[1] + eps
            }
            StretchAreaKind::Polygon(p) => {
                if p.pts.len() < 3 {
                    return false;
                }
                let eps = scaled_eps(lp.x, lp.y, p.aabb, base_tol);
                if lp.x < p.aabb[0] - eps
                    || lp.x > p.aabb[2] + eps
                    || lp.y < p.aabb[1] - eps
                    || lp.y > p.aabb[3] + eps
                {
                    return false;
                }
                point_in_polygon_2d(lp.x, lp.y, &p.pts, eps)
            }
        }
    }
}

/// Pre-bound slice reference for repeated stretch containment checks without
/// re-projecting polygons or copying buffers per entity.
#[derive(Clone, Copy)]
pub struct CompiledStretchAreas<'a> {
    areas: &'a [StretchArea],
    base_tol: f64,
}

impl<'a> CompiledStretchAreas<'a> {
    pub fn new(areas: &'a [StretchArea]) -> Self {
        Self {
            areas,
            base_tol: 1.0e-9,
        }
    }

    pub fn with_tolerance(areas: &'a [StretchArea], base_tol: f64) -> Self {
        Self {
            areas,
            base_tol: base_tol.max(1.0e-9),
        }
    }

    pub fn contains(&self, world_pt: DVec3) -> bool {
        self.areas
            .iter()
            .any(|area| area.contains_with_tol(world_pt, self.base_tol))
    }

    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }
}

#[inline]
fn scaled_eps(px: f64, py: f64, aabb: [f64; 4], base_tol: f64) -> f64 {
    let max_coord = px
        .abs()
        .max(py.abs())
        .max(aabb[0].abs())
        .max(aabb[1].abs())
        .max(aabb[2].abs())
        .max(aabb[3].abs())
        .max(1.0);
    (max_coord * 1.0e-12).max(base_tol.max(1.0e-9))
}

#[inline]
fn point_on_segment_2d(px: f64, py: f64, a: [f64; 2], b: [f64; 2], eps: f64) -> bool {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len2 = dx * dx + dy * dy;
    if len2 <= eps * eps {
        return (px - a[0]).hypot(py - a[1]) <= eps;
    }
    let t = (((px - a[0]) * dx + (py - a[1]) * dy) / len2).clamp(0.0, 1.0);
    let cx = a[0] + t * dx;
    let cy = a[1] + t * dy;
    (px - cx).hypot(py - cy) <= eps
}

/// Closed even-odd ray-casting test in 2D `f64` coordinates (includes edges
/// within `tol`), bounded to [`MAX_STRETCH_POLYGON_POINTS`].
pub fn point_in_polygon_2d(px: f64, py: f64, poly: &[[f64; 2]], tol: f64) -> bool {
    let n = poly.len().min(MAX_STRETCH_POLYGON_POINTS);
    if n < 3 || !px.is_finite() || !py.is_finite() {
        return false;
    }
    let eps = tol.max(0.0);
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[j];
        let b = poly[i];
        if point_on_segment_2d(px, py, a, b, eps) {
            return true;
        }
        if (a[1] > py) != (b[1] > py) {
            let x_int = (b[0] - a[0]) * (py - a[1]) / (b[1] - a[1]) + a[0];
            if px < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_boundary_includes_all_four_edges_in_xy_and_rotated_ucs() {
        let square = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ];
        let area = StretchArea::polygon_world(&square).unwrap();
        let compiled = CompiledStretchAreas::new(std::slice::from_ref(&area));
        for pt in [
            DVec3::new(0.0, 5.0, 0.0),
            DVec3::new(5.0, 0.0, 0.0),
            DVec3::new(10.0, 5.0, 0.0),
            DVec3::new(5.0, 10.0, 0.0),
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 0.0),
        ] {
            assert!(
                compiled.contains(pt),
                "expected edge/corner point {pt:?} inside"
            );
        }
        assert!(!compiled.contains(DVec3::new(10.001, 5.0, 0.0)));
        assert!(!compiled.contains(DVec3::new(-0.001, 5.0, 0.0)));

        // Rotated & georeferenced UCS (~1e7 scale): boundary points still match reliably.
        let angle = 0.61_f64;
        let x_ax = DVec3::new(angle.cos(), angle.sin(), 0.0);
        let y_ax = DVec3::new(-angle.sin(), angle.cos(), 0.0);
        let ucs = WorkingPlane::new(DVec3::new(5_000_000.0, 6_000_000.0, 250.0), x_ax, y_ax);
        let ucs_square: Vec<DVec3> = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ]
        .into_iter()
        .map(|p| ucs.to_world(p))
        .collect();
        let ucs_area = StretchArea::try_polygon_on_plane(&ucs_square, ucs).unwrap();
        let ucs_compiled = CompiledStretchAreas::new(std::slice::from_ref(&ucs_area));
        for edge in [
            DVec3::new(0.0, 5.0, 0.0),
            DVec3::new(5.0, 0.0, 0.0),
            DVec3::new(10.0, 5.0, 0.0),
            DVec3::new(5.0, 10.0, 0.0),
        ] {
            assert!(
                ucs_compiled.contains(ucs.to_world(edge)),
                "rotated georeferenced edge {edge:?} must be inside"
            );
        }
        assert!(!ucs_compiled.contains(ucs.to_world(DVec3::new(10.01, 5.0, 0.0))));
    }

    #[test]
    fn rejects_oversized_or_non_finite_polygons() {
        let mut pts: Vec<DVec3> = (0..=MAX_STRETCH_POLYGON_POINTS)
            .map(|k| DVec3::new(k as f64, 0.0, 0.0))
            .collect();
        assert_eq!(
            StretchArea::polygon_world(&pts),
            Err(StretchAreaError::TooManyPoints {
                count: MAX_STRETCH_POLYGON_POINTS + 1,
                max: MAX_STRETCH_POLYGON_POINTS,
            })
        );
        pts.truncate(3);
        pts[1].x = f64::NAN;
        assert_eq!(
            StretchArea::polygon_world(&pts),
            Err(StretchAreaError::NonFinitePoint)
        );
        assert_eq!(
            StretchArea::polygon_world(&pts[..2]),
            Err(StretchAreaError::TooFewPoints { count: 2, min: 3 })
        );
    }

    #[test]
    fn validate_stretch_path_is_the_single_cap_enforcement_point() {
        let triangle = [
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        ];
        assert_eq!(validate_stretch_path(&triangle), Ok(()));
        assert_eq!(
            validate_stretch_path(&triangle[..2]),
            Err(StretchAreaError::TooFewPoints { count: 2, min: 3 })
        );

        let mut over: Vec<DVec3> = (0..=MAX_STRETCH_POLYGON_POINTS)
            .map(|k| DVec3::new(k as f64, 0.0, 0.0))
            .collect();
        assert_eq!(
            validate_stretch_path(&over),
            Err(StretchAreaError::TooManyPoints {
                count: MAX_STRETCH_POLYGON_POINTS + 1,
                max: MAX_STRETCH_POLYGON_POINTS,
            })
        );
        // The constructor delegates to the same check, so a caller cannot
        // bypass the cap by building an area directly.
        assert_eq!(
            StretchArea::polygon_world(&over),
            Err(StretchAreaError::TooManyPoints {
                count: MAX_STRETCH_POLYGON_POINTS + 1,
                max: MAX_STRETCH_POLYGON_POINTS,
            })
        );
        over[1].x = f64::NAN;
        over.truncate(3);
        assert_eq!(
            validate_stretch_path(&over),
            Err(StretchAreaError::NonFinitePoint)
        );
    }

    #[test]
    fn randomized_contains_matches_brute_force_raycast() {
        // Concave L/star-like polygon cleanly tested across 500 deterministic samples.
        let poly_2d = [
            [0.0, 0.0],
            [12.0, 0.0],
            [12.0, 4.0],
            [4.0, 4.0],
            [4.0, 12.0],
            [0.0, 12.0],
        ];
        let poly_3d: Vec<DVec3> = poly_2d
            .iter()
            .map(|&[x, y]| DVec3::new(x, y, 0.0))
            .collect();
        let area = StretchArea::polygon_world(&poly_3d).unwrap();
        let compiled = CompiledStretchAreas::new(std::slice::from_ref(&area));

        let brute = |px: f64, py: f64| -> bool {
            for i in 0..poly_2d.len() {
                let a = poly_2d[i];
                let b = poly_2d[(i + 1) % poly_2d.len()];
                if point_on_segment_2d(px, py, a, b, 1e-9) {
                    return true;
                }
            }
            let mut inside = false;
            let mut j = poly_2d.len() - 1;
            for i in 0..poly_2d.len() {
                if (poly_2d[i][1] > py) != (poly_2d[j][1] > py) {
                    let x_int = (poly_2d[j][0] - poly_2d[i][0]) * (py - poly_2d[i][1])
                        / (poly_2d[j][1] - poly_2d[i][1])
                        + poly_2d[i][0];
                    if px < x_int {
                        inside = !inside;
                    }
                }
                j = i;
            }
            inside
        };

        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..500 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let ux = ((seed >> 32) as f64) / (u32::MAX as f64);
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let uy = ((seed >> 32) as f64) / (u32::MAX as f64);
            let x = ux * 16.0 - 2.0;
            let y = uy * 16.0 - 2.0;
            // Skip razor-thin boundary band where brute-force & scaled eps could differ.
            let near_edge = (0..poly_2d.len()).any(|i| {
                point_on_segment_2d(x, y, poly_2d[i], poly_2d[(i + 1) % poly_2d.len()], 1e-6)
            });
            if near_edge {
                continue;
            }
            assert_eq!(
                compiled.contains(DVec3::new(x, y, 0.0)),
                brute(x, y),
                "mismatch at ({x}, {y})"
            );
        }
    }
}
