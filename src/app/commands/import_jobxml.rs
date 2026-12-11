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

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use std::collections::HashSet;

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

impl OpenCADStudio {
    /// The reduced points of the JobXML file at `path` as COGO points on
    /// the point creation layer, in measurement order.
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
        let scene = &mut self.tabs[i].scene;
        let existing = c3d::cogo_points(&scene.session.document);
        let numbers: HashSet<u32> = existing.iter().map(|p| p.number).collect();
        let used_names: HashSet<String> = existing
            .iter()
            .filter_map(|p| p.name.as_ref())
            .map(|n| n.to_lowercase())
            .collect();
        let names: Vec<&str> = job.points.iter().map(|p| p.name.as_str()).collect();
        let numbering = numbering(&names, &numbers, &used_names);
        let renamed = numbering
            .iter()
            .zip(&names)
            .filter(|((n, _), name)| name.parse::<u32>().ok() != Some(*n))
            .count();
        let mut added = Vec::new();
        let mut statuses = Vec::new();
        let mut numbers_added = Vec::new();
        for (p, (number, name)) in job.points.iter().zip(numbering) {
            let doc = &mut scene.session.document;
            let at = Vector3::new(p.east, p.north, p.elevation.unwrap_or(c3d::NO_ELEVATION));
            let description = Some(p.code.as_str()).filter(|c| !c.is_empty());
            let handle =
                match c3d::add_cogo_point(doc, Some(number), at, description, None, Some(&layer)) {
                    Ok(h) => h,
                    Err(e) => {
                        self.command_line.push_error(&e.to_string());
                        break;
                    }
                };
            if let Some(name) = name {
                if let Err(e) = c3d::set_cogo_point_name(doc, handle, Some(&name)) {
                    self.command_line.push_error(&e.to_string());
                }
            }
            numbers_added.push(number);
            if let Some(status) = super::point_status::Status::of_job_point(p) {
                statuses.push((handle, status));
            }
            added.push((handle, crate::scene::ChangeKind::Added));
        }
        // The file the points came from: a point property on each, and a
        // point group named after the file.
        let file = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| path.to_string(), |f| f.to_string_lossy().into_owned());
        let mut group = None;
        if !added.is_empty() {
            let doc = &mut scene.session.document;
            match super::point_status::ensure_source(doc) {
                Ok(key) => {
                    for (handle, _) in &added {
                        if let Err(e) = super::point_status::set_source(doc, *handle, &key, &file) {
                            self.command_line.push_error(&e);
                            break;
                        }
                    }
                }
                Err(e) => self.command_line.push_error(&e),
            }
            let stem = std::path::Path::new(&file)
                .file_stem()
                .map_or_else(|| file.clone(), |s| s.to_string_lossy().into_owned());
            match add_group(doc, &stem, &file, &numbers_added) {
                Ok(name) => group = Some(name),
                Err(e) => self.command_line.push_error(&e),
            }
        }
        // Where each point's coordinates come from, as a point property.
        if !statuses.is_empty() {
            let doc = &mut scene.session.document;
            match super::point_status::ensure(doc) {
                Ok(key) => {
                    for (handle, status) in &statuses {
                        if let Err(e) = super::point_status::set(doc, *handle, &key, *status) {
                            self.command_line.push_error(&e);
                            break;
                        }
                    }
                }
                Err(e) => self.command_line.push_error(&e),
            }
        }
        scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        self.command_line.push_info(&crate::tf!(
            "IMPORTJOBXML: {} point(s) created ({} GNSS, {} total station, {} keyed in or copied), {} given a new number (name kept), {} deleted point(s) left out.",
            added.len(),
            job.count(PointSource::Gnss),
            job.count(PointSource::TotalStation),
            job.count(PointSource::KeyedIn) + job.count(PointSource::Copied),
            renamed,
            job.deleted
        ));
        if let Some(group) = group {
            self.command_line.push_info(&crate::tf!(
                "IMPORTJOBXML: point group {} holds the imported points.",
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

    /// A new drawing with the synthetic JobXML job imported.
    fn app_with_job() -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let dir = std::env::temp_dir().join(format!("ocs_jobxml_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("synthetic_topo.jxl");
        std::fs::write(
            &file,
            include_str!("../../../crates/ocs_survey/tests/data/synthetic_topo.jxl"),
        )
        .unwrap();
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
        assert!(log.contains("6 point(s) created (2 GNSS, 2 total station, 2 keyed in or copied), 2 given a new number (name kept), 2 deleted point(s) left out"), "{log}");
        assert!(
            log.contains("points without coordinates left out: NOGRID"),
            "{log}"
        );
        assert!(
            log.contains("point group synthetic_topo holds the imported points"),
            "{log}"
        );

        // Each point knows its file and, where the file says, its status.
        let doc = &app.tabs[i].scene.session.document;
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
