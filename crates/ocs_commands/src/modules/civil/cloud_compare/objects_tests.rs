//! A made-up cloud against objects of a made-up IFC file, at survey
//! coordinates: what is built too thick, what is missing, and which faces are
//! none.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use document::Handle;
use glam::{DMat4, DVec3};
use ocs_cloud_align::compare::{Way, Why};
use ocs_io::ifc_plan::made_up::{At, MadeUp, Outline};

use super::line::{read, write as write_line, With};
use super::objects::{No, Pick, Source};
use super::report::{write, Header};
use super::run::{run, Answer, Design, Job, Numbers, Objects, Outcome, Painted, Task};
use super::settings::{Field, Kept, Typed};
use crate::modules::civil::cloud_align::run::Progress;
use crate::modules::civil::cloud_align::test_scans::file;
use crate::scene::model::point_cloud::CloudView;

const SITE: [f64; 3] = [500_000.0, 6_900_000.0, 20.0];

fn ifc(tag: &str, made: MadeUp) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ocs-compare-ifc-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(format!("{tag}.ifc"));
    std::fs::write(&path, made.text()).expect("the file");
    path
}

/// The reference of a file, one millimetre of it `scale` drawing units.
fn source(path: PathBuf, types: &str, place: DMat4, scale: f64) -> Source {
    let mut pick = Pick::default();
    pick.hear("TYPES", types);
    Source { insert: Handle::new(0x5A), name: "model".into(), path: Some(path), to_drawing: place * DMat4::from_scale(DVec3::splat(scale)), pick }
}

fn typed() -> Typed {
    let mut t = Typed::default();
    t.set(Field::Most, "0.5".into());
    t.set(Field::ToleranceAbove, "3".into());
    t.set(Field::ToleranceBelow, "3".into());
    t.set(Field::Decimals, "1".into());
    t
}

/// Only faces that look the way the cloud does.
fn facing(mut t: Typed) -> Typed {
    t.facing = true;
    t.set(Field::Radius, "0.3".into());
    t.set(Field::Spacing, "0.05".into());
    t
}

struct Run {
    tag: &'static str,
    points: Vec<DVec3>,
    sources: Vec<Source>,
    typed: Typed,
    scanner: Option<DVec3>,
    metres: f64,
}

impl Run {
    fn new(tag: &'static str, points: Vec<DVec3>, path: PathBuf, types: &str) -> Run {
        Run { tag, points, sources: vec![source(path, types, DMat4::IDENTITY, 0.001)], typed: typed(), scanner: None, metres: 1.0 }
    }

    fn job(&self) -> Job {
        let task = Task::Distances { design: Design::Objects(self.sources.clone()), options: self.typed.measuring().expect("settings") };
        Job { view: CloudView::test_as_is("scan", &file(self.tag, &self.points)), scanner: self.scanner, task, only: None, metres: self.metres }
    }

    fn answer(&self) -> Option<Answer> {
        run(&self.job(), &Progress::default())
    }

    fn done(&self) -> Outcome {
        match self.answer() {
            Some(Answer::Done(o)) => *o,
            other => panic!("{other:?}"),
        }
    }
}

fn objects(o: &Outcome) -> &Objects {
    o.distances.as_ref().and_then(|d| d.design.objects()).expect("objects")
}

fn of(o: &Outcome, name: &str) -> Option<Numbers> {
    objects(o).each().find(|(c, _)| c.object.name == name).unwrap_or_else(|| panic!("no {name}")).1.copied()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1.2e-4, "{a} for {b}");
}

fn site(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::from(SITE) + DVec3::new(x, y, z)
}

/// Points over a rectangle every 50 mm, 0.1 m off its rim.
fn over(a: f64, b: f64, at: impl Fn(f64, f64) -> DVec3) -> Vec<DVec3> {
    let steps = |v: f64| ((v - 0.2) / 0.05).round() as i32;
    (0..=steps(a)).flat_map(|i| (0..=steps(b)).map(move |j| (0.1 + f64::from(i) * 0.05, 0.1 + f64::from(j) * 0.05))).map(|(p, q)| at(p, q)).collect()
}

/// A wall of 4 m along x, 200 mm thick over y = 0, and 3 m high.
fn wall(f: &mut MadeUp, name: &str, x: f64) -> usize {
    f.object("IFCWALL", name, At::new([x + 2.0, 0.0, 0.0]), Outline::Rectangle(4.0, 0.2), 3.0)
}

/// Its south face, with `off` in front of it.
fn south(off: f64) -> Vec<DVec3> {
    over(4.0, 3.0, |x, z| site(x, -0.1 - off, z))
}

#[test]
fn a_wall_too_thick_is_plus_and_one_too_thin_is_minus() {
    let mut f = MadeUp::new(At::new(SITE), true);
    f.storey("Ground");
    wall(&mut f, "Wall 1", 0.0);
    wall(&mut f, "Wall 2", 10.0);
    f.object("IFCSLAB", "Slab", At::new([2.0, 0.0, 5.0]), Outline::Rectangle(4.0, 4.0), 0.2);
    let path = ifc("wall", f);
    for off in [0.005, -0.005] {
        let r = Run::new("ifc-wall", south(off), path.clone(), "WALL");
        let o = r.done();
        let d = o.distances.as_ref().expect("distances");
        let n = d.numbers.expect("numbers");
        assert_eq!(n.count, r.points.len());
        near(n.mean, off);
        near(n.highest.distance, off);
        near(n.lowest.distance, off);
        assert_eq!(objects(&o).ready.objects.len(), 2, "the slab was not chosen");
        assert!(of(&o, "Wall 2").is_none() && objects(&o).not_scanned() == 1);
        let painted = Painted::of(d, r.typed.colours().expect("colours")).expect("colours");
        assert_eq!(painted.within, [0, 0]);
        // red is too much, blue is missing
        let [red, _, blue] = painted.colour(off);
        assert_eq!(red > blue, off > 0.0);
        let (text, table) = write(&o, d, &painted, &Header::default());
        let said = if off > 0.0 { "+5.0" } else { "-5.0" };
        for part in ["IFC objects", "too much material", "material is missing", "Normals were not used", "Wall 1", "not scanned", "Ground", said] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!text.contains("surface") && !text.contains("NOT CLOSED"), "{text}");
        let far = if off > 0.0 { "+5.0," } else { ",-5.0" };
        let row = format!("Wall 1,WALL,Ground,{},0,{said},0.0,{far},,", n.count);
        assert!(table.contains(if off > 0.0 { "Farthest inside,none" } else { "Farthest outside,none" }), "{table}");
        assert!(table.contains(&row) && table.contains("Wall 2,WALL,Ground,0,,,,,,not scanned,"), "{table}");
    }
}

#[test]
fn a_thin_wall_scanned_from_one_side_is_never_measured_to_its_back() {
    let mut f = MadeUp::new(At::new(SITE), true);
    wall(&mut f, "Wall", 0.0);
    let path = ifc("thin", f);
    // 130 mm behind the south face: nearer to the north one
    let mut r = Run::new("ifc-thin", south(-0.130), path, "WALL");
    r.scanner = Some(site(2.0, -10.0, 1.5));
    near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, -0.070);
    r.typed = facing(r.typed);
    let n = r.done().distances.and_then(|d| d.numbers).expect("numbers");
    near(n.lowest.distance, -0.130);
    near(n.mean, -0.130);
    r.typed.way = Way::AlongNormal;
    let n = r.done().distances.and_then(|d| d.numbers).expect("numbers");
    near(n.lowest.distance, -0.130);
    near(n.highest.distance, -0.130);
}

#[test]
fn both_sides_of_a_wall_each_go_to_their_own() {
    let mut f = MadeUp::new(At::new(SITE), true);
    wall(&mut f, "Wall", 0.0);
    let mut points = south(0.004);
    points.extend(over(4.0, 3.0, |x, z| site(x, 0.1 + 0.008, z)));
    let r = Run::new("ifc-both", points, ifc("both", f), "WALL");
    let n = r.done().distances.and_then(|d| d.numbers).expect("numbers");
    near(n.mean, 0.006);
    near(n.lowest.distance, 0.004);
    near(n.highest.distance, 0.008);
}

#[test]
fn the_foot_of_a_slab_on_a_wall_is_no_face() {
    let mut f = MadeUp::new(At::new(SITE), true);
    wall(&mut f, "Wall", 0.0);
    f.object("IFCSLAB", "Slab", At::new([2.0, 0.0, 3.0]), Outline::Rectangle(4.0, 4.0), 0.2);
    let path = ifc("slab-on-wall", f);
    // the underside, 6 mm too low, and points within the wall where it meets
    // the slab
    let r = Run::new("ifc-slab", over(4.0, 1.8, |x, y| site(x, -2.0 + y, 3.0 - 0.006)), path.clone(), "WALL,SLAB");
    let n = r.done().distances.and_then(|d| d.numbers).expect("numbers");
    near(n.lowest.distance, 0.006);
    near(n.highest.distance, 0.006);
    let r = Run::new("ifc-slab-in", (0..20).map(|k| site(0.5 + f64::from(k) * 0.1, 0.0, 3.0 - 0.002)).collect(), path, "WALL,SLAB");
    let o = r.done();
    let d = o.distances.as_ref().expect("distances");
    // to the side of the wall, not to the face 2 mm above
    let n = d.numbers.expect("numbers");
    near(n.lowest.distance, -0.1);
    near(n.highest.distance, -0.1);
    let buried: Vec<f64> = objects(&o).ready.objects.iter().map(|o| o.buried).collect();
    assert!(buried.iter().all(|b| (b - 0.8).abs() < 1e-4), "{buried:?}");
    let painted = Painted::of(d, r.typed.colours().expect("colours")).expect("colours");
    let text = write(&o, d, &painted, &Header::default()).0;
    assert!(text.contains("Left out: 1.60 square metres"), "{text}");
}

#[test]
fn points_in_a_doorway_go_to_its_edge_or_nowhere() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let host = wall(&mut f, "Wall", 0.0);
    f.opening(host, At::new([2.0, 0.0, 0.0]), Outline::Rectangle(1.0, 0.4), 2.1);
    let path = ifc("door", f);
    // the middle is half a metre from either side
    for (x, off, wanted) in [(2.0, 0.0, 0.5), (1.55, 0.0, 0.05), (1.0, 0.005, 0.005)] {
        let mut r = Run::new("ifc-door", vec![site(x, -0.1 - off, 1.0)], path.clone(), "WALL");
        r.typed.set(Field::Most, "0.6".into());
        near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, wanted);
        r.typed.set(Field::Most, "0.4".into());
        let far = r.done().distances.expect("distances").left[Why::Far as usize];
        assert_eq!(far, usize::from(wanted > 0.4));
    }
}

#[test]
fn a_round_column_is_off_by_no_more_than_the_report_says() {
    let mut f = MadeUp::new(At::new(SITE), true);
    f.object("IFCCOLUMN", "Column", At::new([0.0; 3]), Outline::Circle(0.4), 3.0);
    let points = (0..3600).map(|k| {
        let turn = f64::from(k).to_radians() / 10.0;
        site(0.4 * turn.cos(), 0.4 * turn.sin(), 0.5 + f64::from(k % 100) * 0.02)
    });
    let r = Run::new("ifc-column", points.collect(), ifc("column", f), "COLUMN");
    let o = r.done();
    let d = o.distances.as_ref().expect("distances");
    let gap = objects(&o).ready.objects[0].gap;
    let n = d.numbers.expect("numbers");
    // the file of the points is to a tenth of a millimetre
    assert!(gap > 1e-5 && n.highest.distance <= gap + 1e-4 && n.lowest.distance > -1e-4, "{gap} {n:?}");
    let painted = Painted::of(d, r.typed.colours().expect("colours")).expect("colours");
    let text = write(&o, d, &painted, &Header::default()).0;
    assert!(text.contains(&format!("at most {:.1} mm off the true curve", gap * 1000.0)), "{text}");
}

#[test]
fn a_turned_moved_and_scaled_reference_measures_as_it_is_drawn() {
    // near nought in the file, and placed by the reference
    let mut f = MadeUp::new(At::new([0.0; 3]), false);
    wall(&mut f, "Wall", 0.0);
    let path = ifc("placed", f);
    let turn = DMat4::from_translation(DVec3::from(SITE)) * DMat4::from_rotation_z(0.6) * DMat4::from_rotation_x(0.1);
    let own = |v: DVec3| turn.transform_point3(v - DVec3::from(SITE));
    let mut r = Run::new("ifc-placed", south(0.005).into_iter().map(own).collect(), path.clone(), "WALL");
    r.sources = vec![source(path.clone(), "WALL", turn, 0.001)];
    near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, 0.005);
    // a drawing in millimetres
    let mut mm = Run::new("ifc-mm", south(0.005).into_iter().map(|p| (p - DVec3::from(SITE)) * 1000.0).collect(), path.clone(), "WALL");
    mm.sources = vec![source(path.clone(), "WALL", DMat4::IDENTITY, 1.0)];
    mm.metres = 0.001;
    near(mm.done().distances.and_then(|d| d.numbers).expect("numbers").mean, 0.005);
    // a mirrored one: outside stays outside
    let mirror = DMat4::from_translation(DVec3::from(SITE)) * DMat4::from_scale(DVec3::new(-1.0, 1.0, 1.0));
    let own = |v: DVec3| mirror.transform_point3(v - DVec3::from(SITE));
    let mut r = Run::new("ifc-mirror", south(0.005).into_iter().map(own).collect(), path.clone(), "WALL");
    r.sources = vec![source(path, "WALL", mirror, 0.001)];
    near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, 0.005);
}

#[test]
fn an_open_body_is_named_as_one() {
    let mut f = MadeUp::new(At::new(SITE), true);
    let corners = [[0., 0., 0.], [4., 0., 0.], [4., 0., 3.], [0., 0., 3.]];
    f.triangles("IFCPLATE", "Sheet", At::new([0.0; 3]), &corners, &[[0, 1, 2], [0, 2, 3]], false);
    // the face looks south
    let r = Run::new("ifc-open", over(4.0, 3.0, |x, z| site(x, -0.005, z)), ifc("open", f), "PLATE");
    let o = r.done();
    let d = o.distances.as_ref().expect("distances");
    near(d.numbers.expect("numbers").mean, 0.005);
    let painted = Painted::of(d, r.typed.colours().expect("colours")).expect("colours");
    let text = write(&o, d, &painted, &Header::default()).0;
    assert!(text.contains("NOT CLOSED, so without an inside: PLATE Sheet."), "{text}");
}

#[test]
fn a_stop_and_files_and_choices_that_give_no_faces_are_said() {
    let mut f = MadeUp::new(At::new(SITE), true);
    wall(&mut f, "Wall", 0.0);
    let path = ifc("said", f);
    let r = Run::new("ifc-said", south(0.0), path.clone(), "WALL");
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(run(&r.job(), &progress).is_none());
    let none = Run::new("ifc-said", south(0.0), path.clone(), "ROOF");
    assert!(matches!(none.answer(), Some(Answer::NoFaces(No::Objects))));
    let gone = Run::new("ifc-said", south(0.0), path.with_file_name("gone.ifc"), "WALL");
    assert!(matches!(gone.answer(), Some(Answer::NoFaces(No::Unread(why))) if why.starts_with("model:")));
    std::fs::write(path.with_file_name("broken.ifc"), "no such thing").expect("a file");
    let broken = Run::new("ifc-said", south(0.0), path.with_file_name("broken.ifc"), "WALL");
    assert!(matches!(broken.answer(), Some(Answer::NoFaces(No::Unread(_)))));
}

#[test]
fn a_file_that_came_anew_is_read_again() {
    let made = |thick: f64| {
        let mut f = MadeUp::new(At::new(SITE), true);
        f.object("IFCWALL", "Wall", At::new([2.0, 0.0, 0.0]), Outline::Rectangle(4.0, thick), 3.0);
        ifc("anew", f)
    };
    let r = Run::new("ifc-anew", south(0.0), made(0.2), "WALL");
    near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, 0.0);
    let path = made(0.18);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(later)).expect("its time");
    near(r.done().distances.and_then(|d| d.numbers).expect("numbers").mean, 0.010);
}

#[test]
fn a_line_says_the_objects_and_is_read_back() {
    let mut pick = Pick::default();
    pick.hear("TYPES", "WALL@Ground floor,SLAB");
    pick.hear("OBJECTS", "0000000000000000000040");
    pick.hear("NOT", "0000000000000000000041");
    let picks = [(Handle::new(0x5A), pick.clone())];
    let text = write_line(Handle::new(0x2F), &With::Objects(&picks), &typed(), 1.0);
    let line = read(&text, 1.0).expect("a line");
    assert_eq!((line.ifc, line.surface), (vec![("5A".to_string(), pick)], None), "{text}");
    assert_eq!(line.typed, typed());
    let line = read("X IFC \"Model A\" TYPES wall IFC B NAMES \"Lining\" MAXDISTANCE 0.1", 1.0).expect("a line");
    assert_eq!(line.ifc.iter().map(|(n, p)| (n.as_str(), p.say())).collect::<Vec<_>>(), [("Model A", vec![("TYPES", "WALL".to_string())]), ("B", vec![("NAMES", "Lining".to_string())])]);
    for (wrong, why) in [("TYPES WALL", "put IFC"), ("IFC A", "Which objects"), ("SURFACE S IFC A TYPES WALL", "not both"), ("IFC A TYPES", "needs a value")] {
        assert!(read(&format!("X {wrong}"), 1.0).is_err_and(|e| e.contains(why)), "{wrong}");
    }
}

#[test]
fn a_cloud_keeps_the_objects_and_says_when_they_are_too_many() {
    let mut doc = document::Document::new();
    let cloud = doc.add_entity(document::EntityType::Point(document::entities::Point::default())).expect("a point");
    let mut pick = Pick::default();
    pick.hear("TYPES", "WALL@Überdachung Süd,SLAB");
    (0..300).for_each(|k| {
        pick.objects.insert(format!("{k:0>22}"));
    });
    let kept = Kept::Objects(vec![(Handle::new(0x5A), pick.clone()), (Handle::new(0x5B), Pick { names: ["a; b".into()].into(), ..Pick::default() })]);
    // a name with a mark of its own comes back as two
    assert!(typed().write(&kept, &mut doc, cloud));
    let (t, back) = Typed::read(&doc, cloud).expect("the settings");
    assert_eq!(t, typed());
    let Kept::Objects(back) = back else { panic!("{back:?}") };
    assert_eq!(back[0], (Handle::new(0x5A), pick.clone()));
    assert_eq!((back[1].0, back[1].1.names.len()), (Handle::new(0x5B), 2));
    (0..900).for_each(|k| {
        pick.objects.insert(format!("x{k:0>21}"));
    });
    assert!(!typed().write(&Kept::Objects(vec![(Handle::new(0x5A), pick)]), &mut doc, cloud));
    assert_eq!(Typed::read(&doc, cloud).expect("what it was").0, typed());
}
