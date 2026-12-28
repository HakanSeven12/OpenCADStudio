//! A made-up cloud with a file against a made-up surface, as the window runs
//! it, at survey coordinates.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use document::classes::aec::civil as c3d;
use document::types::Vector3;
use glam::DVec3;
use ocs_cloud_align::compare::{Way, Why};

use super::legend::share;
use super::report::{write, Header};
use super::run::{run, Answer, Job, Outcome, Painted, Task};
use super::settings::{Field, Typed, Wrong};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_align::test_scans::file;
use crate::modules::civil::cutfill::bands::Side;
use crate::modules::civil::cutfill_map::Scheme;
use crate::scene::model::point_cloud::{self, CloudView};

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

fn answer(view: CloudView, typed: &Typed) -> Option<Answer> {
    let task = Task::Distances { surface: "Batter".into(), tin: batter(), options: typed.measuring().expect("settings") };
    run(&Job { view, scanner: None, task, only: typed.classes.clone(), metres: 1.0 }, &Progress::default())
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
    let d = o.distances.as_ref().expect("distances");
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
    let (text, table) = write(&o, d, &p, &head);
    for said in ["square to the surface", "Greatest distance", "6561", "Highest above", "+27", "outside the surface", "Share within the tolerance"] {
        assert!(text.contains(said), "{said}: {text}");
    }
    assert!(table.contains("# Colours\r\n") && table.contains("Surface,Batter") && table.contains("cloud above the surface"), "{table}");
    assert!(!text.contains("OUT OF DATE"));
    assert!(write(&o, d, &p, &Header { outdated: true, ..head }).0.contains("OUT OF DATE"));
    let drawn = super::legend::draw(&o, &p, &t.names, [0.0, 0.0], 1.0);
    let solids = drawn.iter().filter(|e| matches!(e, document::EntityType::Hatch(_))).count();
    assert_eq!(solids, 7);
}

#[test]
fn the_other_ways_and_the_normals_alone() {
    let mut t = typed();
    t.way = Way::Height;
    let lifted = view("compare-ways", |_| 0.030);
    let n = done(lifted.clone(), &t).distances.and_then(|d| d.numbers).expect("numbers");
    assert!((n.mean - 0.030).abs() < 1e-4);
    t.way = Way::AlongNormal;
    assert_eq!(t.measuring(), Err(Wrong::Missing(Field::Radius)));
    t.set(Field::Radius, "1".into());
    t.set(Field::Spacing, "0.2".into());
    let o = done(lifted.clone(), &t);
    let d = o.distances.expect("distances");
    assert!((d.numbers.expect("numbers").mean - 0.030 * square()).abs() < 2e-4);
    // the one far away and the one beside have no neighbours
    assert_eq!(d.left[Why::TooFew as usize], 2);
    let task = Task::Normals(t.normals().expect("normals"));
    let Some(Answer::Done(o)) = run(&Job { view: lifted, scanner: Some(AT + DVec3::Z * 50.0), task, only: None, metres: 1.0 }, &Progress::default()) else { panic!("normals") };
    let found = o.normals.expect("normals");
    assert_eq!((found.good, found.left[Why::TooFew as usize]), (6561, 2));
    assert_eq!(found.values[3000], [(-127.0 / 5f64.sqrt()).round() as i8, 0, (127.0 * square()).round() as i8]);
    assert!(found.thickness < 0.01 && o.distances.is_none());
}

#[test]
fn a_run_is_stopped_and_a_cloud_without_its_file_is_said() {
    let options = typed().measuring().expect("settings");
    let task = Task::Distances { surface: "Batter".into(), tin: batter(), options };
    let job = Job { view: view("compare-stop", |_| 0.0), scanner: None, task, only: None, metres: 1.0 };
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
    t.facing = true;
    t.set(Field::Radius, "0.2".into());
    let n = t.measuring().expect("settings").normals.expect("normals");
    assert!((n.spacing - 0.02).abs() < 1e-12 && (n.mean_radius - 0.1).abs() < 1e-12);
    t.set(Field::LeastPlaces, "2".into());
    assert_eq!(t.measuring(), Err(Wrong::Number(Field::LeastPlaces)));
    assert_eq!([share(0, 9), share(9, 9), share(1, 100_000), share(99_999, 100_000), share(1, 3)], ["0", "100", "0.1", "99.9", "33.3"]);
}

#[test]
fn the_settings_are_kept_on_the_cloud() {
    let mut doc = document::Document::new();
    let cloud = doc.add_entity(document::EntityType::Point(Default::default())).expect("added");
    assert!(Typed::read(&doc, cloud).is_none());
    let mut t = typed();
    (t.way, t.facing, t.scheme, t.swap) = (Way::AlongNormal, true, Scheme::BlueYellow, true);
    t.show_in(false);
    t.write("Deck = top", &mut doc, cloud);
    assert_eq!(Typed::read(&doc, cloud), Some((t, "Deck = top".to_string())));
}

#[test]
fn a_step_or_no_limits_colour_too() {
    let mut t = typed();
    for field in [Field::LimitsAbove, Field::LimitsBelow] {
        t.set(field, String::new());
    }
    let o = done(view("compare-fade", |y| (y - 10.0) * 0.01), &t);
    let d = o.distances.expect("distances");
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
fn points_left_out_by_class_are_counted_and_help_no_normal() {
    let view = lined("compare-classes");
    let mut t = typed();
    t.way = Way::AlongNormal;
    t.set(Field::Radius, "1".into());
    t.set(Field::Spacing, "0.2".into());
    // all together: the plants spoil every patch
    let all = done(view.clone(), &t);
    let d = all.distances.as_ref().expect("distances");
    assert!(d.left[Why::NotFlat as usize] > 12_000, "{:?}", d.left);
    assert_eq!(all.left_out(), 0);

    t.tick(5, &[5, LINING]);
    t.name(LINING, "lining");
    let o = done(view.clone(), &t);
    let d = o.distances.as_ref().expect("distances");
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
    let (text, table) = write(&o, d, &p, &head);
    for said in ["70 lining", "Points left out by class", "high vegetation"] {
        assert!(text.contains(said) && table.contains(said), "{said}: {text}");
    }
    assert!(table.contains("# Classes\r\n") && table.contains("70,lining,yes,6561") && table.contains("5,high vegetation,no,6561"), "{table}");
    let drawn = super::legend::draw(&o, &p, &t.names, [0.0, 0.0], 1.0);
    let texts: Vec<&str> = drawn.iter().filter_map(|e| if let document::EntityType::Text(t) = e { Some(t.value.as_str()) } else { None }).collect();
    assert!(texts.contains(&"Classes: 70 lining") && texts.contains(&"left out by class"), "{texts:?}");

    // the normals alone leave them out as well
    let task = Task::Normals(t.normals().expect("normals"));
    let Some(Answer::Done(o)) = run(&Job { view: view.clone(), scanner: None, task, only: t.classes.clone(), metres: 1.0 }, &Progress::default()) else { panic!("normals") };
    assert_eq!((o.normals.as_ref().expect("normals").good, o.left_out()), (6561, 6561));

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
        let d = o.distances.as_ref().expect("distances");
        assert_eq!((d.numbers.expect("numbers").count, o.left_out(), o.classes.len()), (6561, 0, 0));
        let p = Painted::of(d, t.colours().expect("colours")).expect("bands");
        let text = write(&o, d, &p, &Header::default()).0;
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
        t.write("Batter", &mut doc, handle);
        assert_eq!(Typed::read(&doc, handle), Some((t.clone(), "Batter".to_string())));
    }
}
