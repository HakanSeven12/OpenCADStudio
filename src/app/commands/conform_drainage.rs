//! CONFORMDRAINAGE: the drainage conformance report (pipes and pits;
//! #4776). Each COGO point (or each point of a point group) goes to the
//! nearest design pipe (a line, 3D polyline or feature line on a layer,
//! drawn in the flow direction at invert level) and is compared with it:
//! its offset in plan, its level, and the as-built grade from the shot
//! before it against the design grade. Design pits and as-built pits
//! (each a point group, or the COGO points, points and block inserts on a
//! layer) are compared centre to centre. The report is saved
//! as text, with a CSV of each table. Nothing in the drawing changes.
//!
//! Bare, the command opens its dialog; with options
//! (`crate::modules::civil::conform_drainage`) it runs as typed, for
//! scripts. The tolerances, height and search distance are remembered for
//! the next run.

use document::classes::aec::civil as c3d;
use document::EntityType;
use iced::Task;
use ocs_survey::conform::string::{DesignString, Vertex};
use ocs_survey::conform::{self, drainage, drainage_pits};

use super::conform_surface::{civil, point_id, safe, today, units};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::conform_drainage::{parse, Request, Source, NAME};

/// The design pipes on `layer` (case ignored): lines, 3D polylines and
/// feature lines, in drawing order; each with its name and vertices.
fn pipes_on(doc: &document::Document, layer: &str) -> Vec<(String, Vec<Vertex>, bool)> {
    let v = |p: &document::types::Vector3, bulge: f64| Vertex { east: p.x, north: p.y, level: p.z, bulge };
    let mut pipes = Vec::new();
    for e in doc.entities() {
        if !e.common().layer.eq_ignore_ascii_case(layer) {
            continue;
        }
        let hex = format!("{:X}", e.common().handle.value());
        match e {
            EntityType::Line(l) => pipes.push((format!("line {hex}"), vec![v(&l.start, 0.0), v(&l.end, 0.0)], false)),
            EntityType::Polyline3D(p) => {
                pipes.push((format!("3D polyline {hex}"), p.vertices.iter().map(|x| v(&x.position, 0.0)).collect(), p.is_closed()))
            }
            _ => {
                let Some(name) = civil(e, "AECC_FEATURE_LINE").and_then(|f| f.feature_line_name()).map(|n| n.0) else { continue };
                let Some(points) = c3d::feature_line_vertices(doc, e.common().handle) else { continue };
                let n = points.len();
                let vertices = points.iter().enumerate().map(|(i, p)| v(&p.point, if i + 1 < n { p.bulge } else { 0.0 })).collect();
                pipes.push((name, vertices, false));
            }
        }
    }
    pipes
}

/// The layers that hold a line, 3D polyline or feature line, with how
/// many, by name.
fn pipe_layers(doc: &document::Document) -> Vec<(String, usize)> {
    let mut layers: Vec<(String, usize)> = Vec::new();
    for e in doc.entities() {
        let pipe = matches!(e, EntityType::Line(_) | EntityType::Polyline3D(_)) || civil(e, "AECC_FEATURE_LINE").is_some();
        if !pipe {
            continue;
        }
        let layer = &e.common().layer;
        match layers.iter_mut().find(|(l, _)| l == layer) {
            Some(entry) => entry.1 += 1,
            None => layers.push((layer.clone(), 1)),
        }
    }
    layers.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    layers
}

/// The COGO point number `e` draws, if it is a COGO point.
fn cogo_number(e: &EntityType) -> Option<u32> {
    let EntityType::Extended(x) = e else { return None };
    let document::entities::ExtendedEntityData::Civil(a) = &x.data else { return None };
    a.cogo_point_number()
}

/// The layers that hold COGO points, points or block inserts (pits),
/// with how many, by name.
fn pit_layers(doc: &document::Document) -> Vec<(String, usize)> {
    let mut layers: Vec<(String, usize)> = Vec::new();
    for e in doc.entities().filter(|e| matches!(e, EntityType::Point(_) | EntityType::Insert(_)) || cogo_number(e).is_some()) {
        let layer = &e.common().layer;
        match layers.iter_mut().find(|(l, _)| l == layer) {
            Some(entry) => entry.1 += 1,
            None => layers.push((layer.clone(), 1)),
        }
    }
    layers.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    layers
}

/// The COGO points, points and block inserts on `layer` (case ignored)
/// as pits: a COGO point by its point ID, a point by its handle (hex), a
/// block by its name and handle; with the layer's name as the drawing
/// has it.
fn layer_pits(doc: &document::Document, layer: &str) -> Option<(Vec<conform::surface::Shot>, String)> {
    let cogo: std::collections::HashMap<u32, c3d::CogoPoint> = c3d::cogo_points(doc).into_iter().map(|p| (p.number, p)).collect();
    let mut name = None;
    let mut pits = Vec::new();
    for e in doc.entities() {
        if !e.common().layer.eq_ignore_ascii_case(layer) {
            continue;
        }
        let hex = format!("{:X}", e.common().handle.value());
        let (id, at) = match e {
            EntityType::Point(p) => (hex, p.location),
            EntityType::Insert(b) => (format!("{} {hex}", b.block_name), b.insert_point),
            _ => {
                let Some(p) = cogo_number(e).and_then(|n| cogo.get(&n)) else { continue };
                name.get_or_insert_with(|| e.common().layer.clone());
                pits.push(conform::surface::Shot {
                    id: point_id(p),
                    east: p.position.x,
                    north: p.position.y,
                    level: (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z),
                });
                continue;
            }
        };
        name.get_or_insert_with(|| e.common().layer.clone());
        pits.push(conform::surface::Shot { id, east: at.x, north: at.y, level: Some(at.z) });
    }
    Some((pits, name?))
}

/// The default report: beside the drawing, `<drawing> <layer> drainage
/// conformance.txt`; none before the drawing is first saved.
fn default_file(current: Option<&std::path::Path>, layer: &str) -> Option<String> {
    let path = current?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(path.with_file_name(format!("{} {} drainage conformance.txt", safe(&stem), safe(layer))).to_string_lossy().into_owned())
}

/// The pits' CSV beside the report: `<report> pits.csv`.
fn pits_csv(text_path: &std::path::Path) -> std::path::PathBuf {
    let stem = text_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    text_path.with_file_name(format!("{stem} pits.csv"))
}

fn start_conformdrainage(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() {
        app.conform_drainage(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let layers = pipe_layers(doc);
    if layers.is_empty() {
        app.command_line.push_error(&crate::tf!("{}: the drawing has no line, 3D polyline or feature line to use as a pipe.", NAME));
        return Some(Task::none());
    }
    if !crate::sys::file_dia() {
        app.command_line.push_info(&crate::tf!(
            "{}: LAYER \"<layer>\" [GROUP \"<pipe shots>\"] [PITS \"<group>\" | PITSLAYER \"<layer>\"] [PITSHOTS \"<group>\" | PITSHOTSLAYER \"<layer>\"] [PLAN <mm>] [ABOVE <mm>] [BELOW <mm>] [GRADE <%>] [HEIGHT <d>] [SEARCH <d>] [PITPLAN <mm>] [PITLEVEL <mm>] [BY \"<text>\"] [FILE \"<report.txt>\"]",
            NAME
        ));
        return Some(Task::none());
    }
    let groups = super::point_tools::point_groups(doc).into_iter().map(|g| g.0).collect();
    let pit_layers = pit_layers(doc);
    let file = default_file(app.tabs[i].current_path.as_deref(), &layers[0].0).unwrap_or_default();
    let prefs = &app.prefs;
    app.dialogs.conform_drainage_dialog = Some(crate::ui::window::conform_drainage::State {
        layer: Some(layers[0].0.clone()),
        layers,
        groups,
        pit_layers,
        group: None,
        pits: None,
        pit_shots: None,
        plan: prefs.conform_drainage_plan_mm.to_string(),
        above: prefs.conform_drainage_above_mm.to_string(),
        below: prefs.conform_drainage_below_mm.to_string(),
        grade: prefs.conform_drainage_grade.to_string(),
        height: prefs.conform_drainage_height.to_string(),
        search: prefs.conform_drainage_search.to_string(),
        pit_plan: prefs.conform_pit_plan_mm.to_string(),
        pit_level: prefs.conform_pit_level_mm.to_string(),
        reported_by: String::new(),
        file,
    });
    app.active_modal = Some(crate::app::ModalKind::ConformDrainage);
    Some(Task::none())
}

/// The COGO points of point group `name` (all points for none) as shots,
/// with what the report calls them; an error naming the group when there
/// is none by that name.
fn shots(doc: &document::Document, name: Option<&str>) -> Result<(Vec<conform::surface::Shot>, String), String> {
    let mut points = c3d::cogo_points(doc);
    let label = match name {
        None => crate::t!("All points").into_owned(),
        Some(name) => {
            let Some(group) = super::point_tools::point_groups(doc).into_iter().find(|g| g.0.eq_ignore_ascii_case(name)) else {
                return Err(crate::tf!("no point group named \"{}\".", name).into_owned());
            };
            points.retain(|p| group.2.contains(&p.number));
            group.0
        }
    };
    let shots = points
        .iter()
        .map(|p| conform::surface::Shot {
            id: point_id(p),
            east: p.position.x,
            north: p.position.y,
            level: (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z),
        })
        .collect();
    Ok((shots, label))
}

impl OpenCADStudio {
    /// Writes the drainage conformance report `request` asks for.
    fn conform_drainage(&mut self, i: usize, request: &Request) {
        let fail = |app: &mut OpenCADStudio, message: String| app.command_line.push_error(&format!("{NAME}: {message}"));
        let doc = &self.tabs[i].scene.session.document;
        let Some(layer) = request.layer.clone() else {
            return fail(self, crate::t!("name the design pipes' layer (LAYER \"<layer>\").").into_owned());
        };
        let found = pipes_on(doc, &layer);
        if found.is_empty() {
            return fail(self, crate::tf!("no line, 3D polyline or feature line on layer \"{}\".", layer).into_owned());
        }
        let pipes: Vec<drainage::Pipe> = found
            .into_iter()
            .filter_map(|(name, vertices, closed)| Some(drainage::Pipe { name, line: DesignString::new(&vertices, closed)? }))
            .collect();
        if pipes.is_empty() {
            return fail(self, crate::tf!("the pipes on layer \"{}\" have no length.", layer).into_owned());
        }
        let layer_name = doc
            .entities()
            .map(|e| e.common().layer.clone())
            .find(|l| l.eq_ignore_ascii_case(&layer))
            .unwrap_or(layer);

        let (pipe_shots, points_label) = match shots(doc, request.group.as_deref()) {
            Ok(s) => s,
            Err(e) => return fail(self, e),
        };
        if pipe_shots.is_empty() {
            return fail(self, crate::t!("no COGO points to check.").into_owned());
        }
        let pit_source = |source: &Source| match source {
            Source::Group(g) => shots(doc, Some(g)),
            Source::Layer(l) => layer_pits(doc, l)
                .map(|(pits, name)| (pits, format!("{} {name}", crate::t!("Layer"))))
                .ok_or_else(|| crate::tf!("no COGO point, point or block on layer \"{}\".", l).into_owned()),
        };
        let pits = match (&request.pits, &request.pit_shots) {
            (Some(d), Some(b)) => match (pit_source(d), pit_source(b)) {
                (Ok(d), Ok(b)) => Some((d, b)),
                (Err(e), _) | (_, Err(e)) => return fail(self, e),
            },
            _ => None,
        };

        let (mm_per_unit, unit) = units(doc.header.insertion_units);
        let decimals = doc.header.linear_unit_precision.clamp(0, 8) as usize;
        let prefs = &self.prefs;
        let settings = drainage::Settings {
            plan: request.plan.unwrap_or(prefs.conform_drainage_plan_mm),
            level: conform::Tolerance {
                above: request.above.unwrap_or(prefs.conform_drainage_above_mm),
                below: request.below.unwrap_or(prefs.conform_drainage_below_mm),
            },
            grade: request.grade.unwrap_or(prefs.conform_drainage_grade),
            height: request.height.unwrap_or(prefs.conform_drainage_height),
            search: request.search.unwrap_or(prefs.conform_drainage_search),
            mm_per_unit,
        };
        let pit_settings = drainage_pits::Settings {
            plan: request.pit_plan.unwrap_or(prefs.conform_pit_plan_mm),
            level: {
                let l = request.pit_level.unwrap_or(prefs.conform_pit_level_mm);
                conform::Tolerance { above: l, below: l }
            },
            search: settings.search,
            mm_per_unit,
        };
        let checked = drainage::check(&pipe_shots, &pipes, &settings);

        let current = self.tabs[i].current_path.clone();
        let Some(file) = request.file.clone().or_else(|| default_file(current.as_deref(), &layer_name)) else {
            return fail(self, crate::t!("save the drawing first, or give the report's file (FILE \"<report.txt>\").").into_owned());
        };
        let drawing = current
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let header = drainage::Header {
            date: today(),
            drawing,
            pipes: format!("layer {layer_name} ({} pipes)", pipes.len()),
            points: points_label,
            unit: unit.to_string(),
            reported_by: request.reported_by.clone(),
        };
        let report = drainage::report(&checked, &pipes, &header, &settings, decimals);
        let mut text = conform::text(&report);
        let pit_rows = pits.as_ref().map(|((d, dl), (b, bl))| (drainage_pits::check(d, b, &pit_settings), dl, bl));
        let pit_report = pit_rows.as_ref().map(|(rows, dl, bl)| drainage_pits::report(rows, dl, bl, unit, &pit_settings, decimals));
        if let Some(r) = &pit_report {
            text.push_str("\n\n");
            text.push_str(&conform::text(r));
        }
        let text_path = std::path::PathBuf::from(&file);
        let csv_path = text_path.with_extension("csv");
        let pits_path = pits_csv(&text_path);
        let written = std::fs::write(&text_path, text).and_then(|()| std::fs::write(&csv_path, conform::csv(&report))).and_then(|()| match &pit_report {
            Some(r) => std::fs::write(&pits_path, conform::csv(r)),
            None => Ok(()),
        });
        if let Err(e) = written {
            return fail(self, crate::tf!("unable to save the report {}: {}", text_path.display(), e).into_owned());
        }

        self.prefs.conform_drainage_plan_mm = settings.plan;
        self.prefs.conform_drainage_above_mm = settings.level.above;
        self.prefs.conform_drainage_below_mm = settings.level.below;
        self.prefs.conform_drainage_grade = settings.grade;
        self.prefs.conform_drainage_height = settings.height;
        self.prefs.conform_drainage_search = settings.search;
        if pit_report.is_some() {
            self.prefs.conform_pit_plan_mm = pit_settings.plan;
            self.prefs.conform_pit_level_mm = pit_settings.level.above;
        }
        self.save_config();

        let rows = &checked.rows;
        let ok = rows.iter().filter(|r| r.ok()).count();
        let past = rows.iter().filter(|r| r.place != ocs_survey::conform::string::Place::On).count();
        self.command_line.push_info(&crate::tf!(
            "{}: {} pipe shot(s): {} OK, {} not OK, {} past the ends of their pipe; {} not near a pipe.",
            NAME,
            rows.len(),
            ok,
            rows.len() - ok - past,
            past,
            checked.unmatched
        ));
        if let Some((rows, _, _)) = &pit_rows {
            let ok = rows.iter().filter(|r| r.ok()).count();
            self.command_line.push_info(&crate::tf!("{}: {} pit row(s): {} OK, {} not OK.", NAME, rows.len(), ok, rows.len() - ok));
        }
        self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text_path.display(), csv_path.display()));
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_conformdrainage,
});

inventory::submit!(crate::command::CommandRegistration { names: &["CONFORMDRAINAGE"] });

#[cfg(test)]
#[path = "conform_drainage_tests.rs"]
mod tests;
