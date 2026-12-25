//! IMPORTPOINTS: COGO points from a delimited point file (PNEZD and the
//! other point file formats), as one undo step. (#4289)

use document::classes::aec::civil as c3d;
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

/// How many skipped lines, and how many changed numbers and names, the
/// command line lists.
const LISTED: usize = 10;

/// One point read from a line of the file. A point number that is not a
/// whole number above zero is the point's name.
#[derive(Debug, PartialEq)]
struct FilePoint {
    number: Option<u32>,
    name: Option<String>,
    position: [f64; 3],
    description: Option<String>,
    /// The line of the file it stands on, the first is 1.
    line: usize,
}

/// Why a line gives no point.
#[derive(Debug, PartialEq)]
enum Skip {
    Columns,
    NotANumber(String),
}

/// How the fields of a line are told apart.
#[derive(Clone, Copy, PartialEq)]
enum Separator {
    Mark(char),
    Spaces,
}

/// The fields of `line` between `mark`s. A field in double quotes may hold
/// the mark, and two quotes for one.
fn split_marked(line: &str, mark: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut rest = line;
    loop {
        let field = rest.trim_start_matches([' ', '\u{a0}']);
        if let Some((text, after)) = quoted(field, mark) {
            fields.push(text);
            match after {
                Some(after) => rest = after,
                None => return fields,
            }
            continue;
        }
        match field.split_once(mark) {
            Some((text, after)) => {
                fields.push(text.trim().to_string());
                rest = after;
            }
            None => {
                fields.push(field.trim().to_string());
                return fields;
            }
        }
    }
}

/// The text of a field that is in double quotes as a whole, and what
/// follows its mark.
fn quoted(field: &str, mark: char) -> Option<(String, Option<&str>)> {
    let body = field.strip_prefix('"')?;
    let mut from = 0;
    loop {
        let end = from + body[from..].find('"')?;
        let after = &body[end + 1..];
        if after.starts_with('"') {
            from = end + 2;
            continue;
        }
        let after = after.trim_start_matches(' ');
        let after = if after.is_empty() { None } else { Some(after.strip_prefix(mark)?) };
        return Some((body[..end].replace("\"\"", "\"").trim().to_string(), after));
    }
}

/// A finite number. A decimal comma is read only between semicolons, where
/// it cannot be a separator.
fn number(field: &str, separator: Separator) -> Option<f64> {
    let value = if separator == Separator::Mark(';') && !field.contains('.') && field.matches(',').count() == 1 {
        field.replace(',', ".").parse::<f64>()
    } else {
        field.parse::<f64>()
    };
    value.ok().filter(|v| v.is_finite())
}

fn parse_line(line: &str, columns: &[char], separator: Separator) -> Result<FilePoint, Skip> {
    let (fields, join) = match separator {
        Separator::Mark(mark) => (split_marked(line, mark), mark),
        Separator::Spaces => (line.split_whitespace().map(str::to_string).collect(), ' '),
    };
    if fields.len() < columns.len() - usize::from(columns.last() == Some(&'D')) {
        return Err(Skip::Columns);
    }
    let mut point = FilePoint { number: None, name: None, position: [0.0, 0.0, c3d::NO_ELEVATION], description: None, line: 0 };
    for (k, column) in columns.iter().enumerate() {
        let Some(field) = fields.get(k) else { break };
        let value = || number(field, separator).ok_or_else(|| Skip::NotANumber(field.clone()));
        match column {
            'P' => match field.parse::<u32>().ok().filter(|n| *n > 0 && *n <= i32::MAX as u32) {
                Some(n) => point.number = Some(n),
                None => point.name = Some(field.clone()).filter(|n| !n.is_empty()),
            },
            'N' => point.position[1] = value()?,
            'E' => point.position[0] = value()?,
            'Z' if field.is_empty() => {}
            'Z' => point.position[2] = value()?,
            _ => {
                let rest = fields[k..].join(&join.to_string());
                let rest = rest.trim_end_matches(join);
                point.description = Some(rest.to_string()).filter(|d| !d.is_empty());
            }
        }
    }
    Ok(point)
}

/// The points of `text` in `format`, and the lines skipped (headers,
/// comments, lines with a coordinate that is not a number) with the
/// reason. A line is split on commas, semicolons or tabs, whichever gives
/// a point, else on spaces; a description is the rest of the line. An
/// empty level, and a format without one, gives a point with no elevation.
fn parse(text: &str, format: &str) -> (Vec<FilePoint>, Vec<(usize, Skip)>) {
    let columns: Vec<char> = format.chars().collect();
    let mut points = Vec::new();
    let mut skipped = Vec::new();
    for (k, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut reason = None;
        let mut found = None;
        let mut marked = false;
        for separator in [Separator::Mark(','), Separator::Mark(';'), Separator::Mark('\t'), Separator::Spaces] {
            if matches!(separator, Separator::Mark(mark) if !line.contains(mark)) {
                continue;
            }
            // Marks that gave every column leave nothing to find between
            // spaces: numbers in a description would pass for coordinates.
            if separator == Separator::Spaces && marked {
                continue;
            }
            match parse_line(line, &columns, separator) {
                // Tabs that only line the columns up: an empty field is not
                // a missing level when a number follows it.
                Ok(point) if separator == Separator::Mark('\t') && lined_up(line, &columns, &point) => {}
                Ok(point) => {
                    found = Some(point);
                    break;
                }
                // A wrong number says more than too few columns.
                Err(why) => {
                    marked |= why != Skip::Columns && separator != Separator::Mark('\t');
                    if reason.is_none() || (reason == Some(Skip::Columns) && separator != Separator::Spaces) {
                        reason = Some(why);
                    }
                }
            }
        }
        match found {
            Some(point) => points.push(FilePoint { line: k + 1, ..point }),
            None => skipped.push((k + 1, reason.unwrap_or(Skip::Columns))),
        }
    }
    (points, skipped)
}

/// Whether tabs in `line` only line its columns up, so that splitting on
/// each of them loses a value.
fn lined_up(line: &str, columns: &[char], point: &FilePoint) -> bool {
    let fields = split_marked(line, '\t');
    let number_after = |k: usize| fields.get(k + 1).is_some_and(|f| f.parse::<f64>().is_ok());
    let empty = |column: char| columns.iter().position(|c| *c == column).filter(|k| fields.get(*k).is_some_and(|f| f.is_empty()));
    empty('P').is_some() || (point.position[2] == c3d::NO_ELEVATION && empty('Z').is_some_and(number_after))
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
    /// next free one, and a name it has already is left out. Both are
    /// reported, as is every skipped line.
    pub(super) fn import_points(&mut self, i: usize, format: &str, path: &str) {
        crate::servers::allow_chosen(std::path::Path::new(path));
        let Some(bytes) = crate::scene::model::pdf_raster::source_bytes(path) else {
            self.command_line.push_error(&crate::tf!("Unable to read the point file: {}", path));
            return;
        };
        let (mut points, skipped) = parse(&super::attout::decode(&bytes), format);
        // Points with a number first, so that none without one takes a
        // number the file gives to a later point.
        points.sort_by_key(|p| p.number.is_none());
        self.push_undo_snapshot(i, "IMPORTPOINTS");
        let layer = super::point_tools::point_layer(&self.tabs[i].scene.session.document, self.tabs[i].active_layer.clone());
        let scene = &mut self.tabs[i].scene;
        // One pass over the point database for the whole file (#4921): a
        // point at a time read and rewrote it for every point.
        let new: Vec<_> = points
            .iter()
            .map(|p| (p.number, Vector3::new(p.position[0], p.position[1], p.position[2]), p.description.as_deref()))
            .collect();
        let document = &mut scene.session.document;
        let mut names: std::collections::HashSet<String> =
            c3d::cogo_points(document).into_iter().filter_map(|p| p.name).map(|n| n.to_ascii_lowercase()).collect();
        let handles = c3d::create::add_cogo_points(document, &new, Some(&layer)).unwrap_or_else(|e| {
            self.command_line.push_error(&e.to_string());
            Vec::new()
        });
        let mut notes: Vec<(usize, String)> = Vec::new();
        let mut named = Vec::new();
        for (point, handle) in points.iter().zip(&handles) {
            let given = document.get_entity(*handle).and_then(crate::modules::civil::traverse_pick::cogo_number).unwrap_or(0);
            if let Some(number) = point.number.filter(|n| *n != given) {
                notes.push((point.line, crate::tf!("Line {}: number {} is used already, the point is {}.", point.line, number, given).into_owned()));
            }
            let Some(name) = &point.name else { continue };
            if names.insert(name.to_ascii_lowercase()) {
                named.push((*handle, Some(name.as_str())));
            } else {
                notes.push((point.line, crate::tf!("Line {}: name \"{}\" is used already, the point is {} without a name.", point.line, name, given).into_owned()));
            }
        }
        // One pass again: a name at a time rewrote the database for each.
        if let Err(e) = c3d::set_cogo_point_names(document, &named) {
            self.command_line.push_error(&e.to_string());
        }
        let added: Vec<_> = handles.into_iter().map(|h| (h, crate::scene::ChangeKind::Added)).collect();
        scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        self.command_line.push_info(&crate::tf!(
            "IMPORTPOINTS: {} point(s) created, {} line(s) skipped.",
            added.len(),
            skipped.len()
        ));
        let reasons: Vec<String> = skipped
            .into_iter()
            .map(|(line, why)| match why {
                Skip::Columns => crate::tf!("Line {} skipped: not enough columns.", line).into_owned(),
                Skip::NotANumber(text) => crate::tf!("Line {} skipped: \"{}\" is not a number.", line, text).into_owned(),
            })
            .collect();
        notes.sort_by_key(|(line, _)| *line);
        for list in [reasons, notes.into_iter().map(|(_, note)| note).collect()] {
            for line in list.iter().take(LISTED) {
                self.command_line.push_info(line);
            }
            if list.len() > LISTED {
                self.command_line.push_info(&crate::tf!("... and {} more.", list.len() - LISTED));
            }
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case("IMPORTPOINTS")),
    start: start_importpoints,
});

inventory::submit!(crate::command::CommandRegistration { names: &["IMPORTPOINTS"] });

#[cfg(test)]
#[path = "import_points_tests.rs"]
mod file_tests;
