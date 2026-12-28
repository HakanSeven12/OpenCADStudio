//! A made-up cloud with a file against a made-up surface, as the window runs
//! it, at survey coordinates.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use document::classes::aec::civil as c3d;
use document::types::Vector3;
use glam::DVec3;
use ocs_cloud_align::compare::{Way, Why};

use super::legend::share;
use super::line::{read, write as write_line};
use super::report::{write, Header};
use super::run::{run, Answer, Job, Outcome, Painted};
use super::settings::{Field, Typed, Wrong};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_align::test_scans::file;
use crate::modules::civil::cutfill::bands::Side;
use crate::modules::civil::cutfill_map::Scheme;
use crate::scene::model::point_cloud::{self, CloudView};

/// The handle of the batter.
const SURFACE: document::Handle = document::Handle::new(0x2F);

const AT: DVec3 = DVec3::new(500_000.0, 6_900_000.0, 0.0);

/// A batter of 1:2 over 20 m by 20 m.
fn batter() -> Arc<c3d::TinSurface> {
    let mut doc = document::Document::new();
    let v: Vec<Vector3> = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)].iter().map(|(x, y)| Vector3::new(AT.x + x, AT.y + y, 10.0 + x / 2.0)).collect();
    let made = c3d::add_tin_surface_from_triangles(&mut doc, "Batter", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None);
    made.expect("the surface");
    let handle = crate::modules::civil::quick_profile::surfaces(&doc)[0].0;
    crate::entities::civil::current_tin(&doc, handle).expect("its triangles")
}

/// Points on the batter, lifted by `lift`, and one far above and one beside it.
fn view(tag: &str, lift: impl Fn(f64) -> f64) -> CloudView {
    let mut points: Vec<DVec3> = (0..=80).flat_map(|i| (0..=80).map(move |j| (i, j))).map(|(i, j)| {
        let (x, y) = (2.0 + f64::from(i) * 0.2, 2.0 + f64::from(j) * 0.2);
        AT + DVec3::new(x, y, 10.0 + x / 2.0 + lift(y))
    }).collect();
    points.push(AT + DVec3::new(10.0, 10.0, 30.0));
    points.push(AT + DVec3::new(-5.0, 10.0, 10.0));
    CloudView::test_as_is("scan", &file(tag, &points))
}

fn typed() -> Typed {
    let mut t = Typed::default();
    t.set(Field::Most, "2".into());
    t.set(Field::ToleranceAbove, "10".into());
    t.set(Field::ToleranceBelow, "20".into());
    t.set(Field::LimitsAbove, "50, 20".into());
    t.set(Field::LimitsBelow, "50".into());
    t
}

fn job(view: CloudView, typed: &Typed) -> Job {
    let options = typed.measuring().expect("settings");
    Job { view, surface: (SURFACE, "Batter".into()), tin: batter(), options, only: typed.classes.clone(), metres: 1.0 }
}

fn answer(view: CloudView, typed: &Typed) -> Option<Answer> {
    run(&job(view, typed), &Progress::default())
}

fn done(view: CloudView, typed: &Typed) -> Outcome {
    match answer(view, typed) {
        Some(Answer::Done(o)) => *o,
        other => panic!("{other:?}"),
    }
}

/// Square to a slope of 1:2 is this share of the height.
fn square() -> f64 {
    2.0 / 5f64.sqrt()
}

#[test]
fn a_batter_is_measured_coloured_and_reported() {
    let t = typed();
    // 30 mm too high at the one half, 5 mm too low at the other
    let o = done(view("compare-batter", |y| if y < 10.01 { 0.030 } else { -0.005 }), &t);
    let d = &o.distances;
    let n = d.numbers.expect("numbers");
    assert_eq!((n.count, d.left[Why::Far as usize], d.left[Why::Outside as usize]), (6561, 1, 1));
    assert!((n.highest.distance - 0.030 * square()).abs() < 1e-4 && (n.lowest.distance + 0.005 * square()).abs() < 1e-4, "{n:?}");
    assert!(n.highest.at[1] < AT.y + 10.1 && n.lowest.at[1] > AT.y + 10.1);
    let high = (6561.0 - 40.0 * 81.0) / 6561.0;
    assert!((n.mean - square() * (0.030 * high - 0.005 * (1.0 - high))).abs() < 1e-4);
    assert!((n.spread - square() * 0.035 * (high * (1.0 - high)).sqrt()).abs() < 1e-4);

    let p = Painted::of(d, t.colours().expect("colours")).expect("bands");
    assert_eq!(p.sides(), [41 * 81, 40 * 81, 0]);
    let rows = p.rows();
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["> +50", "+20 .. +50", "+10 .. +20", "-20 .. +10", "-50 .. -20", "< -50"]);
    assert_eq!(rows[1].count, Some(41 * 81));
    // above is red and below is blue, as cut and fill are
    assert!(rows[0].side == Side::Cut && rows[0].colour[0] > rows[0].colour[2]);
    assert!(rows[5].side == Side::Fill && rows[5].colour[2] > rows[5].colour[0]);
    let (places, palette) = p.points(&d.values);
    // the points keep the order the cloud is held in
    let shown = |colour: [u8; 3]| places.iter().filter(|c| palette[usize::from(**c)] == colour).count();
    assert_eq!((shown(rows[1].colour), shown(rows[3].colour), shown(super::run::NOT_MEASURED)), (41 * 81, 40 * 81, 2));
    let fits = |(c, v): (&u8, &ocs_cloud_align::compare::Value)| palette[usize::from(*c)] == v.get().map_or(super::run::NOT_MEASURED, |v| p.colour(v));
    assert!(places.iter().zip(d.values.iter()).all(fits));
    let mut swapped = t.clone();
    swapped.swap = true;
    let other = Painted::of(d, swapped.colours().expect("colours")).expect("bands");
    assert_eq!(other.rows()[0].colour, rows[5].colour);

    let head = Header { date: "28/12/2026".into(), drawing: "site.dwg".into(), outdated: false, ..Default::default() };
    let (text, table) = write(&o, &p, &head);
    for said in ["square to the surface", "Greatest distance", "6561", "Highest above", "+27", "outside the surface", "Points in the file", "Share within the tolerance"] {
        assert!(text.contains(said), "{said}: {text}");
    }
    assert!(table.contains("# Colours\r\n") && table.contains("Surface,Batter") && table.contains("cloud above the surface"), "{table}");
    // how many are past the limit and past the rim, and with none of them
    for said in ["1", "0"] {
        let mut o = o.clone();
        if said == "0" {
            o.distances.left = [0; Why::ALL.len()];
        }
        let table = write(&o, &p, &head).1;
        assert!(table.contains(&format!(" of 2 m,{said}\r\n")) && table.contains(&format!("outside the surface or over a hole,{said}\r\n")), "{table}");
    }
    assert!(!text.contains("OUT OF DATE") && !text.contains("From a part"));
    // read thinned out: both numbers are said
    let mut thinned = done(view("compare-thinned", |_| 0.0), &t);
    thinned.in_file = 40_000_000;
    let (text, table) = write(&thinned, &p, &head);
    assert!(text.contains("From a part of the points: 6563 of the 40000000 in the file were read."), "{text}");
    assert!(table.contains("Points in the file,40000000") && table.contains("Points read,6563"), "{table}");
    assert!(write(&o, &p, &Header { outdated: true, ..head }).0.contains("OUT OF DATE"));
    let drawn = super::legend::draw(&o, &p, &t.names, [0.0, 0.0], 1.0);
    let solids = drawn.iter().filter(|e| matches!(e, document::EntityType::Hatch(_))).count();
    assert_eq!(solids, 7);
}

#[test]
fn in_height_a_lift_is_the_whole_of_it() {
    let mut t = typed();
    t.way = Way::Height;
    let n = done(view("compare-ways", |_| 0.030), &t).distances.numbers.expect("numbers");
    assert!((n.mean - 0.030).abs() < 1e-4);
}

#[test]
fn a_run_is_stopped_and_a_cloud_without_its_file_is_said() {
    let job = job(view("compare-stop", |_| 0.0), &typed());
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(run(&job, &progress).is_none());
    let gone = Job { view: CloudView::test_as_is("gone", &std::env::temp_dir().join("ocs-compare-no-such.las")), ..job };
    assert!(matches!(run(&gone, &Progress::default()), Some(Answer::Unread)));
}

#[test]
fn what_is_typed_is_judged_and_keeps_its_length() {
    let mut t = Typed::default();
    assert_eq!(t.measuring(), Err(Wrong::Missing(Field::Most)));
    t = typed();
    let r = t.colours().expect("colours");
    assert_eq!((r.tolerance_down, r.tolerance_up), (0.010, 0.020));
    assert_eq!((r.cut_limits.clone(), r.fill_limits.clone()), (vec![0.020, 0.050], vec![0.050]));
    t.show_in(false);
    assert_eq!((t.get(Field::LimitsAbove), t.get(Field::Most)), ("0.05, 0.02", "2"));
    let metres = t.colours().expect("colours");
    assert!((metres.cut_limits[1] - r.cut_limits[1]).abs() < 1e-12);
    for (field, value, wrong) in [
        (Field::LimitsAbove, "0.005", Wrong::Limits(Field::LimitsAbove)),
        (Field::LimitsBelow, "a", Wrong::Number(Field::LimitsBelow)),
        (Field::ToleranceBelow, "-1", Wrong::Number(Field::ToleranceBelow)),
        (Field::Decimals, "7", Wrong::Number(Field::Decimals)),
    ] {
        let mut t = t.clone();
        t.set(field, value.into());
        assert_eq!(t.colours().err(), Some(wrong), "{field:?}");
    }
    assert_eq!([share(0, 9), share(9, 9), share(1, 100_000), share(99_999, 100_000), share(1, 3)], ["0", "100", "0.1", "99.9", "33.3"]);
}

#[test]
fn the_settings_are_kept_on_the_cloud() {
    let mut doc = document::Document::new();
    let cloud = doc.add_entity(document::EntityType::Point(Default::default())).expect("added");
    assert!(Typed::read(&doc, cloud).is_none());
    let mut t = typed();
    (t.way, t.scheme, t.swap) = (Way::Height, Scheme::BlueYellow, true);
    t.show_in(false);
    t.write(SURFACE, &mut doc, cloud);
    assert_eq!(Typed::read(&doc, cloud), Some((t, SURFACE)));
}

#[test]
fn a_step_or_no_limits_colour_too() {
    let mut t = typed();
    for field in [Field::LimitsAbove, Field::LimitsBelow] {
        t.set(field, String::new());
    }
    let o = done(view("compare-fade", |y| (y - 10.0) * 0.01), &t);
    let d = o.distances;
    let p = Painted::of(&d, t.colours().expect("colours")).expect("bands");
    assert!(p.fades());
    let texts: Vec<String> = p.rows().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["+72", "+41", "0", "-46", "-72"]);
    t.set(Field::Step, "25".into());
    let p = Painted::of(&d, t.colours().expect("colours")).expect("bands");
    let texts: Vec<String> = p.rows().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["> +50", "+25 .. +50", "+10 .. +25", "-20 .. +10", "-25 .. -20", "-50 .. -25", "< -50"]);
    t.set(Field::Step, "1".into());
    assert_eq!(Painted::of(&d, t.colours().expect("colours")).err(), Some(Wrong::SmallStep));
}

/// The user's own class: a lining sprayed on the batter.
const LINING: u8 = 70;

/// The lining 30 mm thick, and plants (class 5) up to 0.8 m high all over it.
fn lined(tag: &str) -> CloudView {
    let mut points = Vec::new();
    for (i, j) in (0..=80).flat_map(|i| (0..=80).map(move |j| (i, j))) {
        let (x, y) = (2.0 + f64::from(i) * 0.2, 2.0 + f64::from(j) * 0.2);
        let on = AT + DVec3::new(x, y, 10.0 + x / 2.0);
        points.push(on + DVec3::Z * 0.030);
        points.push(on + DVec3::Z * (0.2 + 0.6 * f64::from((i * 7 + j * 13) % 11) / 10.0));
    }
    let view = CloudView::test_as_is("scan", &file(tag, &points));
    let read = point_cloud::load(&view.source).expect("the cloud");
    // the points do not keep the order of the file
    let shown = view.shown(&read);
    let high = |p: [f64; 3]| p[2] - (10.0 + (p[0] - AT.x) / 2.0);
    let classes = (0..read.positions.len()).map(|i| if high(shown.at(i).expect("a point")) < 0.1 { LINING } else { 5 }).collect();
    assert!(point_cloud::classes::set(&view.source, classes));
    view
}

#[test]
fn points_left_out_by_class_are_counted() {
    let view = lined("compare-classes");
    let mut t = typed();
    // all together: the plants are measured as well
    let all = done(view.clone(), &t);
    let d = &all.distances;
    assert!(d.numbers.is_some_and(|n| n.count == 2 * 6561 && n.mean > 0.2), "{d:?}");
    assert_eq!(all.left_out(), 0);

    t.tick(5, &[5, LINING]);
    t.name(LINING, "lining");
    let o = done(view.clone(), &t);
    let d = &o.distances;
    let n = d.numbers.expect("numbers");
    assert_eq!((n.count, o.left_out()), (6561, 6561));
    assert_eq!(d.left, [0; Why::ALL.len()], "left out by class is no reason of the measuring");
    assert!((n.mean - 0.030 * square()).abs() < 2e-4 && n.spread < 2e-4, "{n:?}");
    assert_eq!(o.classes.iter().map(|c| (c.class, c.points, c.used)).collect::<Vec<_>>(), [(5, 6561, false), (LINING, 6561, true)]);

    let p = Painted::of(d, t.colours().expect("colours")).expect("bands");
    let (places, palette) = p.points(&d.values);
    let grey = places.iter().filter(|c| palette[usize::from(**c)] == super::run::NOT_MEASURED).count();
    assert_eq!(grey, 6561);
    let head = Header { names: t.names.clone(), ..Default::default() };
    let (text, table) = write(&o, &p, &head);
    for said in ["70 lining", "Points left out by class", "high vegetation"] {
        assert!(text.contains(said) && table.contains(said), "{said}: {text}");
    }
    assert!(table.contains("# Classes\r\n") && table.contains("70,lining,yes,6561") && table.contains("5,high vegetation,no,6561"), "{table}");
    let drawn = super::legend::draw(&o, &p, &t.names, [0.0, 0.0], 1.0);
    let texts: Vec<&str> = drawn.iter().filter_map(|e| if let document::EntityType::Text(t) = e { Some(t.value.as_str()) } else { None }).collect();
    assert!(texts.contains(&"Classes: 70 lining") && texts.contains(&"left out by class"), "{texts:?}");

    t.classes = Some([200].into());
    assert!(matches!(answer(view, &t), Some(Answer::NoneOfClass)));
}

/// The choice of classes is no condition: without classes all is compared.
#[test]
fn a_cloud_without_classes_is_compared_whole() {
    let mut t = typed();
    for (only, said) in [(None, "cars and plants are in it"), (Some([LINING].into()), "70 was chosen, but the cloud has no classes")] {
        t.classes = only;
        let o = done(view("compare-no-classes", |_| 0.0), &t);
        let d = &o.distances;
        assert_eq!((d.numbers.expect("numbers").count, o.left_out(), o.classes.len()), (6561, 0, 0));
        let p = Painted::of(d, t.colours().expect("colours")).expect("bands");
        let text = write(&o, &p, &Header::default()).0;
        assert!(text.contains(said), "{text}");
    }
}

#[test]
fn classes_are_ticked_and_named() {
    let mut t = Typed::default();
    let present = [2, 5, LINING];
    t.tick(5, &present);
    assert_eq!(t.classes, Some([2, LINING].into()));
    // all of them again is no choice: a class that comes later is in
    t.tick(5, &present);
    assert_eq!(t.classes, None);
    present.iter().for_each(|c| t.tick(*c, &present));
    assert_eq!(t.classes, Some([].into()));
    t.name(LINING, "lining\n=1");
    t.name(71, " ");
    assert_eq!(t.names, std::collections::BTreeMap::from([(LINING, "lining=1".to_string())]));
    // written on a cloud and read again, none ticked included
    for classes in [Some([].into()), Some((0..=255).collect()), None] {
        t.classes = classes;
        let mut doc = document::Document::new();
        let handle = doc.add_entity(document::EntityType::Point(Default::default())).expect("an entity");
        t.write(SURFACE, &mut doc, handle);
        assert_eq!(Typed::read(&doc, handle), Some((t.clone(), SURFACE)));
    }
}

/// No typed number sizes anything without a limit.
#[test]
fn no_typed_number_is_without_a_limit() {
    let mut t = typed();
    for value in ["inf", "0", "-1", "NaN"] {
        t.set(Field::Most, value.into());
        assert_eq!(t.measuring().err(), Some(Wrong::Number(Field::Most)), "{value}");
    }
    t.set(Field::TextHeight, "1e30".into());
    assert_eq!(t.text_height(), Err(Wrong::Number(Field::TextHeight)));
    let many: Vec<String> = (1..=31).map(|k| (100 + k).to_string()).collect();
    t.set(Field::LimitsAbove, many.join(","));
    assert_eq!(t.colours().err(), Some(Wrong::TooMany(Field::LimitsAbove)));
    // a step has a limit where the distances are known
    let o = done(view("compare-tiny-step", |y| (y - 10.0) * 0.01), &typed());
    for step in ["1e-9", "1e-300"] {
        let mut t = typed();
        [Field::LimitsAbove, Field::LimitsBelow].into_iter().for_each(|f| t.set(f, String::new()));
        t.set(Field::Step, step.into());
        let d = &o.distances;
        assert_eq!(Painted::of(d, t.colours().expect("colours")).err(), Some(Wrong::SmallStep), "{step}");
    }
}

/// The line the window builds, read again, asks for the same, in a drawing in
/// metres and in one in feet.
#[test]
fn the_line_of_the_window_asks_for_the_same() {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    for metres in [1.0, 0.3048, 0.001] {
        for (way, millimetres) in [(Way::Square, true), (Way::Height, false)] {
            let mut t = typed();
            (t.way, t.scheme, t.swap, t.classes) = (way, Scheme::MountainDepth, true, Some([2, LINING].into()));
            t.name(LINING, "sprayed \"thin\" lining, new");
            for (field, value) in [(Field::Step, "25"), (Field::Decimals, "1"), (Field::TextHeight, "0.5")] {
                t.set(field, value.into());
            }
            t.show_in(millimetres);
            let text = write_line(SURFACE, "Deck top", &t, metres);
            let line = read(&text, metres).unwrap_or_else(|why| panic!("{why}: {text}"));
            assert_eq!((line.cloud.as_deref(), line.surface.as_deref()), (Some("2F"), Some("Deck top")));
            assert!(!line.keep && line.report.is_none());
            assert_eq!((line.typed.classes.clone(), line.typed.names[&LINING].as_str()), (t.classes.clone(), "sprayed 'thin' lining, new"));
            let (a, b) = (t.measuring().expect("settings"), line.typed.measuring().expect("settings"));
            assert!(a.way == b.way && near(a.most, b.most), "{text}");
            let (a, b) = (t.colours().expect("colours"), line.typed.colours().expect("colours"));
            let pairs = a.cut_limits.iter().chain(&a.fill_limits).zip(b.cut_limits.iter().chain(&b.fill_limits));
            assert!(a.cut_limits.len() == b.cut_limits.len() && pairs.into_iter().all(|(a, b)| near(*a, *b)), "{text}");
            assert!(near(a.tolerance_up, b.tolerance_up) && near(a.tolerance_down, b.tolerance_down) && near(a.step.expect("a step"), b.step.expect("a step")));
            assert_eq!((a.colors, a.red_high, a.millimetres, a.decimals), (b.colors, b.red_high, b.millimetres, b.decimals));
            assert_eq!(line.typed.text_height(), Ok(0.5));
        }
    }
    let mut t = Typed::default();
    t.classes = Some([].into());
    let line = read(&write_line(SURFACE, "Batter", &t, 1.0), 1.0).expect("a line");
    assert_eq!(line.typed.classes, t.classes, "none is not all");
}

#[test]
fn a_typed_line_is_read_in_drawing_units_and_what_is_wrong_is_said() {
    let line = read("_POINTCLOUDCOMPARE surface \"Deck top\" MaxDistance 0.5 TOLERANCE 0.01,-0.02 LIMITS 0.05,0.03 UNIT mm KEEP yes REPORT \"C:\\out dir\\a.txt\"", 1.0).expect("a line");
    assert!(line.keep && line.cloud.is_none() && line.report.as_deref() == Some("C:\\out dir\\a.txt"));
    let c = line.typed.colours().expect("colours");
    assert_eq!((c.tolerance_down, c.tolerance_up, c.cut_limits, c.fill_limits), (0.010, 0.020, vec![0.030, 0.050], vec![0.030, 0.050]));
    assert_eq!(line.typed.get(Field::LimitsAbove), "50, 30");
    let one = read("POINTCLOUDCOMPARE TOLERANCE 0.01 UNIT M", 1.0).expect("a line").typed.colours().expect("colours");
    assert_eq!((one.tolerance_down, one.tolerance_up), (0.01, 0.01));
    for (text, said) in [
        ("MAXDISTANCE", "MAXDISTANCE needs a value"),
        ("MAXDISTANCE far", "far"),
        ("MAXDISTANCE 1,2", "1 to 1 numbers"),
        ("TOLERANCE 1,2,3", "1 to 2 numbers"),
        ("MEASURE sideways", "MEASURE is one of SQUARE"),
        ("CLASSES 2,300", "CLASSES is a list"),
        ("CLASSNAME lining", "70=lining"),
        ("COLORS pink", "COLORS is"),
        ("UNIT feet", "UNIT is M or MM"),
        ("KEEP maybe", "KEEP"),
        ("DEPTH 2", "Unknown option \"DEPTH\""),
        ("SURFACE \"Deck", "not closed"),
    ] {
        let why = read(&format!("POINTCLOUDCOMPARE {text}"), 1.0).expect_err(text);
        assert!(why.contains(said), "{text}: {why}");
    }
}
