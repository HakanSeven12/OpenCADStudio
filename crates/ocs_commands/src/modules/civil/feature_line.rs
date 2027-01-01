//! The Feature Line menu's commands: Create Feature Line (DRAWFEATURELINE,
//! drawn point by point after its window), the alignment and corridor
//! picks of Create Feature Lines from Alignment and Create Feature Line
//! from Corridor, and Create Feature Line from Stepped Offset
//! (OFFSETFEATURE). The prompts and messages are the measured ones.

use super::typed::{factor, length};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::model::wire_model::WireModel;
use document::{EntityType, Handle};
use glam::{DVec2, DVec3};

fn t(s: &'static str) -> String {
    crate::t!(s).into_owned()
}

/// DRAWFEATURELINE's line, handed to the app: `x y z bulge;...` and
/// `closed` when Close ended it.
pub const DRAW_DONE: &str = "_FLDRAW_DONE";
/// DRAWFEATURELINE's Surface (`<x> <y>`): the app shows Select Surface
/// and answers with [`SURFACE_ANSWER`] typed to the command; with `auto`
/// after the point it answers with the surface chosen last (or the
/// drawing's first) without the window.
pub const DRAW_SURFACE: &str = "_FLDRAW_SURFACE";
/// The elevation Select Surface gave (`<name>\t<z>`; empty: cancelled).
pub const SURFACE_ANSWER: &str = "\u{1}SURFACE ";
/// Create Feature Lines from Alignment: the alignment picked (`<handle>`
/// hexadecimal), or the list asked (nothing after it).
pub const ALIGNMENT_PICKED: &str = "_FLALIGN_PICKED";
/// Create Feature Line from Corridor: `All`, `Regions <h>...`,
/// `Polygons <h>...` or `Lines <corridor>:<code>...`.
pub const CORRIDOR_PICKED: &str = "_FLCORRIDOR_PICKED";
/// OFFSETFEATURE's offset: `<source> <layer: S|C> <x y z bulge;...>`.
pub const OFFSET_DONE: &str = "_FLOFFSET_DONE";
/// OFFSETFEATURE's Name: the app shows Select Feature Line and answers
/// with [`NAME_ANSWER`].
pub const OFFSET_NAME: &str = "_FLOFFSET_NAME";
/// The feature line Select Feature Line gave (`<handle>`; empty:
/// cancelled).
pub const NAME_ANSWER: &str = "\u{1}FEATURELINE ";

/// How a segment's end takes its elevation. The mode chosen stays for the
/// next segment (measured).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rise {
    Grade,
    Slope,
    Elevation,
    Difference,
    Transition,
}

/// The Slope option (a run over a rise): its own text, apart from the
/// generic "Slope" that some languages give the word they use for Grade
/// (tr-TR: Grade "Eğim", this Slope "Şev").
fn slope_option() -> CmdOption {
    CmdOption { source_label: None, label: crate::tr!("featureline-cmd", "fl-slope-ratio"), keyword: "S".into() }
}

impl Rise {
    fn word(self) -> &'static str {
        match self {
            Rise::Grade => "Grade",
            Rise::Slope => "Slope",
            Rise::Elevation => "Elevation",
            Rise::Difference => "Difference",
            Rise::Transition => "Transition",
        }
    }

    fn of(typed: &str, among: &[Rise]) -> Option<Rise> {
        let up = typed.trim().to_ascii_uppercase();
        if up.is_empty() {
            return None;
        }
        among.iter().copied().find(|r| {
            let w = r.word().to_ascii_uppercase();
            w.starts_with(&up)
        })
    }
}

/// A point of the line being drawn: where it is, its elevation (none while
/// a transition leaves it open) and the bulge of the segment that ends at
/// it.
#[derive(Clone, Copy, Debug)]
struct Drawn {
    at: DVec2,
    z: Option<f64>,
    bulge: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum DrawStep {
    Start,
    StartElevation,
    Next,
    ArcEnd,
    ArcRadius,
    ArcSecond,
    ArcSecondEnd(DVec2),
    Length,
    Rise,
    /// The rise's SUrface: the surface's elevation at the point (the
    /// default) or one typed.
    SurfaceElevation(f64),
}

/// The rise DRAWFEATURELINE used last in this session (measured: the next
/// run starts with it).
static DRAW_RISE: std::sync::Mutex<Option<Rise>> = std::sync::Mutex::new(None);

/// The decimal places the drawing's ambient settings give distances,
/// elevations, grades and slopes (measured: the metric template 3, 3, 2,
/// 2; Corridor-5c, in feet, 4, 3, 3, 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    pub distance: usize,
    pub elevation: usize,
    pub grade: usize,
    pub slope: usize,
}

impl Default for Places {
    fn default() -> Self {
        Self { distance: 3, elevation: 3, grade: 2, slope: 2 }
    }
}

/// The part of DRAWFEATURELINE after its window: a start point and its
/// elevation, then each next point (a line or an arc tangent to the line
/// before it) with the elevation its rise gives.
pub struct DrawFeatureLineCommand {
    step: DrawStep,
    points: Vec<Drawn>,
    rise: Rise,
    arc: bool,
    /// Whether the drawing has a surface (the start elevation offers
    /// Surface).
    surfaces: bool,
    /// The drawing's unit mark ("m", "'").
    unit: &'static str,
    /// A radius given for the next arc.
    radius: Option<f64>,
    places: Places,
}

impl DrawFeatureLineCommand {
    pub fn new(surfaces: bool, unit: &'static str, places: Places) -> Self {
        let rise = DRAW_RISE.lock().ok().and_then(|r| *r).unwrap_or(Rise::Grade);
        Self { step: DrawStep::Start, points: Vec::new(), rise, arc: false, surfaces, unit, radius: None, places }
    }

    /// Asks the app for a surface's elevation at the last point (`auto`:
    /// the surface chosen last, without the window).
    fn surface_asked(&self, auto: bool) -> CmdResult {
        let at = self.points.last().map_or(DVec2::ZERO, |p| p.at);
        CmdResult::Dispatch(format!("{DRAW_SURFACE} {} {}{}", at.x, at.y, if auto { " auto" } else { "" }))
    }

    /// A rise option's label: with a surface, Slope and Surface take two
    /// letters (measured "SLope", "SUrface").
    fn rise_option(&self, r: Rise) -> CmdOption {
        match r {
            Rise::Slope if self.surfaces => CmdOption::new("SLope", "SL"),
            Rise::Slope => slope_option(),
            _ => CmdOption::new(r.word(), &r.word()[..1]),
        }
    }

    fn last(&self) -> Option<Drawn> {
        self.points.last().copied()
    }

    /// The elevation of the last point with one (the line's current
    /// elevation).
    fn current_z(&self) -> f64 {
        self.points.iter().rev().find_map(|p| p.z).unwrap_or(0.0)
    }

    /// The direction the line leaves its last point in: along the last
    /// segment, or the tangent at the end of the last arc.
    fn direction(&self) -> Option<DVec2> {
        let n = self.points.len();
        if n < 2 {
            return None;
        }
        let (a, b) = (self.points[n - 2].at, self.points[n - 1].at);
        let chord = (b - a).normalize_or_zero();
        let bulge = self.points[n - 1].bulge;
        if bulge == 0.0 {
            return Some(chord);
        }
        // The tangent at an arc's end turns by half its angle past the chord.
        let half = 2.0 * bulge.atan();
        Some(DVec2::from_angle(half).rotate(chord))
    }

    /// The bulge of an arc from the last point to `end`, tangent to the
    /// line before it (a straight continuation when there is none).
    fn tangent_bulge(&self, end: DVec2) -> f64 {
        let (Some(dir), Some(start)) = (self.direction(), self.last()) else { return 0.0 };
        let chord = end - start.at;
        if chord.length_squared() < 1e-24 {
            return 0.0;
        }
        // The arc's half-angle is the angle from the tangent to the chord.
        let half = dir.angle_to(chord);
        (half / 2.0).tan()
    }

    /// The plan length of the segment ending at point `k`.
    fn segment_length(&self, k: usize) -> f64 {
        let (a, b) = (self.points[k - 1].at, self.points[k].at);
        let chord = a.distance(b);
        let bulge = self.points[k].bulge;
        if bulge == 0.0 {
            return chord;
        }
        let theta = 4.0 * bulge.atan();
        let r = chord / (2.0 * (theta / 2.0).sin()).abs();
        r * theta.abs()
    }

    /// The point placed: its segment's length line, then its rise prompt.
    fn placed(&mut self, at: DVec2, bulge: f64) -> CmdResult {
        self.points.push(Drawn { at, z: None, bulge });
        self.step = DrawStep::Rise;
        let k = self.points.len() - 1;
        let unit = self.unit;
        let p = self.places;
        // Measured: the line shows the segment as if level (the rise's
        // default), before the rise is asked, each value with the drawing's
        // precision.
        CmdResult::ReportMessage(crate::tf!(
            "Distance {}{},  Grade {},  Slope Horizontal,  Elevation {}{}",
            format!("{:.*}", p.distance, self.segment_length(k)),
            unit,
            format!("{:.*}", p.grade, 0.0),
            format!("{:.*}", p.elevation, self.current_z()),
            unit
        )
        .into_owned())
    }

    /// The rise typed: the new point's elevation, and the open transition
    /// points before it graded between their known ends.
    fn rise_given(&mut self, value: f64) {
        let k = self.points.len() - 1;
        let base = self.current_z();
        let len = self.segment_length(k);
        let z = match self.rise {
            Rise::Grade => base + value / 100.0 * len,
            // A slope is run over rise; the default (99999999) is level.
            Rise::Slope if value.abs() >= 99_999_999.0 || value == 0.0 => base,
            Rise::Slope => base + len / value,
            Rise::Elevation => value,
            Rise::Difference => base + value,
            Rise::Transition => base,
        };
        self.points[k].z = Some(z);
        self.settle_transitions();
        self.step = if self.arc { DrawStep::ArcEnd } else { DrawStep::Next };
    }

    /// Points a transition left open take the grade between the known
    /// points on each side, by plan length.
    fn settle_transitions(&mut self) {
        let n = self.points.len();
        let mut i = 0;
        while i < n {
            if self.points[i].z.is_some() {
                i += 1;
                continue;
            }
            let start = i - 1;
            let mut end = i;
            while end < n && self.points[end].z.is_none() {
                end += 1;
            }
            if end == n {
                return;
            }
            let lengths: Vec<f64> = (start + 1..=end).map(|k| self.segment_length(k)).collect();
            let total: f64 = lengths.iter().sum();
            let (z0, z1) = (self.points[start].z.unwrap_or(0.0), self.points[end].z.unwrap_or(0.0));
            let mut walked = 0.0;
            for (j, k) in (start + 1..end).enumerate() {
                walked += lengths[j];
                self.points[k].z = Some(if total > 0.0 { z0 + (z1 - z0) * walked / total } else { z0 });
            }
            i = end;
        }
    }

    fn rise_options(&self) -> Vec<Rise> {
        [Rise::Grade, Rise::Slope, Rise::Elevation, Rise::Difference, Rise::Transition].into_iter().filter(|r| *r != self.rise).collect()
    }

    /// The line handed to the app.
    fn done(&mut self, closed: bool) -> CmdResult {
        if self.points.len() < 2 {
            return CmdResult::Done;
        }
        // A transition still open at the end stays at the line's elevation.
        let z = self.current_z();
        let mut s = format!("{DRAW_DONE} ");
        for (k, p) in self.points.iter().enumerate() {
            // The bulge kept is the one of the segment that starts at the point.
            let bulge = self.points.get(k + 1).map_or(0.0, |q| q.bulge);
            s.push_str(&format!("{} {} {} {};", p.at.x, p.at.y, p.z.unwrap_or(z), bulge));
        }
        if closed {
            s.push_str("closed");
        }
        CmdResult::Dispatch(s)
    }

    fn point_required() -> Option<CmdResult> {
        Some(CmdResult::ReportError(t("Point or option keyword required.")))
    }
}

impl Drop for DrawFeatureLineCommand {
    fn drop(&mut self) {
        if let Ok(mut r) = DRAW_RISE.lock() {
            *r = Some(self.rise);
        }
    }
}

impl DrawFeatureLineCommand {
    fn full_prompt(&self) -> String {
        let keys = |o: Vec<CmdOption>| o.iter().map(|o| o.label.clone()).collect::<Vec<_>>().join("/");
        match self.step {
            DrawStep::Next | DrawStep::ArcEnd => format!("{} [{}]:", self.prompt_head(), keys(self.options())),
            DrawStep::Rise => {
                let p = self.places;
                let default = match self.rise {
                    Rise::Slope => format!("{:.*}", p.slope, 99_999_999.0),
                    Rise::Elevation => format!("{:.*}", p.elevation, self.current_z()),
                    Rise::Difference => format!("{:.*}", p.elevation, 0.0),
                    _ => format!("{:.*}", p.grade, 0.0),
                };
                format!("{} [{}] <{default}>:", self.prompt_head(), keys(self.options()))
            }
            DrawStep::SurfaceElevation(z) => format!("{} [{}] <{:.*}>:", self.prompt_head(), keys(self.options()), self.places.elevation, z),
            _ => self.prompt_head(),
        }
    }

    fn prompt_head(&self) -> String {
        match self.step {
            DrawStep::Start => t("Specify start point:"),
            DrawStep::StartElevation if self.surfaces => crate::tf!("Specify elevation or [Surface] <{}>:", format!("{:.*}", self.places.elevation, self.current_z())).into_owned(),
            DrawStep::StartElevation => crate::tf!("Specify elevation <{}>:", format!("{:.*}", self.places.elevation, self.current_z())).into_owned(),
            DrawStep::Next => t("Specify the next point or"),
            DrawStep::ArcEnd => t("Specify arc end point or"),
            DrawStep::ArcRadius => t("Specify radius:"),
            DrawStep::ArcSecond => t("Specify second point:"),
            DrawStep::ArcSecondEnd(_) => t("Specify end point:"),
            DrawStep::Length => t("Specify length:"),
            DrawStep::Rise => match self.rise {
                Rise::Grade => t("Specify grade or"),
                Rise::Slope => t("Specify slope or"),
                Rise::Elevation => t("Specify elevation or"),
                Rise::Difference => t("Specify elevation difference or"),
                Rise::Transition => t("Specify grade or"),
            },
            DrawStep::SurfaceElevation(_) => t("Surface elevation or"),
        }
    }

    fn step_options(&self) -> Vec<CmdOption> {
        let n = self.points.len();
        match self.step {
            // Measured: Arc only on the first segment, Length and Undo from
            // the second, Close from the third.
            DrawStep::Next => {
                let mut o = vec![CmdOption::new("Arc", "A")];
                if n >= 2 {
                    o.push(CmdOption::new("Length", "L"));
                }
                if n >= 3 {
                    o.push(CmdOption::new("Close", "C"));
                }
                if n >= 2 {
                    o.push(CmdOption::new("Undo", "U"));
                }
                o
            }
            DrawStep::ArcEnd => {
                let mut o = vec![CmdOption::new("Radius", "R"), CmdOption::new("Secondpnt", "S"), CmdOption::new("Line", "L")];
                if n >= 3 {
                    o.push(CmdOption::new("Close", "C"));
                }
                if n >= 2 {
                    o.push(CmdOption::new("Undo", "U"));
                }
                o
            }
            DrawStep::Rise => {
                let mut o: Vec<CmdOption> = self.rise_options().into_iter().map(|r| self.rise_option(r)).collect();
                // Measured: with a surface the rise offers SUrface before
                // Transition.
                if self.surfaces {
                    let at = o.iter().position(|c| c.keyword == "T").unwrap_or(o.len());
                    o.insert(at, CmdOption::new("SUrface", "SU"));
                }
                o
            }
            DrawStep::SurfaceElevation(_) => vec![CmdOption::new("Select surface", "S")],
            _ => Vec::new(),
        }
    }
}

impl CadCommand for DrawFeatureLineCommand {
    fn name(&self) -> &'static str {
        "DRAWFEATURELINE"
    }

    fn prompt(&self) -> String {
        self.full_prompt()
    }

    fn options(&self) -> Vec<CmdOption> {
        self.step_options()
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            DrawStep::Start | DrawStep::Next | DrawStep::ArcEnd | DrawStep::ArcSecond | DrawStep::ArcSecondEnd(_) => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, DrawStep::Next | DrawStep::ArcEnd)
    }

    fn groups_undo(&self) -> bool {
        true
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let p = pt.truncate();
        match self.step {
            DrawStep::Start => {
                self.points.push(Drawn { at: p, z: None, bulge: 0.0 });
                self.step = DrawStep::StartElevation;
                CmdResult::NeedPoint
            }
            DrawStep::Next => self.placed(p, 0.0),
            DrawStep::ArcEnd => {
                let bulge = match self.radius.take() {
                    // A radius given: the arc of that radius, turning the way
                    // the tangent arc would.
                    Some(r) => {
                        let chord = self.last().map_or(0.0, |s| s.at.distance(p));
                        let sign = self.tangent_bulge(p).signum();
                        if r <= chord / 2.0 {
                            return CmdResult::ReportError(t("Invalid radius."));
                        }
                        sign * ((r - (r * r - chord * chord / 4.0).sqrt()) / (chord / 2.0))
                    }
                    None => self.tangent_bulge(p),
                };
                self.placed(p, bulge)
            }
            DrawStep::ArcSecond => {
                self.step = DrawStep::ArcSecondEnd(p);
                CmdResult::NeedPoint
            }
            DrawStep::ArcSecondEnd(mid) => {
                let Some(start) = self.last() else { return CmdResult::NeedPoint };
                // The arc through the three points.
                let (a, m, b) = (start.at, mid, p);
                let cross = (m - a).perp_dot(b - a);
                if cross.abs() < 1e-12 {
                    return self.placed(p, 0.0);
                }
                let angle = |u: DVec2, v: DVec2| u.angle_to(v);
                let half = angle(m - a, b - a) + angle(b - m, b - a);
                let bulge = -(half / 2.0).tan();
                self.placed(p, bulge)
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            DrawStep::StartElevation => {
                let z = self.current_z();
                if let Some(p) = self.points.last_mut() {
                    p.z = Some(z);
                }
                self.step = DrawStep::Next;
                CmdResult::NeedPoint
            }
            DrawStep::Rise => {
                let default = match self.rise {
                    Rise::Slope => 99_999_999.0,
                    Rise::Elevation => self.current_z(),
                    _ => 0.0,
                };
                self.rise_given(default);
                CmdResult::NeedPoint
            }
            DrawStep::SurfaceElevation(z) => {
                self.rise = Rise::Elevation;
                self.rise_given(z);
                CmdResult::NeedPoint
            }
            DrawStep::Next | DrawStep::ArcEnd => self.done(false),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if let Some(answer) = text.strip_prefix(SURFACE_ANSWER) {
            if let Some((name, z)) = answer.split_once('\t') {
                let rise = matches!(self.step, DrawStep::Rise | DrawStep::SurfaceElevation(_));
                if let (Ok(z), Some(p)) = (z.parse::<f64>(), self.points.last_mut()) {
                    // The start's Surface sets the elevation; the rise's
                    // asks for it with the surface's as the default.
                    if rise {
                        self.step = DrawStep::SurfaceElevation(z);
                    } else {
                        p.z = Some(z);
                        self.step = DrawStep::Next;
                    }
                    return Some(CmdResult::ReportMessage(crate::tf!("Surface:  {}", name).into_owned()));
                }
            }
            return Some(CmdResult::NeedPoint);
        }
        let typed = text.trim();
        let up = typed.to_ascii_uppercase();
        let word = |w: &str| !up.is_empty() && w.starts_with(&up);
        match self.step {
            DrawStep::StartElevation => {
                if self.surfaces && word("SURFACE") {
                    let at = self.points.last().map_or(DVec2::ZERO, |p| p.at);
                    return Some(CmdResult::Dispatch(format!("{DRAW_SURFACE} {} {}", at.x, at.y)));
                }
                match length(typed) {
                    Some(z) => {
                        if let Some(p) = self.points.last_mut() {
                            p.z = Some(z);
                        }
                        self.step = DrawStep::Next;
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(t("Requires numeric value or option keyword."))),
                }
            }
            DrawStep::Next | DrawStep::ArcEnd => {
                let n = self.points.len();
                let arc = self.step == DrawStep::ArcEnd;
                if word("ARC") && !arc {
                    self.arc = true;
                    self.step = DrawStep::ArcEnd;
                } else if word("LINE") && arc || word("LENGTH") && !arc && n >= 2 {
                    if arc {
                        self.arc = false;
                        self.step = DrawStep::Next;
                    } else {
                        self.step = DrawStep::Length;
                    }
                } else if word("RADIUS") && arc {
                    self.step = DrawStep::ArcRadius;
                } else if word("SECONDPNT") && arc {
                    self.step = DrawStep::ArcSecond;
                } else if word("CLOSE") && n >= 3 {
                    let first = self.points[0];
                    let bulge = if arc { self.tangent_bulge(first.at) } else { 0.0 };
                    self.points.push(Drawn { at: first.at, z: first.z, bulge });
                    self.settle_transitions();
                    return Some(self.done(true));
                } else if word("UNDO") && n >= 2 {
                    self.points.pop();
                } else if let Some(d) = length(typed).filter(|_| n >= 1) {
                    // A distance alone goes on along the line's direction.
                    let Some(dir) = self.direction().or(Some(DVec2::X)) else { return Self::point_required() };
                    let from = self.points[n - 1].at;
                    return Some(self.placed(from + dir * d, 0.0));
                } else {
                    return Self::point_required();
                }
                Some(CmdResult::NeedPoint)
            }
            DrawStep::ArcRadius => match length(typed).filter(|r| *r > 0.0) {
                Some(r) => {
                    self.radius = Some(r);
                    self.step = DrawStep::ArcEnd;
                    Some(CmdResult::NeedPoint)
                }
                None => Some(CmdResult::ReportError(t("Requires numeric value."))),
            },
            DrawStep::Length => match length(typed).filter(|d| *d > 0.0) {
                Some(d) => {
                    let n = self.points.len();
                    let Some(dir) = self.direction() else { return Some(CmdResult::NeedPoint) };
                    let from = self.points[n - 1].at;
                    Some(self.placed(from + dir * d, 0.0))
                }
                None => Some(CmdResult::ReportError(t("Requires numeric value."))),
            },
            DrawStep::SurfaceElevation(_) => {
                if word("SELECT SURFACE") {
                    return Some(self.surface_asked(false));
                }
                match length(typed) {
                    Some(z) => {
                        self.rise = Rise::Elevation;
                        self.rise_given(z);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(t("Requires numeric value or option keyword."))),
                }
            }
            DrawStep::Rise => {
                if self.surfaces && up.len() >= 2 && "SURFACE".starts_with(&up) {
                    return Some(self.surface_asked(true));
                }
                if let Some(r) = Rise::of(typed, &self.rise_options()) {
                    if r == Rise::Transition {
                        // A transition leaves the point open and goes on.
                        self.rise = r;
                        self.step = if self.arc { DrawStep::ArcEnd } else { DrawStep::Next };
                        return Some(CmdResult::NeedPoint);
                    }
                    self.rise = r;
                    return Some(CmdResult::NeedPoint);
                }
                let value = if self.rise == Rise::Elevation { length(typed) } else { factor(typed) };
                match value {
                    Some(v) => {
                        self.rise_given(v);
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(t("Requires numeric value or option keyword."))),
                }
            }
            _ => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let mut path: Vec<[f64; 3]> = Vec::new();
        for (k, p) in self.points.iter().enumerate() {
            if k > 0 && p.bulge != 0.0 {
                arc_points(self.points[k - 1].at, p.at, p.bulge, &mut path);
            }
            path.push([p.at.x, p.at.y, 0.0]);
        }
        if matches!(self.step, DrawStep::Next | DrawStep::ArcEnd) {
            if let Some(last) = self.last() {
                if self.step == DrawStep::ArcEnd {
                    arc_points(last.at, pt.truncate(), self.tangent_bulge(pt.truncate()), &mut path);
                }
                path.push([pt.x, pt.y, 0.0]);
            }
        }
        if path.len() < 2 {
            return Vec::new();
        }
        vec![WireModel::solid_f64("feature_line_draw".into(), path, WireModel::CYAN, false)]
    }
}

/// The points between `a` and `b` along an arc of `bulge` (not the ends).
fn arc_points(a: DVec2, b: DVec2, bulge: f64, out: &mut Vec<[f64; 3]>) {
    let theta = 4.0 * bulge.atan();
    let chord = b - a;
    let len = chord.length();
    if len < 1e-12 || theta.abs() < 1e-9 {
        return;
    }
    let r = len / (2.0 * (theta / 2.0).sin());
    let mid = (a + b) / 2.0;
    let normal = DVec2::new(-chord.y, chord.x) / len;
    let centre = mid + normal * (r * (theta / 2.0).cos());
    let start = (a - centre).to_angle();
    for k in 1..24 {
        let ang = start + theta * f64::from(k) / 24.0;
        let p = centre + DVec2::from_angle(ang) * r.abs();
        out.push([p.x, p.y, 0.0]);
    }
}

/// Create Feature Lines from Alignment's pick: an alignment, or Enter for
/// the list.
#[derive(Default)]
pub struct AlignmentPickCommand {
    /// Whether the object picked is an alignment.
    alignment: bool,
}

impl crate::command::PickInjection for AlignmentPickCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.alignment = crate::entities::civil::civil_class(&entity) == Some("AECC_ALIGNMENT");
    }
}

impl CadCommand for AlignmentPickCommand {
    fn name(&self) -> &'static str {
        "CREATEFEATURELINEFROMALIGN"
    }

    fn prompt(&self) -> String {
        t("Select an alignment <or press enter key to select from list>:")
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if !self.alignment {
            return CmdResult::ReportError(t("Selected entity must be of type: Alignment"));
        }
        CmdResult::Dispatch(format!("{ALIGNMENT_PICKED} {:X}", handle.value()))
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(ALIGNMENT_PICKED.into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CorridorMode {
    Lines,
    Regions,
    Polygons,
}

/// Create Feature Line from Corridor's selection: corridor feature lines,
/// corridor regions or closed polylines, gathered until Enter.
pub struct CorridorFeatureLinePickCommand {
    mode: CorridorMode,
    /// The corridors' feature lines near a pick: (corridor, code, plan
    /// points of each run).
    lines: Vec<(Handle, String, Vec<Vec<DVec2>>)>,
    /// What is selected: `corridor:code`, region and polygon handles.
    picked_lines: Vec<String>,
    picked: Vec<Handle>,
}

impl CorridorFeatureLinePickCommand {
    /// `lines`: every corridor's feature lines (corridor, code, runs).
    pub fn new(lines: Vec<(Handle, String, Vec<Vec<DVec2>>)>) -> Self {
        Self { mode: CorridorMode::Lines, lines, picked_lines: Vec::new(), picked: Vec::new() }
    }

    fn finish(&self) -> CmdResult {
        let s = match self.mode {
            CorridorMode::Lines => format!("{CORRIDOR_PICKED} Lines {}", self.picked_lines.join(" ")),
            CorridorMode::Regions => format!("{CORRIDOR_PICKED} Regions {}", self.picked.iter().map(|h| format!("{:X}", h.value())).collect::<Vec<_>>().join(" ")),
            CorridorMode::Polygons => format!("{CORRIDOR_PICKED} Polygons {}", self.picked.iter().map(|h| format!("{:X}", h.value())).collect::<Vec<_>>().join(" ")),
        };
        CmdResult::Dispatch(s)
    }

    fn total(&self) -> usize {
        if self.mode == CorridorMode::Lines { self.picked_lines.len() } else { self.picked.len() }
    }

    fn none_new(&self) -> CmdResult {
        let s = match self.mode {
            CorridorMode::Lines => crate::tf!("No new feature line selected, {} feature line(s) selected in total.", self.total()),
            _ => crate::tf!("No new region selected, {} region(s) selected in total.", self.total()),
        };
        CmdResult::ReportMessage(s.into_owned())
    }
}

impl CadCommand for CorridorFeatureLinePickCommand {
    fn name(&self) -> &'static str {
        "FEATURELINESFROMCORRIDOR"
    }

    fn prompt(&self) -> String {
        let head = match self.mode {
            CorridorMode::Lines => t("Select corridor feature lines or"),
            CorridorMode::Regions => t("Select corridor regions or"),
            CorridorMode::Polygons => t("Select polygons: or"),
        };
        format!("{head} [{}]:", self.options().iter().map(|o| o.label.clone()).collect::<Vec<_>>().join("/"))
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.mode {
            CorridorMode::Lines => vec![CmdOption::new("All", "A"), CmdOption::new("by Regions", "R"), CmdOption::new("within Polygon", "P")],
            CorridorMode::Regions => vec![CmdOption::new("All", "A"), CmdOption::new("within Polygon", "P"), CmdOption::new("Feature line", "F")],
            CorridorMode::Polygons => vec![CmdOption::new("All", "A"), CmdOption::new("by Region", "R"), CmdOption::new("Feature line", "F")],
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        self.mode != CorridorMode::Lines
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if self.picked.contains(&handle) {
            return self.none_new();
        }
        self.picked.push(handle);
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let up = text.trim().to_ascii_uppercase();
        if up.is_empty() {
            return None;
        }
        let is = |w: &str| w.starts_with(&up);
        if is("ALL") {
            return Some(CmdResult::Dispatch(format!("{CORRIDOR_PICKED} All")));
        }
        let to = match self.mode {
            CorridorMode::Lines if up == "R" || "BY REGIONS".starts_with(&up) || is("REGIONS") => CorridorMode::Regions,
            CorridorMode::Polygons if up == "R" || "BY REGION".starts_with(&up) => CorridorMode::Regions,
            CorridorMode::Lines | CorridorMode::Regions if up == "P" || "WITHIN POLYGON".starts_with(&up) => CorridorMode::Polygons,
            CorridorMode::Regions | CorridorMode::Polygons if is("FEATURE LINE") => CorridorMode::Lines,
            _ => return Some(CmdResult::ReportError(t("Invalid option keyword."))),
        };
        self.mode = to;
        self.picked.clear();
        self.picked_lines.clear();
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.mode != CorridorMode::Lines {
            return CmdResult::ReportError(t("Nothing selected."));
        }
        // The nearest corridor feature line within a hair of the pick.
        let p = pt.truncate();
        let near = |run: &Vec<DVec2>| {
            run.windows(2)
                .map(|w| {
                    let ab = w[1] - w[0];
                    let t = ((p - w[0]).dot(ab) / ab.length_squared().max(1e-24)).clamp(0.0, 1.0);
                    (w[0] + ab * t).distance(p)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let best = self.lines.iter().map(|(c, code, runs)| (format!("{:X}:{}", c.value(), code), runs.iter().map(near).fold(f64::INFINITY, f64::min))).min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((key, d)) if d.is_finite() && d <= 1.0 => {
                if self.picked_lines.contains(&key) {
                    return self.none_new();
                }
                self.picked_lines.push(key);
                CmdResult::NeedPoint
            }
            _ => self.none_new(),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.total() == 0 {
            // Measured: Enter with nothing selected ends the command.
            return CmdResult::Measurement(match self.mode {
                CorridorMode::Lines => crate::tf!("No new feature line selected, {} feature line(s) selected in total.", 0).into_owned(),
                _ => crate::tf!("No new region selected, {} region(s) selected in total.", 0).into_owned(),
            });
        }
        self.finish()
    }
}

/// A source's plan path for OFFSETFEATURE: each point with its elevation
/// and the bulge of the segment that starts there, and whether it closes.
pub type OffsetPath = (Vec<(DVec2, f64, f64)>, bool);

/// The path `d` to the right (negative: left) of `path`: lines parallel,
/// arcs concentric, corners where the offset lines meet.
pub fn offset_path(path: &OffsetPath, d: f64) -> Option<Vec<(DVec2, f64, f64)>> {
    let (pts, closed) = path;
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let segs = if *closed { n } else { n - 1 };
    // Each segment's offset ends (start, end) and its bulge.
    let mut offs: Vec<(DVec2, DVec2, f64)> = Vec::with_capacity(segs);
    for k in 0..segs {
        let (a, b) = (pts[k].0, pts[(k + 1) % n].0);
        let bulge = pts[k].2;
        let chord = b - a;
        if chord.length() < 1e-12 {
            continue;
        }
        if bulge == 0.0 {
            let right = DVec2::new(chord.y, -chord.x).normalize() * d;
            offs.push((a + right, b + right, 0.0));
        } else {
            let theta = 4.0 * bulge.atan();
            let len = chord.length();
            let r = len / (2.0 * (theta / 2.0).sin());
            let normal = DVec2::new(-chord.y, chord.x) / len;
            let centre = (a + b) / 2.0 + normal * (r * (theta / 2.0).cos());
            // Counterclockwise arcs have their centre on the left: to the
            // right is away from it.
            let grow = if theta > 0.0 { d } else { -d };
            let scale = (r.abs() + grow) / r.abs();
            if scale <= 0.0 {
                return None;
            }
            offs.push((centre + (a - centre) * scale, centre + (b - centre) * scale, bulge));
        }
    }
    let m = offs.len();
    if m == 0 {
        return None;
    }
    let mut out: Vec<(DVec2, f64, f64)> = Vec::new();
    let meet = |p: (DVec2, DVec2, f64), q: (DVec2, DVec2, f64)| -> DVec2 {
        // Straight neighbours meet where their lines cross; otherwise (an
        // arc, tangent to its neighbours) at the shared end.
        if p.2 == 0.0 && q.2 == 0.0 {
            let (r, s) = (p.1 - p.0, q.1 - q.0);
            let den = r.perp_dot(s);
            if den.abs() > 1e-12 {
                let t = (q.0 - p.0).perp_dot(s) / den;
                return p.0 + r * t;
            }
        }
        (p.1 + q.0) / 2.0
    };
    for k in 0..m {
        let start = if k == 0 && !*closed { offs[0].0 } else { meet(offs[(k + m - 1) % m], offs[k]) };
        out.push((start, pts[k].1, offs[k].2));
    }
    if !*closed {
        out.push((offs[m - 1].1, pts[n - 1].1, 0.0));
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OffsetStep {
    Distance,
    Layer,
    Object,
    Side,
    Rise,
    Variable(usize),
}

/// How OFFSETFEATURE raises the offset line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OffsetRise {
    Difference,
    Grade,
    Slope,
    Elevation,
}

impl OffsetRise {
    fn word(self) -> &'static str {
        match self {
            OffsetRise::Difference => "Difference",
            OffsetRise::Grade => "Grade",
            OffsetRise::Slope => "Slope",
            OffsetRise::Elevation => "Elevation",
        }
    }
}

/// What OFFSETFEATURE keeps between runs (measured: the distance, the
/// layer choice, the rise and its value).
#[derive(Clone, Copy, Debug)]
pub struct OffsetMemory {
    pub distance: Option<f64>,
    pub current_layer: bool,
    pub rise: OffsetRise,
    pub value: f64,
}

impl Default for OffsetMemory {
    fn default() -> Self {
        Self { distance: None, current_layer: false, rise: OffsetRise::Difference, value: 0.0 }
    }
}

/// OFFSETFEATURE: an offset copy of a feature line, survey figure,
/// polyline or 3D polyline, raised by a difference, a grade, a slope or to
/// an elevation (or per PI with Variable).
pub struct OffsetFeatureCommand {
    step: OffsetStep,
    memory: OffsetMemory,
    through: bool,
    multiple: bool,
    /// The picked object's path (the app reads it on the pick).
    source: Option<(Handle, OffsetPath)>,
    /// The side picked: the signed distance (positive to the right).
    signed: f64,
    /// Variable: the differences given so far.
    variable: Vec<f64>,
    /// The paths of the named feature lines (Name's list).
    pub paths: Vec<(Handle, OffsetPath)>,
    /// Whether a feature line of the drawing has a name: Name is offered
    /// then only (measured: shown with a named line, sited or not; not in
    /// a drawing whose lines are all unnamed, nor in one without lines).
    pub named: bool,
    /// The drawing's precisions for the defaults shown.
    pub places: Places,
    /// The object the pick found, read before the pick is handled.
    picked: Option<(Handle, OffsetPath)>,
    picked_entity: Option<EntityType>,
}

impl crate::command::PickInjection for OffsetFeatureCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.step == OffsetStep::Object
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
    fn inject_picked_from(&mut self, document: &document::Document) {
        let Some(e) = self.picked_entity.take() else { return };
        let handle = e.common().handle;
        let path = match crate::entities::civil::civil_class(&e) {
            Some("AECC_FEATURE_LINE") => feature_line_path(document, handle),
            Some(_) => None,
            None => entity_path(&e),
        };
        self.picked = path.map(|p| (handle, p));
    }
}

/// A feature line's points as OFFSETFEATURE offsets them.
pub fn feature_line_path(document: &document::Document, handle: Handle) -> Option<OffsetPath> {
    let v = document::classes::aec::civil::feature_line_vertices(document, handle)?;
    let repeated = v.len() > 2 && v.first().map(|p| (p.point.x, p.point.y)) == v.last().map(|p| (p.point.x, p.point.y));
    let closed = document::classes::aec::civil::feature_line_closed(document, handle).unwrap_or(repeated);
    let n = if closed && repeated { v.len() - 1 } else { v.len() };
    Some((v[..n].iter().map(|p| (DVec2::new(p.point.x, p.point.y), p.point.z, p.bulge)).collect(), closed))
}

/// What OFFSETFEATURE answered last in this session.
static OFFSET_MEMORY: std::sync::Mutex<Option<OffsetMemory>> = std::sync::Mutex::new(None);

impl Drop for OffsetFeatureCommand {
    fn drop(&mut self) {
        if let Ok(mut m) = OFFSET_MEMORY.lock() {
            *m = Some(self.memory);
        }
    }
}

impl OffsetFeatureCommand {
    /// The command with what it answered last in this session.
    pub fn remembered(paths: Vec<(Handle, OffsetPath)>) -> Self {
        let memory = OFFSET_MEMORY.lock().ok().and_then(|m| *m).unwrap_or_default();
        Self::new(memory, paths)
    }

    pub fn new(memory: OffsetMemory, paths: Vec<(Handle, OffsetPath)>) -> Self {
        Self { step: OffsetStep::Distance, memory, through: false, multiple: false, source: None, signed: 0.0, variable: Vec::new(), paths, named: true, places: Places::default(), picked: None, picked_entity: None }
    }

    pub fn memory(&self) -> OffsetMemory {
        self.memory
    }

    fn layer_line(&self) -> CmdResult {
        CmdResult::ReportMessage(if self.memory.current_layer { t("Offset layer = Current") } else { t("Offset layer = Source") })
    }

    /// The side (or through point) `p`: the signed distance.
    fn side_of(&self, p: DVec2) -> Option<f64> {
        let (_, (pts, closed)) = self.source.as_ref()?;
        let n = pts.len();
        let segs = if *closed { n } else { n - 1 };
        let (mut best, mut side) = (f64::INFINITY, 1.0);
        for k in 0..segs {
            let (a, b) = (pts[k].0, pts[(k + 1) % n].0);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-24)).clamp(0.0, 1.0);
            let dist = (a + ab * t).distance(p);
            if dist < best {
                best = dist;
                side = if ab.perp_dot(p - a) > 0.0 { -1.0 } else { 1.0 };
            }
        }
        let d = if self.through { best } else { self.memory.distance? };
        Some(side * d)
    }

    /// The offset line with its rise, handed to the app.
    fn written(&mut self) -> CmdResult {
        let Some((h, path)) = self.source.clone() else { return CmdResult::NeedPoint };
        let Some(mut pts) = offset_path(&path, self.signed) else { return CmdResult::ReportError(t("Unable to offset the object.")) };
        let dist = self.signed.abs();
        for (k, p) in pts.iter_mut().enumerate() {
            p.1 = match (self.variable.get(k), self.memory.rise) {
                (Some(dz), _) => p.1 + dz,
                (None, OffsetRise::Difference) => p.1 + self.memory.value,
                (None, OffsetRise::Grade) => p.1 + self.memory.value / 100.0 * dist,
                (None, OffsetRise::Slope) if self.memory.value.abs() >= 99_999_999.0 || self.memory.value == 0.0 => p.1,
                (None, OffsetRise::Slope) => p.1 + dist / self.memory.value,
                (None, OffsetRise::Elevation) => self.memory.value,
            };
        }
        let layer = if self.memory.current_layer { "C" } else { "S" };
        let mut s = format!("{OFFSET_DONE} {:X} {layer} ", h.value());
        for p in &pts {
            s.push_str(&format!("{} {} {} {};", p.0.x, p.0.y, p.1, p.2));
        }
        if path.1 {
            s.push_str("closed");
        }
        self.variable.clear();
        CmdResult::Dispatch(s)
    }

    fn rise_options(&self) -> Vec<CmdOption> {
        let mut o: Vec<CmdOption> = [OffsetRise::Grade, OffsetRise::Slope, OffsetRise::Elevation, OffsetRise::Difference]
            .into_iter()
            .filter(|r| *r != self.memory.rise)
            .map(|r| if r == OffsetRise::Slope { slope_option() } else { CmdOption::new(r.word(), &r.word()[..1]) })
            .collect();
        if !matches!(self.step, OffsetStep::Variable(_)) {
            o.push(CmdOption::new("Variable", "V"));
        }
        o
    }

    /// The step after the side: the rise asked.
    fn after_side(&mut self, p: DVec2) -> CmdResult {
        match self.side_of(p) {
            Some(d) => {
                self.signed = d;
                self.step = OffsetStep::Rise;
                CmdResult::NeedPoint
            }
            None => CmdResult::ReportError(t("Point or option keyword required.")),
        }
    }
}

impl OffsetFeatureCommand {
    fn full_prompt(&self) -> String {
        let keys = self.options().iter().map(|o| o.label.clone()).collect::<Vec<_>>().join("/");
        let default = match self.step {
            OffsetStep::Distance => self.memory.distance.map(|d| format!(" <{:.*}>", self.places.distance, d)),
            OffsetStep::Layer => Some(if self.memory.current_layer { format!(" <{}>", t("Current")) } else { format!(" <{}>", t("Source")) }),
            OffsetStep::Rise | OffsetStep::Variable(_) => Some(match self.memory.rise {
                OffsetRise::Grade => format!(" <{:.*}>", self.places.grade, self.memory.value),
                OffsetRise::Slope => format!(" <{:.*}>", self.places.slope, self.memory.value),
                _ => format!(" <{:.*}>", self.places.elevation, self.memory.value),
            }),
            _ => None,
        }
        .unwrap_or_default();
        if self.step == OffsetStep::Object && keys.is_empty() {
            return t("Select an object to offset:");
        }
        format!("{} [{keys}]{default}:", self.prompt_head())
    }
}

impl OffsetFeatureCommand {
    fn prompt_head(&self) -> String {
        match self.step {
            OffsetStep::Distance => t("Specify offset distance or"),
            OffsetStep::Layer => t("Specify the offset layer"),
            OffsetStep::Object => t("Select an object to offset or"),
            OffsetStep::Side if self.through => t("Specify through point or"),
            OffsetStep::Side => t("Specify side to offset or"),
            OffsetStep::Rise | OffsetStep::Variable(_) => match self.memory.rise {
                OffsetRise::Difference => t("Specify elevation difference or"),
                OffsetRise::Grade => t("Specify grade or"),
                OffsetRise::Slope => t("Specify slope or"),
                OffsetRise::Elevation => t("Specify elevation or"),
            },
        }
    }
}

impl CadCommand for OffsetFeatureCommand {
    fn name(&self) -> &'static str {
        "OFFSETFEATURE"
    }

    fn prompt(&self) -> String {
        self.full_prompt()
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            OffsetStep::Distance => vec![CmdOption::new("Through", "T"), CmdOption::new("Layer", "L")],
            OffsetStep::Layer => vec![CmdOption::new("Source", "S"), CmdOption::new("Current", "C")],
            OffsetStep::Object if self.named => vec![CmdOption::new("Name", "N")],
            OffsetStep::Object => Vec::new(),
            OffsetStep::Side => vec![CmdOption::new("Multiple", "M")],
            OffsetStep::Rise | OffsetStep::Variable(_) => self.rise_options(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            OffsetStep::Object | OffsetStep::Side => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == OffsetStep::Object
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.picked.take().filter(|p| p.0 == handle) {
            Some(p) => {
                self.source = Some(p);
                self.step = OffsetStep::Side;
                CmdResult::NeedPoint
            }
            None => CmdResult::ReportError(t("Nothing selected.")),
        }
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            OffsetStep::Side => self.after_side(pt.truncate()),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            OffsetStep::Distance => match self.memory.distance {
                Some(_) => {
                    self.step = OffsetStep::Object;
                    CmdResult::NeedPoint
                }
                // Measured: Enter with no distance yet ends the command.
                None => CmdResult::Done,
            },
            OffsetStep::Layer => {
                self.step = OffsetStep::Distance;
                self.layer_line()
            }
            OffsetStep::Object => CmdResult::Done,
            OffsetStep::Side if self.multiple => {
                self.multiple = false;
                self.step = OffsetStep::Object;
                CmdResult::NeedPoint
            }
            OffsetStep::Side => CmdResult::Done,
            OffsetStep::Rise => self.rise_answered(self.memory.value),
            OffsetStep::Variable(k) => self.variable_answered(k, self.memory.value),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if let Some(answer) = text.strip_prefix(NAME_ANSWER) {
            let found = u64::from_str_radix(answer.trim(), 16).ok().map(Handle::new).and_then(|h| self.paths.iter().find(|p| p.0 == h).cloned());
            if let Some(p) = found {
                self.source = Some(p);
                self.step = OffsetStep::Side;
            }
            return Some(CmdResult::NeedPoint);
        }
        let typed = text.trim();
        let up = typed.to_ascii_uppercase();
        let word = |w: &str| !up.is_empty() && w.starts_with(&up);
        match self.step {
            OffsetStep::Distance => {
                if word("THROUGH") {
                    self.through = true;
                    self.step = OffsetStep::Object;
                    return Some(CmdResult::NeedPoint);
                }
                if word("LAYER") {
                    self.step = OffsetStep::Layer;
                    return Some(CmdResult::NeedPoint);
                }
                match length(typed).filter(|d| *d > 0.0) {
                    Some(d) => {
                        self.memory.distance = Some(d);
                        self.through = false;
                        self.step = OffsetStep::Object;
                        Some(CmdResult::NeedPoint)
                    }
                    None => Some(CmdResult::ReportError(t("Requires numeric distance or option keyword."))),
                }
            }
            OffsetStep::Layer => {
                if word("SOURCE") {
                    self.memory.current_layer = false;
                } else if word("CURRENT") {
                    self.memory.current_layer = true;
                } else {
                    return Some(CmdResult::ReportError(t("Invalid option keyword.")));
                }
                self.step = OffsetStep::Distance;
                Some(self.layer_line())
            }
            OffsetStep::Object => {
                if self.named && word("NAME") {
                    return Some(CmdResult::Dispatch(OFFSET_NAME.into()));
                }
                Some(CmdResult::ReportError(t("Point or option keyword required.")))
            }
            OffsetStep::Side => {
                if word("MULTIPLE") {
                    self.multiple = true;
                    return Some(CmdResult::NeedPoint);
                }
                Some(CmdResult::ReportError(t("Point or option keyword required.")))
            }
            OffsetStep::Rise | OffsetStep::Variable(_) => {
                let rises = [OffsetRise::Grade, OffsetRise::Slope, OffsetRise::Elevation, OffsetRise::Difference];
                if let Some(r) = rises.into_iter().filter(|r| *r != self.memory.rise).find(|r| word(&r.word().to_ascii_uppercase())) {
                    self.memory.rise = r;
                    self.memory.value = if r == OffsetRise::Slope { 99_999_999.0 } else { 0.0 };
                    return Some(CmdResult::NeedPoint);
                }
                if self.step == OffsetStep::Rise && word("VARIABLE") {
                    self.memory.rise = OffsetRise::Difference;
                    self.variable.clear();
                    self.step = OffsetStep::Variable(0);
                    return Some(CmdResult::NeedPoint);
                }
                let value = if self.memory.rise == OffsetRise::Elevation || self.memory.rise == OffsetRise::Difference { length(typed) } else { factor(typed) };
                match (value, self.step) {
                    (Some(v), OffsetStep::Variable(k)) => Some(self.variable_answered(k, v)),
                    (Some(v), _) => Some(self.rise_answered(v)),
                    (None, _) => Some(CmdResult::ReportError(t("Requires numeric value or option keyword."))),
                }
            }
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        if self.step != OffsetStep::Side {
            return Vec::new();
        }
        let (Some((_, path)), Some(d)) = (self.source.as_ref(), self.side_of(pt.truncate())) else { return Vec::new() };
        let Some(pts) = offset_path(path, d) else { return Vec::new() };
        let mut run: Vec<[f64; 3]> = Vec::new();
        for (k, p) in pts.iter().enumerate() {
            if k > 0 && pts[k - 1].2 != 0.0 {
                arc_points(pts[k - 1].0, p.0, pts[k - 1].2, &mut run);
            }
            run.push([p.0.x, p.0.y, 0.0]);
        }
        if path.1 && pts.len() > 1 {
            run.push([pts[0].0.x, pts[0].0.y, 0.0]);
        }
        vec![WireModel::solid_f64("offset_feature".into(), run, WireModel::CYAN, false)]
    }
}

impl OffsetFeatureCommand {
    fn rise_answered(&mut self, v: f64) -> CmdResult {
        self.memory.value = v;
        let done = self.written();
        self.step = if self.multiple { OffsetStep::Side } else { OffsetStep::Object };
        done
    }

    fn variable_answered(&mut self, k: usize, v: f64) -> CmdResult {
        self.variable.push(v);
        self.memory.value = v;
        let n = self.source.as_ref().map_or(0, |s| s.1 .0.len());
        if k + 1 < n {
            self.step = OffsetStep::Variable(k + 1);
            return CmdResult::NeedPoint;
        }
        let done = self.written();
        self.step = OffsetStep::Object;
        done
    }
}

/// The plan path of a line, polyline or 3D polyline for OFFSETFEATURE.
pub fn entity_path(e: &EntityType) -> Option<OffsetPath> {
    match e {
        EntityType::LwPolyline(p) => Some((p.vertices.iter().map(|v| (DVec2::new(v.location.x, v.location.y), p.elevation, v.bulge)).collect(), p.is_closed)),
        EntityType::Polyline2D(p) => Some((p.vertices.iter().map(|v| (DVec2::new(v.location.x, v.location.y), p.elevation, v.bulge)).collect(), p.is_closed())),
        EntityType::Polyline3D(p) => Some((p.vertices.iter().map(|v| (DVec2::new(v.position.x, v.position.y), v.position.z, 0.0)).collect(), p.is_closed())),
        _ => None,
    }
}

/// A feature line's points as the app hands them over (x, y, z, bulge) for
/// OFFSETFEATURE.
pub fn path_of(points: &[(DVec3, f64)], closed: bool) -> OffsetPath {
    (points.iter().map(|(p, b)| (p.truncate(), p.z, *b)).collect(), closed)
}
