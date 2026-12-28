//! Section properties of a plane area: its centroid, second moments, principal
//! axes and extents, as an engineer reads them off a cross-section.
//!
//! Like [`area`](super::area), everything is an integral along the boundary
//! (Green's theorem), so the pieces of a loop are measured one by one and
//! summed, and what a hole encloses is taken out.

use super::area::NODES;
use super::bounds::analytic_curve_bounds;
use super::curve::Curve;
use super::transform::Transform;

/// A plane area measured in one frame. Two of them in the same frame add up to
/// a built-up section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub area: f64,
    pub centroid: [f64; 2],
    /// `∫y² dA`, `∫x² dA` about the centroid, along the frame's axes.
    pub central_moments: [f64; 2],
    /// `∫xy dA` about the centroid.
    pub central_product: f64,
    /// The smallest and largest corner of the box around the area.
    pub bounds: ([f64; 2], [f64; 2]),
}

/// One principal moment and the unit direction of its axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrincipalMoment {
    pub moment: f64,
    pub direction: [f64; 2],
}

impl Section {
    /// The area inside closed `loops`: outlines, and the holes in them. A loop
    /// may be wound either way, and its pieces may be drawn either way.
    ///
    /// `None` when they enclose nothing, when a loop does not close or crosses
    /// itself, so that no single area is meant, or when a curve is unbounded.
    pub fn of_loops(loops: &[Vec<Curve>]) -> Option<Self> {
        let first = loops.iter().flatten().next()?;
        if loops.iter().flatten().any(|c| matches!(c, Curve::Ray(_) | Curve::XLine(_))) {
            return None;
        }
        // About a point of the boundary, so survey coordinates lose no digits.
        let reference = first.point_at(0.0);
        let shift = Transform::translation([-reference[0], -reference[1]]);
        let local = loops
            .iter()
            .filter(|pieces| !pieces.is_empty())
            .map(|pieces| pieces.iter().map(|curve| curve.transformed(&shift)).collect())
            .collect::<Option<Vec<Vec<Curve>>>>()?;
        let bounds = extents(&local)?;
        let size = (bounds.1[0] - bounds.0[0]).max(bounds.1[1] - bounds.0[1]);
        let outlines = local
            .iter()
            .map(|pieces| Outline::of(pieces, 1e-6 * size))
            .collect::<Option<Vec<_>>>()?;
        let mut sum = [0.0; 6];
        for (index, outline) in outlines.iter().enumerate() {
            let around = outlines
                .iter()
                .enumerate()
                .filter(|(other, around)| *other != index && around.holds(outline))
                .count();
            // Inside one other loop it is a hole, inside two an island.
            let sign = if around % 2 == 0 { 1.0 } else { -1.0 };
            for (total, value) in sum.iter_mut().zip(outline.moments) {
                *total += sign * value;
            }
        }
        let [area, x, y, xx, yy, xy] = sum;
        if !(area > 0.0) || sum.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let (cx, cy) = (x / area, y / area);
        let back = |p: [f64; 2]| [p[0] + reference[0], p[1] + reference[1]];
        Some(Self {
            area,
            centroid: back([cx, cy]),
            central_moments: [(yy - area * cy * cy).max(0.0), (xx - area * cx * cx).max(0.0)],
            central_product: xy - area * cx * cy,
            bounds: (back(bounds.0), back(bounds.1)),
        })
    }

    /// This area and `other` as one section, bending together.
    pub fn joined(self, other: Self) -> Self {
        let area = self.area + other.area;
        let centroid = [0, 1].map(|k| {
            // Weighted from one centroid towards the other: no large products.
            self.centroid[k] + (other.centroid[k] - self.centroid[k]) * other.area / area
        });
        let about = |section: &Self| {
            let [dx, dy] = [0, 1].map(|k| section.centroid[k] - centroid[k]);
            [
                section.central_moments[0] + section.area * dy * dy,
                section.central_moments[1] + section.area * dx * dx,
                section.central_product + section.area * dx * dy,
            ]
        };
        let (a, b) = (about(&self), about(&other));
        Self {
            area,
            centroid,
            central_moments: [a[0] + b[0], a[1] + b[1]],
            central_product: a[2] + b[2],
            bounds: (
                [0, 1].map(|k| self.bounds.0[k].min(other.bounds.0[k])),
                [0, 1].map(|k| self.bounds.1[k].max(other.bounds.1[k])),
            ),
        }
    }

    /// The moments about the frame's X and Y axes.
    pub fn moments(&self) -> [f64; 2] {
        let [cx, cy] = self.centroid;
        [
            self.central_moments[0] + self.area * cy * cy,
            self.central_moments[1] + self.area * cx * cx,
        ]
    }

    /// The product of inertia about the frame's axes.
    pub fn product(&self) -> f64 {
        self.central_product + self.area * self.centroid[0] * self.centroid[1]
    }

    /// The radii of gyration about the frame's X and Y axes.
    pub fn radii_of_gyration(&self) -> [f64; 2] {
        self.moments().map(|moment| (moment / self.area).sqrt())
    }

    /// The elastic section moduli about the centroid's axes parallel to X and
    /// Y: the moment over the distance to the farthest fibre, so the smaller of
    /// the two sides.
    pub fn section_moduli(&self) -> [f64; 2] {
        let reach = |k: usize| {
            (self.bounds.1[k] - self.centroid[k]).max(self.centroid[k] - self.bounds.0[k])
        };
        [
            self.central_moments[0] / reach(1),
            self.central_moments[1] / reach(0),
        ]
    }

    /// The principal moments about the centroid, the larger one first. Equal
    /// ones keep the frame's axes.
    pub fn principal_moments(&self) -> [PrincipalMoment; 2] {
        let [ix, iy] = self.central_moments;
        let mean = 0.5 * (ix + iy);
        let half = 0.5 * (ix - iy);
        let radius = half.hypot(self.central_product);
        let angle = if radius <= 1e-10 * mean {
            0.0
        } else {
            0.5 * (-self.central_product).atan2(half)
        };
        let (sin, cos) = angle.sin_cos();
        [
            PrincipalMoment { moment: mean + radius, direction: [cos, sin] },
            PrincipalMoment { moment: (mean - radius).max(0.0), direction: [-sin, cos] },
        ]
    }
}

/// The box around `loops`; a spline's is that of a fine tessellation.
fn extents(loops: &[Vec<Curve>]) -> Option<([f64; 2], [f64; 2])> {
    let mut bounds: Option<([f64; 2], [f64; 2])> = None;
    for curve in loops.iter().flatten() {
        let (low, high) = match analytic_curve_bounds(std::slice::from_ref(curve)) {
            Some(tight) => tight,
            None => curve.tessellate(512.0).into_iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(low, high), p| {
                    ([0, 1].map(|k| low[k].min(p[k])), [0, 1].map(|k| high[k].max(p[k])))
                },
            ),
        };
        bounds = Some(match bounds {
            None => (low, high),
            Some((a, b)) => ([0, 1].map(|k| a[k].min(low[k])), [0, 1].map(|k| b[k].max(high[k]))),
        });
    }
    bounds.filter(|(low, high)| low.iter().chain(high).all(|value| value.is_finite()))
}

/// One closed loop: `[1, x, y, x², y², xy]` integrated over what it encloses,
/// and the polygon it is seen as when asking what lies inside it.
struct Outline {
    moments: [f64; 6],
    polygon: Vec<[f64; 2]>,
}

impl Outline {
    /// `None` when the pieces do not close within `tolerance`, or cross.
    fn of(pieces: &[Curve], tolerance: f64) -> Option<Self> {
        let distance = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        if let [curve] = pieces {
            // A curve that crosses itself covers another area than it winds.
            let (signed, covered) = (curve.chain_area(), curve.chord_closed_area()?);
            if (signed.abs() - covered.abs()).abs() > 1e-6 * covered.abs() {
                return None;
            }
        }
        let start_of = |curve: &Curve| curve.point_at(0.0);
        let end_of = |curve: &Curve| curve.point_at(1.0);
        let first = pieces.first()?;
        // The first piece runs towards the second.
        let mut at = start_of(first);
        if let Some(next) = pieces.get(1) {
            let reach = |p| distance(p, start_of(next)).min(distance(p, end_of(next)));
            if reach(start_of(first)) < reach(end_of(first)) {
                at = end_of(first);
            }
        }
        let begin = at;
        let mut moments = [0.0; 6];
        let mut polygon = Vec::new();
        for curve in pieces {
            let (start, end) = (start_of(curve), end_of(curve));
            let forward = distance(at, start) <= distance(at, end);
            let (from, to) = if forward { (start, end) } else { (end, start) };
            if distance(at, from) > tolerance {
                return None;
            }
            add_moments(curve, if forward { 1.0 } else { -1.0 }, &mut moments);
            let mut points = curve.tessellate(64.0);
            if !forward {
                points.reverse();
            }
            polygon.extend(points);
            at = to;
        }
        if distance(at, begin) > tolerance {
            return None;
        }
        if moments[0] < 0.0 {
            moments = moments.map(|value| -value);
        }
        Some(Self { moments, polygon })
    }

    /// Whether `inner` lies inside. Loops of one section do not cross, so most
    /// of a few points decides, whatever single point the two may share.
    fn holds(&self, inner: &Self) -> bool {
        let count = inner.polygon.len();
        let inside = [0, 1, 2]
            .iter()
            .filter(|k| {
                let k = **k * count / 3;
                let (a, b) = (inner.polygon[k], inner.polygon[(k + 1) % count]);
                self.surrounds([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])])
            })
            .count();
        inside >= 2
    }

    fn surrounds(&self, [x, y]: [f64; 2]) -> bool {
        let mut inside = false;
        let count = self.polygon.len();
        for k in 0..count {
            let ([x0, y0], [x1, y1]) = (self.polygon[k], self.polygon[(k + 1) % count]);
            if (y0 > y) != (y1 > y) && x < x0 + (y - y0) * (x1 - x0) / (y1 - y0) {
                inside = !inside;
            }
        }
        inside
    }
}

/// Adds `curve`'s share of a loop's moments, `sign` -1 for one run backwards.
fn add_moments(curve: &Curve, sign: f64, sum: &mut [f64; 6]) {
    if matches!(curve, Curve::Polyline(_)) {
        for (index, piece) in curve.segments().iter().enumerate() {
            let turned = if curve.segment_reversed(index) { -sign } else { sign };
            add_smooth(piece, turned, sum);
        }
        return;
    }
    add_smooth(curve, sign, sum);
}

fn add_smooth(curve: &Curve, sign: f64, sum: &mut [f64; 6]) {
    for panel in curve.panels().windows(2) {
        let half = 0.5 * (panel[1] - panel[0]);
        let middle = panel[0] + half;
        for (node, weight) in NODES {
            let t = middle + half * node;
            let ([x, y], [dx, dy]) = (curve.point_at(t), curve.tangent_at(t));
            let w = sign * weight * half;
            sum[0] += w * 0.5 * (x * dy - y * dx);
            sum[1] += w * 0.5 * x * x * dy;
            sum[2] -= w * 0.5 * y * y * dx;
            sum[3] += w * x * x * x * dy / 3.0;
            sum[4] -= w * y * y * y * dx / 3.0;
            sum[5] += w * 0.5 * x * x * y * dy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom2d::polyline::{Polyline, PolylineVertex};
    use crate::geom2d::{Arc, Circle, Line};
    use std::f64::consts::PI;

    fn ring(points: &[[f64; 2]]) -> Vec<Curve> {
        (0..points.len())
            .map(|k| {
                Curve::Line(Line {
                    start: points[k],
                    end: points[(k + 1) % points.len()],
                })
            })
            .collect()
    }

    fn rectangle(min: [f64; 2], max: [f64; 2]) -> Vec<Curve> {
        ring(&[min, [max[0], min[1]], max, [min[0], max[1]]])
    }

    fn reversed(points: &[[f64; 2]]) -> Vec<Curve> {
        ring(&points.iter().rev().copied().collect::<Vec<_>>())
    }

    #[track_caller]
    fn close(got: f64, want: f64) {
        assert!((got - want).abs() <= 1e-9 * want.abs().max(1.0), "{got} vs {want}");
    }

    #[test]
    fn a_rectangle_has_b_h_cubed_over_twelve() {
        let s = Section::of_loops(&[rectangle([0.0, 0.0], [3.0, 8.0])]).unwrap();
        close(s.area, 24.0);
        close(s.central_moments[0], 3.0 * 512.0 / 12.0);
        close(s.central_moments[1], 8.0 * 27.0 / 12.0);
        close(s.central_product, 0.0);
        // About the corner: b·h³/3, h·b³/3 and b²h²/4.
        close(s.moments()[0], 512.0);
        close(s.moments()[1], 72.0);
        close(s.product(), 144.0);
        // b·h²/6 and h·b²/6.
        close(s.section_moduli()[0], 32.0);
        close(s.section_moduli()[1], 12.0);
        close(s.radii_of_gyration()[0], (512.0_f64 / 24.0).sqrt());
        let [i, j] = s.principal_moments();
        close(i.moment, 128.0);
        close(j.moment, 18.0);
        close(i.direction[0].abs(), 1.0);
    }

    /// A tube: the inner circle is taken out whichever way it is wound, and a
    /// bar inside it counts again.
    #[test]
    fn a_hole_is_taken_out() {
        let outer = Curve::Circle(Circle { centre: [5.0, 7.0], radius: 2.0 });
        for bulge in [1.0, -1.0] {
            let hole = Curve::Polyline(Polyline {
                closed: true,
                vertices: [[4.0, 7.0], [6.0, 7.0]]
                    .map(|position| PolylineVertex { position, bulge })
                    .to_vec(),
            });
            let s = Section::of_loops(&[vec![outer.clone()], vec![hole.clone()]]).unwrap();
            close(s.area, 3.0 * PI);
            close(s.centroid[0], 5.0);
            close(s.centroid[1], 7.0);
            for moment in s.central_moments {
                close(moment, PI * (16.0 - 1.0) / 4.0);
            }
            // Equal in every direction: the axes stay the frame's.
            assert_eq!(s.principal_moments()[0].direction, [1.0, 0.0]);
            let bar = Curve::Circle(Circle { centre: [5.0, 7.0], radius: 0.5 });
            let s = Section::of_loops(&[vec![outer.clone()], vec![hole], vec![bar]]).unwrap();
            close(s.area, 3.25 * PI);
        }
    }

    /// An L 100×100×10: textbook values, and a principal axis at 45°.
    #[test]
    fn an_angle_section_has_its_principal_axis_at_45_degrees() {
        let l = [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 10.0],
            [10.0, 10.0],
            [10.0, 100.0],
            [0.0, 100.0],
        ];
        let s = Section::of_loops(&[ring(&l)]).unwrap();
        close(s.area, 1900.0);
        let c = (1000.0 * 50.0 + 900.0 * 5.0) / 1900.0;
        close(s.centroid[0], c);
        let ix = 100.0 * 1000.0 / 12.0 + 1000.0 * (c - 5.0) * (c - 5.0)
            + 10.0 * 729_000.0 / 12.0 + 900.0 * (55.0 - c) * (55.0 - c);
        close(s.central_moments[0], ix);
        close(s.section_moduli()[0], ix / (100.0 - c));
        let [i, j] = s.principal_moments();
        close(i.moment + j.moment, 2.0 * ix);
        assert!(i.moment > j.moment);
        // The strong axis of an L runs across its legs.
        close(i.direction[0].abs(), std::f64::consts::FRAC_1_SQRT_2);
        close(i.direction[0] * i.direction[1], 0.5);
        // The moment along the reported axis is the reported moment.
        for p in [i, j] {
            let [u, v] = p.direction;
            let along = s.central_moments[0] * u * u + s.central_moments[1] * v * v
                - 2.0 * s.central_product * u * v;
            close(along, p.moment);
        }
        // Wound the other way it is the same section.
        let back = Section::of_loops(&[reversed(&l)]).unwrap();
        close(back.central_moments[0], s.central_moments[0]);
        close(back.central_product, s.central_product);
    }

    #[test]
    fn survey_coordinates_keep_the_digits() {
        let (x, y) = (6_521_454.125, 7_596_871.125);
        let s = Section::of_loops(&[rectangle([x, y], [x + 0.25, y + 0.5])]).unwrap();
        assert!((s.central_moments[0] - 0.25 * 0.125 / 12.0).abs() < 1e-12);
        assert!(s.central_product.abs() < 1e-12);
    }

    #[test]
    fn joined_sections_are_one_section() {
        let whole = Section::of_loops(&[rectangle([1.0, 2.0], [4.0, 10.0])]).unwrap();
        let low = Section::of_loops(&[rectangle([1.0, 2.0], [4.0, 5.0])]).unwrap();
        let high = Section::of_loops(&[rectangle([1.0, 5.0], [4.0, 10.0])]).unwrap();
        let sum = low.joined(high);
        close(sum.area, whole.area);
        close(sum.centroid[1], whole.centroid[1]);
        close(sum.central_moments[0], whole.central_moments[0]);
        close(sum.central_moments[1], whole.central_moments[1]);
        close(sum.section_moduli()[0], whole.section_moduli()[0]);
    }

    /// A half disc whose arc is drawn against the chord: r⁴(π/8 − 8/9π).
    #[test]
    fn pieces_drawn_either_way_close_a_loop() {
        let arc = Curve::Arc(Arc { centre: [0.0, 0.0], radius: 2.0, start_angle: 0.0, end_angle: PI });
        for chord in [([-2.0, 0.0], [2.0, 0.0]), ([2.0, 0.0], [-2.0, 0.0])] {
            let chord = Curve::Line(Line { start: chord.0, end: chord.1 });
            let s = Section::of_loops(&[vec![arc.clone(), chord]]).unwrap();
            close(s.area, 2.0 * PI);
            close(s.centroid[1], 8.0 / (3.0 * PI));
            close(s.central_moments[0], 16.0 * (PI / 8.0 - 8.0 / (9.0 * PI)));
            close(s.central_moments[1], 2.0 * PI);
        }
        assert!(Section::of_loops(&[vec![arc]]).is_none(), "an open arc");
    }

    /// A figure eight covers no single area with one sign.
    #[test]
    fn a_crossing_outline_has_no_section() {
        let eight = Curve::Polyline(Polyline {
            closed: true,
            vertices: [[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 4.0]]
                .map(|position| PolylineVertex { position, bulge: 0.0 })
                .to_vec(),
        });
        assert!(Section::of_loops(&[vec![eight]]).is_none());
        assert!(Section::of_loops(&[]).is_none());
    }
}
