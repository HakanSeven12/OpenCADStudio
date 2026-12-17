// Ported from acadrust (MPL-2.0), classes/civil/tin_tie.rs; this file stays under MPL-2.0.
//! A batter from a point down or up to a target surface: where it daylights.
//!
//! The batter runs out from a 3D start point along one plan direction. If
//! the start is above the surface it is in fill and goes down at the fill
//! grade; below the surface it is in cut and goes up at the cut grade. The
//! daylight point is the first place where the batter meets the surface.
//!
//! The surface is taken along the ray with the exact line cut of
//! `tin_cut.rs`, so the section has a point at every triangle edge and is
//! straight between them: the batter meets each straight piece at most once
//! and the crossing is found in closed form, with no stepping.

use crate::cut::{SectionPoint, TriangleCut};
use crate::Error;
use crate::{Vector2, Vector3};

/// How far apart the batter and the surface may be and still meet: 1 µm.
const TOUCH: f64 = 1e-6;

/// The batter's grades (rise or fall per unit of plan distance, both
/// positive: 1 in 4 is 0.25) and how far out in plan it is followed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Batter {
    pub cut_grade: f64,
    pub fill_grade: f64,
    pub max_distance: f64,
}

/// Which way the batter goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatterSide {
    /// The start is below the surface: the batter goes up.
    Cut,
    /// The start is above the surface: the batter goes down.
    Fill,
    /// The start is on the surface (within 1 µm): it is its own daylight.
    OnSurface,
}

/// Where the batter meets the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Daylight {
    /// The daylight point; its elevation is the batter's there.
    pub position: Vector3,
    /// The plan distance from the start.
    pub distance: f64,
    pub side: BatterSide,
}

/// What a batter finds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BatterOutcome {
    Daylight(Daylight),
    /// The ray does not reach the surface within the maximum distance.
    OffSurface,
    /// The batter has not met the surface by the maximum distance or by
    /// the surface's edge, whichever comes first (`checked` is how far,
    /// in plan, the surface was there to check against).
    NotReached {
        side: BatterSide,
        checked: f64,
    },
    /// The batter crosses the ground where the surface is not there: in a
    /// hole, or before the ray reaches the surface. It passes from above to
    /// below (or below to above) somewhere between the plan distances
    /// `from` and `to`.
    InGap {
        side: BatterSide,
        from: f64,
        to: f64,
    },
}

impl BatterOutcome {
    /// The daylight point, when the batter found one.
    pub fn daylight(&self) -> Option<&Daylight> {
        match self {
            BatterOutcome::Daylight(d) => Some(d),
            _ => None,
        }
    }
}

/// The batter from `start` along the plan `direction` to the surface
/// `target`. The side (cut or fill) is decided by the surface below the
/// start, or, when the start is off the surface, by the surface where the
/// ray first reaches it. Refused: a direction with no length, a grade or
/// maximum distance that is not a positive number, or a start that is not
/// a number.
pub fn batter_daylight(
    target: &TriangleCut,
    start: Vector3,
    direction: Vector2,
    batter: &Batter,
) -> Result<BatterOutcome, Error> {
    let length = direction.x.hypot(direction.y);
    if !(length > 0.0 && length.is_finite()) {
        return Err(refused("the batter has no direction"));
    }
    let positive = |v: f64| v > 0.0 && v.is_finite();
    if !(positive(batter.cut_grade) && positive(batter.fill_grade) && positive(batter.max_distance))
    {
        return Err(refused(
            "a batter grade or its maximum distance is not a positive number",
        ));
    }
    if !(start.x.is_finite() && start.y.is_finite() && start.z.is_finite()) {
        return Err(refused("the batter's start is not a number"));
    }
    let (ux, uy) = (direction.x / length, direction.y / length);
    let from = Vector2::new(start.x, start.y);
    let to = Vector2::new(
        start.x + ux * batter.max_distance,
        start.y + uy * batter.max_distance,
    );
    let runs = target.cut(&[from, to])?;
    Ok(first_crossing(&runs, start.z, batter))
}


fn refused(message: &str) -> Error {
    crate::invalid(message)
}

/// The first place along the section `runs` where the batter from
/// elevation `z0` at chainage 0 meets the ground.
fn first_crossing(runs: &[Vec<SectionPoint>], z0: f64, batter: &Batter) -> BatterOutcome {
    let Some(first) = runs.first().and_then(|r| r.first()) else {
        return BatterOutcome::OffSurface;
    };
    let side = if (z0 - first.position.z).abs() <= TOUCH {
        if first.chainage <= 0.0 {
            return BatterOutcome::Daylight(Daylight {
                position: Vector3::new(first.position.x, first.position.y, z0),
                distance: 0.0,
                side: BatterSide::OnSurface,
            });
        }
        // Level with the ground where the ray first reaches it, from off
        // the surface: the batter has crossed it before.
        return BatterOutcome::InGap {
            side: BatterSide::OnSurface,
            from: 0.0,
            to: first.chainage,
        };
    } else if z0 > first.position.z {
        BatterSide::Fill
    } else {
        BatterSide::Cut
    };
    // The batter's elevation, and how far it still is from the ground on
    // the side it started (positive: not reached yet).
    let batter_z = |c: f64| match side {
        BatterSide::Fill => z0 - batter.fill_grade * c,
        _ => z0 + batter.cut_grade * c,
    };
    let ahead = |p: &SectionPoint| {
        let d = batter_z(p.chainage) - p.position.z;
        if side == BatterSide::Fill {
            d
        } else {
            -d
        }
    };
    let daylight = |p: &SectionPoint| {
        BatterOutcome::Daylight(Daylight {
            position: Vector3::new(p.position.x, p.position.y, batter_z(p.chainage)),
            distance: p.chainage,
            side,
        })
    };
    // Where the surface was last seen, and the batter's lead there.
    let mut last = 0.0;
    for run in runs {
        let mut previous: Option<(&SectionPoint, f64)> = None;
        for p in run {
            let e = ahead(p);
            match previous {
                None if e < -TOUCH => {
                    return BatterOutcome::InGap {
                        side,
                        from: last,
                        to: p.chainage,
                    }
                }
                None if e <= TOUCH => return daylight(p),
                Some((q, f)) if e <= TOUCH => {
                    // `f` > TOUCH: the batter meets this straight piece once.
                    let t = f / (f - e);
                    let c = q.chainage + t * (p.chainage - q.chainage);
                    let x = q.position.x + t * (p.position.x - q.position.x);
                    let y = q.position.y + t * (p.position.y - q.position.y);
                    return BatterOutcome::Daylight(Daylight {
                        position: Vector3::new(x, y, batter_z(c)),
                        distance: c,
                        side,
                    });
                }
                _ => {}
            }
            previous = Some((p, e));
        }
        if let Some(end) = run.last() {
            last = end.chainage;
        }
    }
    BatterOutcome::NotReached {
        side,
        checked: last,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Survey coordinates.
    const E: f64 = 500_000.0;
    const N: f64 = 6_000_000.0;

    /// A square of `size` m centred on (E, N), at `z(x, y)` with x and y
    /// measured from (E, N), in 10 m squares split along a diagonal;
    /// `hole(column, row)` leaves a square hidden.
    fn ground(
        size: f64,
        z: impl Fn(f64, f64) -> f64,
        hole: impl Fn(usize, usize) -> bool,
    ) -> TriangleCut {
        let n = (size / 10.0) as usize;
        let h = size / 2.0;
        let mut vertices = Vec::new();
        for r in 0..=n {
            for c in 0..=n {
                let (x, y) = (10.0 * c as f64 - h, 10.0 * r as f64 - h);
                vertices.push(Vector3::new(E + x, N + y, z(x, y)));
            }
        }
        let at = |c: usize, r: usize| r * (n + 1) + c;
        let (mut triangles, mut drawn) = (Vec::new(), Vec::new());
        for r in 0..n {
            for c in 0..n {
                triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
                triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
                drawn.extend([!hole(c, r); 2]);
            }
        }
        TriangleCut::new(vertices, triangles, &drawn).unwrap()
    }

    fn start(x: f64, y: f64, z: f64) -> Vector3 {
        Vector3::new(E + x, N + y, z)
    }

    /// 1 in 2 in cut, 1 in 4 in fill, out to 100 m.
    const BATTER: Batter = Batter {
        cut_grade: 0.5,
        fill_grade: 0.25,
        max_distance: 100.0,
    };

    fn daylight(o: BatterOutcome) -> Daylight {
        *o.daylight().unwrap_or_else(|| panic!("no daylight: {o:?}"))
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn flat_ground_in_fill() {
        let g = ground(200.0, |_, _| 10.0, |_, _| false);
        // 2 m above level ground at 1 in 4: daylight 8 m out, eastwards.
        let d = daylight(
            batter_daylight(&g, start(3.0, 4.0, 12.0), Vector2::new(1.0, 0.0), &BATTER).unwrap(),
        );
        assert_eq!(d.side, BatterSide::Fill);
        assert!(
            near(d.distance, 8.0)
                && near(d.position.x, E + 11.0)
                && near(d.position.y, N + 4.0)
                && near(d.position.z, 10.0),
            "{d:?}"
        );
    }

    #[test]
    fn flat_ground_in_cut() {
        let g = ground(200.0, |_, _| 10.0, |_, _| false);
        // 3 m below at 1 in 2, north-west (direction not of unit length).
        let d = daylight(
            batter_daylight(&g, start(0.0, 0.0, 7.0), Vector2::new(-3.0, 3.0), &BATTER).unwrap(),
        );
        assert_eq!(d.side, BatterSide::Cut);
        let s = 6.0 / 2f64.sqrt();
        assert!(
            near(d.distance, 6.0)
                && near(d.position.x, E - s)
                && near(d.position.y, N + s)
                && near(d.position.z, 10.0),
            "{d:?}"
        );
    }

    #[test]
    fn a_sloping_plane_daylights_where_the_formula_says() {
        // Ground rising east at 1 in 20 and north at 1 in 50; a batter run
        // north-east meets a ground grade m = (0.05 + 0.02) / √2 along it.
        let z = |x: f64, y: f64| 20.0 + 0.05 * x + 0.02 * y;
        let g = ground(200.0, z, |_, _| false);
        let m = 0.07 / 2f64.sqrt();
        let (x0, y0) = (-7.0, 3.0);
        let g0 = z(x0, y0);
        // Fill, 4 m up: z0 - f c = g0 + m c.
        let d = daylight(
            batter_daylight(&g, start(x0, y0, g0 + 4.0), Vector2::new(1.0, 1.0), &BATTER).unwrap(),
        );
        assert_eq!(d.side, BatterSide::Fill);
        let c = 4.0 / (BATTER.fill_grade + m);
        assert!(near(d.distance, c), "{} vs {c}", d.distance);
        let (x, y) = (x0 + c / 2f64.sqrt(), y0 + c / 2f64.sqrt());
        assert!(
            near(d.position.x, E + x) && near(d.position.y, N + y) && near(d.position.z, z(x, y)),
            "{d:?}"
        );
        // Cut, 2.5 m down: z0 + k c = g0 + m c, the ground rising slower.
        let d = daylight(
            batter_daylight(&g, start(x0, y0, g0 - 2.5), Vector2::new(1.0, 1.0), &BATTER).unwrap(),
        );
        assert_eq!(d.side, BatterSide::Cut);
        let c = 2.5 / (BATTER.cut_grade - m);
        assert!(
            near(d.distance, c)
                && near(d.position.z, z(x0 + c / 2f64.sqrt(), y0 + c / 2f64.sqrt())),
            "{d:?} vs {c}"
        );
    }

    #[test]
    fn a_ray_that_misses_the_surface() {
        let g = ground(100.0, |_, _| 10.0, |_, _| false);
        // From east of the surface, pointing further east.
        let o =
            batter_daylight(&g, start(80.0, 0.0, 12.0), Vector2::new(1.0, 0.0), &BATTER).unwrap();
        assert_eq!(o, BatterOutcome::OffSurface);
    }

    #[test]
    fn the_maximum_distance_cuts_the_batter_off() {
        let g = ground(200.0, |_, _| 10.0, |_, _| false);
        // 2 m of fill needs 8 m: 5 m is not far enough.
        let short = Batter {
            max_distance: 5.0,
            ..BATTER
        };
        let o =
            batter_daylight(&g, start(0.0, 0.0, 12.0), Vector2::new(0.0, -1.0), &short).unwrap();
        assert!(
            matches!(o, BatterOutcome::NotReached { side: BatterSide::Fill, checked } if near(checked, 5.0)),
            "{o:?}"
        );
        // And a batter that runs off the surface's edge first.
        let o =
            batter_daylight(&g, start(95.0, 0.0, 12.0), Vector2::new(1.0, 0.0), &BATTER).unwrap();
        assert!(
            matches!(o, BatterOutcome::NotReached { side: BatterSide::Fill, checked } if near(checked, 5.0)),
            "{o:?}"
        );
    }

    #[test]
    fn a_start_exactly_on_the_surface_is_its_own_daylight() {
        let z = |x: f64, y: f64| 15.0 + 0.03 * x - 0.01 * y;
        let g = ground(200.0, z, |_, _| false);
        let d = daylight(
            batter_daylight(
                &g,
                start(12.5, -7.5, z(12.5, -7.5)),
                Vector2::new(0.0, 1.0),
                &BATTER,
            )
            .unwrap(),
        );
        assert_eq!(d.side, BatterSide::OnSurface);
        assert!(
            near(d.distance, 0.0)
                && near(d.position.x, E + 12.5)
                && near(d.position.z, z(12.5, -7.5)),
            "{d:?}"
        );
    }

    #[test]
    fn a_start_off_the_surface_takes_its_side_where_the_ray_meets_it() {
        let g = ground(100.0, |_, _| 10.0, |_, _| false);
        // 10 m west of the surface's edge, 5 m up: fill, 20 m out.
        let d = daylight(
            batter_daylight(&g, start(-60.0, 0.0, 15.0), Vector2::new(1.0, 0.0), &BATTER).unwrap(),
        );
        assert_eq!(d.side, BatterSide::Fill);
        assert!(
            near(d.distance, 20.0) && near(d.position.x, E - 40.0),
            "{d:?}"
        );
        // Only 1 m up: the batter is down to the ground 4 m out, before the
        // surface starts at 10 m.
        let o =
            batter_daylight(&g, start(-60.0, 0.0, 11.0), Vector2::new(1.0, 0.0), &BATTER).unwrap();
        assert!(
            matches!(o, BatterOutcome::InGap { side: BatterSide::Fill, from, to } if near(from, 0.0) && near(to, 10.0)),
            "{o:?}"
        );
    }

    #[test]
    fn a_hole_in_the_section() {
        // Level ground with the square x 10..20, y 0..10 hidden.
        let g = ground(200.0, |_, _| 10.0, |c, r| c == 11 && r == 10);
        // 3 m of fill needs 12 m, which falls in the hole: the batter passes
        // the ground there, unseen.
        let o =
            batter_daylight(&g, start(0.0, 5.0, 13.0), Vector2::new(1.0, 0.0), &BATTER).unwrap();
        assert!(
            matches!(o, BatterOutcome::InGap { side: BatterSide::Fill, from, to } if near(from, 10.0) && near(to, 20.0)),
            "{o:?}"
        );
        // 6 m of fill needs 24 m, past the hole: found on the far side.
        let d = daylight(
            batter_daylight(&g, start(0.0, 5.0, 16.0), Vector2::new(1.0, 0.0), &BATTER).unwrap(),
        );
        assert!(
            near(d.distance, 24.0) && near(d.position.x, E + 24.0),
            "{d:?}"
        );
    }

    #[test]
    fn bad_batters_are_refused() {
        let g = ground(100.0, |_, _| 10.0, |_, _| false);
        let s = start(0.0, 0.0, 12.0);
        let east = Vector2::new(1.0, 0.0);
        let refused = |s: Vector3, d: Vector2, b: Batter| {
            matches!(batter_daylight(&g, s, d, &b), Err(Error(_)))
        };
        assert!(refused(s, Vector2::new(0.0, 0.0), BATTER));
        assert!(refused(
            s,
            east,
            Batter {
                fill_grade: 0.0,
                ..BATTER
            }
        ));
        assert!(refused(
            s,
            east,
            Batter {
                max_distance: f64::NAN,
                ..BATTER
            }
        ));
        assert!(refused(start(0.0, 0.0, f64::NAN), east, BATTER));
    }
}
