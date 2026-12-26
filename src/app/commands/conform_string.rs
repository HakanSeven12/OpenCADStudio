//! CONFORMSTRING: the string conformance report (kerb, barrier, edge
//! line; #4776). Each COGO point (or each point of a point group) is
//! compared with a design string (a feature line or a 3D polyline): its
//! chainage, its offset square to the string (IN toward the road, OUT
//! away from it) and its level against the string's, less a depth. The
//! report is saved as text and as CSV with the same rows. Nothing in the
//! drawing changes.
//!
//! Bare, the command opens its dialog; with options
//! (`crate::modules::civil::conform_string`) it runs as typed, for
//! scripts. The depth, tolerances and gap are remembered for the next run.

use document::classes::aec::civil as c3d;
use document::{EntityType, Handle};
use iced::Task;
use ocs_survey::conform::{self, string};

use super::conform_surface::{alignments, civil, point_id, safe, today, units};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::conform_string::{parse, Request, Road, NAME};

/// A design string the drawing holds.
struct Candidate {
    /// What the dialog lists.
    label: String,
    /// What the command line names it by: a feature line's name, a 3D
    /// polyline's handle (hex).
    key: String,
    /// What the report's header calls it.
    title: String,
    handle: Handle,
}

/// The drawing's feature lines (by name) and 3D polylines (by handle).
fn candidates(doc: &document::Document) -> Vec<Candidate> {
    let mut lines: Vec<Candidate> = doc
        .entities()
        .filter_map(|e| {
            let name = civil(e, "AECC_FEATURE_LINE")?.feature_line_name()?.0;
            Some(Candidate { label: name.clone(), key: name.clone(), title: name, handle: e.common().handle })
        })
        .collect();
    lines.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    for e in doc.entities() {
        if let EntityType::Polyline3D(p) = e {
            let hex = format!("{:X}", p.common.handle.value());
            lines.push(Candidate {
                label: format!("3D polyline {hex} ({})", p.common.layer),
                key: hex.clone(),
                title: format!("3D polyline {hex} on layer {}", p.common.layer),
                handle: p.common.handle,
            });
        }
    }
    lines
}

/// The string `name` names: a feature line's name, a 3D polyline's
/// handle (`2F1`, `#2F1`, `0x2F1`) or the dialog's label.
fn find<'a>(all: &'a [Candidate], name: &str) -> Option<&'a Candidate> {
    let name = name.trim();
    let hex = name.trim_start_matches('#').trim_start_matches("0x").trim_start_matches("0X");
    all.iter()
        .find(|c| c.key == name || c.label == name)
        .or_else(|| all.iter().find(|c| c.key.eq_ignore_ascii_case(name) || c.label.eq_ignore_ascii_case(name)))
        .or_else(|| all.iter().find(|c| c.key.eq_ignore_ascii_case(hex)))
}

/// The string's vertices (bulges for a feature line's arcs) and whether
/// it is closed.
fn vertices(doc: &document::Document, handle: Handle) -> Option<(Vec<string::Vertex>, bool)> {
    match doc.get_entity(handle)? {
        EntityType::Polyline3D(p) => Some((
            p.vertices.iter().map(|v| string::Vertex { east: v.position.x, north: v.position.y, level: v.position.z, bulge: 0.0 }).collect(),
            p.is_closed(),
        )),
        _ => {
            let points = c3d::feature_line_vertices(doc, handle)?;
            let n = points.len();
            Some((
                points
                    .iter()
                    .enumerate()
                    .map(|(i, v)| string::Vertex {
                        east: v.point.x,
                        north: v.point.y,
                        level: v.point.z,
                        bulge: if i + 1 < n { v.bulge } else { 0.0 },
                    })
                    .collect(),
                false,
            ))
        }
    }
}

/// The default report: beside the drawing, `<drawing> <string>
/// conformance.txt`; none before the drawing is first saved.
fn default_file(current: Option<&std::path::Path>, string: &str) -> Option<String> {
    let path = current?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(path.with_file_name(format!("{} {} conformance.txt", safe(&stem), safe(string))).to_string_lossy().into_owned())
}

fn start_conformstring(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() {
        app.conform_string(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let strings = candidates(doc);
    if strings.is_empty() {
        app.command_line.push_error(&crate::tf!("{}: the drawing has no feature line or 3D polyline to check against.", NAME));
        return Some(Task::none());
    }
    if !crate::sys::file_dia() {
        app.command_line.push_info(&crate::tf!(
            "{}: STRING \"<name>\" [ALIGNMENT \"<name>\"] [GROUP \"<point group>\"] [ROAD LEFT|RIGHT|ALIGNMENT] [DEPTH <d>] [IN <mm>] [OUT <mm>] [ABOVE <mm>] [BELOW <mm>] [START <ch>] [END <ch>] [GAP <d>] [SEARCH <d>] [BY \"<text>\"] [FILE \"<report.txt>\"]",
            NAME
        ));
        return Some(Task::none());
    }
    let alignment_names = alignments(doc).into_iter().map(|(n, _)| n).collect();
    let groups = super::point_tools::point_groups(doc).into_iter().map(|g| g.0).collect();
    let first = &strings[0];
    let file = default_file(app.tabs[i].current_path.as_deref(), &first.key).unwrap_or_default();
    let prefs = &app.prefs;
    app.dialogs.conform_string_dialog = Some(crate::ui::window::conform_string::State {
        string: Some(first.label.clone()),
        strings: strings.iter().map(|c| (c.label.clone(), c.key.clone())).collect(),
        alignments: alignment_names,
        groups,
        alignment: None,
        group: None,
        road: None,
        depth: prefs.conform_string_depth.to_string(),
        inward: prefs.conform_in_mm.to_string(),
        outward: prefs.conform_out_mm.to_string(),
        above: prefs.conform_string_above_mm.to_string(),
        below: prefs.conform_string_below_mm.to_string(),
        start: String::new(),
        end: String::new(),
        gap: prefs.conform_string_gap.to_string(),
        search: String::new(),
        reported_by: String::new(),
        file,
    });
    app.active_modal = Some(crate::app::ModalKind::ConformString);
    Some(Task::none())
}

impl OpenCADStudio {
    /// Writes the string conformance report `request` asks for.
    fn conform_string(&mut self, i: usize, request: &Request) {
        let fail = |app: &mut OpenCADStudio, message: String| app.command_line.push_error(&format!("{NAME}: {message}"));
        let doc = &self.tabs[i].scene.session.document;
        let all = candidates(doc);
        let Some(name) = request.string.clone().or_else(|| (all.len() == 1).then(|| all[0].key.clone())) else {
            return fail(self, crate::t!("name the design string (STRING \"<feature line name or 3D polyline handle>\").").into_owned());
        };
        let Some(chosen) = find(&all, &name) else {
            return fail(self, crate::tf!("no feature line or 3D polyline \"{}\".", name).into_owned());
        };
        let Some(design) = vertices(doc, chosen.handle).and_then(|(v, closed)| string::DesignString::new(&v, closed)) else {
            return fail(self, crate::tf!("\"{}\" has no length to check against.", chosen.title).into_owned());
        };
        let (title, key) = (chosen.title.clone(), chosen.key.clone());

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
        let shots: Vec<string::Shot> = points
            .iter()
            .map(|p| string::Shot {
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
        let undrawn = super::conform_surface::undrawn(doc, alignment.as_ref().map(|(n, _)| n.as_str()), decimals);
        let prefs = &self.prefs;
        let settings = string::Settings {
            depth: request.depth.unwrap_or(prefs.conform_string_depth),
            level: conform::Tolerance {
                above: request.above.unwrap_or(prefs.conform_string_above_mm),
                below: request.below.unwrap_or(prefs.conform_string_below_mm),
            },
            sideways: string::Sideways {
                inward: request.inward.unwrap_or(prefs.conform_in_mm),
                outward: request.outward.unwrap_or(prefs.conform_out_mm),
            },
            road: match request.road {
                Some(Road::Left) => string::RoadSide::Left,
                Some(Road::Right) => string::RoadSide::Right,
                Some(Road::Alignment) | None => string::RoadSide::FromAlignment,
            },
            start: request.start,
            end: request.end,
            gap: request.gap.unwrap_or(prefs.conform_string_gap),
            search: request.search.filter(|d| *d > 0.0),
            mm_per_unit,
        };
        let reader = alignment.as_ref().map(|(_, r)| r as &dyn Fn(f64, f64) -> Option<(f64, f64)>);
        let checked = string::check(&shots, &design, reader, &settings);

        let current = self.tabs[i].current_path.clone();
        let Some(file) = request.file.clone().or_else(|| default_file(current.as_deref(), &key)) else {
            return fail(self, crate::t!("save the drawing first, or give the report's file (FILE \"<report.txt>\").").into_owned());
        };
        let drawing = current
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let header = string::Header {
            date: today(),
            drawing,
            string: title,
            alignment: alignment.as_ref().map(|(n, _)| n.clone()),
            points: points_label,
            unit: unit.to_string(),
            reported_by: request.reported_by.clone(),
        };
        let mut report = string::report(&checked, design.length(), &header, &settings, decimals);
        report.notes.extend(undrawn.iter().cloned());
        let text_path = std::path::PathBuf::from(&file);
        let csv_path = text_path.with_extension("csv");
        let written = std::fs::write(&text_path, conform::text(&report)).and_then(|()| std::fs::write(&csv_path, conform::csv(&report)));
        if let Err(e) = written {
            return fail(self, crate::tf!("unable to save the report {}: {}", text_path.display(), e).into_owned());
        }

        self.prefs.conform_string_depth = settings.depth;
        self.prefs.conform_string_gap = settings.gap;
        self.prefs.conform_in_mm = settings.sideways.inward;
        self.prefs.conform_out_mm = settings.sideways.outward;
        self.prefs.conform_string_above_mm = settings.level.above;
        self.prefs.conform_string_below_mm = settings.level.below;
        self.save_config();

        let rows = &checked.rows;
        let ok = rows.iter().filter(|r| r.ok()).count();
        let past = rows.iter().filter(|r| r.place != string::Place::On).count();
        let left_out = checked.outside_limits + checked.beyond_search;
        self.command_line.push_info(&crate::tf!(
            "{}: {} shot(s): {} OK, {} not OK, {} past the ends of the string; {} left out.",
            NAME,
            rows.len(),
            ok,
            rows.len() - ok - past,
            past,
            left_out
        ));
        self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text_path.display(), csv_path.display()));
        for note in &undrawn {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_conformstring,
});

inventory::submit!(crate::command::CommandRegistration { names: &["CONFORMSTRING"] });

#[cfg(test)]
#[path = "conform_string_tests.rs"]
mod tests;
