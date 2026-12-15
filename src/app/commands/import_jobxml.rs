//! IMPORTJOBXML: COGO points from the reduced points of a Trimble JobXML
//! (`.jxl`) file, in measurement order, as one undo step (#4613).
//!
//! The file is read by `ocs_survey::jobxml` and left as it is; the drawing
//! only gets the points. Each point's raw description is its field code
//! with its control words, so PROCESSLINEWORK can join them.

use document::classes::civil as c3d;
use document::types::Vector3;
use iced::Task;
use ocs_survey::PointSource;

mod features;

use super::point_status::{self, Status};
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use std::collections::{HashMap, HashSet};

fn start_importjobxml(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    // Not trimmed at the end: a bare Enter at the file name step leaves an
    // empty name, which ends the command.
    let mut words = command_text.trim_start().splitn(2, char::is_whitespace);
    let _verb = words.next();
    match words.next().map(|p| p.trim().trim_matches('"').to_string()) {
        Some(path) if path.is_empty() => Some(Task::none()),
        Some(path) => {
            app.import_jobxml(i, &path);
            Some(Task::none())
        }
        None if !crate::sys::file_dia() => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "IMPORTJOBXML",
                "Enter JobXML file name:",
            );
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        None => {
            let filters = vec![(
                crate::t!("JobXML files (*.jxl)").into_owned(),
                vec!["jxl".to_string(), "xml".to_string()],
            )];
            let title = crate::t!("Import JobXML").into_owned();
            Some(Task::perform(
                super::dgn_import::pick(title, filters),
                |path| match path {
                    Some(path) => Message::Command(format!("IMPORTJOBXML {path}")),
                    None => Message::Noop,
                },
            ))
        }
    }
}

/// The COGO point number and name of each JobXML point name in `names`.
/// A whole number the drawing does not use is the point's number. Any
/// other name (text, or a number already used) is kept as the point's name
/// (unless the drawing has it already, case ignored) and the point takes a
/// number after all the drawing's and the file's numbers, so a station
/// named `STN1` never pushes the numbered shots along.
fn numbering(
    names: &[&str],
    numbers: &HashSet<u32>,
    used_names: &HashSet<String>,
) -> Vec<(u32, Option<String>)> {
    let mut taken = numbers.clone();
    let own: Vec<Option<u32>> = names
        .iter()
        .map(|name| {
            name.parse::<u32>()
                .ok()
                .filter(|n| *n > 0 && *n <= i32::MAX as u32 && taken.insert(*n))
        })
        .collect();
    let mut next = taken.iter().max().map_or(1, |m| m.saturating_add(1));
    let mut used_names = used_names.clone();
    names
        .iter()
        .zip(own)
        .map(|(name, own)| match own {
            Some(n) => (n, None),
            None => {
                let n = next;
                next = next.saturating_add(1);
                let name = Some(name.to_string())
                    .filter(|s| !s.trim().is_empty() && used_names.insert(s.to_lowercase()));
                (n, name)
            }
        })
        .collect()
}

/// A point group of `numbers` named `name`, or `name (2)`, `name (3)` ...
/// when the drawing has that name (the same file imported again).
fn add_group(
    doc: &mut document::Document,
    name: &str,
    file: &str,
    numbers: &[u32],
) -> Result<String, String> {
    let description = crate::tf!("Points imported from {}", file);
    let mut last = String::new();
    for k in 1..=99 {
        let candidate = if k == 1 {
            name.to_string()
        } else {
            format!("{name} ({k})")
        };
        match c3d::add_point_group(doc, &candidate, Some(&description), numbers) {
            Ok(_) => return Ok(candidate),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// A drawing point a file's point of the same name lands on.
#[derive(Debug, Clone)]
struct Known {
    number: u32,
    handle: document::Handle,
    status: Option<Status>,
    position: Vector3,
    description: Option<String>,
}

/// How a point is known by name: its name, or for a point without one
/// (IMPORTJOBXML's numbered shots) its number; case ignored.
fn identity(name: Option<&str>, number: u32) -> String {
    name.map_or_else(|| number.to_string(), str::to_lowercase)
}

/// At most `max` names, then how many more.
fn listed(names: &[String], max: usize) -> String {
    let mut s = names
        .iter()
        .take(max)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > max {
        s.push_str(&crate::tf!(" and {} more", names.len() - max));
    }
    s
}

impl OpenCADStudio {
    /// The reduced points of the JobXML file at `path` as COGO points on
    /// the point creation layer, in measurement order. A point whose name
    /// the drawing has already (another day's file, or this file imported
    /// again) is updated, not duplicated, when the file's coordinates are
    /// as good or better by coordinate status (Control, Adjusted,
    /// Surveyed, Keyed in); otherwise the drawing's are kept.
    pub(crate) fn import_jobxml(&mut self, i: usize, path: &str) {
        let Some(bytes) = crate::scene::model::pdf_raster::source_bytes(path) else {
            self.command_line
                .push_error(&crate::tf!("Unable to read the JobXML file: {}", path));
            return;
        };
        let job = match ocs_survey::jobxml::read(&String::from_utf8_lossy(&bytes)) {
            Ok(job) => job,
            Err(e) => {
                self.command_line
                    .push_error(&crate::tf!("Unable to read the JobXML file: {}", e));
                return;
            }
        };
        if job.points.is_empty() {
            self.command_line.push_info(&crate::t!(
                "IMPORTJOBXML: the file has no points to import."
            ));
            return;
        }
        self.push_undo_snapshot(i, "IMPORTJOBXML");
        let layer = super::point_tools::point_layer(
            &self.tabs[i].scene.session.document,
            self.tabs[i].active_layer.clone(),
        );
        let file = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.to_string(), |f| f.to_string_lossy().into_owned());
        let scene = &mut self.tabs[i].scene;
        // The status property first, so the drawing's statuses can be read.
        let status_key = point_status::ensure(&mut scene.session.document);
        let source_key = point_status::ensure_source(&mut scene.session.document);
        for e in [&status_key, &source_key]
            .into_iter()
            .filter_map(|k| k.as_ref().err())
        {
            self.command_line.push_error(e);
        }
        let status_key = status_key.ok();
        let source_key = source_key.ok();

        // The drawing's points by name (a named point wins over an unnamed
        // one numbered the same).
        let doc = &scene.session.document;
        let existing = c3d::cogo_points(doc);
        let handles: HashMap<u32, document::Handle> = doc
            .entities()
            .filter_map(|e| {
                Some((
                    crate::modules::civil::traverse_pick::cogo_number(e)?,
                    e.common().handle,
                ))
            })
            .collect();
        let mut known: HashMap<String, Known> = HashMap::new();
        let mut by_name: Vec<&c3d::CogoPoint> = existing.iter().collect();
        by_name.sort_by_key(|p| p.name.is_some());
        for p in by_name {
            let Some(&handle) = handles.get(&p.number) else {
                continue;
            };
            known.insert(
                identity(p.name.as_deref(), p.number),
                Known {
                    number: p.number,
                    handle,
                    status: status_key.as_deref().and_then(|k| point_status::of(p, k)),
                    position: p.position,
                    description: p.description.clone(),
                },
            );
        }

        // Numbers for the names the drawing does not have yet, each once.
        let numbers: HashSet<u32> = existing.iter().map(|p| p.number).collect();
        let used_names: HashSet<String> = existing
            .iter()
            .filter_map(|p| p.name.as_ref())
            .map(|n| n.to_lowercase())
            .collect();
        let mut seen = HashSet::new();
        let fresh: Vec<&str> = job
            .points
            .iter()
            .map(|p| p.name.as_str())
            .filter(|n| !known.contains_key(&n.to_lowercase()) && seen.insert(n.to_lowercase()))
            .collect();
        let numbering: HashMap<String, (u32, Option<String>)> = fresh
            .iter()
            .map(|n| n.to_lowercase())
            .zip(numbering(&fresh, &numbers, &used_names))
            .collect();
        let renamed = fresh
            .iter()
            .filter(|n| {
                let (number, _) = numbering[&n.to_lowercase()];
                n.parse::<u32>().ok() != Some(number)
            })
            .count();

        let mut changes = Vec::new();
        let mut created = 0;
        let mut updated: Vec<String> = Vec::new();
        let mut feature_updates: Vec<String> = Vec::new();
        let mut coordinate_updates: Vec<String> = Vec::new();
        let mut unchanged = 0;
        let mut kept: Vec<String> = Vec::new();
        let mut group_numbers: Vec<u32> = Vec::new();
        for p in &job.points {
            let doc = &mut scene.session.document;
            let status = Status::of_job_point(p);
            let description = Some(p.code.as_str()).filter(|c| !c.is_empty());
            let id = p.name.to_lowercase();
            let handle = match known.get(&id).cloned() {
                Some(old) => {
                    if !group_numbers.contains(&old.number) {
                        group_numbers.push(old.number);
                    }
                    if !point_status::replaces(old.status, status) {
                        kept.push(format!(
                            "{} ({})",
                            p.name,
                            old.status.map_or("", Status::label)
                        ));
                        continue;
                    }
                    // Preflight before touching this point, even when only
                    // its feature snapshot has changed.
                    let snapshot = match features::prepare(doc, Some(old.handle), p.features.as_deref()) {
                        Ok(snapshot) => snapshot,
                        Err(e) => {
                            self.command_line.push_error(&crate::tf!(
                                "IMPORTJOBXML: point {}: {}", p.name, e
                            ));
                            continue;
                        }
                    };
                    // A 2D record keeps the drawing's elevation.
                    let at = Vector3::new(p.east, p.north, p.elevation.unwrap_or(old.position.z));
                    let description = description.map(str::to_string).or(old.description.clone());
                    let same = at == old.position
                        && description == old.description
                        && (status.is_none() || status == old.status);
                    if same {
                        if let Some(snapshot) = snapshot {
                            if let Err(e) = features::write(doc, old.handle, snapshot) {
                                self.command_line.push_error(&crate::tf!(
                                    "IMPORTJOBXML: point {}: {}", p.name, e
                                ));
                                continue;
                            }
                            if !updated.contains(&p.name) {
                                updated.push(p.name.clone());
                            }
                            if !feature_updates.contains(&p.name) {
                                feature_updates.push(p.name.clone());
                            }
                            changes.push((old.handle, crate::scene::ChangeKind::Modified));
                        } else {
                            unchanged += 1;
                        }
                        // Feature-only changes do not replace coordinate provenance.
                        continue;
                    }
                    if let Err(e) =
                        c3d::set_cogo_point(doc, old.handle, old.number, at, description.as_deref())
                    {
                        self.command_line.push_error(&e.to_string());
                        continue;
                    }
                    if let Some(snapshot) = snapshot {
                        if let Err(e) = features::write(doc, old.handle, snapshot) {
                            self.command_line.push_error(&crate::tf!(
                                "IMPORTJOBXML: point {}: {}", p.name, e
                            ));
                            continue;
                        }
                    }
                    known.insert(
                        id,
                        Known {
                            status: status.or(old.status),
                            position: at,
                            description,
                            ..old.clone()
                        },
                    );
                    if !updated.contains(&p.name) {
                        updated.push(p.name.clone());
                    }
                    if !coordinate_updates.contains(&p.name) {
                        coordinate_updates.push(p.name.clone());
                    }
                    changes.push((old.handle, crate::scene::ChangeKind::Modified));
                    old.handle
                }
                None => {
                    let snapshot = match features::prepare(doc, None, p.features.as_deref()) {
                        Ok(snapshot) => snapshot,
                        Err(e) => {
                            self.command_line.push_error(&crate::tf!(
                                "IMPORTJOBXML: point {}: {}", p.name, e
                            ));
                            continue;
                        }
                    };
                    let (number, name) = numbering[&id].clone();
                    let at =
                        Vector3::new(p.east, p.north, p.elevation.unwrap_or(c3d::NO_ELEVATION));
                    let handle = match c3d::add_cogo_point(
                        doc,
                        Some(number),
                        at,
                        description,
                        None,
                        Some(&layer),
                    ) {
                        Ok(h) => h,
                        Err(e) => {
                            self.command_line.push_error(&e.to_string());
                            break;
                        }
                    };
                    if let Some(snapshot) = snapshot {
                        if let Err(e) = features::write(doc, handle, snapshot) {
                            self.command_line.push_error(&crate::tf!(
                                "IMPORTJOBXML: point {}: {}", p.name, e
                            ));
                            break;
                        }
                    }
                    if let Some(name) = name {
                        if let Err(e) = c3d::set_cogo_point_name(doc, handle, Some(&name)) {
                            self.command_line.push_error(&e.to_string());
                        }
                    }
                    known.insert(
                        id,
                        Known {
                            number,
                            handle,
                            status,
                            position: at,
                            description: description.map(str::to_string),
                        },
                    );
                    created += 1;
                    group_numbers.push(number);
                    changes.push((handle, crate::scene::ChangeKind::Added));
                    handle
                }
            };
            // Where the point's coordinates now come from.
            if let (Some(key), Some(status)) = (&status_key, status) {
                if let Err(e) = point_status::set(doc, handle, key, status) {
                    self.command_line.push_error(&e);
                }
            }
            if let Some(key) = &source_key {
                if let Err(e) = point_status::set_source(doc, handle, key, &file) {
                    self.command_line.push_error(&e);
                }
            }
        }
        // A point group named after the file holds all its points: those
        // it created, updated, or found better in the drawing.
        let mut group = None;
        if !group_numbers.is_empty() {
            let stem = std::path::Path::new(&file)
                .file_stem()
                .map_or_else(|| file.clone(), |s| s.to_string_lossy().into_owned());
            match add_group(&mut scene.session.document, &stem, &file, &group_numbers) {
                Ok(name) => group = Some(name),
                Err(e) => self.command_line.push_error(&e),
            }
        }
        scene.bump_entities(&changes);
        self.tabs[i].dirty = true;
        self.command_line.push_info(&crate::tf!(
            "IMPORTJOBXML: {} point(s) in the file ({} GNSS, {} total station, {} keyed in or copied): {} created, {} updated, {} already in the drawing unchanged, {} kept (the drawing's are better); {} given a new number (name kept), {} deleted point(s) left out.",
            job.points.len(),
            job.count(PointSource::Gnss),
            job.count(PointSource::TotalStation),
            job.count(PointSource::KeyedIn) + job.count(PointSource::Copied),
            created,
            updated.len(),
            unchanged,
            kept.len(),
            renamed,
            job.deleted
        ));
        if !coordinate_updates.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: updated with this file's coordinates: {}",
                listed(&coordinate_updates, 20)
            ));
        }
        if !feature_updates.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: updated feature attributes: {}",
                listed(&feature_updates, 20)
            ));
        }
        if !kept.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: kept, the drawing's coordinates have a better status: {}",
                listed(&kept, 20)
            ));
        }
        if let Some(group) = group {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: point group {} holds the file's points.",
                group
            ));
        }
        if !job.skipped.is_empty() {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: points without coordinates left out: {}",
                job.skipped.join(", ")
            ));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case("IMPORTJOBXML")),
    start: start_importjobxml,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["IMPORTJOBXML"]
});

#[cfg(test)]
mod tests {
    use super::*;
    use document::EntityType;

    #[test]
    fn numbers_and_names_of_jobxml_points() {
        let numbers: HashSet<u32> = [5u32].into_iter().collect();
        let names: HashSet<String> = ["cp1".to_string()].into_iter().collect();
        let got = numbering(
            &["STN1", "1", "2", "5", "CP1", "0", "01", "100"],
            &numbers,
            &names,
        );
        assert_eq!(
            got,
            [
                (101, Some("STN1".into())), // text: after the highest number (100)
                (1, None),
                (2, None),
                (102, Some("5".into())), // 5 is used in the drawing
                (103, None),             // CP1 is a name the drawing has
                (104, Some("0".into())),
                (105, Some("01".into())), // 1 is taken by point "1"
                (100, None),
            ]
        );
        assert_eq!(
            numbering(&["A"], &HashSet::new(), &HashSet::new()),
            [(1, Some("A".into()))]
        );
    }

    /// `text` written to a file `name` in a folder of `test`'s own.
    fn job_file(test: &str, name: &str, text: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ocs_jobxml_{test}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        file
    }

    const DAY1: &str = include_str!("../../../crates/ocs_survey/tests/data/synthetic_topo.jxl");
    const DAY2: &str = include_str!("../../../crates/ocs_survey/tests/data/synthetic_day2.jxl");

    /// A new drawing with the synthetic JobXML job imported.
    fn app_with_job() -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let file = job_file("one", "synthetic_topo.jxl", DAY1);
        let i = app.active_tab;
        let _ = start_importjobxml(&mut app, &format!("IMPORTJOBXML {}", file.display()), i);
        (app, i)
    }

    #[test]
    fn jobxml_points_in_order_then_linework_then_one_undo() {
        let (mut app, i) = app_with_job();
        assert_eq!(app.command_line.last_error, None);
        let points = c3d::cogo_points(&app.tabs[i].scene.session.document);
        let got: Vec<(u32, Option<&str>, Option<&str>)> = points
            .iter()
            .map(|p| (p.number, p.name.as_deref(), p.description.as_deref()))
            .collect();
        // In measurement order; numbered shots keep their numbers and the
        // named ones take numbers after the highest (100), keeping their names.
        assert_eq!(
            got,
            [
                (101, Some("STN1"), Some("CONTROL")),
                (1, None, Some("TK01 B")),
                (2, None, Some("TK01")),
                (4, None, Some("TK01 E")),
                (102, Some("CP1"), Some("TREE")),
                (100, None, Some("PEG")),
            ]
        );
        assert_eq!(
            (
                points[0].position.x,
                points[0].position.y,
                points[0].position.z
            ),
            (500_000.0, 6_000_000.0, 25.0)
        );
        assert_eq!(
            points[5].position.z,
            c3d::NO_ELEVATION,
            "a 2D point has no elevation"
        );
        let log: String = app
            .command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect();
        assert!(log.contains("6 point(s) in the file (2 GNSS, 2 total station, 2 keyed in or copied): 6 created, 0 updated, 0 already in the drawing unchanged, 0 kept (the drawing's are better); 2 given a new number (name kept), 2 deleted point(s) left out"), "{log}");
        assert!(
            log.contains("points without coordinates left out: NOGRID"),
            "{log}"
        );
        assert!(
            log.contains("point group synthetic_topo holds the file's points"),
            "{log}"
        );

        // The initial import stores only the snapshots supplied by the file.
        let doc = &app.tabs[i].scene.session.document;
        let handle_for = |n| doc.entities().find_map(|e| {
            (crate::modules::civil::traverse_pick::cogo_number(e) == Some(n))
                .then_some(e.common().handle)
        }).unwrap();
        let point = handle_for(1);
        let expected = ocs_survey::jobxml::read(DAY1).unwrap().points[1].features.clone();
        assert_eq!(features::read(doc, point).unwrap(), expected);
        assert_eq!(features::read(doc, handle_for(2)).unwrap(), None);
        let dictionary = doc.extension_dictionary_handle(point).unwrap();
        let record = doc.xrecord(point, "OCS_JOBXML_FEATURES").unwrap().handle;

        // Each point knows its file and, where the file says, its status.
        let source = super::super::point_status::source_key(doc).expect("source property");
        assert!(points.iter().all(|p| p.properties.contains(&(
            source.clone(),
            c3d::PropertyValue::Text("synthetic_topo.jxl".into())
        ))));
        let status = super::super::point_status::key(doc).expect("status property");
        assert_eq!(
            super::super::point_status::of(&points[0], &status),
            Some(super::super::point_status::Status::Control),
            "STN1 is classed Control"
        );

        // The codes join into the kerb line in measurement order.
        let numbers: Vec<u32> = points.iter().map(|p| p.number).collect();
        app.process_linework(i, &numbers);
        let lines: Vec<(String, Vec<[f64; 3]>)> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some((
                    p.common.layer.clone(),
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            lines,
            [(
                "KERB".to_string(),
                vec![
                    [500_010.0, 6_000_010.0, 25.1],
                    [500_010.0, 6_000_020.0, 25.2],
                    [500_010.0, 6_000_030.0, 25.3]
                ]
            )]
        );

        // Undo the linework, then the import: one step each.
        for _ in 0..2 {
            let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        }
        assert!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).is_empty(),
            "one undo takes back every point"
        );
        let doc = &app.tabs[i].scene.session.document;
        assert!(!doc.objects.contains_key(&dictionary));
        assert!(!doc.objects.contains_key(&record));
    }

    fn log(app: &OpenCADStudio) -> String {
        app.command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect()
    }

    /// Number, name, east, status and source file of a drawing point.
    type Row = (u32, Option<String>, f64, Option<Status>, Option<String>);

    /// (number, name, east, status, source file) of each drawing point.
    fn points_of(app: &OpenCADStudio, i: usize) -> Vec<Row> {
        let doc = &app.tabs[i].scene.session.document;
        let status = point_status::key(doc).unwrap();
        let source = point_status::source_key(doc).unwrap();
        c3d::cogo_points(doc)
            .iter()
            .map(|p| {
                let file = p.properties.iter().find_map(|(k, v)| match v {
                    c3d::PropertyValue::Text(t) if *k == source => Some(t.clone()),
                    _ => None,
                });
                (
                    p.number,
                    p.name.clone(),
                    p.position.x,
                    point_status::of(p, &status),
                    file,
                )
            })
            .collect()
    }

    /// Two days sharing control: the second updates the points it has
    /// better or equal coordinates for, keeps the drawing's Control, adds
    /// its new point, and duplicates nothing; then the first day imported
    /// again changes no count and cannot take back the Control.
    #[test]
    fn a_second_day_updates_by_name_and_status() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let day1 = job_file("two", "synthetic_topo.jxl", DAY1);
        let day2 = job_file("two", "synthetic_day2.jxl", DAY2);
        app.import_jobxml(i, &day1.to_string_lossy());
        let first = points_of(&app, i);
        assert_eq!(first.len(), 6);

        app.import_jobxml(i, &day2.to_string_lossy());
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let text = log(&app);
        assert!(
            text.contains("5 point(s) in the file (3 GNSS, 0 total station, 2 keyed in or copied): 1 created, 2 updated, 1 already in the drawing unchanged, 1 kept (the drawing's are better)"),
            "{text}"
        );
        assert!(
            text.contains("updated with this file's coordinates: CP1, 1"),
            "{text}"
        );
        assert!(
            text.contains("kept, the drawing's coordinates have a better status: stn1 (Control)"),
            "{text}"
        );
        assert!(
            text.contains("point group synthetic_day2 holds the file's points"),
            "{text}"
        );
        let second = points_of(&app, i);
        assert_eq!(second.len(), 7, "only 200 is new: {second:?}");
        let find = |v: &[Row], n: u32| v.iter().find(|p| p.0 == n).cloned().unwrap();
        let day = |s: &str| Some(s.to_string());
        // STN1 (101) stays the first day's Control.
        assert_eq!(
            find(&second, 101),
            (
                101,
                day("STN1"),
                500_000.0,
                Some(Status::Control),
                day("synthetic_topo.jxl")
            )
        );
        // CP1 (102) becomes the second day's keyed-in Control.
        assert_eq!(
            find(&second, 102),
            (
                102,
                day("CP1"),
                500_025.985,
                Some(Status::Control),
                day("synthetic_day2.jxl")
            )
        );
        // Point 1 measured again: the newer coordinates.
        assert_eq!(find(&second, 1).2, 500_010.004);
        assert_eq!(find(&second, 1).4, day("synthetic_day2.jxl"));
        assert_eq!(
            find(&second, 200),
            (
                200,
                None,
                500_200.0,
                Some(Status::Surveyed),
                day("synthetic_day2.jxl")
            )
        );

        // The first day again: nothing new, CP1 stays Control, point 1
        // takes the first day's coordinates back.
        app.import_jobxml(i, &day1.to_string_lossy());
        assert_eq!(app.command_line.last_error, None, "{}", log(&app));
        let third = points_of(&app, i);
        assert_eq!(third.len(), 7, "re-importing duplicates nothing");
        assert_eq!(find(&third, 102).2, 500_025.985);
        assert_eq!(find(&third, 102).3, Some(Status::Control));
        assert_eq!(find(&third, 1).2, 500_010.0);
        let text = log(&app);
        assert!(
            text.contains("0 created, 1 updated, 4 already in the drawing unchanged, 1 kept"),
            "{text}"
        );
        assert!(
            text.contains("point group synthetic_topo (2) holds the file's points"),
            "{text}"
        );

        // Each import is one undo step.
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(points_of(&app, i), second);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(points_of(&app, i), first);
    }

    #[test]
    fn jobxml_feature_only_reimport_undo_redo_and_status_policy() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let xml = |class: &str, snapshot: &str| format!(
            r#"<JOBFile><Reductions><Point><Name>1</Name><Code>TREE</Code>
              <Classification>{class}</Classification><SurveyMethod>RTK</SurveyMethod>
              <Grid><East>1</East><North>2</North><Elevation>3</Elevation></Grid>
              {snapshot}</Point></Reductions></JOBFile>"#
        );
        let import = |app: &mut OpenCADStudio, file: &str, class: &str, snapshot: &str| {
            let path = job_file("features", file, &xml(class, snapshot));
            app.import_jobxml(i, &path.to_string_lossy());
            assert_eq!(app.command_line.last_error, None, "{}", log(app));
        };
        let snapshot = |app: &OpenCADStudio| {
            let doc = &app.tabs[i].scene.session.document;
            let handle = doc.entities().find_map(|e| {
                (crate::modules::civil::traverse_pick::cogo_number(e) == Some(1))
                    .then_some(e.common().handle)
            }).unwrap();
            features::read(doc, handle).unwrap()
        };
        let first = r#"<Features><Feature Name="TREE">
          <Attribute><Name> Label </Name><Value> 00123 </Value></Attribute>
          <Attribute><Name> Label </Name><Value>second &amp; ä</Value></Attribute>
          </Feature><Feature Name="TREE"/></Features>"#;
        let second = r#"<Features><Feature Name="TREE">
          <Attribute><Name>Label</Name><Value>changed</Value></Attribute>
          </Feature></Features>"#;
        let read_expected = |value: &str| {
            ocs_survey::jobxml::read(&xml("Control", value)).unwrap().points.remove(0).features
        };

        import(&mut app, "no_features.jxl", "Control", "");
        let coordinates = points_of(&app, i);
        assert_eq!(snapshot(&app), None);
        import(&mut app, "first_features.jxl", "Control", first);
        assert_eq!(snapshot(&app), read_expected(first));
        assert_eq!(points_of(&app, i), coordinates, "feature-only import keeps point provenance");
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(snapshot(&app), None, "undo dictionary and XRecord creation");
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Redo));
        assert_eq!(snapshot(&app), read_expected(first), "redo creates the snapshot");

        import(&mut app, "second_features.jxl", "Control", second);
        assert_eq!(snapshot(&app), read_expected(second));
        assert_eq!(points_of(&app, i), coordinates);
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
        assert_eq!(snapshot(&app), read_expected(first), "undo feature-only replacement");
        let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Redo));
        assert_eq!(snapshot(&app), read_expected(second), "redo feature-only replacement");

        import(&mut app, "same.jxl", "Control", second);
        assert!(log(&app).contains("0 created, 0 updated, 1 already in the drawing unchanged"));
        import(&mut app, "lower.jxl", "Normal", first);
        assert_eq!(snapshot(&app), read_expected(second), "lower status cannot replace features");
        import(&mut app, "absent.jxl", "Control", "");
        assert_eq!(snapshot(&app), read_expected(second), "absent features do not clear");
        import(&mut app, "empty.jxl", "Control", "<Features/>");
        assert_eq!(snapshot(&app), Some(Vec::new()), "explicit empty clears features");
        assert_eq!(points_of(&app, i), coordinates);
    }

    #[test]
    fn a_file_that_is_not_jobxml_is_refused() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let file = std::env::temp_dir().join(format!("ocs_jobxml_bad_{}.jxl", std::process::id()));
        std::fs::write(&file, "<LandXML/>").unwrap();
        let i = app.active_tab;
        app.import_jobxml(i, &file.to_string_lossy());
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("not a JobXML file")),
            "{:?}",
            app.command_line.last_error
        );
        assert!(c3d::cogo_points(&app.tabs[i].scene.session.document).is_empty());
    }
}
