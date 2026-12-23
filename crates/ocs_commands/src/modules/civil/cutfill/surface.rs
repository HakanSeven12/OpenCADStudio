//! The difference between two surfaces: what is to be cut away and what is to
//! be filled in, and where.

use ocs_tin::{overlay::volume_overlay, Tin, Vector3};

use crate::modules::civil::cutfill::error::Error;

/// The difference between an initial and a final surface.
///
/// Every vertex of the surface holds final minus initial, so a positive
/// difference is ground that has to be filled in and a negative one is ground
/// that has to be cut away.
#[derive(Debug)]
pub struct Difference {
    /// The surface of the differences, its drawn triangles where the two
    /// surfaces overlap.
    pub tin: Tin,
    /// Metres per drawing unit of the surfaces.
    pub unit: f64,
}

impl Difference {
    /// The difference between the initial surface and the final one.
    ///
    /// The two surfaces are cut along each other's edges, so on every part of
    /// the result the difference is one plane and its volume is exact.
    /// Refused when the two surfaces share no area.
    pub fn new(initial: &Tin, final_surface: &Tin, unit: f64) -> Result<Difference, Error> {
        if !(unit > 0.0 && unit.is_finite()) {
            return Err(Error::Settings("the unit must be a positive number of metres".into()));
        }
        let (vertices, triangles, hidden) =
            volume_overlay(&initial.drawn_triangles(), &final_surface.drawn_triangles(), unit, &[])?;
        Ok(Difference {
            tin: Tin { vertices, triangles, drawn: hidden.iter().map(|h| !h).collect() },
            unit,
        })
    }

    /// The difference with a milling shift taken off it.
    ///
    /// The shift is the target depth: the final surface is lowered by it, so
    /// the difference is reduced by it and the zero of the difference moves.
    /// The classes, the quantities and the contours all follow it.
    pub fn shifted(&self, shift: f64) -> Difference {
        let mut tin = self.tin.clone();
        for v in &mut tin.vertices {
            v.z -= shift;
        }
        Difference { tin, unit: self.unit }
    }

    /// The difference at plan points, to find out where the surface is.
    pub fn elevations(&self) -> ocs_tin::analysis::Elevations {
        self.tin.elevations()
    }

    /// The drawn triangles of the difference, the parts where the two
    /// surfaces overlap.
    pub fn triangles(&self) -> Vec<[Vector3; 3]> {
        self.tin.drawn_triangles()
    }

    /// The plan bounds of the difference, `(east_min, north_min, east_max,
    /// north_max)`; `None` when there is nothing to bound.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut any = false;
        for t in self.tin.triangles.iter().zip(&self.tin.drawn) {
            if !t.1 {
                continue;
            }
            any = true;
            for i in t.0 {
                let v = self.tin.vertices[*i];
                b[0] = b[0].min(v.x);
                b[1] = b[1].min(v.y);
                b[2] = b[2].max(v.x);
                b[3] = b[3].max(v.y);
            }
        }
        any.then_some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::test_support::{flat_tin, grid_tin};

    /// A square of ground at a real coordinate.
    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    #[test]
    fn two_flat_planes_differ_by_their_height() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 110.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        assert_eq!(difference.triangles().len(), 8);
        for t in difference.triangles() {
            for p in t {
                assert!((p.z - 10.0).abs() < 1e-12, "difference {p:?}");
            }
        }
        // The plan area of the square, in square metres.
        let area: f64 = difference.triangles().iter().map(|t| {
            ((t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[2].x - t[0].x) * (t[1].y - t[0].y)).abs() / 2.0
        }).sum();
        assert!((area - 400.0).abs() < 1e-9, "area {area}");
    }

    #[test]
    fn a_tilted_plane_over_a_flat_one_crosses_zero_on_a_known_line() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = grid_tin(EAST, NORTH, 2, 2, 10.0, 10.0, |e, _| 100.0 + 0.01 * (e - EAST));
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        for t in difference.triangles() {
            for p in t {
                assert!((p.z - 0.01 * (p.x - EAST)).abs() < 1e-12, "difference {p:?}");
            }
        }
        // The zero of the difference is on the first row of the grid.
        let zero: Vec<f64> = difference.triangles().iter().flat_map(|t| t.iter()).filter(|p| p.z.abs() < 1e-12).map(|p| p.x).collect();
        assert!(!zero.is_empty());
        for e in zero {
            assert!((e - EAST).abs() < 1e-9, "zero at {e}");
        }
    }

    #[test]
    fn surfaces_that_do_not_overlap_are_refused() {
        let initial = flat_tin(EAST, NORTH, 1, 1, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST + 1000.0, NORTH, 1, 1, 10.0, 10.0, 100.0);
        let error = Difference::new(&initial, &final_surface, 1.0).unwrap_err();
        assert_eq!(error, Error::Surface("the surfaces do not overlap".into()));
    }

    #[test]
    fn a_milling_shift_moves_the_zero() {
        let initial = flat_tin(EAST, NORTH, 1, 1, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 1, 1, 10.0, 10.0, 100.5);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let milled = difference.shifted(0.5);
        for t in milled.triangles() {
            for p in t {
                assert!(p.z.abs() < 1e-12, "difference {p:?}");
            }
        }
    }

    #[test]
    fn the_bounds_of_the_difference_are_the_bounds_of_the_ground() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 110.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let bounds = difference.bounds().unwrap();
        assert_eq!(bounds, [EAST, NORTH, EAST + 20.0, NORTH + 20.0]);
    }

    #[test]
    fn a_unit_that_is_not_a_number_is_refused() {
        let initial = flat_tin(EAST, NORTH, 1, 1, 10.0, 10.0, 100.0);
        let error = Difference::new(&initial, &initial, 0.0).unwrap_err();
        assert!(matches!(error, Error::Settings(_)), "{error:?}");
    }
}
