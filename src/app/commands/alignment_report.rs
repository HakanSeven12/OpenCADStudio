//! ALIGNMENTREPORT: the geometry report of an alignment (its straights,
//! curves and spirals, and the vertical geometry of a layout profile) and a
//! set-out table at an interval and at offsets, shown in a panel and saved
//! as text and CSV. Points at the set-out stations, when asked for, go in
//! the drawing as one undo step.
//!
//! The alignment is read from the drawing
//! (`crate::modules::civil::alignreport::from_drawing`); bare, the command
//! opens its panel; with options (`crate::modules::civil::alignment_report`)
//! it runs as typed and answers in text.

use iced::Task;

use super::conform_surface::alignments;
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::alignment_report::{parse, Request, NAME};
use crate::modules::civil::alignreport::{from_drawing, report, setout::SetoutTable};
use crate::ui::window::alignment_report::{AlignmentReportMsg, Shown, State};

/// What the report worked out.
#[derive(Debug)]
pub(in crate::app) struct Made {
    pub geometry_text: String,
    pub geometry_csv: String,
    pub setout_text: Option<String>,
    pub setout_csv: Option<String>,
    pub table: Option<SetoutTable>,
    /// What should be looked at: what was read another way or left out.
    pub notes: Vec<String>,
}

/// The layout profiles of each alignment of the drawing, by name.
pub(in crate::app) fn profiles_by_alignment(doc: &document::Document) -> Vec<(String, Vec<String>)> {
    alignments(doc)
        .into_iter()
        .map(|(name, handle)| (name, from_drawing::layout_profile_names(doc, handle.value())))
        .collect()
}

/// Works out the reports `r` asks for.
pub(in crate::app) fn work_out(doc: &document::Document, r: &Request) -> Result<Made, String> {
    let options = r.options()?;
    let wanted = r.alignment.as_deref().unwrap_or_default();
    let all = alignments(doc);
    let (_, handle) = all
        .iter()
        .find(|(n, _)| n == wanted)
        .or_else(|| all.iter().find(|(n, _)| n.eq_ignore_ascii_case(wanted)))
        .ok_or_else(|| crate::tf!("no alignment \"{}\" in the drawing.", wanted).into_owned())?;
    let e = doc.get_entity(*handle).ok_or_else(|| crate::tf!("no alignment \"{}\" in the drawing.", wanted).into_owned())?;
    let read = from_drawing::read(doc, e)?;
    let mut alignment = read.alignment;
    // Only the profile asked for is reported; none without one.
    match &r.profile {
        Some(name) => {
            let names: Vec<String> = alignment.profiles.iter().map(|p| p.name.clone()).collect();
            alignment.profiles.retain(|p| p.name.eq_ignore_ascii_case(name));
            if alignment.profiles.is_empty() {
                let listed = if names.is_empty() { crate::t!("none").into_owned() } else { names.join(", ") };
                return Err(crate::tf!("the alignment has no layout profile \"{}\" (it has: {}).", name, listed).into_owned());
            }
            alignment.profiles.truncate(1);
            alignment.profiles[0].name = name.clone();
        }
        None => alignment.profiles.clear(),
    }
    let failed = |e: report::Error| e.to_string();
    let horizontal = &read.horizontal;
    let mut geometry_text = report::geometry_text_of(&alignment, horizontal, &options).map_err(failed)?;
    // What should be known about the reading goes in the report itself.
    if !read.notes.is_empty() {
        let mut head = String::from("NOTES\n");
        for note in &read.notes {
            head.push_str(&format!("- {note}\n"));
        }
        head.push('\n');
        geometry_text.insert_str(0, &head);
    }
    let geometry_csv = report::geometry_csv_of(&alignment, horizontal, &options).map_err(failed)?;
    let (setout_text, setout_csv, table) = match options.setout {
        Some(_) => {
            let table = report::build_setout_of(&alignment, horizontal, &options).map_err(failed)?;
            (Some(report::setout_text_of(&table, &options)), Some(report::setout_csv_of(&table, &options)), Some(table))
        }
        None => (None, None, None),
    };
    Ok(Made { geometry_text, geometry_csv, setout_text, setout_csv, table, notes: read.notes })
}

/// The text file: the geometry report, then the set-out table.
pub(in crate::app) fn text_file(made: &Made) -> String {
    let mut out = made.geometry_text.clone();
    if let Some(setout) = &made.setout_text {
        out.push('\n');
        out.push_str(setout);
    }
    out
}

/// The CSV file: the geometry tables, then the set-out table.
pub(in crate::app) fn csv_file(made: &Made) -> String {
    let mut out = made.geometry_csv.clone();
    if let Some(setout) = &made.setout_csv {
        out.push_str(setout);
    }
    out
}

/// The set-out points as COGO points take them: where, the description
/// (chainage, offset and the key points), and the level, none where the
/// profile gives none.
pub(in crate::app) fn points(table: &SetoutTable, decimals: usize) -> Vec<(glam::DVec3, String, Option<f64>)> {
    let mut out = Vec::new();
    for station in &table.stations {
        for (k, p) in station.points.iter().enumerate() {
            let mut description = format!("CH {} OS {}", report_number(station.chainage, decimals), report_number(p.offset, decimals));
            if k == 0 && !station.key_points.is_empty() {
                description.push(' ');
                description.push_str(&station.key_points.join("/"));
            }
            out.push((glam::DVec3::new(p.easting, p.northing, p.level.unwrap_or(0.0)), description, p.level));
        }
    }
    out
}

fn report_number(v: f64, decimals: usize) -> String {
    crate::modules::civil::alignreport::round::format_number(v, decimals)
}

impl OpenCADStudio {
    /// Runs ALIGNMENTREPORT as `r` asks: works it out, saves the files it
    /// names, and adds the set-out points when POINTS YES, as one undo step.
    /// Returns what it says, and what it worked out.
    pub(in crate::app) fn alignment_report(&mut self, i: usize, r: &Request) -> Result<(Vec<String>, Made), String> {
        let doc = &self.tabs[i].scene.session.document;
        let made = work_out(doc, r)?;
        let mut lines: Vec<String> = made.notes.clone();
        let save = |path: &str, text: String| std::fs::write(path, text).map_err(|e| crate::tf!("unable to save {}: {}", path, e).into_owned());
        if let Some(path) = &r.text {
            save(path, text_file(&made))?;
            lines.push(crate::tf!("Report saved: {}", path).into_owned());
        }
        if let Some(path) = &r.csv {
            save(path, csv_file(&made))?;
            lines.push(crate::tf!("Report saved: {}", path).into_owned());
        }
        if r.points {
            let table = made.table.as_ref().ok_or_else(|| crate::t!("Type the interval of the set-out table.").into_owned())?;
            let decimals = r.decimals.unwrap_or_default();
            let points = points(table, decimals);
            self.push_undo_snapshot(i, NAME);
            for (at, description, level) in &points {
                self.add_created_cogo_point(*at, Some(description.clone()), *level, false);
            }
            self.finish_pending_history(i);
            lines.push(crate::tf!("Added {} set-out point(s).", points.len()).into_owned());
        }
        Ok((lines, made))
    }

    /// Opens the panel with the drawing's alignments and their layout
    /// profiles, the selected alignment chosen.
    pub(in crate::app) fn open_alignment_report(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let profiles = profiles_by_alignment(doc);
        if profiles.is_empty() {
            self.command_line.push_error(&crate::tf!("{}: the drawing has no alignment.", NAME));
            return;
        }
        let set = &self.tabs[i].scene.session.selection_set.selected;
        let chosen = alignments(doc).into_iter().find(|(_, h)| set.contains(h)).map(|(n, _)| n);
        let state = State { profiles, alignment: chosen, ..State::default() };
        self.dialogs.alignment_report_dialog = Some(state);
        self.active_modal = Some(crate::app::ModalKind::AlignmentReport);
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_alignment_report(&mut self, msg: AlignmentReportMsg) -> Task<Message> {
        let i = self.active_tab;
        match msg {
            AlignmentReportMsg::Report => {
                let Some(state) = &self.dialogs.alignment_report_dialog else { return Task::none() };
                let done = state.request().and_then(|r| self.alignment_report(i, &r));
                let shown = match done {
                    Ok((lines, made)) => {
                        lines.iter().for_each(|l| self.command_line.push_info(l));
                        Ok(Shown { geometry: made.geometry_text, setout: made.setout_text, notes: lines })
                    }
                    Err(e) => {
                        self.command_line.push_error(&format!("{NAME}: {e}"));
                        Err(e)
                    }
                };
                if let Some(state) = &mut self.dialogs.alignment_report_dialog {
                    state.shown = Some(shown);
                }
            }
            msg => {
                if let Some(state) = &mut self.dialogs.alignment_report_dialog {
                    state.update(msg);
                }
            }
        }
        Task::none()
    }
}

fn start_alignment_report(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request == Request::default() && crate::sys::file_dia() {
        app.open_alignment_report(i);
        return Some(Task::none());
    }
    if request == Request::default() {
        app.command_line.push_info(&crate::tf!(
            "{}: ALIGNMENT \"<name>\" [PROFILE \"<name>\"] DECIMALS <n> SECONDS <n> [INTERVAL <d> [LEFT \"<d>[@<%>] ...\"] [RIGHT \"<d>[@<%>] ...\"]] [TEXT \"<file.txt>\"] [CSV \"<file.csv>\"] [POINTS YES]",
            NAME
        ));
        return Some(Task::none());
    }
    match app.alignment_report(i, &request) {
        Ok((lines, made)) => {
            lines.iter().for_each(|l| app.command_line.push_info(l));
            if request.text.is_none() && request.csv.is_none() {
                for line in text_file(&made).lines() {
                    app.command_line.push_output(line);
                }
            }
        }
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_alignment_report,
});

inventory::submit!(crate::command::CommandRegistration { names: &["ALIGNMENTREPORT"] });

#[cfg(test)]
#[path = "alignment_report_tests.rs"]
mod tests;
