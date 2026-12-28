//! CONFORMPOINT: the point conformance report (pits, piles, bolts, set-out
//! points; #4776). Each as-built COGO point is paired with a design COGO
//! point (by the nearest in plan or 3D within a search distance, by the
//! design point's ID in the shot's description, or by description and
//! then nearest) and compared in plan (dE / dN, chainage / offset from
//! an alignment, or radial distance) and, unless switched off, in level.
//! Design points with no shot and shots with no design point are listed at
//! the end. The report is saved as text and as CSV with the same rows.
//! Nothing in the drawing changes.
//!
//! The design points are a point group or a layer; the shots another point
//! group or layer, or every COGO point not among the design points. Bare, the command opens its
//! dialog; with options (`crate::modules::civil::conform_point`) it runs
//! as typed, for scripts. The choices and tolerances are remembered for
//! the next run.

use document::classes::aec::civil as c3d;
use iced::Task;
use ocs_survey::conform::{self, point};

use super::conform_surface::{alignments, point_id, safe, today, units};
use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::conform_point::{parse, Check, Pair, Request, Source, NAME};
use crate::ui::window::conform_point::source_label;

/// Each COGO point's layer, by point number.
fn point_layers(doc: &document::Document) -> std::collections::HashMap<u32, String> {
    doc.entities()
        .filter_map(|e| {
            let document::EntityType::Extended(x) = e else { return None };
            let document::entities::ExtendedEntityData::Civil(a) = &x.data else { return None };
            Some((a.cogo_point_number()?, e.common().layer.clone()))
        })
        .collect()
}

/// Where points can come from: the drawing's point groups (not the
/// built-in group of every point: "All other points" covers it), then the
/// layers that hold COGO points.
fn sources(doc: &document::Document) -> Vec<Source> {
    let mut out: Vec<Source> = super::point_tools::point_groups(doc)
        .into_iter()
        .map(|g| g.0)
        .filter(|n| !n.eq_ignore_ascii_case("_All Points"))
        .map(Source::Group)
        .collect();
    let mut layers: Vec<String> = point_layers(doc).into_values().collect();
    layers.sort_by_key(|l| l.to_lowercase());
    layers.dedup();
    out.extend(layers.into_iter().map(Source::Layer));
    out
}

/// `source` spelt as the drawing spells it, and the point numbers it
/// holds; an error when there is no such point group (a layer with no
/// points simply holds none).
fn members(doc: &document::Document, source: &Source) -> Result<(Source, Vec<u32>), String> {
    match source {
        Source::Group(name) => super::point_tools::point_groups(doc)
            .into_iter()
            .find(|g| g.0.eq_ignore_ascii_case(name))
            .map(|g| (Source::Group(g.0), g.2))
            .ok_or_else(|| crate::tf!("no point group named \"{}\".", name).into_owned()),
        Source::Layer(name) => {
            let on: Vec<(u32, String)> = point_layers(doc).into_iter().filter(|(_, l)| l.eq_ignore_ascii_case(name)).collect();
            let spelt = on.first().map_or_else(|| name.clone(), |(_, l)| l.clone());
            Ok((Source::Layer(spelt), on.into_iter().map(|(n, _)| n).collect()))
        }
    }
}

/// The default report: beside the drawing, `<drawing> <design points>
/// conformance.txt`; none before the drawing is first saved.
fn default_file(current: Option<&std::path::Path>, group: &str) -> Option<String> {
    let path = current?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(path.with_file_name(format!("{} {} conformance.txt", safe(&stem), safe(group))).to_string_lossy().into_owned())
}

fn start_conformpoint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request != Request::default() {
        app.conform_point(i, &request);
        return Some(Task::none());
    }
    let doc = &app.tabs[i].scene.session.document;
    let sources = sources(doc);
    if sources.is_empty() {
        app.command_line.push_error(&crate::tf!("{}: the drawing has no COGO points.", NAME));
        return Some(Task::none());
    }
    if !crate::sys::file_dia() {
        app.command_line.push_info(&crate::tf!(
            "{}: DESIGN \"<point group>\" | DESIGNLAYER \"<layer>\" [ASBUILT \"<point group>\" | ASBUILTLAYER \"<layer>\"] [PAIR NEAREST|DESC|DESCNEAREST] [SEARCH <d>] [DISTANCE 2D|3D] [CHECK RADIAL|EN|CHOFF] [ALIGNMENT \"<name>\"] [PLAN <mm>] [LEVEL ON|OFF] [ABOVE <mm>] [BELOW <mm>] [BY \"<text>\"] [FILE \"<report.txt>\"]",
            NAME
        ));
        return Some(Task::none());
    }
    let alignment_names = alignments(doc).into_iter().map(|(n, _)| n).collect();
    let first = match &sources[0] {
        Source::Group(n) | Source::Layer(n) => n.clone(),
    };
    let file = default_file(app.tabs[i].current_path.as_deref(), &first).unwrap_or_default();
    let prefs = &app.prefs;
    app.dialogs.conform_point_dialog = Some(crate::ui::window::conform_point::State {
        design: Some(source_label(&sources[0])),
        sources: sources.iter().map(|x| (source_label(x), x.clone())).collect(),
        alignments: alignment_names,
        asbuilt: None,
        pair: Pair::from_word(&prefs.conform_point_pair).unwrap_or(Pair::Nearest),
        search: prefs.conform_point_search.to_string(),
        three_d: prefs.conform_point_3d,
        check: Check::from_word(&prefs.conform_point_check).unwrap_or(Check::Radial),
        alignment: None,
        plan: prefs.conform_point_plan_mm.to_string(),
        level: prefs.conform_point_level,
        above: prefs.conform_point_above_mm.to_string(),
        below: prefs.conform_point_below_mm.to_string(),
        reported_by: String::new(),
        file,
    });
    app.active_modal = Some(crate::app::ModalKind::ConformPoint);
    Some(Task::none())
}

fn survey_point(p: &c3d::CogoPoint) -> point::Point {
    point::Point {
        id: point_id(p),
        code: p.description.clone().filter(|d| !d.trim().is_empty()),
        east: p.position.x,
        north: p.position.y,
        level: (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z),
    }
}

impl OpenCADStudio {
    /// Writes the point conformance report `request` asks for.
    fn conform_point(&mut self, i: usize, request: &Request) {
        let fail = |app: &mut OpenCADStudio, message: String| app.command_line.push_error(&format!("{NAME}: {message}"));
        let doc = &self.tabs[i].scene.session.document;
        let Some(design_source) = request.design.as_ref() else {
            return fail(self, crate::t!("name the design points (DESIGN \"<point group>\" or DESIGNLAYER \"<layer>\").").into_owned());
        };
        let (design_source, design_numbers) = match members(doc, design_source) {
            Ok(m) => m,
            Err(e) => return fail(self, e),
        };
        let (shots_source, shot_numbers) = match &request.asbuilt {
            None => (None, None),
            Some(source) => match members(doc, source) {
                Ok((s, n)) => (Some(s), Some(n)),
                Err(e) => return fail(self, e),
            },
        };
        let same = |a: &Source, b: &Source| match (a, b) {
            (Source::Group(x), Source::Group(y)) | (Source::Layer(x), Source::Layer(y)) => x.eq_ignore_ascii_case(y),
            _ => false,
        };
        if shots_source.as_ref().is_some_and(|a| same(a, &design_source)) {
            return fail(self, crate::t!("the design points and the as-built points are the same.").into_owned());
        }
        let all = c3d::cogo_points(doc);
        let design: Vec<point::Point> = all.iter().filter(|p| design_numbers.contains(&p.number)).map(survey_point).collect();
        let shots: Vec<point::Point> = all
            .iter()
            .filter(|p| match &shot_numbers {
                Some(n) => n.contains(&p.number),
                None => !design_numbers.contains(&p.number),
            })
            .map(survey_point)
            .collect();
        let design_label = source_label(&design_source);
        if design.is_empty() {
            return fail(self, crate::tf!("\"{}\" has no COGO points.", design_label).into_owned());
        }
        if shots.is_empty() {
            return fail(self, crate::t!("no as-built COGO points to check.").into_owned());
        }
        let shots_label = shots_source.as_ref().map_or_else(|| crate::t!("All other points").into_owned(), source_label);

        let prefs = &self.prefs;
        let pair = request.pair.or_else(|| Pair::from_word(&prefs.conform_point_pair)).unwrap_or(Pair::Nearest);
        let check = request.check.or_else(|| Check::from_word(&prefs.conform_point_check)).unwrap_or(Check::Radial);
        let alignment = match (check, &request.alignment) {
            (Check::ChainageOffset, None) => {
                return fail(self, crate::t!("the chainage / offset check needs an alignment (ALIGNMENT \"<name>\").").into_owned())
            }
            (Check::ChainageOffset, Some(name)) => {
                let found = alignments(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(n, h)| {
                    let reader = crate::modules::civil::point_alignment::station_offset_reader(doc.get_entity(h)?)?;
                    Some((n, reader))
                });
                match found {
                    Some(pair) => Some(pair),
                    None => return fail(self, crate::tf!("no alignment named \"{}\".", name).into_owned()),
                }
            }
            _ => None,
        };

        let (mm_per_unit, unit) = units(doc.header.insertion_units);
        let decimals = doc.header.linear_unit_precision.clamp(0, 8) as usize;
        // Points across from a part of the alignment that is not drawn have
        // no chainage: the report says which part.
        let undrawn = super::conform_surface::undrawn(doc, alignment.as_ref().map(|(n, _)| n.as_str()), decimals);
        let level_on = request.level.unwrap_or(prefs.conform_point_level);
        let level = conform::Tolerance {
            above: request.above.unwrap_or(prefs.conform_point_above_mm),
            below: request.below.unwrap_or(prefs.conform_point_below_mm),
        };
        let settings = point::Settings {
            pairing: match pair {
                Pair::Nearest => point::Pairing::Nearest,
                Pair::Description => point::Pairing::Description,
                Pair::DescriptionNearest => point::Pairing::DescriptionThenNearest,
            },
            method: match check {
                Check::Radial => point::Method::Radial,
                Check::EastNorth => point::Method::EastNorth,
                Check::ChainageOffset => point::Method::ChainageOffset,
            },
            search: request.search.unwrap_or(prefs.conform_point_search),
            three_d: request.three_d.unwrap_or(prefs.conform_point_3d),
            plan: request.plan.unwrap_or(prefs.conform_point_plan_mm),
            level: level_on.then_some(level),
            mm_per_unit,
        };
        let reader = alignment.as_ref().map(|(_, r)| r as &dyn Fn(f64, f64) -> Option<(f64, f64)>);
        let checked = point::check(&design, &shots, reader, &settings);

        let current = self.tabs[i].current_path.clone();
        let stem = match &design_source {
            Source::Group(n) | Source::Layer(n) => n.clone(),
        };
        let Some(file) = request.file.clone().or_else(|| default_file(current.as_deref(), &stem)) else {
            return fail(self, crate::t!("save the drawing first, or give the report's file (FILE \"<report.txt>\").").into_owned());
        };
        let drawing = current
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[i].tab_title.clone());
        let header = point::Header {
            date: today(),
            drawing,
            design: design_label,
            shots: shots_label,
            alignment: alignment.as_ref().map(|(n, _)| n.clone()),
            unit: unit.to_string(),
            reported_by: request.reported_by.clone(),
        };
        let mut report = point::report(&design, &shots, &checked, &header, &settings, decimals);
        report.notes.extend(undrawn.iter().cloned());
        let text_path = std::path::PathBuf::from(&file);
        let csv_path = text_path.with_extension("csv");
        let written = std::fs::write(&text_path, conform::text(&report)).and_then(|()| std::fs::write(&csv_path, conform::csv(&report)));
        if let Err(e) = written {
            return fail(self, crate::tf!("unable to save the report {}: {}", text_path.display(), e).into_owned());
        }

        self.prefs.conform_point_pair = pair.word().to_string();
        self.prefs.conform_point_check = check.word().to_string();
        self.prefs.conform_point_search = settings.search;
        self.prefs.conform_point_3d = settings.three_d;
        self.prefs.conform_point_plan_mm = settings.plan;
        self.prefs.conform_point_level = level_on;
        self.prefs.conform_point_above_mm = level.above;
        self.prefs.conform_point_below_mm = level.below;
        self.save_config();

        let rows = &checked.rows;
        let ok = rows.iter().filter(|r| r.ok()).count();
        self.command_line.push_info(&crate::tf!(
            "{}: {} pair(s): {} OK, {} not OK; {} design point(s) with no shot, {} shot(s) with no design point.",
            NAME,
            rows.len(),
            ok,
            rows.len() - ok,
            checked.no_shot.len(),
            checked.no_design.len()
        ));
        self.command_line.push_info(&crate::tf!("{}: report saved: {} (and {})", NAME, text_path.display(), csv_path.display()));
        for note in &undrawn {
            self.command_line.push_info(&format!("{NAME}: {note}"));
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_conformpoint,
});

inventory::submit!(crate::command::CommandRegistration { names: &["CONFORMPOINT"] });

#[cfg(test)]
#[path = "conform_point_tests.rs"]
mod tests;
