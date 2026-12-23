//! The plan area and the volume in each class of the map.

use ocs_tin::analysis::clip_by_elevation;
use ocs_tin::Vector3;

use crate::modules::civil::cutfill::bands::Bands;
use crate::modules::civil::cutfill::surface::Difference;

/// The plan area and the volume in one class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassQuantity {
    /// Which class of the map this is.
    pub class: usize,
    /// The plan area of the class, in square drawing units.
    pub area: f64,
    /// The volume of the difference over the class, signed: negative where
    /// the ground is to be cut away, positive where it is to be filled in.
    pub volume: f64,
}

/// The totals of the map: everything, and the cut and fill parts of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    /// The plan area of the whole map, in square drawing units.
    pub area: f64,
    /// The plan area where the ground is to be cut away.
    pub cut_area: f64,
    /// The plan area where the ground is to be filled in.
    pub fill_area: f64,
    /// The volume to cut away, a positive number.
    pub cut_volume: f64,
    /// The volume to fill in, a positive number.
    pub fill_volume: f64,
    /// The plan area that lies exactly at zero: neither cut nor fill.
    pub zero_area: f64,
}

impl Totals {
    /// Fill minus cut.
    pub fn net(&self) -> f64 {
        self.fill_volume - self.cut_volume
    }
}

/// The quantities of every class of the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Quantities {
    /// The quantities of each class, in the order of the classes.
    pub classes: Vec<ClassQuantity>,
    /// The totals of the map.
    pub totals: Totals,
}

/// The plan area and the volume in each class of the map.
///
/// Every triangle of the difference is cut at the limits of the classes, so
/// the areas and the volumes are exact: the part of a triangle in a class is
/// cut at the class's own limits, not judged by the middle of the triangle.
///
/// The volumes are the volume of the difference over the class, signed: the
/// cut classes come out negative. The totals split the map at the zero, so
/// the ground within the tolerance counts as the little cut and the little
/// fill it is.
pub fn quantities(difference: &Difference, bands: &Bands) -> Quantities {
    let mut classes: Vec<ClassQuantity> = bands
        .classes()
        .iter()
        .enumerate()
        .map(|(class, _)| ClassQuantity { class, area: 0.0, volume: 0.0 })
        .collect();
    let mut totals = Totals::default();

    for t in difference.triangles() {
        // Two equal surfaces differ by rounding only.
        let t = t.map(|mut p| {
            if p.z.abs() < 1e-9 {
                p.z = 0.0;
            }
            p
        });
        let zmin = t.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let zmax = t.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        // A flat triangle on a limit lies in two classes by the clipping:
        // it counts in the one its value belongs to, once.
        let only = (zmin == zmax).then(|| bands.class_of(zmin));
        for (k, class) in bands.classes().iter().enumerate() {
            if only.is_some_and(|c| c != k) || zmax < class.lower || zmin > class.upper {
                continue;
            }
            // A triangle wholly inside the class needs no cutting.
            let poly = if zmin >= class.lower && zmax <= class.upper {
                t.to_vec()
            } else {
                clip_by_elevation(&t, class.lower, class.upper)
            };
            if poly.len() < 3 {
                continue;
            }
            let (area, volume) = area_and_volume(&poly);
            if area <= 0.0 {
                continue;
            }
            classes[k].area += area;
            classes[k].volume += volume;
        }
        totals.area += triangle_area(t);
        if zmin == 0.0 && zmax == 0.0 {
            totals.zero_area += triangle_area(t);
            continue;
        }
        // The totals, split at the zero.
        let cut = clip_by_elevation(&t, f64::NEG_INFINITY, 0.0);
        if cut.len() >= 3 {
            let (area, volume) = area_and_volume(&cut);
            totals.cut_area += area;
            totals.cut_volume -= volume;
        }
        let fill = clip_by_elevation(&t, 0.0, f64::INFINITY);
        if fill.len() >= 3 {
            let (area, volume) = area_and_volume(&fill);
            totals.fill_area += area;
            totals.fill_volume += volume;
        }
    }
    Quantities { classes, totals }
}

/// The plan area of a triangle, in square drawing units.
fn triangle_area(t: [Vector3; 3]) -> f64 {
    let (a, b, c) = (t[0], t[1], t[2]);
    ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0
}

/// The plan area and the volume of a cut piece of a triangle.
///
/// The difference is one plane over a triangle, so the volume of a piece of it
/// is its plan area times the mean of the difference at its corners. The piece
/// is cut into triangles from its first corner, and each of them is worked
/// out on its own.
fn area_and_volume(poly: &[Vector3]) -> (f64, f64) {
    if poly.len() < 3 {
        return (0.0, 0.0);
    }
    let mut area = 0.0;
    let mut volume = 0.0;
    for k in 1..poly.len() - 1 {
        let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
        let piece = ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0;
        area += piece;
        volume += piece * (a.z + b.z + c.z) / 3.0;
    }
    (area, volume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::cutfill::bands::Bands;
    use crate::modules::civil::cutfill::surface::Difference;
    use crate::modules::civil::cutfill::test_support::{flat_tin, grid_tin, pyramid_tin};

    const EAST: f64 = 500_000.0;
    const NORTH: f64 = 6_900_000.0;

    /// A tilted final surface over a flat initial one: the difference runs
    /// from -0.1 to +0.1, and the zero is on the line ten metres in.
    fn tilted() -> Difference {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = grid_tin(EAST, NORTH, 2, 2, 10.0, 10.0, |e, _| 100.0 + 0.01 * (e - EAST - 10.0));
        Difference::new(&initial, &final_surface, 1.0).unwrap()
    }

    #[test]
    fn a_tilted_plane_over_a_flat_one_gives_known_prisms() {
        let difference = tilted();
        let bands = Bands::new(&[], &[], 0.0).unwrap();
        let q = quantities(&difference, &bands);
        // The cut is a prism ten metres wide, ten deep and 0.1 high at its
        // deepest: 0.01 * 50 * 20.
        assert!((q.totals.cut_volume - 10.0).abs() < 1e-9, "cut {:?}", q.totals);
        assert!((q.totals.fill_volume - 10.0).abs() < 1e-9, "fill {:?}", q.totals);
        assert!((q.totals.area - 400.0).abs() < 1e-9, "area {:?}", q.totals);
        assert!((q.totals.net()).abs() < 1e-9);
        assert!((q.totals.cut_area - 200.0).abs() < 1e-9);
        assert!((q.totals.fill_area - 200.0).abs() < 1e-9);
    }

    #[test]
    fn the_classes_add_up_to_the_totals() {
        let difference = tilted();
        let bands = Bands::new(&[0.02, 0.05, 0.10], &[0.02, 0.05, 0.10], 0.01).unwrap();
        let q = quantities(&difference, &bands);
        let area: f64 = q.classes.iter().map(|c| c.area).sum();
        let volume: f64 = q.classes.iter().map(|c| c.volume).sum();
        assert!((area - q.totals.area).abs() < 1e-9, "area {area} {:?}", q.totals);
        assert!((volume - q.totals.net()).abs() < 1e-9, "volume {volume}");
        // Every class is on one side or the other, so the areas do too.
        let cut: f64 = q.classes.iter().filter(|c| bands.classes()[c.class].side == crate::modules::civil::cutfill::bands::Side::Cut).map(|c| c.area).sum();
        let fill: f64 = q.classes.iter().filter(|c| bands.classes()[c.class].side == crate::modules::civil::cutfill::bands::Side::Fill).map(|c| c.area).sum();
        let within: f64 = q.classes.iter().filter(|c| bands.classes()[c.class].side == crate::modules::civil::cutfill::bands::Side::Within).map(|c| c.area).sum();
        assert!((cut + fill + within - q.totals.area).abs() < 1e-9);
    }

    #[test]
    fn the_class_within_the_tolerance_has_the_area_it_should() {
        // The difference is 0.01 for every metre east of the zero, so the
        // tolerance of 0.01 covers two metres of the twenty.
        let difference = tilted();
        let bands = Bands::new(&[0.02, 0.05, 0.10], &[0.02, 0.05, 0.10], 0.01).unwrap();
        let q = quantities(&difference, &bands);
        let within = q.classes.iter().find(|c| bands.classes()[c.class].side == crate::modules::civil::cutfill::bands::Side::Within).unwrap();
        assert!((within.area - 40.0).abs() < 1e-9, "within {within:?}");
    }

    #[test]
    fn ground_exactly_at_zero_is_neither_cut_nor_fill_and_counts_once() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let difference = Difference::new(&initial, &initial, 1.0).unwrap();
        for tolerance in [0.0, 0.02] {
            let bands = Bands::new(&[0.1], &[0.1], tolerance).unwrap();
            let q = quantities(&difference, &bands);
            assert!((q.totals.zero_area - 400.0).abs() < 1e-9, "{:?}", q.totals);
            assert_eq!((q.totals.cut_area, q.totals.fill_area), (0.0, 0.0));
            let area: f64 = q.classes.iter().map(|c| c.area).sum();
            assert!((area - 400.0).abs() < 1e-9, "{area}");
        }
    }

    #[test]
    fn the_cut_and_fill_totals_agree_with_the_surface_engine() {
        let difference = tilted();
        let bands = Bands::new(&[0.02], &[0.03], 0.01).unwrap();
        let q = quantities(&difference, &bands);
        let report = ocs_tin::volume::volume_report(difference.triangles());
        assert!((q.totals.cut_volume - report.cut).abs() < 1e-9, "{:?} {report:?}", q.totals);
        assert!((q.totals.fill_volume - report.fill).abs() < 1e-9, "{:?} {report:?}", q.totals);
        assert!((q.totals.area - report.area).abs() < 1e-9);
        assert!((q.totals.cut_area - report.cut_area).abs() < 1e-9);
        assert!((q.totals.fill_area - report.fill_area).abs() < 1e-9);
    }

    #[test]
    fn two_flat_planes_give_a_known_volume() {
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.5);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let bands = Bands::new(&[], &[], 0.0).unwrap();
        let q = quantities(&difference, &bands);
        assert!((q.totals.cut_volume - 0.0).abs() < 1e-12);
        assert!((q.totals.fill_volume - 200.0).abs() < 1e-9, "{:?}", q.totals);
        assert!((q.totals.area - 400.0).abs() < 1e-9);
    }

    #[test]
    fn a_pyramid_gives_a_known_volume() {
        // A pyramid twenty metres across and three high: a third of the base
        // area times the height.
        let initial = flat_tin(EAST, NORTH, 2, 2, 10.0, 10.0, 100.0);
        let final_surface = pyramid_tin(EAST, NORTH, 20.0, 100.0, 3.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let bands = Bands::new(&[], &[], 0.0).unwrap();
        let q = quantities(&difference, &bands);
        assert!((q.totals.fill_volume - 400.0).abs() < 1e-9, "{:?}", q.totals);
        assert!((q.totals.area - 400.0).abs() < 1e-9);
    }

    #[test]
    fn a_milling_shift_moves_the_zero() {
        let difference = tilted();
        let bands = Bands::new(&[], &[], 0.0).unwrap();
        // Milling a fifth of a metre deeper takes everything that was within
        // a fifth of the zero to the cut side.
        let milled = quantities(&difference.shifted(0.2), &bands);
        assert!((milled.totals.fill_volume).abs() < 1e-9, "{:?}", milled.totals);
        assert!((milled.totals.cut_volume - 80.0).abs() < 1e-9, "{:?}", milled.totals);
        assert!((milled.totals.area - 400.0).abs() < 1e-9);
    }
    #[test]
    fn a_hole_in_the_ground_is_not_counted() {
        let mut initial = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 100.0);
        let final_surface = grid_tin(EAST, NORTH, 4, 4, 10.0, 10.0, |_, _| 110.0);
        // The middle cell of the ground is not there.
        for drawn in &mut initial.drawn[10..12] {
            *drawn = false;
        }
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let bands = Bands::new(&[], &[], 0.0).unwrap();
        let q = quantities(&difference, &bands);
        // Forty metres across with a ten metre hole in the middle.
        assert!((q.totals.area - (40.0 * 40.0 - 100.0)).abs() < 1e-9, "{:?}", q.totals);
        assert!((q.totals.fill_volume - 10.0 * (40.0 * 40.0 - 100.0)).abs() < 1e-6, "{:?}", q.totals);
    }

    #[test]
    fn a_class_with_no_ground_in_it_is_nought_and_not_an_error() {
        let difference = tilted();
        let bands = Bands::new(&[50.0], &[50.0], 0.01).unwrap();
        let q = quantities(&difference, &bands);
        let open = bands.classes().len() - 1;
        assert_eq!(q.classes[open].area, 0.0);
        assert_eq!(q.classes[open].volume, 0.0);
    }

    #[test]
    fn empty_ground_gives_nought() {
        let empty = Difference { tin: ocs_tin::Tin::default(), unit: 1.0 };
        let bands = Bands::new(&[], &[], 0.01).unwrap();
        let q = quantities(&empty, &bands);
        assert_eq!(q.totals.area, 0.0);
        assert_eq!(q.totals.cut_volume, 0.0);
        assert_eq!(q.totals.fill_volume, 0.0);
    }

    #[test]
    fn ground_that_is_not_a_number_does_not_panic() {
        let initial = grid_tin(EAST, NORTH, 1, 1, 10.0, 10.0, |e, _| if e > EAST { f64::NAN } else { 100.0 });
        let final_surface = grid_tin(EAST, NORTH, 1, 1, 10.0, 10.0, |_, _| 110.0);
        let difference = Difference::new(&initial, &final_surface, 1.0).unwrap();
        let bands = Bands::new(&[], &[], 0.01).unwrap();
        let q = quantities(&difference, &bands);
        // The numbers are not numbers, but nothing has gone wrong.
        assert!(q.totals.area.is_nan() || q.totals.area >= 0.0, "{:?}", q.totals);
    }

}
