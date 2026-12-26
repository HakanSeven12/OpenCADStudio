//! QUICKPROFILE: a temporary long or cross section along a line, shown in
//! its own pallet. Nothing is written to the drawing.
//!
//! The line is two clicks or a picked object (a line, polyline, 3D
//! polyline, feature line, survey figure or alignment), chainage 0 at its
//! start; or, Across, an alignment the section is square to
//! (`quick_profile_steps`). Every TIN and grid surface of the drawing is cut along it exactly
//! (`TinSurface::cut`: a point at every triangle edge crossed, broken at
//! holes and the surface's edge), and every other line it crosses is
//! labelled with its name or code: feature lines and survey figures by
//! name, surface breaklines by their definition's name, lines and
//! polylines by their layer (the code, as linework processing leaves it).
//!
//! This module is the pure part: the command that takes the line, and the
//! section, grades and differences worked out from the drawing.

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use document::entities::ExtendedEntityData;
use document::{EntityType, Handle};
use glam::DVec3;

/// Hands the line back to the host: `L x1 y1 x2 y2` (two clicks) or
/// `O <handle>` (a picked object, hexadecimal).
pub const PICKED: &str = "_QUICKPROFILE_PICKED";

/// Keeps the section in front in the drawing.
pub const KEEP: &str = "_QUICKPROFILE_KEEP";

/// Arcs are cut into chords at this many segments per radian (a 50 m
/// radius is off its chords by under 2 mm).
const SEGMENTS_PER_RADIAN: f64 = 64.0;

/// "Select a line, polyline, feature line, survey figure or alignment or
/// [Points]:", then "Specify second point:" when the first click hits
/// nothing (or after Points).
#[derive(Default)]
pub struct QuickProfileCommand {
    points: bool,
    /// Across: an alignment is picked, and the section is square to it.
    across: bool,
    first: Option<DVec3>,
}

impl QuickProfileCommand {
    pub fn new() -> Self {
        Self::default()
    }

    fn two_points(a: DVec3, b: DVec3) -> CmdResult {
        if (a.x - b.x).hypot(a.y - b.y) <= 0.0 {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{PICKED} L {} {} {} {}", a.x, a.y, b.x, b.y))
    }
}

impl CadCommand for QuickProfileCommand {
    fn name(&self) -> &'static str {
        "QUICKPROFILE"
    }

    fn prompt(&self) -> String {
        if self.across {
            return crate::tr!("quick-profile", "select-alignment");
        }
        match (self.points, self.first) {
            (_, Some(_)) => crate::tr!("quick-profile", "second-point"),
            (true, None) => crate::tr!("quick-profile", "first-point"),
            (false, None) => crate::tr!("quick-profile", "select"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.points || self.across || self.first.is_some() {
            Vec::new()
        } else {
            vec![CmdOption::new("Points", "P"), CmdOption::new("Across", "A")]
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        !self.points && self.first.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if self.across {
            // Where the alignment was picked: the section starts at the
            // step nearest it.
            if handle == Handle::NULL {
                return CmdResult::NeedPoint;
            }
            return CmdResult::Dispatch(format!("{PICKED} A {:X} {} {}", handle.value(), pt.x, pt.y));
        }
        if handle == Handle::NULL {
            // A click on nothing is the first of two points.
            self.first = Some(pt);
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{PICKED} O {:X}", handle.value()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.across {
            return CmdResult::NeedPoint;
        }
        match self.first {
            None => {
                self.first = Some(pt);
                CmdResult::NeedPoint
            }
            Some(a) => Self::two_points(a, pt),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.first.is_some() || self.points || self.across {
            return None;
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "P" | "POINTS" => self.points = true,
            "A" | "ACROSS" => self.across = true,
            _ => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandStart::new(&["QUICKPROFILE"], || Box::new(QuickProfileCommand::new())));

/// What the host was handed: the two clicked points, or a picked object.
#[derive(Debug, Clone, PartialEq)]
pub enum Picked {
    Points([f64; 2], [f64; 2]),
    Object(Handle),
    /// Across this alignment, picked at this point.
    Across(Handle, [f64; 2]),
}

/// Reads the text after [`PICKED`].
pub fn parse_picked(rest: &str) -> Option<Picked> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    match words.as_slice() {
        ["L", a, b, c, d] => Some(Picked::Points([a.parse().ok()?, b.parse().ok()?], [c.parse().ok()?, d.parse().ok()?])),
        ["O", h] => u64::from_str_radix(h, 16).ok().map(|h| Picked::Object(Handle::new(h))),
        ["A", h, x, y] => Some(Picked::Across(Handle::new(u64::from_str_radix(h, 16).ok()?), [x.parse().ok()?, y.parse().ok()?])),
        _ => None,
    }
}

fn arch(e: &EntityType) -> Option<&document::classes::ToolsetEntity> {
    match e {
        EntityType::Extended(x) => match &x.data {
            ExtendedEntityData::Civil(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// A feature line's 3D points: its edge in the topology of the site (or
/// feature line container) that holds it.
fn feature_line_points(doc: &document::Document, e: &EntityType) -> Option<Vec<[f64; 3]>> {
    let a = arch(e)?;
    let container = a.feature_line_container()?;
    let document::objects::ObjectType::Civil(o) = doc.objects.get(&Handle::new(container))? else { return None };
    // A siteless line's own container lists no members.
    let members = o.site_members();
    let index = members.iter().position(|h| *h == e.common().handle.value()).or_else(|| members.is_empty().then_some(0))?;
    let topology = o.topology()?;
    Some(topology.edge_points(index).into_iter().map(|p| [p.x, p.y, p.z]).collect())
}

/// The 3D points of a linear object, in its own order; `None` for anything
/// that is not one. Arcs are cut into chords; a closed object ends where it
/// starts.
pub fn object_points(doc: &document::Document, e: &EntityType) -> Option<Vec<[f64; 3]>> {
    let points: Vec<[f64; 3]> = match e {
        EntityType::Line(l) => vec![[l.start.x, l.start.y, l.start.z], [l.end.x, l.end.y, l.end.z]],
        EntityType::Polyline3D(p) => {
            let mut v: Vec<[f64; 3]> = p.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect();
            if p.is_closed() && v.len() > 2 {
                v.push(v[0]);
            }
            v
        }
        EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Arc(_) => {
            crate::entities::curve::entity_curve(e)?.tessellate(SEGMENTS_PER_RADIAN)
        }
        EntityType::Extended(_) => {
            let a = arch(e)?;
            match a.dxf_name.as_str() {
                "AECC_FEATURE_LINE" => feature_line_points(doc, e)?,
                "AECC_SVFIGURE" => a.survey_figure_geometry()?.vertices.iter().map(|v| [v.x, v.y, v.z]).collect(),
                "AECC_ALIGNMENT" => super::point_intersect::alignment_curve(e)?.tessellate(SEGMENTS_PER_RADIAN).into_iter().map(|[x, y]| [x, y, 0.0]).collect(),
                _ => return None,
            }
        }
        _ => return None,
    };
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(points.len());
    for p in points {
        if out.last().is_none_or(|q| q[0] != p[0] || q[1] != p[1]) {
            out.push(p);
        }
    }
    (out.len() >= 2).then_some(out)
}

/// The plan path of a picked object.
pub fn object_path(doc: &document::Document, e: &EntityType) -> Option<Vec<[f64; 2]>> {
    Some(object_points(doc, e)?.into_iter().map(|[x, y, _]| [x, y]).collect())
}

/// A line the section may cross, with the text it is labelled by.
#[derive(Debug, Clone, PartialEq)]
pub struct Linework {
    pub handle: Handle,
    pub label: String,
    pub points: Vec<[f64; 3]>,
    /// A 2D object at elevation 0: its crossings have no elevation.
    pub flat: bool,
}

/// Every line in model space the section can label, and each surface's
/// breaklines held by its definitions.
pub fn linework(doc: &document::Document) -> Vec<Linework> {
    let mut out = Vec::new();
    for e in doc.model_space_entities() {
        let handle = e.common().handle;
        if let Some(a) = arch(e) {
            if matches!(a.dxf_name.as_str(), "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE") {
                let name = a.surface_name().unwrap_or_default();
                for d in a.tin_definitions().map(|(d, _)| d).unwrap_or_default() {
                    use document::classes::aec::civil::TinOperation as Op;
                    let lines = match &d.operation {
                        Op::Breaklines(_, lines) | Op::WallBreaklines { lines, .. } => lines,
                        _ => continue,
                    };
                    let label = d.texts.first().filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| name.clone());
                    for line in lines.polylines.iter().filter(|l| l.len() >= 2) {
                        out.push(Linework { handle, label: label.clone(), points: line.iter().map(|p| [p.x, p.y, p.z]).collect(), flat: false });
                    }
                }
                continue;
            }
        }
        if matches!(e, EntityType::Extended(_)) && !arch(e).is_some_and(|a| matches!(a.dxf_name.as_str(), "AECC_FEATURE_LINE" | "AECC_SVFIGURE")) {
            continue;
        }
        let Some(points) = object_points(doc, e) else { continue };
        let label = match arch(e) {
            Some(a) if a.dxf_name == "AECC_FEATURE_LINE" => a.feature_line_name().map(|n| n.0).filter(|n| !n.is_empty()).unwrap_or_else(|| e.common().layer.clone()),
            Some(a) => a.survey_figure().map(|f| f.name).filter(|n| !n.is_empty()).unwrap_or_else(|| e.common().layer.clone()),
            None => e.common().layer.clone(),
        };
        let flat = !matches!(e, EntityType::Polyline3D(_) | EntityType::Extended(_)) && points.iter().all(|p| p[2] == 0.0);
        out.push(Linework { handle, label, points, flat });
    }
    out
}

/// One surface along the section: runs of (chainage, elevation).
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceCut {
    pub handle: Handle,
    pub name: String,
    pub runs: Vec<Vec<[f64; 2]>>,
}

/// A line the section crosses.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    pub chainage: f64,
    pub elevation: Option<f64>,
    pub label: String,
}

/// A quick section: the plan path, the surfaces cut along it and the lines
/// it crosses (in chainage order).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Section {
    pub path: Vec<[f64; 2]>,
    pub length: f64,
    pub surfaces: Vec<SurfaceCut>,
    pub crossings: Vec<Crossing>,
    /// The alignment the section was taken along, if it was one: such a
    /// section can be kept in the drawing.
    pub alignment: Option<Handle>,
    /// Where a cross section square to an alignment stands; none for a
    /// section along a line.
    pub across: Option<super::quick_profile_steps::Across>,
}

/// A part of a surface along an alignment, as a surface profile keeps it.
pub struct SampledRun {
    /// Where it runs along the alignment, as distances from its start; none
    /// for the whole of it.
    pub range: Option<(f64, f64)>,
    /// Station and elevation at every triangle edge crossed, stations rising.
    pub chain: Vec<document::types::Vector2>,
}

/// TIN surface `surface` along `alignment`: one run, or one for each part
/// where the surface has holes or ends. Empty when they do not meet, or when
/// either is not of its kind.
pub fn surface_along(doc: &document::Document, alignment: Handle, surface: Handle) -> Vec<SampledRun> {
    let is = |h: Handle, class: &str| doc.get_entity(h).filter(|e| arch(e).is_some_and(|a| a.dxf_name == class));
    let (Some(entity), Some(_)) = (is(alignment, "AECC_ALIGNMENT"), is(surface, "AECC_TIN_SURFACE")) else { return Vec::new() };
    let (Some(path), Some(stations), Some(tin)) = (object_path(doc, entity), super::point_alignment::StationReader::of(entity), crate::entities::civil::current_tin(doc, surface)) else {
        return Vec::new();
    };
    let line: Vec<ocs_tin::Vector2> = path.iter().map(|p| ocs_tin::Vector2::new(p[0], p[1])).collect();
    let cut = ocs_model::entities::civil::engine_tin_of(&tin).cut(&line).unwrap_or_default();
    let (start, length) = (stations.start(), stations.length());
    cut.iter()
        .flat_map(|run| {
            // A part of the alignment that is not drawn has no stations: the
            // run stops before it and starts again after it.
            let mut chains: Vec<Vec<document::types::Vector2>> = vec![Vec::with_capacity(run.len())];
            for p in run {
                // The path is the alignment's chords: the station is read
                // from the curve itself.
                let Some(station) = stations.at(p.position.x, p.position.y) else {
                    if chains.last().is_some_and(|c| !c.is_empty()) {
                        chains.push(Vec::new());
                    }
                    continue;
                };
                let chain = chains.last_mut().expect("a chain");
                if chain.last().is_none_or(|q| station > q.x + 1e-9) {
                    chain.push(document::types::Vector2::new(station, p.position.z));
                }
            }
            chains
        })
        .filter_map(|chain| {
            let (from, to) = (chain.first()?.x - start, chain.last()?.x - start);
            let whole = from <= 1e-6 && to >= length - 1e-6;
            (chain.len() >= 2).then(|| SampledRun { range: (!whole).then(|| (from.max(0.0), to.min(length))), chain })
        })
        .collect()
}

/// The surfaces of the drawing (TIN and grid), by handle and name.
pub fn surfaces(doc: &document::Document) -> Vec<(Handle, String, std::sync::Arc<document::classes::aec::civil::TinSurface>)> {
    doc.model_space_entities()
        .filter_map(|e| {
            let a = arch(e)?;
            matches!(a.dxf_name.as_str(), "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE").then_some(())?;
            let tin = crate::entities::civil::current_tin(doc, e.common().handle)?;
            Some((e.common().handle, a.surface_name().unwrap_or_default(), tin))
        })
        .collect()
}

/// The section of the drawing along `path`. `skip` is the picked object,
/// which lies along the path and is not a crossing.
pub fn section(doc: &document::Document, path: &[[f64; 2]], skip: Option<Handle>) -> Section {
    let line: Vec<ocs_tin::Vector2> = path.iter().map(|p| ocs_tin::Vector2::new(p[0], p[1])).collect();
    let length = path.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let surfaces = doc
        .model_space_entities()
        .filter_map(|e| {
            let a = arch(e)?;
            matches!(a.dxf_name.as_str(), "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE").then_some(())?;
            let handle = e.common().handle;
            // Made ready to cut once while the surface is the same: a section
            // stepped along an alignment cuts it again at every step.
            let runs = match ocs_model::entities::civil::current_cutter(doc, handle) {
                // A surface too far away for the exact cut has nothing to show.
                Some(cutter) => cutter.cut(&line).unwrap_or_default(),
                None => {
                    crate::entities::civil::current_tin(doc, handle)?;
                    Vec::new()
                }
            };
            Some(SurfaceCut { handle, name: a.surface_name().unwrap_or_default(), runs: runs.iter().map(|r| r.iter().map(|p| [p.chainage, p.position.z]).collect()).collect() })
        })
        .collect();
    let mut crossings: Vec<Crossing> = linework(doc).into_iter().filter(|l| Some(l.handle) != skip).flat_map(|l| crossings_of(path, &l)).collect();
    crossings.sort_by(|a, b| a.chainage.total_cmp(&b.chainage).then_with(|| a.label.cmp(&b.label)));
    crossings.dedup_by(|a, b| (a.chainage - b.chainage).abs() < 1e-9 && a.label == b.label);
    let alignment = skip.filter(|h| doc.get_entity(*h).and_then(arch).is_some_and(|a| a.dxf_name == "AECC_ALIGNMENT"));
    Section { path: path.to_vec(), length, surfaces, crossings, alignment, across: None }
}

/// Where `l` crosses the plan path: chainage and its elevation there.
pub fn crossings_of(path: &[[f64; 2]], l: &Linework) -> Vec<Crossing> {
    let mut out = Vec::new();
    let mut start = 0.0;
    for (k, w) in path.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if length == 0.0 {
            continue;
        }
        for s in l.points.windows(2) {
            let (p, q) = (s[0], s[1]);
            let e = [q[0] - p[0], q[1] - p[1]];
            let den = d[0] * e[1] - d[1] * e[0];
            if den == 0.0 {
                continue;
            }
            let f = [p[0] - a[0], p[1] - a[1]];
            let t = (f[0] * e[1] - f[1] * e[0]) / den;
            let u = (f[0] * d[1] - f[1] * d[0]) / den;
            // The path's own end belongs to the next piece, except the last.
            let last = k + 2 == path.len();
            if t >= 0.0 && (t < 1.0 || last && t <= 1.0) && (0.0..=1.0).contains(&u) {
                let z = p[2] + u * (q[2] - p[2]);
                out.push(Crossing { chainage: start + t * length, elevation: (!l.flat).then_some(z), label: l.label.clone() });
            }
        }
        start += length;
    }
    out
}

/// The elevation of `runs` at chainage `c`, `None` off them.
pub fn elevation_at(runs: &[Vec<[f64; 2]>], c: f64) -> Option<f64> {
    runs.iter().find_map(|r| {
        r.windows(2).find_map(|w| {
            let (a, b) = (w[0], w[1]);
            (a[0] <= c && c <= b[0] && b[0] > a[0]).then(|| a[1] + (c - a[0]) / (b[0] - a[0]) * (b[1] - a[1]))
        })
    })
}

/// The height of surface `a` above surface `b` at chainage `c`.
pub fn difference(a: &SurfaceCut, b: &SurfaceCut, c: f64) -> Option<f64> {
    Some(elevation_at(&a.runs, c)? - elevation_at(&b.runs, c)?)
}

/// The plan point at chainage `c` along `path` (its ends past either end).
pub fn plan_at(path: &[[f64; 2]], c: f64) -> Option<[f64; 2]> {
    let mut left = c.max(0.0);
    for w in path.windows(2) {
        let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= length && length > 0.0 {
            let t = left / length;
            return Some([w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]);
        }
        left -= length;
    }
    path.last().copied()
}

/// One grade along a run: from and to chainage, rise over run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub from: f64,
    pub to: f64,
    pub grade: f64,
}

/// The grades of a run, piece by piece, with pieces shorter than
/// `min_length` joined to the next (a short last one to the one before).
pub fn grades(run: &[[f64; 2]], min_length: f64) -> Vec<Grade> {
    let mut spans: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut open: Option<[f64; 2]> = None;
    for w in run.windows(2) {
        let start = open.unwrap_or(w[0]);
        if w[1][0] - start[0] >= min_length {
            spans.push((start, w[1]));
            open = None;
        } else {
            open = Some(start);
        }
    }
    if let (Some(_), Some(end)) = (open, run.last()) {
        match spans.last_mut() {
            Some(last) => last.1 = *end,
            None => spans.push((run[0], *end)),
        }
    }
    spans
        .into_iter()
        .filter(|(a, b)| b[0] > a[0])
        .map(|(a, b)| Grade { from: a[0], to: b[0], grade: (b[1] - a[1]) / (b[0] - a[0]) })
        .collect()
}

/// How grades are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GradeStyle {
    #[default]
    Percent,
    /// `1 in x` (a fall written with a minus sign).
    OneIn,
}

/// `grade` as text: `-2.50%`, or `-1 in 40.0`; level is `0.00%` and `level`.
pub fn grade_text(grade: f64, style: GradeStyle) -> String {
    match style {
        GradeStyle::Percent => format!("{:.2}%", grade * 100.0 + 0.0),
        GradeStyle::OneIn if (grade * 1e4).round() == 0.0 => crate::tr!("quick-profile", "level"),
        GradeStyle::OneIn => format!("{}1 in {:.1}", if grade < 0.0 { "-" } else { "" }, 1.0 / grade.abs()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Line, LwPolyline, Polyline3D};
    use document::types::{Vector2, Vector3};

    /// Near the origin and at survey coordinates.
    const PLACES: [(f64, f64); 2] = [(0.0, 0.0), (500_000.0, 6_000_000.0)];

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// A drawing with one surface: two planes meeting at a ridge at x = 40
    /// (z 12), rising at 5 % to it and falling at 10 % after, over
    /// x 0..100, y 0..100.
    fn two_planes(o: (f64, f64)) -> document::Document {
        let mut doc = document::Document::new();
        let z = |x: f64| if x <= 40.0 { 10.0 + 0.05 * x } else { 12.0 - 0.1 * (x - 40.0) };
        let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (100.0, 0.0), (0.0, 100.0), (40.0, 100.0), (100.0, 100.0)].iter().map(|&(x, y)| Vector3::new(o.0 + x, o.1 + y, z(x))).collect();
        let t = [[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
        document::classes::aec::civil::add_tin_surface_from_triangles(&mut doc, "Design", &v, &t, &[false; 4], None).unwrap();
        doc
    }

    #[test]
    fn two_clicks_and_a_pick_hand_the_line_back() {
        let mut c = QuickProfileCommand::new();
        assert!(c.needs_entity_pick());
        assert!(matches!(c.on_entity_pick(Handle::NULL, DVec3::new(500_010.5, 6_000_030.0, 0.0)), CmdResult::NeedPoint));
        assert!(!c.needs_entity_pick());
        let CmdResult::Dispatch(s) = c.on_point(DVec3::new(500_090.5, 6_000_030.0, 0.0)) else { panic!("no line") };
        assert_eq!(parse_picked(&s[PICKED.len()..]), Some(Picked::Points([500_010.5, 6_000_030.0], [500_090.5, 6_000_030.0])));

        let mut c = QuickProfileCommand::new();
        let CmdResult::Dispatch(s) = c.on_entity_pick(Handle::new(0x2A), DVec3::ZERO) else { panic!("no pick") };
        assert_eq!(parse_picked(&s[PICKED.len()..]), Some(Picked::Object(Handle::new(0x2A))));

        let mut c = QuickProfileCommand::new();
        assert!(matches!(c.on_text_input("p"), Some(CmdResult::NeedPoint)));
        assert!(!c.needs_entity_pick());
        assert!(matches!(c.on_point(DVec3::new(1.0, 2.0, 0.0)), CmdResult::NeedPoint));
        // The same point twice is no line.
        assert!(matches!(c.on_point(DVec3::new(1.0, 2.0, 0.0)), CmdResult::NeedPoint));
    }

    #[test]
    fn a_section_across_two_planes_breaks_at_the_ridge() {
        for o in PLACES {
            let doc = two_planes(o);
            let s = section(&doc, &[[o.0 + 10.0, o.1 + 30.0], [o.0 + 90.0, o.1 + 30.0]], None);
            assert!(near(s.length, 80.0));
            assert_eq!(s.surfaces.len(), 1);
            assert_eq!(s.surfaces[0].name, "Design");
            let run = &s.surfaces[0].runs[0];
            let expected = [[0.0, 10.5], [2.0, 10.6], [30.0, 12.0], [48.0, 10.2], [80.0, 7.0]];
            assert_eq!(run.len(), expected.len(), "{run:?}");
            assert!(run.iter().zip(&expected).all(|(p, e)| near(p[0], e[0]) && near(p[1], e[1])), "{run:?}");
            // Grades: the diagonal at chainage 2 splits the 5 % piece.
            let g = grades(run, 0.0);
            assert!(g.iter().map(|g| g.grade).zip([0.05, 0.05, -0.1, -0.1]).all(|(a, b)| near(a, b)), "{g:?}");
            // With a 5 m minimum the 2 m piece joins the next.
            let g = grades(run, 5.0);
            assert_eq!(g.len(), 3, "{g:?}");
            assert!(near(g[0].from, 0.0) && near(g[0].to, 30.0) && near(g[0].grade, 0.05), "{g:?}");
            assert!(near(elevation_at(&s.surfaces[0].runs, 35.0).unwrap(), 11.5));
            assert_eq!(elevation_at(&s.surfaces[0].runs, 81.0), None);
            let p = plan_at(&s.path, 30.0).unwrap();
            assert!(near(p[0], o.0 + 40.0) && near(p[1], o.1 + 30.0));
        }
    }

    #[test]
    fn crossed_lines_are_labelled_with_their_code_and_elevation() {
        for o in PLACES {
            let mut doc = two_planes(o);
            // A 3D kerb line across the section, rising 10.0 → 11.0 over y 0..100.
            let mut kerb = Polyline3D::new();
            kerb.add_vertex(Vector3::new(o.0 + 20.0, o.1, 10.0));
            kerb.add_vertex(Vector3::new(o.0 + 20.0, o.1 + 100.0, 11.0));
            kerb.common.layer = "KERB".into();
            doc.add_entity(EntityType::Polyline3D(kerb)).unwrap();
            // A 2D line at elevation 0 (a plan line): a crossing with no elevation.
            let mut fence = Line::from_points(Vector3::new(o.0 + 70.0, o.1, 0.0), Vector3::new(o.0 + 70.0, o.1 + 100.0, 0.0));
            fence.common.layer = "FENCE".into();
            doc.add_entity(EntityType::Line(fence)).unwrap();
            // A line beside the section is not crossed.
            doc.add_entity(EntityType::Line(Line::from_points(Vector3::new(o.0 + 95.0, o.1 + 40.0, 0.0), Vector3::new(o.0 + 99.0, o.1 + 60.0, 0.0)))).unwrap();

            let s = section(&doc, &[[o.0 + 10.0, o.1 + 30.0], [o.0 + 90.0, o.1 + 30.0]], None);
            assert_eq!(s.crossings.len(), 2, "{:?}", s.crossings);
            assert_eq!(s.crossings[0].label, "KERB");
            assert!(near(s.crossings[0].chainage, 10.0) && near(s.crossings[0].elevation.unwrap(), 10.3));
            assert_eq!(s.crossings[1], Crossing { chainage: s.crossings[1].chainage, elevation: None, label: "FENCE".into() });
            assert!(near(s.crossings[1].chainage, 60.0));
        }
    }

    #[test]
    fn the_picked_object_is_the_path_and_not_a_crossing() {
        for o in PLACES {
            let mut doc = two_planes(o);
            // An L-shaped polyline: east 30 m, then north 40 m.
            let mut pl = LwPolyline::new();
            for (x, y) in [(10.0, 10.0), (40.0, 10.0), (40.0, 50.0)] {
                pl.add_point(Vector2::new(o.0 + x, o.1 + y));
            }
            pl.common.layer = "CL".into();
            let h = doc.add_entity(EntityType::LwPolyline(pl)).unwrap();
            let e = doc.get_entity(h).unwrap().clone();
            let path = object_path(&doc, &e).unwrap();
            assert_eq!(path.len(), 3);
            let s = section(&doc, &path, Some(h));
            assert!(near(s.length, 70.0));
            assert!(s.crossings.is_empty(), "{:?}", s.crossings);
            // Up the ridge at 5 % to chainage 30, then along it (level).
            let run = &s.surfaces[0].runs[0];
            assert!(near(run[0][1], 10.5) && near(*run.last().map(|p| &p[1]).unwrap(), 12.0), "{run:?}");
            let g = grades(run, 0.0);
            assert!(near(g.last().unwrap().grade, 0.0), "{g:?}");
        }
    }

    #[test]
    fn two_surfaces_give_their_difference() {
        for o in PLACES {
            let mut doc = two_planes(o);
            // An as-built 0.25 m below the design everywhere on x 0..40.
            let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (40.0, 100.0), (0.0, 100.0)].iter().map(|&(x, y)| Vector3::new(o.0 + x, o.1 + y, 9.75 + 0.05 * x)).collect();
            document::classes::aec::civil::add_tin_surface_from_triangles(&mut doc, "Asbuilt", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
            let s = section(&doc, &[[o.0 + 10.0, o.1 + 30.0], [o.0 + 90.0, o.1 + 30.0]], None);
            assert_eq!(s.surfaces.len(), 2);
            let (design, asbuilt) = (&s.surfaces[0], &s.surfaces[1]);
            assert!(near(difference(asbuilt, design, 15.0).unwrap(), -0.25));
            // The as-built ends at x = 40 (chainage 30).
            assert_eq!(difference(asbuilt, design, 40.0), None);
        }
    }

    #[test]
    fn grades_are_written_in_percent_or_one_in() {
        assert_eq!(grade_text(-0.025, GradeStyle::Percent), "-2.50%");
        assert_eq!(grade_text(0.0, GradeStyle::Percent), "0.00%");
        assert_eq!(grade_text(-0.025, GradeStyle::OneIn), "-1 in 40.0");
        assert_eq!(grade_text(0.5, GradeStyle::OneIn), "1 in 2.0");
        assert_eq!(grade_text(0.00001, GradeStyle::OneIn), "level");
    }
}
