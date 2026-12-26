//! CONFORMSURFACE: the pavement / surface conformance report (#4776).
//! Each COGO point (or each point of a point group) is compared with the
//! design TIN surface's level at the same spot, less a depth, and the
//! report is saved as text and as CSV with the same rows. Nothing in the
//! drawing changes.
//!
//! Bare, the command opens its dialog; with options
//! (`crate::modules::civil::conform`) it runs as typed, for scripts. The
//! depth and tolerances are remembered for the next run.

use document::classes::aec::civil as c3d;
use document::entities::ExtendedEntityData;
use document::{EntityType, Handle};
use iced::Task;
use ocs_survey::conform::{self, surface};

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::conform::{parse, Request, NAME};

/// The name a point is reported by: its name, else its number.
pub(super) fn point_id(p: &c3d::CogoPoint) -> String {
    p.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| p.number.to_string())
}

pub(super) fn civil<'a>(e: &'a EntityType, dxf_name: &str) -> Option<&'a document::classes::ToolsetEntity> {
    let EntityType::Extended(x) = e else { return None };
    let ExtendedEntityData::Civil(a) = &x.data else { return None };
    (a.dxf_name == dxf_name).then_some(a)
}

/// The drawing's alignments: name and handle.
pub(super) fn alignments(doc: &document::Document) -> Vec<(String, Handle)> {
    doc.entities()
        .filter_map(|e| civil(e, "AECC_ALIGNMENT").map(|a| (a.alignment_name().unwrap_or_default(), e.common().handle)))
        .collect()
}

/// What the undrawn parts of the alignment named `name` mean for a check,
/// one line each, its chainages to `decimals`: none when every part is
/// drawn (or no alignment is used).
pub(super) fn undrawn(doc: &document::Document, name: Option<&str>, decimals: usize) -> Vec<String> {
    name.and_then(|name| alignments(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)))
        .and_then(|(_, h)| doc.get_entity(h))
        .map(|e| crate::modules::civil::point_alignment::undrawn_notes(e, &|s| format!("{s:.decimals$}")))
        .unwrap_or_default()
}

/// The names the dialog offers: surfaces, alignments and point groups.
fn choices(doc: &document::Document) -> (Vec<String>, Vec<String>, Vec<String>) {
    let surfaces = super::surfaces::surfaces(doc).into_iter().map(|(n, _)| n).collect();
    let alignments = alignments(doc).into_iter().map(|(n, _)| n).collect();
    let groups = super::point_tools::point_groups(doc).into_iter().map(|g| g.0).collect();
    (surfaces, alignments, groups)
}

/// Millimetres in a drawing unit, and the unit's mark, from the drawing's
/// insertion units; a unitless drawing is taken as metres.
pub(super) fn units(insertion_units: i16) -> (f64, &'static str) {
    match insertion_units {
        1 => (25.4, "in"),
        2 => (304.8, "ft"),
        4 => (1.0, "mm"),
        5 => (10.0, "cm"),
        6 => (1000.0, "m"),
        21 => (1200.0 / 3.937, "ft"),
        _ => (1000.0, ""),
    }
}

/// A file name piece made safe for any file system.
pub(super) fn safe(name: &str) -> String {
    name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect::<String>().trim().to_string()
}

/// The default report: beside the drawing, `<drawing> <surface>
/// conformance.txt`; none before the drawing is first saved.
fn default_file(current: Option<&std::path::Path>, surface: &str) -> Option<String> {
    let path = current?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(path.with_file_name(format!("{} {} conformance.txt", safe(&stem), safe(surface))).to_string_lossy().into_owned())
}

/// Today's local date, `yyyy-mm-dd`.
pub(super) fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local = secs as f64 + crate::entities::field::utc_offset_days_at(secs) * 86_400.0;
    conform::iso_date((local / 86_400.0).floor() as i64)
}

fn start_conformsurface(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() {
        app.conform_surface(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let (surfaces, alignments, groups) = choices(doc);
    if surfaces.is_empty() {
        app.command_line.push_error(&crate::tf!("{}: the drawing has no surface to check against.", NAME));
        return Some(Task::none());
    }
    if !crate::sys::file_dia() {
        app.command_line.push_info(&crate::tf!(
            "{}: SURFACE \"<name>\" [ALIGNMENT \"<name>\"] [GROUP \"<point group>\"] [DEPTH <d>] [ABOVE <mm>] [BELOW <mm>] [BY \"<text>\"] [FILE \"<report.txt>\"]",
            NAME
        ));
        return Some(Task::none());
    }
    let surface = surfaces.first().cloned();
    let file = surface.as_deref().and_then(|s| default_file(app.tabs[i].current_path.as_deref(), s)).unwrap_or_default();
    app.dialogs.conform_surface_dialog = Some(crate::ui::window::conform_surface::State {
        surfaces,
        alignments,
        groups,
        surface,
        alignment: None,
        group: None,
        depth: app.prefs.conform_depth.to_string(),
        above: app.prefs.conform_above_mm.to_string(),
        below: app.prefs.conform_below_mm.to_string(),
        reported_by: String::new(),
        file,
    });
    app.active_modal = Some(crate::app::ModalKind::ConformSurface);
    Some(Task::none())
}

impl OpenCADStudio {
    /// Writes the surface conformance report `request` asks for.
    fn conform_surface(&mut self, i: usize, request: &Request) {
        let fail = |app: &mut OpenCADStudio, message: String| app.command_line.push_error(&format!("{NAME}: {message}"));
        let doc = &self.tabs[i].scene.session.document;
        let surfaces = super::surfaces::surfaces(doc);
        let Some(surface_name) = request.surface.clone().or_else(|| (surfaces.len() == 1).then(|| surfaces[0].0.clone())) else {
            return fail(self, crate::t!("name the design surface (SURFACE \"<name>\").").into_owned());
        };
        let Some((surface_name, handle)) = surfaces.iter().find(|(n, _)| n.eq_ignore_ascii_case(&surface_name)).cloned() else {
            return fail(self, crate::tf!("no surface named \"{}\".", surface_name).into_owned());
        };
        let tin = crate::entities::civil::current_tin(doc, Handle::new(handle));
        let triangles: Option<Vec<[[f64; 3]; 3]>> = tin.map(|tin| tin.visible_triangles().map(|t| t.map(|v| [v.x, v.y, v.z])).collect());
        let Some(triangles) = triangles.filter(|t| !t.is_empty()) else {
            return fail(self, crate::tf!("\"{}\" is not a TIN surface with triangles.", surface_name).into_owned());
        };
        let tin = surface::Tin::new(triangles);

        let alignment = match &request.alignment {
            None => None,
            Some(name) => {
                let found = alignments(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(n, h)| {
                    let reader = crate::modules::civil::point_alignment::station_offset_reader(doc.get_entity(h)?)?;
                    Some((n, reader))
                });
                match found {
                    Some(pair) => Some(pair),
                    None => return fail(self, crate::tf!("no alignment named \"{}\".", name).into_owned()),
                }
            }
        };

        let mut points = c3d::cogo_points(doc);
        let points_label = match &request.group {
            None => crate::t!("All points").into_owned(),
            Some(name) => {
                let Some(group) = super::point_tools::point_groups(doc).into_iter().find(|g| g.0.eq_ignore_ascii_case(name)) else {
                    return fail(self, crate::tf!("no point group named \"{}\".", name).into_owned());
                };
                points.retain(|p| group.2.contains(&p.number));
                group.0
            }
        };
        if points.is_empty() {
            return fail(self, crate::t!("no COGO points to check.").into_owned());
        }
        let shots: Vec<surface::Shot> = points
            .iter()
            .map(|p| surface::Shot {
                id: point_id(p),
                east: p.position.x,
                north: p.position.y,
                level: (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z),
            })
            .collect();

        let (mm_per_unit, unit) = units(doc.header.insertion_units);
        let decimals = doc.header.linear_unit_precision.clamp(0, 8) as usize;
        // Points across from a part of the alignment that is not drawn have
        // no chainage: the report says which part.
        let undrawn = undrawn(doc, alignment.as_ref().map(|(n, _)| n.as_str()), decimals);
        let settings = surface::Settings {
            depth: request.depth.unwrap_or(self.prefs.conform_depth),
            tolerance: conform::Tolerance {
                above: request.above.unwrap_or(self.prefs.conform_above_mm),
                below: request.below.unwrap_or(self.prefs.conform_below_mm),
            },
            mm_per_unit,
        };
        let reader = alignment.as_ref().map(|(_, r)| r as &dyn Fn(f64, f64) -> Option<(f64, f64)>);
        let rows = surface::check(&shots, &tin, reader, &settings);

        let current = self.tabs[i].current_path.clone();
        let Some(file) = request.file.clone().or_else(|| default_file(current.as_deref(), &surface_name)) else {
            return fail(self, crate::t!("save the drawing first, or give the report's file (FILE \"<report.txt>\").").into_owned());
        };
        let drawing = current
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let header = surface::Header {
            date: today(),
            drawing,
            surface: surface_name,
            alignment: alignment.as_ref().map(|(n, _)| n.clone()),
            points: points_label,
            unit: unit.to_string(),
            reported_by: request.reported_by.clone(),
        };
        let mut report = surface::report(&rows, &header, &settings, decimals);
        report.notes.extend(undrawn.iter().cloned());
        let text_path = std::path::PathBuf::from(&file);
        let csv_path = text_path.with_extension("csv");
        let written = std::fs::write(&text_path, conform::text(&report)).and_then(|()| std::fs::write(&csv_path, conform::csv(&report)));
        if let Err(e) = written {
            return fail(self, crate::tf!("unable to save the report {}: {}", text_path.display(), e).into_owned());
        }

        self.prefs.conform_depth = settings.depth;
        self.prefs.conform_above_mm = settings.tolerance.above;
        self.prefs.conform_below_mm = settings.tolerance.below;
        self.save_config();

        let count = |o: surface::Outcome| rows.iter().filter(|r| r.outcome == o).count();
        use conform::Verdict::*;
        self.command_line.push_info(&crate::tf!(
            "{}: {} shot(s): {} inside, {} high, {} low, {} off the surface, {} with no level.",
            NAME,
            rows.len(),
            count(surface::Outcome::Checked(Within)),
            count(surface::Outcome::Checked(Above)),
            count(surface::Outcome::Checked(Below)),
            count(surface::Outcome::OffSurface),
            count(surface::Outcome::NoLevel)
        ));
        self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text_path.display(), csv_path.display()));
        for note in &undrawn {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_conformsurface,
});

inventory::submit!(crate::command::CommandRegistration { names: &["CONFORMSURFACE"] });

#[cfg(test)]
#[path = "conform_surface_tests.rs"]
mod tests;
