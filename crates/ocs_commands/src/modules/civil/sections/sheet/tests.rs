//! Section sheets against answers worked out another way: levels read off
//! the surfaces' own triangles, crossfalls by hand, page numbers counted.

use ocs_tin::Tin;

use super::cell::build;
use super::fan::fan;
use super::layout::layout;
use super::table::{columns, corners, crossfall, slopes};
use super::*;
use crate::modules::civil::sections::section::{cut, Point, Section};
use crate::modules::civil::sections::test_support::{grid, holed, surface, Straight, E0, N0};

fn style(name: &str, colour: i16) -> Style {
    Style { name: name.into(), colour, drawn: true, row: true, ..Style::default() }
}

fn spec() -> Spec {
    Spec {
        paper: [420.0, 297.0],
        margin: 10.0,
        title_height: 20.0,
        scale: 250.0,
        exaggeration: 2.0,
        columns: 2,
        centre: 100.0,
        interval: Some(5.0),
        merge: 0.0,
        decimals: 3,
        slope_decimals: 1,
        text: 2.0,
        datum_step: 1.0,
        steep: 20.0,
        styles: vec![style("Ground", 3), Style { corners: true, ..style("Design", 1) }],
        pair: Some(("Ground".into(), "Design".into())),
        crossfall: Some("Design".into()),
        first: 1,
        total: None,
        note: String::new(),
        strings: None,
    }
}

/// A road 14 wide falling 3% each way from 10.000, with 1:3 batters, on a
/// grid whose nodes fall on its corners: each triangle is flat, so the
/// surface is exactly this.
fn design_level(_e: f64, n: f64) -> f64 {
    let y = (n - N0).abs();
    if y <= 7.0 { 10.0 - 0.03 * y } else { 10.0 - 0.21 - (y - 7.0) / 3.0 }
}

fn ground_level(e: f64, n: f64) -> f64 {
    8.0 + 0.4 * ((e - E0) / 7.0).sin() + 0.06 * (n - N0) + 0.2 * ((n - N0) / 3.0).cos()
}

fn surfaces() -> (Tin, Tin) {
    let ground = grid(E0 - 10.0, E0 + 110.0, 5.0, N0 - 25.0, N0 + 25.0, 1.0, ground_level);
    let design = grid(E0 - 10.0, E0 + 110.0, 10.0, N0 - 20.0, N0 + 20.0, 0.5, design_level);
    (ground, design)
}

fn section_at(chainage: f64, ground: &Tin, design: &Tin) -> Section {
    cut(&Straight(100.0), chainage, 20.0, 20.0, &[surface("Ground", ground), surface("Design", design)]).expect("a section")
}

/// The level of `tin` at (e, n) from its own triangles: the plane of the
/// drawn triangle the point is in, worked out without the section cutter.
fn tin_level(tin: &Tin, e: f64, n: f64) -> Option<f64> {
    for (t, drawn) in tin.triangles.iter().zip(&tin.drawn) {
        if !drawn {
            continue;
        }
        let [a, b, c] = t.map(|i| tin.vertices[i]);
        let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let l1 = ((b.y - c.y) * (e - c.x) + (c.x - b.x) * (n - c.y)) / d;
        let l2 = ((c.y - a.y) * (e - c.x) + (a.x - c.x) * (n - c.y)) / d;
        let l3 = 1.0 - l1 - l2;
        if l1 >= -1e-9 && l2 >= -1e-9 && l3 >= -1e-9 {
            return Some(l1 * a.z + l2 * b.z + l3 * c.z);
        }
    }
    None
}

#[test]
fn texts_too_close_move_apart_in_order_and_others_stay() {
    let f = fan(&[0.0, 10.0, 20.0], 2.0, -50.0, 50.0);
    assert_eq!(f.at, vec![0.0, 10.0, 20.0]);
    assert!(f.fits);
    // Two at 5.0 and 5.5 with 2 between: centred on where they wanted to be.
    let f = fan(&[0.0, 5.0, 5.5, 20.0], 2.0, -50.0, 50.0);
    assert!((f.at[1] - 4.25).abs() < 1e-12 && (f.at[2] - 6.25).abs() < 1e-12, "{:?}", f.at);
    assert_eq!((f.at[0], f.at[3]), (0.0, 20.0));
    // A crowd at the edge stays inside and in order, each 2 from the next.
    let f = fan(&[9.5, 9.8, 10.0], 2.0, -10.0, 10.0);
    assert!(f.fits);
    assert!((f.at[2] - 10.0).abs() < 1e-12 && (f.at[1] - 8.0).abs() < 1e-12 && (f.at[0] - 6.0).abs() < 1e-12, "{:?}", f.at);
    // A moved group that reaches the next one takes it in.
    let f = fan(&[0.0, 0.1, 0.2, 3.0], 2.0, -50.0, 50.0);
    assert!(f.at.windows(2).all(|w| w[1] - w[0] >= 2.0 - 1e-12), "{:?}", f.at);
    // More texts than room: spread evenly and said.
    let f = fan(&[0.0, 0.0, 0.0, 0.0], 2.0, 0.0, 3.0);
    assert!(!f.fits);
    assert_eq!(f.at, vec![0.0, 1.0, 2.0, 3.0]);
}

#[test]
fn crossfalls_read_away_from_the_centre_line() {
    let s = spec();
    let p = |offset, level| Point { offset, level };
    // Falling 3% to the right, and to the left.
    assert_eq!(crossfall(p(0.0, 10.0), p(7.0, 9.79), &s).as_deref(), Some("-3.0%"));
    assert_eq!(crossfall(p(-7.0, 9.79), p(0.0, 10.0), &s).as_deref(), Some("-3.0%"));
    // Rising to the left is positive.
    assert_eq!(crossfall(p(-7.0, 10.21), p(0.0, 10.0), &s).as_deref(), Some("3.0%"));
    // Steeper than 20%: 1 up or down in 3 across.
    assert_eq!(crossfall(p(7.0, 9.79), p(10.0, 8.79), &s).as_deref(), Some("1:3.0"));
    // Exactly 20% stays a percentage.
    assert_eq!(crossfall(p(0.0, 0.0), p(5.0, 1.0), &s).as_deref(), Some("20.0%"));
    assert_eq!(crossfall(p(1.0, 0.0), p(1.0, 1.0), &s), None);
}

#[test]
fn points_on_a_straight_run_are_not_corners() {
    let p = |offset, level| Point { offset, level };
    // 1:3 up to -7, then 3% up to the centre line, then 3% down.
    let run = [p(-10.0, 8.79), p(-8.5, 9.29), p(-7.0, 9.79), p(-3.0, 9.91), p(0.0, 10.0), p(2.0, 9.94)];
    let c = corners(&run);
    let offsets: Vec<f64> = c.iter().map(|q| q.offset).collect();
    assert_eq!(offsets, vec![-10.0, -7.0, 0.0, 2.0]);
}

#[test]
fn table_levels_match_the_surfaces_read_another_way() {
    let (ground, design) = surfaces();
    let s = spec();
    for chainage in [0.0, 23.5, 61.25, 100.0] {
        let section = section_at(chainage, &ground, &design);
        let cols = columns(&section, &s);
        assert!(cols.len() >= 9, "{} columns", cols.len());
        for c in &cols {
            // Straight east: left is north.
            let (e, n) = (E0 + chainage, N0 - c.offset);
            let g = tin_level(&ground, e, n);
            let d = tin_level(&design, e, n);
            let close = |a: Option<f64>, b: Option<f64>| match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                (None, None) => true,
                _ => false,
            };
            assert!(close(c.levels[0], g), "ground at ch {chainage} offset {}: {:?} {:?}", c.offset, c.levels[0], g);
            assert!(close(c.levels[1], d), "design at ch {chainage} offset {}: {:?} {:?}", c.offset, c.levels[1], d);
            assert!(close(c.difference, d.zip(g).map(|(d, g)| d - g)));
        }
        // The design's own corners are columns, the interval's too.
        for want in [-20.0, -15.0, -7.0, 0.0, 7.0, 15.0, 20.0] {
            assert!(cols.iter().any(|c| (c.offset - want).abs() < 1e-6), "no column at {want} at ch {chainage}");
        }
        // Design levels by hand.
        let at = |o: f64| cols.iter().find(|c| (c.offset - o).abs() < 1e-6).and_then(|c| c.levels[1]).expect("a level");
        assert!((at(0.0) - 10.0).abs() < 1e-9 && (at(7.0) - 9.79).abs() < 1e-9 && (at(-15.0) - (9.79 - 8.0 / 3.0)).abs() < 1e-9);
    }
}

#[test]
fn crossfalls_of_the_design_are_its_segments() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let texts: Vec<String> = slopes(&section, &spec()).into_iter().map(|s| s.text).collect();
    assert_eq!(texts, vec!["1:3.0", "-3.0%", "-3.0%", "1:3.0"]);
}

#[test]
fn a_gap_in_a_surface_stays_a_gap() {
    let (ground, design) = surfaces();
    // A hole in the ground 3 to 8 m left of the centre line.
    let ground = holed(ground, |_, n| n > N0 + 3.0 && n < N0 + 8.0);
    let section = section_at(40.0, &ground, &design);
    let s = spec();
    let cell = build(&section, 40.0, &s);
    let ground_paths = cell.paths.iter().filter(|p| p.kind == Kind::Surface && p.colour == Some(3)).count();
    assert_eq!(ground_paths, 2);
    let cols = columns(&section, &s);
    let gap = cols.iter().find(|c| (c.offset + 5.0).abs() < 1e-9).expect("a column at -5");
    assert_eq!(gap.levels[0], None);
    assert_eq!(gap.difference, None);
    assert!(gap.levels[1].is_some());
}

#[test]
fn a_cell_has_its_table_drops_datum_and_chainage() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let s = spec();
    let cell = build(&section, 1040.0, &s);
    assert!(cell.labels.iter().any(|l| l.text == "CH 1040.000"));
    // The datum is the lowest level shown, rounded down to a metre.
    let low = section.lines.iter().flat_map(|l| l.pieces.iter().flatten()).map(|p| p.level).fold(f64::INFINITY, f64::min);
    assert_eq!(cell.datum, low.floor());
    assert!(cell.labels.iter().any(|l| l.text == format!("DATUM {:.3}", low.floor())));
    let cols = columns(&section, &s);
    assert_eq!(cell.paths.iter().filter(|p| p.kind == Kind::Drop).count(), cols.len());
    // Levels are upright, in their surface's colour.
    let upright = cell.labels.iter().filter(|l| (l.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert!(upright.clone().filter(|l| l.colour == Some(1)).count() == cols.len());
    // No two upright texts in a row touch.
    let mut xs: Vec<(i64, f64)> = upright.map(|l| ((l.at[1] * 1000.0).round() as i64, l.at[0])).collect();
    xs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    assert!(xs.windows(2).all(|w| w[0].0 != w[1].0 || w[1].1 - w[0].1 >= s.text - 1e-9));
    assert!(cell.notes.is_empty(), "{:?}", cell.notes);
}

fn cells(n: usize) -> Vec<cell::Cell> {
    let (ground, design) = surfaces();
    let s = spec();
    (0..n).map(|k| build(&section_at(k as f64 * 10.0, &ground, &design), k as f64 * 10.0, &s)).collect()
}

#[test]
fn sheets_are_numbered_and_numbered_again_when_the_set_grows() {
    let s = spec();
    let few = layout(&cells(5), &s, "Made-up road", "25/12/2026", true).expect("sheets");
    let per_sheet = few.sheets[0].chainages.len();
    assert!(per_sheet >= 2, "{per_sheet} sections on a sheet");
    let n = few.sheets.len();
    for (k, sheet) in few.sheets.iter().enumerate() {
        assert_eq!((sheet.number, sheet.total), (k + 1, n));
        assert!(sheet.labels.iter().any(|l| l.text == format!("SHEET {} OF {}", k + 1, n)));
    }
    // Every section is on exactly one sheet, in order.
    let all: Vec<f64> = few.sheets.iter().flat_map(|s| s.chainages.clone()).collect();
    assert_eq!(all, vec![0.0, 10.0, 20.0, 30.0, 40.0]);
    // Rebuilt with more sections: more sheets, and every one says so.
    let more = layout(&cells(11), &s, "Made-up road", "25/12/2026", true).expect("sheets");
    let m = more.sheets.len();
    assert!(m > n);
    assert!(more.sheets.iter().all(|sheet| sheet.total == m && sheet.labels.iter().any(|l| l.text.ends_with(&format!("OF {m}")))));
    // Part of a bigger set: the first number and the total typed.
    let part = layout(&cells(5), &Spec { first: 5, total: Some(30), ..spec() }, "Made-up road", "25/12/2026", false).expect("sheets");
    assert_eq!(part.sheets[0].fields.iter().find(|f| f.0 == "SHEET").map(|f| f.1.as_str()), Some("5"));
    assert_eq!(part.sheets[0].fields.iter().find(|f| f.0 == "SHEETS").map(|f| f.1.as_str()), Some("30"));
    // Without our own title block no box and no sheet text is drawn.
    assert!(part.sheets.iter().all(|s| !s.paths.iter().any(|p| p.kind == Kind::Title)));
    // Everything is inside the border.
    for sheet in &more.sheets {
        for p in sheet.paths.iter().flat_map(|p| p.points.iter()) {
            assert!(p[0] >= 10.0 - 1e-9 && p[0] <= 410.0 + 1e-9 && p[1] >= 10.0 - 1e-9 && p[1] <= 287.0 + 1e-9, "{p:?}");
        }
    }
    // The range of chainages of each sheet.
    assert_eq!(few.sheets[0].fields.iter().find(|f| f.0 == "CHAINAGE").map(|f| f.1.clone()), Some(format!("CH 0.000 TO {:.3}", few.sheets[0].to)));
}

#[test]
fn what_does_not_fit_is_said() {
    let narrow = Spec { centre: 30.0, ..spec() };
    let e = layout(&cells(1), &narrow, "T", "D", true).unwrap_err();
    assert!(e.contains("chainage 0.000") && e.contains("mm left of its centre line"), "{e}");
    let short = Spec { paper: [420.0, 80.0], ..spec() };
    let e = layout(&cells(1), &short, "T", "D", true).unwrap_err();
    assert!(e.contains("high") || e.contains("no room"), "{e}");
    assert!(layout(&[], &spec(), "T", "D", true).is_err());
    assert!(Spec { scale: 0.0, ..spec() }.check().unwrap_err().contains("SCALE"));
    assert!(Spec { interval: None, styles: vec![style("Ground", 3), style("Design", 1)], ..spec() }.check().is_err());
    assert!(Spec { merge: -1.0, ..spec() }.check().unwrap_err().contains("MERGE"));
    assert!(Spec { pair: Some(("Ground".into(), "Kerb".into())), ..spec() }.check().unwrap_err().contains("Kerb"));
    assert!(Spec { columns: 0, ..spec() }.check().is_err());
    assert!(Spec { first: 0, ..spec() }.check().is_err());
}

#[test]
fn columns_closer_than_the_merge_distance_are_one_and_the_interval_stays() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let offsets = |spec: &Spec| columns(&section, spec).into_iter().map(|c| c.offset).collect::<Vec<f64>>();
    // The design's corners at -7, 0 and 7 and its ends at -20 and 20; the
    // interval every 5 m.
    let all = offsets(&spec());
    assert!(all.iter().any(|o| (o + 7.0).abs() < 1e-9) && all.iter().any(|o| (o + 5.0).abs() < 1e-9));
    // Merged within 2.5 m: -7 goes into -5 (the interval's), -20 and 20
    // stay as the interval's.
    let merged = offsets(&Spec { merge: 2.5, ..spec() });
    assert_eq!(merged, vec![-20.0, -15.0, -10.0, -5.0, 0.0, 5.0, 10.0, 15.0, 20.0]);
    // Corners only: the design's own.
    let corners = offsets(&Spec { interval: None, ..spec() });
    assert_eq!(corners.len(), 5, "{corners:?}");
}

fn strings_spec(place: StringPlace, columns: StringColumns) -> Spec {
    let mut s = spec();
    s.styles[1].strings = true;
    s.strings = Some(Strings { text: StringText::Description, place, columns, check: Some(0.05) });
    s
}

/// The design's kerb line at 4 m left (north) and a flat fence at 9 m
/// right, along the road at chainage 30..50.
fn kerb_and_fence() -> Vec<marks::StringLine> {
    let kerb = marks::StringLine { surface: "Design".into(), name: "KB".into(), description: Some("Kerb".into()), points: vec![[E0 + 30.0, N0 + 4.0, 9.88], [E0 + 50.0, N0 + 4.0, 9.88]], flat: false };
    let fence = marks::StringLine { surface: "Design".into(), name: "FE".into(), description: None, points: vec![[E0 + 30.0, N0 - 9.0, 0.0], [E0 + 50.0, N0 - 9.0, 0.0]], flat: true };
    vec![kerb, fence]
}

#[test]
fn row_names_and_the_legend_take_the_typed_name() {
    let (ground, design) = surfaces();
    let mut s = spec();
    s.styles[0].label = Some("Existing".into());
    let cell = build(&section_at(40.0, &ground, &design), 40.0, &s);
    assert!(cell.labels.iter().any(|l| l.text == "Existing" && l.rotation == 0.0));
    assert!(!cell.labels.iter().any(|l| l.text == "Ground"));
    let sheets = layout(&[cell], &s, "Made-up road", "25/12/2026", true).unwrap();
    assert!(sheets.sheets[0].labels.iter().any(|l| l.text == "Existing"), "the legend");
}

#[test]
fn notes_go_under_their_chainage_and_one_with_no_section_is_said() {
    let (found, said) = notes_at(&[0.0, 20.0, 40.0], &[(20.0, "Culvert".into()), (25.0, "Driveway".into()), (20.0004, "under".into())], 3);
    assert_eq!(found, vec![None, Some("Culvert under".into()), None]);
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("25.000") && said[0].contains("Driveway"), "{said:?}");
    let (ground, design) = surfaces();
    let s = spec();
    let section = section_at(40.0, &ground, &design);
    let plain = build(&section, 40.0, &s);
    let noted = cell::build_with(&section, 40.0, &s, &cell::Extras { note: Some("Culvert".into()), ..Default::default() });
    let ch = |c: &cell::Cell| c.labels.iter().find(|l| l.text == "CH 40.000").unwrap().at[1];
    let note = noted.labels.iter().find(|l| l.text == "Culvert").unwrap();
    assert!(note.at[1] < ch(&noted) && ch(&noted) > ch(&plain), "the note is under the chainage");
    assert!((noted.height - plain.height - 1.6 * s.text).abs() < 1e-9);
    // The set's note by the title, and as the NOTE tag.
    let sheets = layout(&[noted], &Spec { note: "Levels on the made-up datum".into(), ..s }, "Made-up road", "25/12/2026", true).unwrap();
    let sheet = &sheets.sheets[0];
    assert!(sheet.labels.iter().any(|l| l.text == "Levels on the made-up datum"));
    assert!(sheet.fields.contains(&("NOTE", "Levels on the made-up datum".to_string())));
}

#[test]
fn strings_are_written_over_the_section_or_in_the_table_and_get_columns() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let strings = marks::strings_across(&section, &kerb_and_fence());
    assert_eq!(strings.len(), 2);
    let extras = cell::Extras { strings: strings.clone(), ..Default::default() };
    // Over the section: the description, else the name; columns beside the interval's.
    let s = strings_spec(StringPlace::Section, StringColumns::Yes);
    let over = cell::build_with(&section, 40.0, &s, &extras);
    let kerb = over.labels.iter().find(|l| l.text == "Kerb").expect("the kerb's description");
    assert_eq!(kerb.colour, Some(1));
    assert!(over.labels.iter().any(|l| l.text == "FE"), "no description: the name");
    assert!(over.notes.iter().any(|n| n.contains("FE") && n.contains("no level")), "{:?}", over.notes);
    let offsets: Vec<f64> = table::columns_with(&section, &s, &[-4.0, 9.0]).iter().map(|c| c.offset).collect();
    assert!(offsets.contains(&-4.0) && offsets.contains(&9.0) && offsets.contains(&-5.0), "{offsets:?}");
    // The kerb is 9.88, the design there 10 - 0.03 * 4 = 9.88: not said.
    assert!(!over.notes.iter().any(|n| n.contains("from its surface")), "{:?}", over.notes);
    // Only at strings: two columns.
    let only = strings_spec(StringPlace::Table, StringColumns::Only);
    assert_eq!(table::columns_with(&section, &only, &[-4.0, 9.0]).len(), 2);
    let table = cell::build_with(&section, 40.0, &only, &extras);
    assert!(table.labels.iter().any(|l| l.text == "Strings" && l.rotation == 0.0), "the row's name");
    assert!(table.labels.iter().any(|l| l.text == "Kerb" && l.rotation != 0.0));
    // A kerb 0.1 high is said.
    let mut high = kerb_and_fence();
    high[0].points.iter_mut().for_each(|p| p[2] += 0.1);
    let said = cell::build_with(&section, 40.0, &s, &cell::Extras { strings: marks::strings_across(&section, &high), ..Default::default() });
    assert!(said.notes.iter().any(|n| n.contains("KB") && n.contains("0.100")), "{:?}", said.notes);
    // In the table without columns: refused.
    assert!(strings_spec(StringPlace::Table, StringColumns::No).check().is_err());
    // Strings ticked but not said how they show: refused.
    assert!(Spec { strings: None, ..strings_spec(StringPlace::Section, StringColumns::No) }.check().is_err());
}

#[test]
fn pipes_and_bodies_are_drawn_where_they_cross_and_written_over_the_section() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let s = spec();
    // A pipe 2 m under the road, square across it, 0.3 inside and 0.4 outside.
    let pipe = marks::Pipe { name: "SW1".into(), a: [E0 + 40.0, N0 + 30.0, 6.0], b: [E0 + 40.0, N0 - 30.0, 6.0], inner: Some(0.3), outer: Some(0.4), said: marks::Said::Invert };
    // Running along the road it is not a crossing ... but one across is.
    let cut = marks::pipe_across(&section, &pipe);
    assert!(cut.is_none(), "it runs along the section line");
    let pipe = marks::Pipe { a: [E0 + 30.0, N0 + 2.0, 6.0], b: [E0 + 50.0, N0 + 2.0, 6.0], ..pipe };
    let cut = marks::pipe_across(&section, &pipe).unwrap();
    let unknown = marks::pipe_across(&section, &marks::Pipe { name: "OLD".into(), inner: None, outer: None, a: [E0 + 30.0, N0 - 6.0, 7.0], b: [E0 + 50.0, N0 - 6.0, 7.0], ..pipe.clone() }).unwrap();
    let slab = ("Slab".to_string(), vec![(vec![[-3.0, 7.0], [3.0, 7.0], [3.0, 7.3], [-3.0, 7.3]], true)]);
    let plain = build(&section, 40.0, &s);
    let cell = cell::build_with(&section, 40.0, &s, &cell::Extras { pipes: vec![cut, unknown], bodies: vec![slab], ..Default::default() });
    // The datum comes down to the pipe's bottom.
    assert_eq!(cell.datum, 5.0);
    let crossing: Vec<_> = cell.paths.iter().filter(|p| p.kind == Kind::Crossing).collect();
    // Two rings, the unsized pipe's cross, the slab.
    assert_eq!(crossing.len(), 5, "{crossing:?}");
    assert!(cell.labels.iter().any(|l| l.text == "SW1 OS -2.000 IL 5.850"), "{:?}", cell.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
    assert!(cell.labels.iter().any(|l| l.text == "OLD OS 6.000 IL 7.000"));
    assert!(cell.labels.iter().any(|l| l.text == "Slab OS 0.000 TOP 7.300"));
    assert!(cell.notes.iter().any(|n| n.contains("OLD") && n.contains("no size")), "{:?}", cell.notes);
    assert!(cell.height > plain.height, "the texts over the section");
    // The outside ring on paper: 0.4 m across is 1.6 mm at 1:250, and 3.2 mm up.
    let ring = crossing.iter().find(|p| p.points.len() == 49).unwrap();
    let (lo, hi) = ring.points.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
    assert!((hi[0] - lo[0] - 1.6).abs() < 1e-3 && (hi[1] - lo[1] - 3.2).abs() < 1e-3, "{lo:?} {hi:?}");
}

#[test]
fn an_old_spec_draws_the_same_cell_as_before() {
    let (ground, design) = surfaces();
    let section = section_at(40.0, &ground, &design);
    let s = spec();
    assert_eq!(build(&section, 40.0, &s), cell::build_with(&section, 40.0, &s, &cell::Extras::default()));
}
