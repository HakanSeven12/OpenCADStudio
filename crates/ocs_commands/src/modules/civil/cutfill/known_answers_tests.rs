//! The answers worked out by hand, and the numbers the review checked.
//!
//! Everything here is made up: the ground is a square at a real coordinate,
//! and the road is a circle.

use crate::modules::civil::cutfill::alignment::{Alignment, RoadPoint};
use crate::modules::civil::cutfill::bands::Bands;
use crate::modules::civil::cutfill::contours::contours;
use crate::modules::civil::cutfill::count::count_road;
use crate::modules::civil::cutfill::label_text::{LengthUnit, TextSettings};
use crate::modules::civil::cutfill::labels::{labels_road, Label, Offsets, RoadSettings};
use crate::modules::civil::cutfill::quantities::quantities;
use crate::modules::civil::cutfill::surface::Difference;
use crate::modules::civil::cutfill::table::{table, LabelKind};
use ocs_tin::{Tin, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A square of ground, nx by ny cells of w metres across, the height at
/// each point from the function given.
fn grid(nx: usize, ny: usize, w: f64, f: impl Fn(f64, f64) -> f64) -> Tin {
    let mut v = vec![];
    let mut t = vec![];
    for j in 0..=ny {
        for i in 0..=nx {
            let (x, y) = (w * i as f64 / nx as f64, w * j as f64 / ny as f64);
            v.push(Vector3::new(E + x, N + y, f(x, y)));
        }
    }
    let a = |i: usize, j: usize| j * (nx + 1) + i;
    for j in 0..ny {
        for i in 0..nx {
            t.push([a(i, j), a(i + 1, j), a(i + 1, j + 1)]);
            t.push([a(i, j), a(i + 1, j + 1), a(i, j + 1)]);
        }
    }
    let n = t.len();
    Tin { vertices: v, triangles: t, drawn: vec![true; n] }
}

/// The ground the roads run over: it reaches west and south of the point as
/// well.
fn ground() -> Difference {
    let mut initial = grid(20, 20, 400.0, |_, _| 100.0);
    let mut final_surface = grid(20, 20, 400.0, |_, _| 110.0);
    for v in &mut initial.vertices {
        v.x -= 200.0;
        v.y -= 200.0;
    }
    for v in &mut final_surface.vertices {
        v.x -= 200.0;
        v.y -= 200.0;
    }
    Difference::new(&initial, &final_surface, 1.0).unwrap()
}

/// A circle the road runs along: it starts at E, N heading north.
struct Arc {
    r: f64,
    left: bool,
}

impl Alignment for Arc {
    fn start(&self) -> f64 {
        0.0
    }

    fn end(&self) -> f64 {
        100.0
    }

    fn at(&self, c: f64) -> Option<RoadPoint> {
        if !(0.0..=100.0).contains(&c) {
            return None;
        }
        let a = c / self.r;
        let s = if self.left { -1.0 } else { 1.0 };
        Some(RoadPoint {
            east: E + s * self.r * (1.0 - a.cos()),
            north: N + self.r * a.sin(),
            direction: [s * a.sin(), a.cos()],
        })
    }
}

/// A straight road running east from E, N.
struct Straight {
    length: f64,
    north: f64,
}

impl Alignment for Straight {
    fn start(&self) -> f64 {
        0.0
    }

    fn end(&self) -> f64 {
        self.length
    }

    fn at(&self, chainage: f64) -> Option<RoadPoint> {
        if !(0.0..=self.length).contains(&chainage) {
            return None;
        }
        Some(RoadPoint { east: E + chainage, north: N + self.north, direction: [1.0, 0.0] })
    }
}

/// The plan area of a ring of points.
fn area_of(points: &[Vector3]) -> f64 {
    let mut twice = 0.0;
    for k in 0..points.len() {
        let a = points[k];
        let b = points[(k + 1) % points.len()];
        twice += a.x * b.y - b.x * a.y;
    }
    twice.abs() / 2.0
}

/// The difference the classes are worked out on: a centimetre a metre, from
/// -0.1 on the west side to +0.1 on the east side, over a square twenty
/// metres across.
fn difference() -> Difference {
    Difference::new(
        &grid(3, 7, 20.0, |x, y| 50.0 + 0.03 * x - 0.02 * y),
        &grid(5, 4, 20.0, |x, y| 49.9 + 0.04 * x - 0.02 * y),
        1.0,
    )
    .unwrap()
}

#[test]
fn the_classes_are_the_ones_worked_out_by_hand() {
    let d = difference();
    let b = Bands::new(&[0.02, 0.05], &[0.02, 0.05], 0.01).unwrap();
    let q = quantities(&d, &b);
    // The class, its area and its volume: the area of a band is the width
    // of the band times the depth of the ground, and the volume is the area
    // times the middle of the band.
    let expected = [
        (100.0, -7.5),
        (60.0, -2.1),
        (20.0, -0.3),
        (40.0, 0.0),
        (20.0, 0.3),
        (60.0, 2.1),
        (100.0, 7.5),
    ];
    assert_eq!(q.classes.len(), expected.len());
    for (class, (area, volume)) in q.classes.iter().zip(expected) {
        assert!((class.area - area).abs() < 1e-6, "{class:?}");
        assert!((class.volume - volume).abs() < 1e-6, "{class:?}");
    }
    // The totals: a prism ten metres wide and ten deep either side of the
    // zero.
    assert!((q.totals.area - 400.0).abs() < 1e-6, "{:?}", q.totals);
    assert!((q.totals.cut_volume - 10.0).abs() < 1e-6, "{:?}", q.totals);
    assert!((q.totals.fill_volume - 10.0).abs() < 1e-6, "{:?}", q.totals);
}

#[test]
fn the_zero_line_is_ten_metres_in_and_moves_with_the_milling() {
    let d = difference();
    let c = contours(&d, &[0.0]);
    assert_eq!(c.lines.len(), 1, "{:?}", c.lines);
    for p in &c.lines[0].points {
        assert!((p.x - (E + 10.0)).abs() < 1e-9, "{p:?}");
    }
    // Milling five centimetres takes the zero to where the difference is
    // five centimetres: fifteen metres in.
    let c = contours(&d.shifted(0.05), &[0.0]);
    assert_eq!(c.lines.len(), 1, "{:?}", c.lines);
    for p in &c.lines[0].points {
        assert!((p.x - (E + 15.0)).abs() < 1e-9, "{p:?}");
    }
}

#[test]
fn the_outline_of_a_flat_area_is_one_ring() {
    // A square of thirty-two triangles, all of them at the difference.
    let d = Difference::new(&grid(4, 4, 20.0, |_, _| 50.0), &grid(4, 4, 20.0, |_, _| 50.0), 1.0).unwrap();
    let c = contours(&d, &[0.0]);
    assert!(c.lines.is_empty(), "{:?}", c.lines);
    assert_eq!(c.flats.len(), 1);
    assert_eq!(c.flats[0].areas.len(), 1);
    assert!(c.flats[0].areas[0].holes.is_empty());
    assert!((area_of(&c.flats[0].areas[0].outer) - 400.0).abs() < 1e-9);
}

#[test]
fn two_separate_flat_areas_give_two_outlines() {
    let mut initial = grid(4, 4, 20.0, |_, _| 50.0);
    // The second column of cells is missing: two separate pieces of ground.
    for j in 0..4 {
        for k in 0..2 {
            initial.drawn[2 * (j * 4 + 1) + k] = false;
        }
    }
    let d = Difference::new(&initial, &grid(4, 4, 20.0, |_, _| 50.0), 1.0).unwrap();
    let c = contours(&d, &[0.0]);
    assert_eq!(c.flats.len(), 1);
    assert_eq!(c.flats[0].areas.len(), 2);
    let mut areas: Vec<f64> = c.flats[0].areas.iter().map(|a| area_of(&a.outer)).collect();
    areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // A strip five metres wide and one ten metres wide.
    assert!((areas[0] - 100.0).abs() < 1e-9, "{areas:?}");
    assert!((areas[1] - 200.0).abs() < 1e-9, "{areas:?}");
}

#[test]
fn the_offsets_past_the_centre_of_a_curve_are_left_out() {
    for left in [true, false] {
        let s = RoadSettings {
            chainage_spacing: 25.0,
            chainage_start: 0.0,
            chainage_end: 100.0,
            offsets: Offsets::List(vec![-12.0, -3.5, 0.0, 3.5, 12.0]),
            boundary: None,
        };
        let l = labels_road(&ground(), &Arc { r: 10.0, left }, &s).unwrap();
        // Five chainages, and at each of them the offset past the centre is
        // left out.
        assert_eq!(l.crossed_over, 5, "left {left}");
        assert_eq!(l.labels.len(), 20, "left {left}");
        let past_the_centre = if left { -12.0 } else { 12.0 };
        for label in &l.labels {
            assert_ne!(label.offset.unwrap(), past_the_centre, "{label:?}");
        }
        // The offset to the left is to the west of the line, which runs
        // north at the start.
        let a = l.labels.iter().find(|l| l.offset == Some(-3.5)).expect("there is one");
        assert!((a.east - (E - 3.5)).abs() < 1e-9, "{a:?}");
    }
}

#[test]
fn the_last_offset_and_chainage_are_not_lost() {
    for (sp, w, last) in [
        (0.1, 0.3, 0.3),
        (0.1, 0.7, 0.7),
        (1.2, 7.2, 7.2),
        (3.5, 7.0, 7.0),
        (0.7, 2.1, 2.1),
        (0.2, 0.6, 0.6),
    ] {
        let s = RoadSettings {
            chainage_spacing: 50.0,
            chainage_start: 0.0,
            chainage_end: 0.0,
            offsets: Offsets::Even { spacing: sp, width: w },
            boundary: None,
        };
        let l = labels_road(&ground(), &Arc { r: 1000.0, left: true }, &s).unwrap();
        assert_eq!(l.labels.last().unwrap().offset, Some(last), "every {sp} to {w}");
    }
    // Every tenth of a metre to three tenths: four places, not three.
    let s = RoadSettings {
        chainage_spacing: 0.1,
        chainage_start: 0.0,
        chainage_end: 0.3,
        offsets: Offsets::List(vec![0.0]),
        boundary: None,
    };
    let l = labels_road(&ground(), &Arc { r: 1000.0, left: true }, &s).unwrap();
    let chainages: Vec<f64> = l.labels.iter().map(|l| l.chainage.unwrap()).collect();
    assert_eq!(chainages, vec![0.0, 0.1, 0.2, 0.3]);
}

#[test]
fn a_silly_offset_spacing_is_an_error_and_not_a_crash() {
    let s = RoadSettings {
        chainage_spacing: 50.0,
        chainage_start: 0.0,
        chainage_end: 100.0,
        offsets: Offsets::Even { spacing: 1e-15, width: 1000.0 },
        boundary: None,
    };
    let error = count_road(&ground(), &Arc { r: 1000.0, left: true }, &s).unwrap_err();
    assert!(matches!(error, crate::modules::civil::cutfill::Error::Settings(_)), "{error:?}");
}

#[test]
fn the_labels_of_a_road_are_only_where_the_ground_is() {
    // The ground is twenty metres across, and the road runs off it.
    let d = Difference::new(&grid(4, 4, 20.0, |_, _| 100.0), &grid(4, 4, 20.0, |_, _| 110.0), 1.0).unwrap();
    let s = RoadSettings {
        chainage_spacing: 7.5,
        chainage_start: 0.0,
        chainage_end: 30.0,
        offsets: Offsets::List(vec![0.0]),
        boundary: None,
    };
    let road = Straight { length: 30.0, north: 2.5 };
    let l = labels_road(&d, &road, &s).unwrap();
    // The labels past the ground are left out.
    let chainages: Vec<f64> = l.labels.iter().map(|l| l.chainage.unwrap()).collect();
    assert_eq!(chainages, vec![0.0, 7.5, 15.0]);
}

#[test]
fn the_table_says_which_unit_each_column_is_in() {
    let initial = grid(4, 4, 20.0, |_, _| 100.0);
    let final_surface = grid(4, 4, 20.0, |_, _| 100.5);
    let settings = TextSettings {
        metres_per_unit: 1.0,
        unit: LengthUnit::Millimetres,
        decimals: 1,
        plus: true,
        level_decimals: 2,
    };
    let labels = vec![Label {
        chainage: Some(10.0),
        offset: Some(0.0),
        east: E + 5.0,
        north: N,
        direction: None,
        rotation_deg: 0.0,
    }];
    let csv = table(&labels, LabelKind::Road, &initial, &final_surface, 0.0, &settings);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Chainage,Offset,Initial (m),Final (m),Difference (mm)");
    // The levels are in metres and have no plus sign; the difference is in
    // millimetres and has one.
    assert!(lines[1].contains("100.00"), "{}", lines[1]);
    assert!(lines[1].contains("100.50"), "{}", lines[1]);
    assert!(lines[1].contains("+500.0"), "{}", lines[1]);
}
