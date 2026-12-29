//! EXTENDGRADE: carry the edge of a design on at its own grade, to a
//! distance, to a string, past a string or the face of two strings, or to
//! the ground, as a new named 3D string; with an optional surface strip,
//! batter to a surface and table.
//!
//! The alignment is optional: without one the start string is the
//! baseline (`crate::modules::civil::grade::baseline`). Bare, the command
//! opens its panel; with options (`crate::modules::civil::extend_grade`)
//! it runs as typed and answers in text. REPORT YES works it out and draws
//! nothing. Run again with the same names, the old result is replaced, as
//! one undo step. The drawing remembers the last line on what it made.

use document::classes::aec::civil as c3d;
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{EntityType, Handle};
use iced::Task;

use super::conform_surface::{alignments, civil};
use crate::app::{Message, OpenCADStudio};
use crate::entities::civil as cv;
use crate::modules::civil::extend_grade::{command_line, parse, Goal, GradeFrom, Request, Side as Sides, Square, NAME};
use crate::modules::civil::grade::{self, Direction, Extended, Grade, GradeSettings, Job, Side, StationSettings, String3d, StringLine, Target};
use crate::modules::civil::point_alignment::RoadLine;

/// The XDATA application on what EXTENDGRADE made.
pub(in crate::app) const APP: &str = "OCS_EXTENDGRADE";

/// The most chainages a job may have when MOST is not given: it only
/// stops a slip of the finger (a spacing of 0.0001) from hanging the
/// program; it is not a survey distance.
pub(in crate::app) const MOST: usize = 200_000;

/// The smallest difference between the offsets of the two grade strings
/// that still gives a grade: a millimetre. Two strings closer than that
/// in the section have no slope between them that means anything.
const GRADE_OFFSET_GAP: f64 = 1e-3;

/// A string the drawing holds.
#[derive(Clone, Debug)]
pub(in crate::app) struct Source {
    /// What the panel lists.
    pub label: String,
    /// What the command line names it by: a feature line's or survey
    /// figure's name, the handle (hex) of a 3D polyline or polyline.
    pub key: String,
    pub handle: Handle,
}

/// The drawing's strings: feature lines and survey figures by name, 3D
/// polylines by their string name or handle, polylines by handle.
pub(in crate::app) fn sources(doc: &document::Document) -> Vec<Source> {
    let mut named: Vec<Source> = doc
        .entities()
        .filter_map(|e| {
            let name = match civil(e, "AECC_FEATURE_LINE") {
                Some(a) => a.feature_line_name()?.0,
                None => civil(e, "AECC_SVFIGURE")?.survey_figure()?.name,
            };
            Some(Source { label: name.clone(), key: name, handle: e.common().handle })
        })
        .collect();
    named.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    for e in doc.entities() {
        let hex = format!("{:X}", e.common().handle.value());
        match e {
            EntityType::Polyline3D(p) => {
                let label = match super::string_name::of(&p.common.extended_data) {
                    Some(n) => format!("{n} (3D polyline {hex})"),
                    None => format!("3D polyline {hex} ({})", p.common.layer),
                };
                named.push(Source { label, key: hex, handle: p.common.handle });
            }
            EntityType::LwPolyline(p) => {
                named.push(Source { label: format!("Polyline {hex} ({}, level {})", p.common.layer, crate::entities::common::format_length(p.elevation)), key: hex, handle: p.common.handle });
            }
            _ => {}
        }
    }
    named
}

/// The string `name` names: its name, the 3D polyline's string name, its
/// handle (`2F1`, `#2F1`, `0x2F1`) or the panel's label.
fn find<'a>(doc: &document::Document, all: &'a [Source], name: &str) -> Option<&'a Source> {
    let name = name.trim();
    let hex = name.trim_start_matches('#').trim_start_matches("0x").trim_start_matches("0X");
    all.iter()
        .find(|c| c.key == name || c.label == name)
        .or_else(|| all.iter().find(|c| c.key.eq_ignore_ascii_case(name) || c.label.eq_ignore_ascii_case(name)))
        .or_else(|| all.iter().find(|c| c.key.eq_ignore_ascii_case(hex)))
        .or_else(|| {
            all.iter().find(|c| {
                doc.get_entity(c.handle)
                    .and_then(|e| match e {
                        EntityType::Polyline3D(p) => super::string_name::of(&p.common.extended_data),
                        _ => None,
                    })
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        })
}

/// A string of the drawing as the calculations take it, named `name`, and
/// whether it is closed. A polyline at level 0 is a line in plan only.
fn string_of(doc: &document::Document, all: &[Source], name: &str) -> Result<(String3d, bool), String> {
    let none = || crate::tf!("no string \"{}\" (a feature line, survey figure, 3D polyline or polyline).", name).into_owned();
    let source = find(doc, all, name).ok_or_else(none)?;
    let e = doc.get_entity(source.handle).ok_or_else(none)?;
    let vertex = |x: f64, y: f64, z: f64, bulge: f64| grade::string3d::Vertex { east: x, north: y, level: z, bulge };
    let (mut vertices, closed, levels) = match e {
        EntityType::Polyline3D(p) => (p.vertices.iter().map(|v| vertex(v.position.x, v.position.y, v.position.z, 0.0)).collect::<Vec<_>>(), p.is_closed(), true),
        EntityType::LwPolyline(p) => (p.vertices.iter().map(|v| vertex(v.location.x, v.location.y, p.elevation, v.bulge)).collect(), p.is_closed, p.elevation != 0.0),
        _ => match civil(e, "AECC_FEATURE_LINE") {
            Some(_) => {
                let points = c3d::feature_line_vertices(doc, source.handle).ok_or_else(none)?;
                (points.iter().map(|v| vertex(v.point.x, v.point.y, v.point.z, v.bulge)).collect(), false, true)
            }
            None => {
                let figure = civil(e, "AECC_SVFIGURE").and_then(|a| a.survey_figure_geometry()).ok_or_else(none)?;
                let v: Vec<_> = figure.vertices.iter().map(|p| vertex(p.x, p.y, p.z, 0.0)).collect();
                let closed = v.len() > 2 && v.first().zip(v.last()).is_some_and(|(a, b)| (a.east - b.east).hypot(a.north - b.north) < 1e-9);
                (v, closed, true)
            }
        },
    };
    // A closed line repeats its first vertex only once, at the end.
    if closed && vertices.len() > 2 {
        let (a, b) = (vertices[0], vertices[vertices.len() - 1]);
        if (a.east - b.east).hypot(a.north - b.north) < 1e-9 {
            vertices.pop();
        }
    }
    if let Some(last) = vertices.last_mut() {
        if !closed {
            last.bulge = 0.0;
        }
    }
    let line = String3d::new(name, vertices).map_err(|e| crate::tf!("\"{}\": {}.", name, e.message()).into_owned())?;
    Ok((if levels { line } else { line.without_levels() }, closed))
}

/// The drawing's surfaces by name.
fn surface(doc: &document::Document, name: &str) -> Result<grade::Tin, String> {
    super::surfaces::surfaces(doc)
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, h)| cv::engine_tin(doc, Handle::new(h)))
        .ok_or_else(|| crate::tf!("no surface named \"{}\".", name).into_owned())
}

/// What a job works out, before anything is drawn.
#[derive(Clone, Debug)]
pub(in crate::app) struct Worked {
    pub request: Request,
    pub extended: Extended,
    /// The strip of each line, always worked out: its folds are where a
    /// line crosses itself, and that is said even when no strip is drawn.
    pub strips: Vec<grade::Strip>,
    /// The batter of each line, when one is asked for.
    pub battered: Vec<grade::Battered>,
    /// The start string as used (turned round when asked).
    pub start: String3d,
    /// The strings in use, for the section preview.
    pub strings: Vec<String3d>,
    pub alignment: Option<String>,
    /// What the alignment's parts that are not drawn mean, one line each.
    pub undrawn: Vec<String>,
    /// The chainage range worked.
    pub from: f64,
    pub to: f64,
    /// The decimals of the drawing.
    pub decimals: usize,
}

/// Works out what `r` asks for; nothing in the drawing changes.
pub(in crate::app) fn work_out(doc: &document::Document, r: &Request) -> Result<Worked, String> {
    let all = sources(doc);
    let Some(start_name) = r.start.clone() else {
        return Err(crate::t!("name the start string (START \"<name or handle>\").").into_owned());
    };
    let grade_source = r.grade_source()?;
    let goal = r.goal()?;
    let batter = r.batter_slopes()?;
    let (mut start, closed) = string_of(doc, &all, &start_name)?;
    if !start.levels {
        return Err(crate::tf!("the start string \"{}\" has no levels.", start_name).into_owned());
    }
    if r.reverse {
        if r.alignment.is_some() {
            return Err(crate::t!("REVERSE is for a start string without an alignment: the alignment gives left and right.").into_owned());
        }
        start = grade::turned_round(&start).map_err(|e| e.message().to_string())?;
    }
    // The other strings in use, each once.
    let mut strings = vec![start.clone()];
    let mut wanted: Vec<String> = Vec::new();
    if let GradeFrom::Between(a, b) = &grade_source {
        wanted.extend([a.clone(), b.clone()]);
    }
    match &goal {
        Goal::ToString(s) | Goal::PastString(s, _) => wanted.push(s.clone()),
        Goal::PastFace(a, b, _) => wanted.extend([a.clone(), b.clone()]),
        _ => {}
    }
    for name in wanted {
        if strings.iter().any(|s| s.name == name) {
            continue;
        }
        strings.push(string_of(doc, &all, &name)?.0);
    }
    let grade = match grade_source {
        GradeFrom::Percent(p) => Grade::Percent(p),
        GradeFrom::Between(a, b) => Grade::Between { a, b },
    };
    let mut ground = None;
    let target = match goal {
        Goal::Distance(d) => Target::Distance { distance: d },
        Goal::ToString(s) => Target::ToString { name: s },
        Goal::PastString(s, past) => Target::PastString { name: s, past },
        Goal::PastFace(first, second, past) => Target::PastFace { first, second, past },
        Goal::Ground(name, reach) => {
            ground = Some(surface(doc, &name)?);
            Target::ToSurface { max_distance: reach }
        }
    };
    let road = match &r.alignment {
        None => None,
        Some(name) => Some(
            alignments(doc)
                .into_iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .and_then(|(_, h)| RoadLine::of(doc.get_entity(h)?))
                .ok_or_else(|| crate::tf!("no alignment named \"{}\".", name).into_owned())?,
        ),
    };
    let baseline = StringLine::new(&start);
    let line: &dyn grade::alignment::Alignment = match &road {
        Some(a) => a,
        None => &baseline,
    };
    let from = r.from.unwrap_or(line.start());
    let to = r.to.unwrap_or(line.end());
    let side = match r.side() {
        Sides::Left => Side::Left,
        Sides::Right => Side::Right,
        Sides::Both => Side::Both,
    };
    let (left_name, right_name) = r.names(&start_name);
    let job = Job {
        alignment: line,
        start: &start,
        strings: &strings,
        grade,
        target,
        stations: StationSettings { from, to, spacing: r.spacing, smallest_gap: r.gap.unwrap_or(0.0), max_stations: r.most.unwrap_or(MOST), checking_step: r.check },
        direction: if r.square == Some(Square::Start) { Direction::ToStartString } else { Direction::Normal },
        surface: ground.as_ref(),
        side,
        left_name: Some(left_name),
        right_name: Some(right_name),
        grade_settings: GradeSettings { min_offset_gap: GRADE_OFFSET_GAP },
    };
    let extended = match &road {
        Some(_) => grade::extend(&job),
        None => grade::extend_along_start(&job, closed, grade::Corners { longest: r.longest }),
    }
    .map_err(|e| e.message().to_string())?;
    let strips = extended.lines.iter().map(|l| grade::strip(&l.pieces)).collect();
    let mut battered = Vec::new();
    if let Some((name, cut, fill, reach)) = batter {
        let tin = surface(doc, &name)?;
        let slopes = grade::BatterSlopes { cut_grade: 1.0 / cut, fill_grade: 1.0 / fill, max_distance: reach };
        for l in &extended.lines {
            battered.push(grade::batter(&l.pieces, &tin, &slopes).map_err(|e| e.message().to_string())?);
        }
    }
    let decimals = doc.header.linear_unit_precision.clamp(0, 8) as usize;
    let places = decimals.max(3);
    let undrawn = road.as_ref().map(|a| a.notes(&|s| format!("{s:.places$}"))).unwrap_or_default();
    Ok(Worked { request: r.clone(), extended, strips, battered, start, strings, alignment: r.alignment.clone(), undrawn, from, to, decimals })
}

fn side_word(side: Side) -> String {
    match side {
        Side::Left => crate::t!("left").into_owned(),
        _ => crate::t!("right").into_owned(),
    }
}

/// What a job worked out, in words: one line per new string, then every
/// gap with its reason, the distance from the true place, and the places
/// where a line crosses itself.
pub(in crate::app) fn said(w: &Worked) -> Vec<String> {
    let d = w.decimals.max(3);
    let f = |v: f64| format!("{v:.d$}");
    let mut out = Vec::new();
    let base = match &w.alignment {
        Some(a) => crate::tf!("along alignment \"{}\"", a).into_owned(),
        None => crate::tf!("along the start string \"{}\" (no alignment)", w.start.name).into_owned(),
    };
    out.push(crate::tf!("{}: chainage {} to {}, {}.", NAME, f(w.from), f(w.to), base).into_owned());
    // No section stands on a part of the alignment that is not drawn.
    out.extend(w.undrawn.iter().map(|n| format!("{NAME}: {n}")));
    for (k, line) in w.extended.lines.iter().enumerate() {
        let points: usize = line.pieces.iter().map(|p| p.points.len()).sum();
        let ends = line.pieces.first().and_then(|p| p.points.first()).zip(line.pieces.last().and_then(|p| p.points.last()));
        let range = ends.map(|(a, b)| format!("{} - {}", f(a.chainage), f(b.chainage))).unwrap_or_else(|| "-".into());
        out.push(
            crate::tf!("\"{}\" ({}): {} point(s) in {} piece(s), chainage {}; {} gap(s).", line.name, side_word(line.side), points, line.pieces.len(), range, line.gaps.len())
                .into_owned(),
        );
        for gap in &line.gaps {
            out.push(format!("  {}", crate::tf!("gap {} to {}: {}", f(gap.from), f(gap.to), gap.reason)));
        }
        for note in &line.notes {
            out.push(format!("  {note}"));
        }
        if w.extended.checking_step.is_some() {
            let dv = line.deviation;
            out.push(format!("  {}", crate::tf!("furthest from the true place between chainages: {} in plan at {}, {} in level at {}.", f(dv.plan), f(dv.plan_at), f(dv.level), f(dv.level_at))));
        }
        if let Some(strip) = w.strips.get(k) {
            for fold in &strip.folds {
                out.push(format!("  {}", crate::tf!("the new line crosses itself at chainage {} (E {}, N {}).", f(fold.chainage), f(fold.east), f(fold.north))));
            }
        }
        if let Some(b) = w.battered.get(k) {
            let n: usize = b.pieces.iter().map(|p| p.points.len()).sum();
            out.push(format!("  {}", crate::tf!("batter: {} point(s) in {} piece(s); {} gap(s).", n, b.pieces.len(), b.gaps.len())));
            for gap in &b.gaps {
                out.push(format!("  {}", crate::tf!("batter gap {} to {}: {}", f(gap.from), f(gap.to), gap.reason)));
            }
        }
    }
    out
}

/// What EXTENDGRADE's XDATA says of an object: its kind and the name of
/// the string it belongs to.
fn tag(entity: &EntityType) -> Option<(&str, &str)> {
    let record = entity.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
    match record.values.as_slice() {
        [XDataValue::String(kind), XDataValue::String(name), ..] => Some((kind.as_str(), name.as_str())),
        _ => None,
    }
}

/// The last line the drawing remembers: the one on the newest object
/// EXTENDGRADE made.
pub(in crate::app) fn remembered(doc: &document::Document) -> Option<Request> {
    doc.entities()
        .filter_map(|e| {
            let record = e.common().extended_data.records().iter().find(|r| r.application_name == APP)?;
            let Some(XDataValue::String(line)) = record.values.get(2) else { return None };
            Some((e.common().handle.value(), line.clone()))
        })
        .max_by_key(|(h, _)| *h)
        .and_then(|(_, line)| parse(&line).ok())
}

/// Kinds of object EXTENDGRADE makes.
const LINE: &str = "LINE";
const STRIP: &str = "STRIP";
const BATTER: &str = "BATTER";

fn polyline(points: Vec<[f64; 3]>, closed: bool) -> EntityType {
    let mut line = document::entities::Polyline3D::new();
    line.vertices = points.into_iter().map(|p| document::entities::Vertex3DPolyline::new(document::types::Vector3::new(p[0], p[1], p[2]))).collect();
    line.flags.closed = closed;
    EntityType::Polyline3D(Box::new(line))
}

/// A piece's points, and whether it closes on itself (a kerb island).
fn closed_ring(points: &[[f64; 3]]) -> bool {
    points.len() > 3 && {
        let (a, b) = (points[0], points[points.len() - 1]);
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
    }
}

impl OpenCADStudio {
    /// Runs EXTENDGRADE as `r` asks: works it out, and unless REPORT YES
    /// draws the new strings (replacing an earlier result of the same
    /// names) as one undo step. Returns what it says.
    pub(in crate::app) fn extend_grade(&mut self, i: usize, r: &Request) -> Result<Vec<String>, String> {
        let doc = &self.tabs[i].scene.session.document;
        let w = work_out(doc, r)?;
        let mut lines = said(&w);
        if let (Some(file), false) = (&r.file, w.extended.lines.is_empty()) {
            let csv = std::path::PathBuf::from(file);
            let text = csv.with_extension("txt");
            let written = std::fs::write(&csv, grade::table(&w.extended, w.decimals.max(3))).and_then(|()| std::fs::write(&text, grade::report(&w.extended, w.decimals.max(3))));
            match written {
                Ok(()) => lines.push(crate::tf!("Table saved: {} (and {})", csv.display(), text.display()).into_owned()),
                Err(e) => return Err(crate::tf!("unable to save the table {}: {}", csv.display(), e).into_owned()),
            }
        }
        if r.report_only {
            lines.push(crate::t!("REPORT YES: nothing drawn.").into_owned());
            return Ok(lines);
        }
        let names: Vec<String> = w.extended.lines.iter().map(|l| l.name.clone()).collect();
        if w.extended.lines.iter().all(|l| l.pieces.is_empty()) {
            return Err(crate::t!("nothing to draw: the work could not be done anywhere.").into_owned());
        }
        let doc = &self.tabs[i].scene.session.document;
        let old: Vec<Handle> = doc.entities().filter(|e| tag(e).is_some_and(|(_, n)| names.iter().any(|m| m.eq_ignore_ascii_case(n)))).map(|e| e.common().handle).collect();
        let taken = super::surfaces::surfaces(doc).into_iter().find(|(n, h)| r.strip && names.iter().any(|m| n.eq_ignore_ascii_case(&format!("{m} strip"))) && !old.contains(&Handle::new(*h)));
        if let Some((n, _)) = taken {
            return Err(crate::tf!("a surface named \"{}\" already exists.", n).into_owned());
        }
        let layer = r.layer.clone().unwrap_or_else(|| doc.header.current_layer_name.clone());
        let tag_app = Some(self.prefs.mc_name_tag.trim()).filter(|t| t.to_ascii_lowercase().ends_with("name")).unwrap_or("StringName").to_string();
        let line_text = command_line(r);

        self.push_undo_snapshot(i, NAME);
        if !old.is_empty() {
            self.tabs[i].scene.erase_entities(&old);
            lines.push(crate::tf!("Replaced the earlier result ({} object(s)).", old.len()).into_owned());
        }
        if self.tabs[i].scene.session.document.layers.get(&layer).is_none() {
            self.ensure_layer(i, &layer);
        }
        let doc = &mut self.tabs[i].scene.session.document;
        if doc.app_ids.get(&tag_app).is_none() {
            let mut app = document::tables::AppId::new(&tag_app);
            app.handle = doc.allocate_handle();
            let _ = doc.app_ids.add(app);
        }
        // The new strings and the batter lines, named.
        let mut made: Vec<(EntityType, &str, String)> = Vec::new();
        for (k, line) in w.extended.lines.iter().enumerate() {
            let several = line.pieces.len() > 1;
            for (n, piece) in line.pieces.iter().enumerate() {
                let pts: Vec<[f64; 3]> = piece.points.iter().map(|p| [p.east, p.north, p.new_level]).collect();
                if pts.len() < 2 {
                    continue;
                }
                let closed = closed_ring(&pts);
                let pts = if closed { pts[..pts.len() - 1].to_vec() } else { pts };
                let string = if several { format!("{} {}", line.name, n + 1) } else { line.name.clone() };
                made.push((polyline(pts, closed), LINE, string));
            }
            if let Some(b) = w.battered.get(k) {
                for (n, piece) in b.pieces.iter().enumerate() {
                    let pts: Vec<[f64; 3]> = piece.points.iter().map(|p| [p.east, p.north, p.level]).collect();
                    if pts.len() < 2 {
                        continue;
                    }
                    let string = if b.pieces.len() > 1 { format!("{} batter {}", line.name, n + 1) } else { format!("{} batter", line.name) };
                    made.push((polyline(pts, false), BATTER, string));
                }
            }
        }
        let text = |s: &str| XDataValue::String(s.to_string());
        let count = made.len();
        let mut owners: Vec<(String, &str)> = Vec::new();
        let entities: Vec<EntityType> = made
            .into_iter()
            .map(|(mut e, kind, string)| {
                e.common_mut().layer = layer.clone();
                let mut record = ExtendedDataRecord::new(&tag_app);
                record.add_value(XDataValue::String(string.clone()));
                e.common_mut().extended_data.add_record(record);
                owners.push((string, kind));
                e
            })
            .collect();
        let handles = self.tabs[i].scene.add_entities(entities);
        let doc = &mut self.tabs[i].scene.session.document;
        for (h, (string, kind)) in handles.iter().zip(&owners) {
            let owner = names.iter().find(|n| string.starts_with(n.as_str())).cloned().unwrap_or_else(|| string.clone());
            ocs_model::entities::dispatch::set_entity_xdata(doc, *h, APP, Some(vec![text(kind), text(&owner), text(&line_text), text(string)]));
        }
        lines.push(crate::tf!("Drew {} string(s) on layer \"{}\".", count, layer).into_owned());
        // The strips, as surfaces.
        if r.strip {
            for (line, strip) in w.extended.lines.iter().zip(&w.strips) {
                if strip.triangles.is_empty() {
                    continue;
                }
                let mut vertices: Vec<document::types::Vector3> = Vec::new();
                let mut triangles: Vec<[usize; 3]> = Vec::new();
                for t in &strip.triangles {
                    let mut corner = [0usize; 3];
                    for (c, p) in t.corners.iter().enumerate() {
                        let found = vertices.iter().position(|v| (v.x - p.x).abs() < 1e-9 && (v.y - p.y).abs() < 1e-9);
                        corner[c] = found.unwrap_or_else(|| {
                            vertices.push(document::types::Vector3::new(p.x, p.y, p.z));
                            vertices.len() - 1
                        });
                    }
                    triangles.push(corner);
                }
                let hidden = vec![false; triangles.len()];
                let name = format!("{} strip", line.name);
                let doc = &mut self.tabs[i].scene.session.document;
                match c3d::add_tin_surface_from_triangles(doc, &name, &vertices, &triangles, &hidden, Some(&layer)) {
                    Ok(h) => {
                        ocs_model::entities::dispatch::set_entity_xdata(doc, h, APP, Some(vec![text(STRIP), text(&line.name), text(&line_text), text(&name)]));
                        lines.push(crate::tf!("Surface \"{}\": {} triangle(s).", name, triangles.len()).into_owned());
                    }
                    Err(e) => lines.push(crate::tf!("The strip \"{}\" could not be made: {}", name, e).into_owned()),
                }
            }
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        Ok(lines)
    }
}

use crate::ui::window::extend_grade::{ExtendGradeMsg, GapRow, Node, NodeKind, Preview, SectionPicture, State};

/// The cross section at `chainage` as the panel draws it: every string in
/// use where it crosses, and the new lines from the start to where they go.
pub(in crate::app) fn section_picture(doc: &document::Document, w: &Worked, chainage: f64) -> SectionPicture {
    let road = w.alignment.as_ref().and_then(|name| alignments(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name))).and_then(|(_, h)| RoadLine::of(doc.get_entity(h)?));
    let baseline = StringLine::new(&w.start);
    let line: &dyn grade::alignment::Alignment = match &road {
        Some(a) => a,
        None => &baseline,
    };
    let r = &w.request;
    let grade_strings = [r.grade_from.as_deref(), r.grade_to.as_deref()];
    let targets = [r.target.as_deref(), r.face1.as_deref(), r.face2.as_deref()];
    let mut picture = SectionPicture { chainage, ..SectionPicture::default() };
    let mut start_at = None;
    let start_level = w.extended.lines.iter().flat_map(|l| l.pieces.iter().flat_map(|p| p.points.iter())).min_by(|a, b| (a.chainage - chainage).abs().total_cmp(&(b.chainage - chainage).abs())).map(|p| p.start_level);
    if let Ok(sec) = grade::section(line, w.strings.iter(), chainage, None) {
        for s in &sec.strings {
            let Some(c) = &s.crossing else { continue };
            let kind = if s.name == w.start.name {
                NodeKind::Start
            } else if targets.contains(&Some(s.name.as_str())) {
                NodeKind::Target
            } else if grade_strings.contains(&Some(s.name.as_str())) {
                NodeKind::Grade
            } else {
                NodeKind::Other
            };
            // A string in plan only is shown at the start's level.
            let level = if s.levels { c.level } else { start_level.unwrap_or(c.level) };
            if kind == NodeKind::Start {
                start_at = Some(picture.nodes.len());
            }
            picture.nodes.push(Node { name: s.name.clone(), offset: c.parameter, level, kind });
        }
    }
    let face: Vec<usize> = picture.nodes.iter().enumerate().filter(|(_, n)| [r.face1.as_deref(), r.face2.as_deref()].contains(&Some(n.name.as_str()))).map(|(k, _)| k).collect();
    if face.len() == 2 {
        picture.face_lines.push((face[0], face[1]));
    }
    for (k, l) in w.extended.lines.iter().enumerate() {
        if let Some(gap) = l.gaps.iter().find(|g| g.from <= chainage && chainage <= g.to) {
            picture.note = Some(crate::tf!("{}: gap here: {}", l.name, gap.reason).into_owned());
            continue;
        }
        let Some(p) = l.pieces.iter().flat_map(|p| p.points.iter()).filter(|p| (p.chainage - chainage).abs() < 1e-6).last() else { continue };
        let from = match start_at {
            Some(k) => k,
            None => {
                picture.nodes.push(Node { name: w.start.name.clone(), offset: p.start_offset, level: p.start_level, kind: NodeKind::Start });
                start_at = Some(picture.nodes.len() - 1);
                picture.nodes.len() - 1
            }
        };
        picture.nodes.push(Node { name: l.name.clone(), offset: p.new_offset, level: p.new_level, kind: NodeKind::Result });
        let new = picture.nodes.len() - 1;
        picture.grade_lines.push((from, new));
        // The batter, from the new point down or up to the surface.
        let foot = w.battered.get(k).and_then(|b| b.pieces.iter().flat_map(|p| p.points.iter()).find(|q| (q.chainage - chainage).abs() < 1e-6));
        if let Some(q) = foot {
            let out = if p.new_offset < p.start_offset { -q.distance } else { q.distance };
            picture.nodes.push(Node { name: crate::tf!("{} batter", l.name).into_owned(), offset: p.new_offset + out, level: q.level, kind: NodeKind::Other });
            picture.face_lines.push((new, picture.nodes.len() - 1));
        }
    }
    picture
}

/// A dashed line through `points`, dashes and spaces `dash` long, as plain
/// lines in colour `colour`.
fn dashed(points: &[[f64; 3]], dash: f64, colour: u8, out: &mut Vec<EntityType>) {
    let mut on = true;
    let mut left = dash;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut t = 0.0;
        while t < len - 1e-12 {
            let step = left.min(len - t);
            if on {
                let p = |u: f64| document::types::Vector3::new(a[0] + (b[0] - a[0]) * u / len, a[1] + (b[1] - a[1]) * u / len, a[2] + (b[2] - a[2]) * u / len);
                let mut line = document::entities::Line::from_points(p(t), p(t + step));
                line.common.color = document::types::Color::Index(colour);
                out.push(EntityType::Line(line));
            }
            t += step;
            left -= step;
            if left <= 1e-12 {
                on = !on;
                left = dash;
            }
        }
    }
}

/// A ring of `r` about a point, in colour `colour`.
fn ring(at: [f64; 3], r: f64, colour: u8) -> EntityType {
    let mut c = document::entities::Circle::new();
    c.center = document::types::Vector3::new(at[0], at[1], at[2]);
    c.radius = r;
    c.common.color = document::types::Color::Index(colour);
    EntityType::Circle(c)
}

impl OpenCADStudio {
    /// Opens the panel with the drawing's strings, alignments and surfaces,
    /// the last line the drawing remembers, and the selected string as the
    /// start.
    pub(in crate::app) fn open_extend_grade(&mut self, i: usize) {
        let doc = &self.tabs[i].scene.session.document;
        let all = sources(doc);
        if all.is_empty() {
            self.command_line.push_error(&crate::tf!("{}: the drawing has no string to start from (a feature line, survey figure, 3D polyline or polyline).", NAME));
            return;
        }
        let mut state = State {
            strings: all.iter().map(|s| (s.label.clone(), s.key.clone())).collect(),
            alignments: alignments(doc).into_iter().map(|a| a.0).collect(),
            surfaces: super::surfaces::surfaces(doc).into_iter().map(|s| s.0).collect(),
            ..State::default()
        };
        if let Some(r) = remembered(doc) {
            state.fill_from(&r);
        }
        let set = &self.tabs[i].scene.session.selection_set.selected;
        if let Some(chosen) = all.iter().find(|s| set.contains(&s.handle)) {
            state.start = Some(chosen.label.clone());
        }
        self.dialogs.extend_grade_dialog = Some(state);
        self.active_modal = Some(crate::app::ModalKind::ExtendGrade);
    }

    /// The panel closes: its plan preview goes.
    pub(in crate::app) fn extend_grade_closed(&mut self) {
        let i = self.active_tab;
        self.tabs[i].scene.set_temp_graphics(Vec::new());
    }

    /// Works out the panel's job, shows it in plan (the new lines dashed,
    /// the gaps ringed, the way along the start string arrowed) and sets
    /// the section to its first chainage.
    fn preview_extend_grade(&mut self) {
        let i = self.active_tab;
        let Some(state) = &self.dialogs.extend_grade_dialog else { return };
        let doc = &self.tabs[i].scene.session.document;
        let worked = state.request().and_then(|r| work_out(doc, &r));
        let w = match worked {
            Ok(w) => w,
            Err(e) => {
                self.tabs[i].scene.set_temp_graphics(Vec::new());
                if let Some(state) = &mut self.dialogs.extend_grade_dialog {
                    state.preview = None;
                    state.said = Some(Err(e));
                }
                return;
            }
        };
        let mut chainages: Vec<f64> = w.extended.lines.iter().flat_map(|l| l.pieces.iter().flat_map(|p| p.points.iter().map(|q| q.chainage))).collect();
        chainages.sort_by(f64::total_cmp);
        chainages.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let road = w.alignment.as_ref().and_then(|name| alignments(doc).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name))).and_then(|(_, h)| RoadLine::of(doc.get_entity(h)?));
        let baseline = StringLine::new(&w.start);
        let line: &dyn grade::alignment::Alignment = match &road {
            Some(a) => a,
            None => &baseline,
        };
        let d = w.decimals.max(3);
        let mut gaps = Vec::new();
        for l in &w.extended.lines {
            for g in &l.gaps {
                let ends: Vec<[f64; 2]> = [g.from, g.to].iter().filter_map(|c| line.at(*c)).map(|p| [p.east, p.north]).collect();
                let pad = (g.to - g.from).max(5.0);
                let at = ends.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0] - pad), b[1].min(p[1] - pad), b[2].max(p[0] + pad), b[3].max(p[1] + pad)]);
                gaps.push(GapRow { text: format!("{} {} {:.d$} - {:.d$}: {}", l.name, side_word(l.side), g.from, g.to, g.reason), at });
            }
        }
        let section = chainages.first().map(|c| section_picture(doc, &w, *c));
        let said = said(&w);
        // The plan: drawn for the zoom of the moment.
        // Without a view yet, a scale from the size of the job.
        let wpp = Some(self.tabs[i].scene.camera_world_per_pixel().unwrap_or(0.0) / f64::from(crate::ui::icons::pixel_scale()))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or((w.start.length() / 800.0).max(1e-3));
        let mut ents: Vec<EntityType> = Vec::new();
        {
            for l in &w.extended.lines {
                for piece in &l.pieces {
                    let pts: Vec<[f64; 3]> = piece.points.iter().map(|p| [p.east, p.north, p.new_level]).collect();
                    dashed(&pts, 8.0 * wpp, 3, &mut ents);
                    for end in [pts.first(), pts.last()].into_iter().flatten() {
                        let at_gap = l.gaps.iter().any(|g| piece.points.iter().any(|p| (p.chainage - g.from).abs() < 1e-3 || (p.chainage - g.to).abs() < 1e-3) && ((piece.points[0].chainage - g.to).abs() < 1e-3 && *end == pts[0] || (piece.points[piece.points.len() - 1].chainage - g.from).abs() < 1e-3 && *end == pts[pts.len() - 1]));
                        if at_gap {
                            ents.push(ring(*end, 6.0 * wpp, 1));
                        }
                    }
                }
            }
            for b in &w.battered {
                for piece in &b.pieces {
                    let pts: Vec<[f64; 3]> = piece.points.iter().map(|p| [p.east, p.north, p.level]).collect();
                    dashed(&pts, 5.0 * wpp, 30, &mut ents);
                }
            }
            if w.alignment.is_none() {
                // The way along the start string: left and right are seen
                // looking this way.
                let reach = (40.0 * wpp).min(w.start.length() / 2.0);
                if let (Some(a), Some(b)) = (w.start.at(0.0), w.start.at(reach)) {
                    let (dx, dy) = (b.direction[0], b.direction[1]);
                    let head = 10.0 * wpp;
                    let tip = [b.east, b.north, b.level];
                    let wing = |s: f64| document::types::Vector3::new(tip[0] - head * dx + s * head * 0.5 * -dy, tip[1] - head * dy + s * head * 0.5 * dx, tip[2]);
                    let v = |p: [f64; 3]| document::types::Vector3::new(p[0], p[1], p[2]);
                    for (p, q) in [(v([a.east, a.north, a.level]), v(tip)), (wing(1.0), v(tip)), (wing(-1.0), v(tip))] {
                        let mut line = document::entities::Line::from_points(p, q);
                        line.common.color = document::types::Color::Index(2);
                        ents.push(EntityType::Line(line));
                    }
                }
            }
        }
        let wires = self.tabs[i].scene.wires_for_entities(&ents);
        self.tabs[i].scene.set_temp_graphics(wires);
        if let Some(state) = &mut self.dialogs.extend_grade_dialog {
            state.preview = Some(Preview { said, gaps, chainages, at: 0, section });
            state.said = None;
        }
        self.dialogs.extend_grade_worked = Some(std::sync::Arc::new(w));
    }

    /// A field or button of the panel.
    pub(in crate::app) fn update_extend_grade(&mut self, msg: ExtendGradeMsg) -> Task<Message> {
        let i = self.active_tab;
        match msg {
            ExtendGradeMsg::Apply => {
                let Some(state) = &self.dialogs.extend_grade_dialog else { return Task::none() };
                let done = state.request().and_then(|r| self.extend_grade(i, &r));
                match &done {
                    Ok(lines) => lines.iter().for_each(|l| self.command_line.push_info(l)),
                    Err(e) => self.command_line.push_error(&format!("{NAME}: {e}")),
                }
                self.tabs[i].scene.set_temp_graphics(Vec::new());
                if let Some(state) = &mut self.dialogs.extend_grade_dialog {
                    state.preview = None;
                    state.said = Some(done.map(|l| l.join(" ")));
                }
            }
            ExtendGradeMsg::Preview => self.preview_extend_grade(),
            ExtendGradeMsg::ZoomGap(k) => {
                let at = self.dialogs.extend_grade_dialog.as_ref().and_then(|s| s.preview.as_ref()).and_then(|p| p.gaps.get(k)).map(|g| g.at);
                if let Some(b) = at {
                    self.tabs[i].scene.zoom_to_window(glam::Vec3::new(b[0] as f32, b[1] as f32, 0.0), glam::Vec3::new(b[2] as f32, b[3] as f32, 0.0));
                }
            }
            msg => {
                let step = matches!(msg, ExtendGradeMsg::Step(_));
                if let Some(state) = &mut self.dialogs.extend_grade_dialog {
                    state.update(msg);
                }
                if step {
                    let doc = &self.tabs[i].scene.session.document;
                    let worked = self.dialogs.extend_grade_worked.clone();
                    if let (Some(w), Some(state)) = (worked, &mut self.dialogs.extend_grade_dialog) {
                        if let Some(p) = &mut state.preview {
                            p.section = p.chainages.get(p.at).map(|c| section_picture(doc, &w, *c));
                        }
                    }
                } else {
                    // A changed field: the preview is old.
                    self.tabs[i].scene.set_temp_graphics(Vec::new());
                }
            }
        }
        Task::none()
    }
}

fn start_extendgrade(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let request = match parse(command_text) {
        Ok(r) => r,
        Err(e) => {
            app.command_line.push_error(&format!("{NAME}: {e}"));
            return Some(Task::none());
        }
    };
    if request == Request::default() && crate::sys::file_dia() {
        app.open_extend_grade(i);
        return Some(Task::none());
    }
    if request == Request::default() {
        app.command_line.push_info(&crate::tf!(
            "{}: START \"<string>\" [ALIGNMENT \"<name>\"] (GRADE <%> | GRADEFROM \"<string>\" GRADETO \"<string>\") (DISTANCE <d> | TARGET \"<string>\" [PAST <d>] | FACE1 \"<string>\" FACE2 \"<string>\" PAST <d> | GROUND \"<surface>\" REACH <d>) [SIDE LEFT|RIGHT|BOTH] [SQUARE ALIGNMENT|START] [FROM <ch>] [TO <ch>] [SPACING <d>] [GAP <d>] [CHECK <d>] [NAME \"<name>\"] [LAYER \"<layer>\"] [STRIP YES] [BATTER \"<surface>\" CUT <x> FILL <x> BATTERREACH <d>] [FILE \"<table.csv>\"] [REPORT YES]",
            NAME
        ));
        return Some(Task::none());
    }
    match app.extend_grade(i, &request) {
        Ok(lines) => lines.iter().for_each(|l| app.command_line.push_info(l)),
        Err(e) => app.command_line.push_error(&format!("{NAME}: {e}")),
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.split_whitespace().next().is_some_and(|verb| verb.eq_ignore_ascii_case(NAME)),
    start: start_extendgrade,
});

inventory::submit!(crate::command::CommandRegistration { names: &["EXTENDGRADE"] });

#[cfg(test)]
#[path = "extend_grade_tests.rs"]
mod tests;
