//! What is typed, and a run on made-up files: the spacing in metres where a
//! cloud is placed, the classes found in OCS, and Cancel.

use ocs_cloud_align::weed::Rule;

use super::run::{run, Answer, Job, Outcome};
use super::settings::{Field, Typed, Wrong};
use crate::modules::civil::cloud_align::run::Progress;
use crate::scene::model::point_cloud::las::{TestFile, TestPoint};
use crate::scene::model::point_cloud::{self, classes, CloudView};
use document::types::Vector3;

fn typed(fields: &[(Field, &str)]) -> Typed {
    let mut typed = Typed::default();
    fields.iter().for_each(|(field, value)| typed.set(*field, value.to_string()));
    typed
}

#[test]
fn nothing_is_built_in_and_what_does_not_read_is_named() {
    assert_eq!(Typed::default().options(), Err(Wrong::Missing(Field::Spacing)));
    assert_eq!(Typed::default().proposed(Field::Spacing), None);
    for wrong in ["0", "-4", "abc", "0.001", "nan", "inf"] {
        assert_eq!(typed(&[(Field::Spacing, wrong)]).options(), Err(Wrong::Number(Field::Spacing)), "{wrong}");
    }
    assert_eq!(typed(&[(Field::Spacing, "40"), (Field::EdgeSpacing, "40")]).options(), Err(Wrong::NotFiner));
    let one = typed(&[(Field::Spacing, " 12,5 ")]);
    let options = one.options().expect("settings");
    assert!((options.spacing - 0.0125).abs() < 1e-12 && options.edges.is_none());
    assert_eq!(one.in_words().as_deref(), Some("12.5 mm"));
}

#[test]
fn the_unit_changes_and_the_lengths_do_not() {
    let mut two = typed(&[(Field::Spacing, "40"), (Field::EdgeSpacing, "10")]);
    let before = two.options().expect("settings");
    let edges = before.edges.expect("edges");
    assert!((edges.spacing - 0.01).abs() < 1e-12 && (edges.radius - 0.08).abs() < 1e-12 && (edges.flat - 0.1).abs() < 1e-12);
    assert_eq!((two.proposed(Field::Radius).as_deref(), two.in_words().as_deref()), (Some("80"), Some("40-10 mm")));
    two.show_in(false);
    assert_eq!((two.get(Field::Spacing), two.get(Field::EdgeSpacing), two.in_words().as_deref()), ("0.04", "0.01", Some("0.04-0.01 m")));
    let after = two.options().expect("settings");
    assert!((after.spacing - before.spacing).abs() < 1e-12);
}

/// A flat yard at E 500000, N 6900000: a point every 10 mm over 1 m by 1 m.
fn yard(name: &str) -> std::path::PathBuf {
    let point = |i: i32| TestPoint { at: [i % 100 * 10, i / 100 * 10, 50_000], class: if i % 100 < 50 { 2 } else { 5 }, ..Default::default() };
    let mut file = TestFile::new(2, 3, (0..10_000).map(point).collect());
    file.offset = [500_000.0, 6_900_000.0, 0.0];
    file.write(name)
}

fn job(source: &std::path::Path, folder: &std::path::Path, scale: f64) -> Job {
    let axis = |k: usize| Vector3::new(if k == 0 { scale } else { 0.0 }, if k == 1 { scale } else { 0.0 }, if k == 2 { scale } else { 0.0 });
    let options = typed(&[(Field::Spacing, "40")]).wanted().expect("settings");
    Job { view: CloudView::test_placed("yard", source, Vector3::new(0.0, 0.0, 0.0), [axis(0), axis(1), axis(2)]), options, rules: [Rule::Coarse; 256], metres: 1.0, to: folder.join("new.las"), write_over: false }
}

fn done(job: &Job) -> Outcome {
    match run(job, &Progress::default()) {
        Some(Answer::Done(outcome)) => *outcome,
        other => panic!("{other:?}"),
    }
}

/// The spacing is metres where the cloud is placed, whatever its own scale and
/// the unit of the drawing.
#[test]
fn a_scaled_cloud_and_a_drawing_in_millimetres_keep_the_spacing() {
    let folder = tempfile::tempdir().expect("a folder");
    let source = yard("weed-scaled.las");
    for (scale, metres) in [(1.0, 1.0), (2.0, 1.0), (0.5, 1.0), (1000.0, 0.001)] {
        let to = folder.path().join(format!("{scale}.las"));
        let outcome = done(&Job { metres, to, ..job(&source, folder.path(), scale) });
        let closest = outcome.weeded.closest.expect("neighbours");
        assert!((0.04 - 1e-9..0.06).contains(&closest), "{scale}: {closest}");
        // read again, in the numbers of the file
        let points = &outcome.cloud.positions;
        let apart = points.iter().enumerate().flat_map(|(i, a)| points[i + 1..].iter().map(move |b| (0..3).map(|k| f64::from(a[k] - b[k]).powi(2)).sum::<f64>().sqrt())).fold(f64::MAX, f64::min);
        assert!(apart * scale * metres > 0.04 - 1e-4, "{scale}: {apart}");
        assert_eq!((outcome.before, outcome.weeded.kept.len()), (10_000, points.len()));
    }
    let _ = std::fs::remove_file(source);
}

/// The classes found in OCS are weeded by and written; one that is left out is
/// not in the new file.
#[test]
fn classes_found_in_ocs_go_to_the_new_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let source = yard("weed-classes.las");
    let shown = point_cloud::load(&source).expect("the yard");
    // class 40 in the east, 41 in the west, 7 in the north
    let found = shown.positions.iter().map(|p| if p[1] - shown.positions[0][1] > 0.8 { 7 } else if p[0] - shown.positions[0][0] > 0.495 { 40 } else { 41 }).collect::<Vec<u8>>();
    assert!(classes::set(&source, found));
    let mut job = job(&source, folder.path(), 1.0);
    job.rules[7] = Rule::LeftOut;
    let outcome = done(&job);
    assert!(outcome.classes_written && outcome.newer && outcome.weeded.left_out > 1800);
    let written = classes::of(&job.to, &outcome.cloud).expect("classes");
    let count = |class: u8| written.values.iter().filter(|c| **c == class).count();
    assert_eq!(count(40) + count(41), written.values.len());
    assert!(count(40) > 100 && count(41) > 100);
    // nothing but left out
    job.rules = [Rule::LeftOut; 256];
    job.to = folder.path().join("none.las");
    assert!(matches!(run(&job, &Progress::default()), Some(Answer::Nothing)) && !job.to.exists());
    let _ = std::fs::remove_file(source);
}

#[test]
fn a_run_that_is_stopped_leaves_no_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let source = yard("weed-stop.las");
    let progress = Progress::default();
    progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(run(&job(&source, folder.path(), 1.0), &progress).is_none());
    assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 0);
    let _ = std::fs::remove_file(source);
}

/// A copy to save the classes in: nothing typed is needed, no rule holds, and
/// a point that the file marks as withheld is there too.
#[test]
fn a_copy_has_every_point_with_the_classes_of_now() {
    let folder = tempfile::tempdir().expect("a folder");
    let source = yard("weed-every.las");
    // the first point withheld: the top bit of its class in this format
    let mut bytes = std::fs::read(&source).expect("the yard");
    let start = u32::from_le_bytes([bytes[96], bytes[97], bytes[98], bytes[99]]) as usize;
    bytes[start + 15] |= 128;
    std::fs::write(&source, &bytes).expect("the yard");
    let shown = point_cloud::load(&source).expect("the yard");
    assert_eq!(shown.positions.len(), 9999);
    let mut every = typed(&[]);
    assert_eq!(every.wanted(), Err(Wrong::Missing(Field::Spacing)));
    every.every = true;
    assert_eq!(every.wanted(), Ok(None));
    let mut job = Job { options: None, rules: [Rule::LeftOut; 256], ..job(&source, folder.path(), 1.0) };
    // as they are in the file, to the last bit
    let plain = done(&job);
    assert!(plain.every && !plain.classes_written && !plain.newer);
    assert_eq!(std::fs::read(&job.to).expect("the copy")[start..], bytes[start..]);
    // own numbers, one after the other over the whole cloud
    let found: Vec<u8> = (0..9999).map(|i| (64 + i % 192) as u8).collect();
    assert!(classes::set(&source, found.clone()));
    job.to = folder.path().join("own.las");
    let own = done(&job);
    assert!(own.classes_written && own.newer);
    assert_eq!((own.weeded.kept.len(), own.withheld, own.cloud.total), (10_000, 1, 10_000));
    assert!(own.cloud.positions == shown.positions, "the same points in the same order");
    let written = classes::of(&job.to, &own.cloud).expect("classes");
    assert!(*written.values == found);
    assert!(std::fs::read(&source).expect("the yard") == bytes);
    let _ = std::fs::remove_file(source);
}
