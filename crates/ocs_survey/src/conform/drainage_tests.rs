//! The drainage report at survey coordinates (E 500,000 / N 6,000,000),
//! with answers worked by hand.

use super::*;
use crate::conform::drainage_pits;
use crate::conform::string::Vertex;
use crate::conform::{csv, text};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn line(name: &str, points: &[(f64, f64, f64)]) -> Pipe {
    let vertices: Vec<Vertex> = points.iter().map(|&(x, y, z)| Vertex { east: E + x, north: N + y, level: z, bulge: 0.0 }).collect();
    Pipe { name: name.into(), line: DesignString::new(&vertices, false).unwrap() }
}

/// Pipe A runs east from (0, 0) invert 10.000 to (20, 0) invert 9.800:
/// 1.00 % falling. Pipe B runs north from the pit at (20, 0), invert
/// 9.780, to (20, 10), invert 9.680: 1.00 % falling.
fn pipes() -> Vec<Pipe> {
    vec![line("A", &[(0.0, 0.0, 10.0), (20.0, 0.0, 9.8)]), line("B", &[(20.0, 0.0, 9.78), (20.0, 10.0, 9.68)])]
}

fn shot(id: &str, x: f64, y: f64, level: Option<f64>) -> Shot {
    Shot { id: id.into(), east: E + x, north: N + y, level }
}

fn shots() -> Vec<Shot> {
    vec![
        // A at 2: design 9.980; 30 mm left (north of an eastward pipe);
        // 5 mm high. The first shot on A: no grade.
        shot("1", 2.0, 0.03, Some(9.985)),
        // A at 2.5: design 9.975; 50 mm right, on the limit; level on.
        // 0.5 m from 1: no grade (a repeat shot).
        shot("2", 2.5, -0.05, Some(9.975)),
        // A at 6: design 9.940; 60 mm left: OFF LINE; 10 mm low, on the
        // limit. Grade from 1 over 4 m: (9.985 - 9.930) / 4 = 1.375 %,
        // 0.375 % over the design's 1.00 %: inside 0.5 %.
        shot("3", 6.0, 0.06, Some(9.93)),
        // A at 10: design 9.900; 20 mm low. Grade from 3: 0.05 / 4 =
        // 1.25 %: OK.
        shot("4", 10.0, 0.0, Some(9.88)),
        // A at 14: design 9.860; 20 mm high. Grade from 4: 0.00 %, 1.00
        // flatter than design: FLAT.
        shot("5", 14.0, 0.0, Some(9.88)),
        // A at 18: design 9.820; 80 mm high. Grade from 5: -0.02 / 4 =
        // -0.50 %, rising: BACK FALL.
        shot("6", 18.0, 0.0, Some(9.9)),
        // 0.5 m before A's start, 0.2 north: 0.539 m away: PAST START.
        shot("7", -0.5, 0.2, Some(10.0)),
        // B at 5: design 9.730; 40 mm right (east of a northward pipe).
        // B's first: no grade.
        shot("9", 20.04, 5.0, Some(9.73)),
        // B at 7: design 9.710; 30 mm low. Grade from 9 over 2 m: 0.05 /
        // 2 = 2.50 %, 1.50 steeper: STEEP.
        shot("12", 20.0, 7.0, Some(9.68)),
        // 0.8 m past B's end: PAST END.
        shot("8", 20.0, 10.8, Some(9.6)),
        // 3 m from A, 10 m from B: matched to no pipe.
        shot("10", 10.0, 3.0, Some(9.9)),
    ]
}

fn row<'a>(c: &'a Checked, id: &str) -> &'a Row {
    c.rows.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no row {id}"))
}

fn close(a: Option<f64>, b: f64) {
    let a = a.expect("a value");
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

#[test]
fn shots_go_to_the_nearest_pipe_in_order_along_it() {
    let c = check(&shots(), &pipes(), &Settings::default());
    let order: Vec<(usize, &str)> = c.rows.iter().map(|r| (r.pipe, r.id.as_str())).collect();
    assert_eq!(
        order,
        vec![(0, "7"), (0, "1"), (0, "2"), (0, "3"), (0, "4"), (0, "5"), (0, "6"), (1, "9"), (1, "12"), (1, "8")]
    );
    assert_eq!(c.unmatched, 1);
}

#[test]
fn offsets_and_levels_in_on_and_out() {
    let c = check(&shots(), &pipes(), &Settings::default());
    let r = row(&c, "1");
    close(r.offset_mm, -30.0);
    close(r.design, 9.98);
    close(r.diff_mm, 5.0);
    assert_eq!(r.result(), "OK");
    let r = row(&c, "2");
    close(r.offset_mm, 50.0);
    assert_eq!(r.plan, Some(Verdict::Within));
    close(r.diff_mm, 0.0);
    assert_eq!(r.grade, None);
    assert_eq!(r.result(), "OK");
    let r = row(&c, "3");
    close(r.offset_mm, -60.0);
    close(r.diff_mm, -10.0);
    assert_eq!(r.result(), "OFF LINE");
    assert_eq!(row(&c, "4").result(), "LOW");
    let r = row(&c, "9");
    close(r.offset_mm, 40.0);
    close(r.diff_mm, 0.0);
    assert_eq!(r.result(), "OK");
}

#[test]
fn grades_over_at_least_a_metre() {
    let c = check(&shots(), &pipes(), &Settings::default());
    assert_eq!(row(&c, "1").grade, None);
    // 2 is 0.5 m from 1: skipped, 3 is graded from 1.
    let g = row(&c, "3").grade.clone().unwrap();
    assert_eq!(g.from, "1");
    close(Some(g.run), 4.0);
    close(Some(g.measured), 1.375);
    close(Some(g.design), 1.0);
    assert_eq!(g.verdict, Verdict::Within);
    let g = row(&c, "4").grade.clone().unwrap();
    assert_eq!(g.from, "3");
    close(Some(g.measured), 1.25);
    let r = row(&c, "5");
    close(r.grade.as_ref().map(|g| g.measured), 0.0);
    assert_eq!(r.result(), "HIGH FLAT");
    let r = row(&c, "6");
    close(r.grade.as_ref().map(|g| g.measured), -0.5);
    assert_eq!(r.result(), "HIGH BACK FALL");
    // B starts again: 9 has none, 12 is graded from 9.
    assert_eq!(row(&c, "9").grade, None);
    let r = row(&c, "12");
    let g = r.grade.as_ref().unwrap();
    assert_eq!(g.from, "9");
    close(Some(g.measured), 2.5);
    assert_eq!(r.result(), "LOW STEEP");
}

#[test]
fn a_grade_on_the_limit_is_inside() {
    // 1.50 % on a 1.00 % pipe: 0.50 over, on the limit.
    let shots = vec![shot("a", 2.0, 0.0, Some(9.98)), shot("b", 4.0, 0.0, Some(9.95))];
    let c = check(&shots, &pipes()[..1], &Settings::default());
    let g = c.rows[1].grade.as_ref().unwrap();
    close(Some(g.measured), 1.5);
    assert_eq!(g.verdict, Verdict::Within);
    // 1.51 %: steep.
    let shots = vec![shot("a", 2.0, 0.0, Some(9.985)), shot("b", 4.0, 0.0, Some(9.9548))];
    let c = check(&shots, &pipes()[..1], &Settings::default());
    assert_eq!(c.rows[1].result(), "STEEP");
}

#[test]
fn past_both_ends() {
    let c = check(&shots(), &pipes(), &Settings::default());
    let r = row(&c, "7");
    assert_eq!(r.place, Place::PastStart);
    assert_eq!((r.offset_mm, r.diff_mm, &r.grade), (None, None, &None));
    assert_eq!(r.result(), "PAST START");
    let r = row(&c, "8");
    assert_eq!(r.place, Place::PastEnd);
    assert_eq!(r.result(), "PAST END");
}

#[test]
fn a_shot_at_the_pit_between_two_pipes_goes_to_the_first() {
    // On A's end and B's start (both square to it): the first pipe given.
    let c = check(&[shot("p", 20.0, 0.0, Some(9.8))], &pipes(), &Settings::default());
    assert_eq!((c.rows[0].pipe, c.rows[0].place), (0, Place::On));
    // Just past A's end, 0.3 m up B: B, square to it.
    let c = check(&[shot("q", 20.0, 0.3, Some(9.777))], &pipes(), &Settings::default());
    assert_eq!((c.rows[0].pipe, c.rows[0].place), (1, Place::On));
    close(c.rows[0].diff_mm, 0.0);
}

#[test]
fn shots_above_the_invert() {
    // Shots on top of a pipe 0.3 m above the invert.
    let settings = Settings { height: 0.3, ..Settings::default() };
    let c = check(&[shot("t", 10.0, 0.0, Some(10.205))], &pipes(), &settings);
    close(c.rows[0].design, 10.2);
    close(c.rows[0].diff_mm, 5.0);
}

#[test]
fn the_report_names_pipes_and_counts() {
    let pipes = pipes();
    let settings = Settings::default();
    let c = check(&shots(), &pipes, &settings);
    let header = Header {
        date: "2026-12-13".into(),
        drawing: "drain.dwg".into(),
        pipes: "Layer DRAIN, 2 pipes".into(),
        points: "Pipe shots".into(),
        unit: "m".into(),
        reported_by: Some("  ".into()),
    };
    let r = report(&c, &pipes, &header, &settings, 3);
    let t = text(&r);
    assert!(t.contains(".. pipe A: 20.000 m long; design grade +1.00 % .."), "{t}");
    assert!(t.contains(".. pipe B: 10.000 m long; design grade +1.00 % .."), "{t}");
    assert!(t.contains("Pipe shots (10 shots listed)"), "{t}");
    assert!(t.contains("1 shot(s) past the start and 1 past the end of their pipe"), "{t}");
    assert!(t.contains("1 shot(s) further than 1.000 m from every pipe: left out."), "{t}");
    assert!(!t.contains("Reported by"), "{t}");
    assert!(t.contains("0.50 % either side of the design grade"), "{t}");
    // Offsets: -30, 50, -60, 0, 0, 0, 40, 0: one out (60 left).
    let stats = r.statistics[0].1.as_ref().unwrap();
    assert_eq!((stats.count, stats.above, stats.within, stats.below), (8, 0, 7, 1));
    // Grades: 3, 4, 5, 6, 12: +0.375, +0.25, -1.00, -1.50, +1.50.
    let stats = r.statistics[2].1.as_ref().unwrap();
    assert_eq!((stats.count, stats.above, stats.within, stats.below), (5, 1, 2, 2));
    assert!(t.contains("  Too steep               1\n"), "{t}");
    let row3 = t.lines().find(|l| l.starts_with("A     3 ")).unwrap_or_else(|| panic!("{t}"));
    assert!(row3.contains("-60.0") && row3.contains("+1.00") && row3.ends_with("OFF LINE"), "{row3}");
    let csv = csv(&r);
    assert!(csv.starts_with("Pipe,Point,Chainage,Easting,Northing,Offset (mm),Measured,Design,Diff (mm),Grade %,Design %,Result\r\n"));
    assert!(csv.contains("\r\nB,12,7.000,500020.000,6000007.000,0.0,9.680,9.710,-30.0,+2.50,+1.00,LOW STEEP\r\n"), "{csv}");
}

fn pit(id: &str, x: f64, y: f64, z: f64) -> Shot {
    shot(id, x, y, Some(z))
}

#[test]
fn pits_paired_and_unpaired() {
    let design = vec![pit("P1", 0.0, 0.0, 11.0), pit("P2", 20.0, 0.0, 10.8), pit("P3", 20.0, 10.0, 10.7)];
    let built = vec![
        // Nearest P1: 30 east, 40 north: 50 mm, on the limit; 5 mm high.
        pit("201", 0.03, 0.04, 11.005),
        // Far from everything: no design pit.
        pit("206", 40.0, 0.0, 10.0),
        // Nearest P2: 60 east, 10 south: 60.8 mm, off; 15 mm low.
        pit("205", 20.06, -0.01, 10.785),
    ];
    let rows = drainage_pits::check(&design, &built, &drainage_pits::Settings::default());
    let ids: Vec<(Option<&str>, Option<&str>)> =
        rows.iter().map(|r| (r.design.as_ref().map(|d| d.id.as_str()), r.built.as_ref().map(|b| b.id.as_str()))).collect();
    assert_eq!(ids, vec![(Some("P1"), Some("201")), (Some("P2"), Some("205")), (Some("P3"), None), (None, Some("206"))]);
    close(rows[0].de_mm, 30.0);
    close(rows[0].dn_mm, 40.0);
    close(rows[0].distance_mm, 50.0);
    close(rows[0].dz_mm, 5.0);
    assert_eq!(rows[0].result(), "OK");
    close(rows[1].distance_mm, 3700f64.sqrt());
    close(rows[1].dz_mm, -15.0);
    assert_eq!(rows[1].result(), "OFF LOW");
    assert_eq!(rows[2].result(), "NO SHOT");
    assert_eq!(rows[3].result(), "NO DESIGN");

    let r = drainage_pits::report(&rows, "Design pits", "Pit shots", "m", &drainage_pits::Settings::default(), 3);
    let t = text(&r);
    assert!(t.contains("1 design pit(s) with no shot and 1 shot(s) with no design pit."), "{t}");
    let line = t.lines().find(|l| l.starts_with("P2 ")).unwrap();
    assert!(line.contains("+60.0") && line.contains("-10.0") && line.contains("60.8") && line.ends_with("OFF LOW"), "{line}");
}

#[test]
fn a_pit_shot_is_paired_once_and_closest_first() {
    // Two design pits 0.8 apart; one shot 0.3 from the second, 0.5 from
    // the first: it goes to the second.
    let design = vec![pit("D1", 0.0, 0.0, 10.0), pit("D2", 0.8, 0.0, 10.0)];
    let built = vec![pit("x", 0.5, 0.0, 10.0)];
    assert_eq!(drainage_pits::pair(&design, &built, 1.0), vec![(1, 0)]);
    // Further than the search distance: unpaired.
    assert_eq!(drainage_pits::pair(&design, &built, 0.2), Vec::<(usize, usize)>::new());
}

/// A curved pipe (one half-circle arc of radius 5 about (10, 0), from
/// (5, 0) to (15, 0)) and a shot exactly at its centre: no panic; the
/// shot is 5 m from the arc, so outside a 1 m search; with a 3 m search
/// and a straight pipe starting 2 m away, it goes to the straight.
#[test]
fn a_shot_at_the_centre_of_a_curved_pipe() {
    let arc = Vertex { east: E + 5.0, north: N, level: 10.0, bulge: 1.0 };
    let end = Vertex { east: E + 15.0, north: N, level: 9.9, bulge: 0.0 };
    let curved = Pipe { name: "C".into(), line: DesignString::new(&[arc, end], false).unwrap() };
    let c = check(&[shot("c", 10.0, 0.0, Some(9.9))], std::slice::from_ref(&curved), &Settings::default());
    assert_eq!((c.rows.len(), c.unmatched), (0, 1));
    let straight = line("S", &[(10.0, 2.0, 9.0), (20.0, 2.0, 8.9)]);
    let wide = Settings { search: 3.0, ..Settings::default() };
    let c = check(&[shot("c", 10.0, 0.0, Some(9.0))], &[curved, straight], &wide);
    assert_eq!((c.rows.len(), c.rows[0].pipe), (1, 1));
}
