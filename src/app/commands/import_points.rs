//! IMPORTPOINTS: COGO points from a delimited point file (PNEZD and the
//! other point file formats), as one undo step. (#4289)

use document::classes::civil as c3d;
use document::types::Vector3;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, KeywordCommand};

/// The point file formats: each letter a column (Point number, Northing,
/// Easting, Z elevation, raw Description).
const FORMATS: [&str; 8] = ["PNEZD", "PENZD", "PNEZ", "PENZ", "PNE", "PEN", "NEZ", "ENZ"];

/// The file name step of each format, with FILEDIA off.
const FILE_STEPS: [&str; 8] = [
    "IMPORTPOINTS PNEZD",
    "IMPORTPOINTS PENZD",
    "IMPORTPOINTS PNEZ",
    "IMPORTPOINTS PENZ",
    "IMPORTPOINTS PNE",
    "IMPORTPOINTS PEN",
    "IMPORTPOINTS NEZ",
    "IMPORTPOINTS ENZ",
];

/// One point read from a line of the file.
#[derive(Debug, PartialEq)]
struct FilePoint {
    number: Option<u32>,
    position: [f64; 3],
    description: Option<String>,
}

/// The points of `text` in `format`, and how many lines were skipped
/// (headers, comments, lines with a field that is not a number). Comma
/// separated lines split on commas, others on spaces and tabs; a
/// description is the rest of the line.
fn parse(text: &str, format: &str) -> (Vec<FilePoint>, usize) {
    let columns: Vec<char> = format.chars().collect();
    let mut points = Vec::new();
    let mut skipped = 0;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = if line.contains(',') {
            line.split(',').map(str::trim).collect()
        } else {
            line.split_whitespace().collect()
        };
        let mut point = FilePoint { number: None, position: [0.0; 3], description: None };
        let mut ok = fields.len() >= columns.len() - usize::from(columns.last() == Some(&'D'));
        for (k, column) in columns.iter().enumerate() {
            let Some(field) = fields.get(k) else { break };
            let number = || field.parse::<f64>().ok().filter(|v| v.is_finite());
            match column {
                'P' => point.number = field.parse::<u32>().ok().filter(|n| *n > 0).or_else(|| {
                    ok = false;
                    None
                }),
                'N' => point.position[1] = number().unwrap_or_else(|| { ok = false; 0.0 }),
                'E' => point.position[0] = number().unwrap_or_else(|| { ok = false; 0.0 }),
                'Z' => point.position[2] = number().unwrap_or_else(|| { ok = false; 0.0 }),
                _ => {
                    let rest = fields[k..].join(if line.contains(',') { "," } else { " " });
                    point.description = Some(rest).filter(|d| !d.is_empty());
                }
            }
        }
        if ok {
            points.push(point);
        } else {
            skipped += 1;
        }
    }
    (points, skipped)
}

fn start_importpoints(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // Not trimmed at the end: a bare Enter at the file name step leaves an
    // empty name, which ends the command.
    let mut words = command_text.trim_start().splitn(3, char::is_whitespace);
    let _verb = words.next();
    let format = words.next().map(str::to_ascii_uppercase).filter(|f| !f.is_empty());
    let path = words.next().map(|p| p.trim().trim_matches('"').to_string());
    match (format, path) {
        (None, _) => {
            let command = KeywordCommand::new(
                "IMPORTPOINTS",
                "IMPORTPOINTS  Point file format [PNEZD/PENZD/PNEZ/PENZ/PNE/PEN/NEZ/ENZ] <PNEZD>:",
                FORMATS.iter().map(|f| (*f, *f, None)).collect(),
            )
            .with_default("PNEZD");
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some(_), Some(path)) if path.is_empty() => Some(Task::none()),
        (Some(format), _) if !FORMATS.contains(&format.as_str()) => {
            app.command_line.push_error(&crate::tf!("Unknown point file format: {}", format));
            Some(Task::none())
        }
        (Some(format), None) if !crate::sys::file_dia() => {
            let name = FILE_STEPS[FORMATS.iter().position(|f| *f == format).unwrap_or(0)];
            let command = crate::command::FreeTextValuePromptCommand::new(name, "Enter point file name:");
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some(format), None) => {
            let filters = vec![(
                crate::t!("Point files (*.csv; *.txt)").into_owned(),
                vec!["csv".to_string(), "txt".to_string(), "prn".to_string()],
            )];
            let title = crate::t!("Import Points").into_owned();
            Some(Task::perform(super::dgn_import::pick(title, filters), move |path| match path {
                Some(path) => Message::Command(format!("IMPORTPOINTS {format} {path}")),
                None => Message::Noop,
            }))
        }
        (Some(format), Some(path)) => {
            app.import_points(i, &format, &path);
            Some(Task::none())
        }
    }
}

impl OpenCADStudio {
    /// The points of the file at `path` in `format` as COGO points on the
    /// point creation layer; a number the drawing has already takes the
    /// next free one.
    pub(super) fn import_points(&mut self, i: usize, format: &str, path: &str) {
        crate::servers::allow_chosen(std::path::Path::new(path));
        let Some(bytes) = crate::scene::model::pdf_raster::source_bytes(path) else {
            self.command_line.push_error(&crate::tf!("Unable to read the point file: {}", path));
            return;
        };
        let (points, skipped) = parse(&String::from_utf8_lossy(&bytes), format);
        self.push_undo_snapshot(i, "IMPORTPOINTS");
        let layer = super::point_tools::point_layer(&self.tabs[i].scene.session.document, self.tabs[i].active_layer.clone());
        let scene = &mut self.tabs[i].scene;
        // One pass over the point database for the whole file (#4921): a
        // point at a time read and rewrote it for every point.
        let new: Vec<_> = points
            .iter()
            .map(|p| (p.number, Vector3::new(p.position[0], p.position[1], p.position[2]), p.description.as_deref()))
            .collect();
        let added: Vec<_> = match c3d::create::add_cogo_points(&mut scene.session.document, &new, Some(&layer)) {
            Ok(handles) => handles.into_iter().map(|h| (h, crate::scene::ChangeKind::Added)).collect(),
            Err(e) => {
                self.command_line.push_error(&e.to_string());
                Vec::new()
            }
        };
        scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        self.command_line.push_info(&crate::tf!(
            "IMPORTPOINTS: {} point(s) created, {} line(s) skipped.",
            added.len(),
            skipped
        ));
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case("IMPORTPOINTS")),
    start: start_importpoints,
});

inventory::submit!(crate::command::CommandRegistration { names: &["IMPORTPOINTS"] });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_file_lines_in_each_column_order() {
        let (points, skipped) = parse("P,N,E,Z,D\n1,200.5,100.25,10,TREE OAK\n\n2 300 400 5 MH 12\nx,1,2,3\n", "PNEZD");
        assert_eq!(skipped, 2, "the header and the line with a bad number");
        assert_eq!(points[0], FilePoint { number: Some(1), position: [100.25, 200.5, 10.0], description: Some("TREE OAK".into()) });
        assert_eq!(points[1].description.as_deref(), Some("MH 12"));
        let (points, _) = parse("100\t200\t3", "ENZ");
        assert_eq!(points, vec![FilePoint { number: None, position: [100.0, 200.0, 3.0], description: None }]);
        let (points, _) = parse("7,10,20,1", "PENZD");
        assert_eq!(points[0].number, Some(7));
        assert_eq!(points[0].position, [10.0, 20.0, 1.0]);
    }
}
