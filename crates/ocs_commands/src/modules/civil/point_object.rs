//! The point creation commands that place COGO points from objects: each
//! picks an object (Automatic a set), works out locations from it, and asks
//! every point's description and elevation as CREATEPOINTMANUAL does before
//! writing it. Esc goes back one prompt; at the object prompt it ends.

use super::typed::{length, whole};
use crate::command::{CadCommand, CmdResult, InputKind, SelectionEntity};
use crate::entities::curve::entity_curve;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::space::PlanarCurve;
use std::collections::VecDeque;
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// A station and offset along the object.
    StationOffset,
    /// A distance along the object.
    Along,
    /// The object's two ends.
    OnObject,
    /// The ends (and an arc's centre) of every selected line and arc.
    Automatic,
    /// Equal segments along the object.
    Divide,
    /// An interval along the object between two stations.
    Measure,
    /// A polyline's vertices at one elevation asked first.
    PolylineManual,
    /// A polyline's vertices at the polyline's own elevation.
    PolylineAuto,
    /// The station seeing three known points under two measured angles.
    Resection,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::StationOffset => "CREATEPTSTATIONOFFSETOBJ",
            Kind::Along => "CREATEPTALONGLNCURVESPIR",
            Kind::OnObject => "CREATEPTONLINECURVESPIRAL",
            Kind::Automatic => "CREATEPOINTAUTOMATIC",
            Kind::Divide => "CREATEPOINTDIVIDEOBJECT",
            Kind::Measure => "CREATEPOINTMEASUREOBJECT",
            Kind::PolylineManual => "CREATEPTPLYLINECTRVERTMAN",
            Kind::PolylineAuto => "CREATEPTPLYLNCTRVERTAUTO",
            Kind::Resection => "CREATEPOINTRESECTION",
        }
    }

    pub fn of(command: &str) -> Option<Kind> {
        Some(match command {
            "CREATEPTSTATIONOFFSETOBJ" => Kind::StationOffset,
            "CREATEPTALONGLNCURVESPIR" => Kind::Along,
            "CREATEPTONLINECURVESPIRAL" => Kind::OnObject,
            "CREATEPOINTAUTOMATIC" => Kind::Automatic,
            "CREATEPOINTDIVIDEOBJECT" => Kind::Divide,
            "CREATEPOINTMEASUREOBJECT" => Kind::Measure,
            "CREATEPTPLYLINECTRVERTMAN" => Kind::PolylineManual,
            "CREATEPTPLYLNCTRVERTAUTO" => Kind::PolylineAuto,
            "CREATEPOINTRESECTION" => Kind::Resection,
            _ => return None,
        })
    }
}

/// The picked object's curve, read from its end nearest the pick.
struct Path {
    curve: PlanarCurve,
    reversed: bool,
}

impl Path {
    fn length(&self) -> f64 {
        self.curve.length()
    }

    /// The point `d` along the path, moved `offset` to the right of the
    /// direction of travel; past either end the path runs on straight.
    fn at(&self, d: f64, offset: f64) -> DVec3 {
        let len = self.length();
        let inner = d.clamp(0.0, len);
        let raw = if self.reversed { len - inner } else { inner };
        let p = DVec3::from_array(self.curve.point_at_distance(raw));
        let mut t = DVec3::from_array(self.curve.tangent_at(self.curve.parameter_at_distance(raw)));
        t.z = 0.0;
        let mut t = t.normalize_or_zero();
        if self.reversed {
            t = -t;
        }
        let p = p + t * (d - inner) + DVec3::new(t.y, -t.x, 0.0) * offset;
        DVec3::new(p.x, p.y, 0.0)
    }
}

#[derive(Clone)]
enum Step {
    DefaultElevation,
    Object,
    StartStation,
    EndStation,
    Station,
    Segments,
    Offset,
    Interval,
    Distance,
    Description,
    Elevation(Option<String>),
    /// Resection: the second and third known points, then the two angles.
    Second(DVec3),
    Third(DVec3, DVec3),
    FirstAngle([DVec3; 3]),
    SecondAngle([DVec3; 3]),
    /// A station, offset, interval or distance prompt answered with a point:
    /// the second point closes it, the value being the distance between.
    ValuePoint(Box<Step>, DVec3),
}

pub struct ObjectPointCommand {
    kind: Kind,
    step: Step,
    picked: Option<EntityType>,
    picked_set: Vec<(Handle, EntityType)>,
    path: Option<Path>,
    start_station: f64,
    end_station: f64,
    station: f64,
    segments: u32,
    offset: f64,
    interval: f64,
    /// Points worked out and waiting for their description (and elevation
    /// when it is not known yet).
    queue: VecDeque<(DVec3, Option<f64>)>,
    /// Polyline vertices - manual: the elevation every vertex takes.
    default_elevation: f64,
    /// Resection: the angles offered, the last ones given.
    angles: (f64, f64),
    description: Option<String>,
    /// Decimal places of the drawing's unitless and angle precisions: the
    /// station, offset and interval defaults take the first, the resection
    /// angles the second (measured: 8 and 1 places, 1 and 0).
    unitless: usize,
    angle: usize,
}

fn t(s: &'static str) -> String {
    crate::t!(s).into_owned()
}

/// Three-point resection: the station from which the first known point turns
/// clockwise by `a` degrees to the second and by `b` to the third. The
/// station lies on the circle through 1 and 2 seeing them under `a` and on
/// the one through 1 and 3 seeing them under `b`; it is point 1 mirrored in
/// the line joining the two centres.
fn resection(p: [DVec3; 3], a: f64, b: f64) -> Result<DVec3, &'static str> {
    use glam::DVec2;
    let mul = |x: DVec2, y: DVec2| DVec2::new(x.x * y.x - x.y * y.y, x.x * y.y + x.y * y.x);
    let div = |x: DVec2, y: DVec2| mul(x, DVec2::new(y.x, -y.y)) / y.length_squared();
    // Measured: a zero angle puts the station on the line through 1 and 2
    // (or 1 and 3), equal angles on the one through 2 and 3; 180° is no
    // solution, not a colinear pair.
    let zero = |deg: f64| {
        let r = deg.rem_euclid(360.0);
        r < 1e-9 || 360.0 - r < 1e-9
    };
    if zero(a) {
        return Err("Points 1 and 2 are colinear.");
    }
    if zero(b) {
        return Err("Points 1 and 3 are colinear.");
    }
    if zero(a - b) {
        return Err("Points 2 and 3 are colinear.");
    }
    let [p1, p2, p3] = p.map(|v| DVec2::new(v.x, v.y));
    // The centre seeing `p`–`q` under the clockwise angle `deg`.
    let centre = |q: DVec2, deg: f64| {
        let e = DVec2::from_angle((-2.0 * deg).to_radians());
        div(mul(e, p1) - q, e - DVec2::X)
    };
    let (c2, c3) = (centre(p2, a), centre(p3, b));
    let u = (c3 - c2).normalize_or_zero();
    if u == DVec2::ZERO {
        return Err("A solution does not exist.");
    }
    let r = p1 - c2;
    let s = c2 + 2.0 * u * r.dot(u) - r;
    // The circles also hold the station seeing the pair under the angle
    // plus 180°: only a station matching both angles is a solution.
    let az = |q: DVec2| (q.x - s.x).atan2(q.y - s.y).to_degrees();
    let same = |x: f64, y: f64| ((x - y).rem_euclid(360.0) + 1e-6).rem_euclid(360.0) < 2e-6;
    if s.distance(p1) < 1e-9 || !same(az(p2) - az(p1), a) || !same(az(p3) - az(p1), b) {
        return Err("A solution does not exist.");
    }
    Ok(DVec3::new(s.x, s.y, 0.0))
}

fn flat(p: [f64; 3]) -> DVec3 {
    DVec3::new(p[0], p[1], 0.0)
}

impl ObjectPointCommand {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            step: if kind == Kind::PolylineManual { Step::DefaultElevation } else { Step::Object },
            picked: None,
            picked_set: Vec::new(),
            path: None,
            start_station: 0.0,
            end_station: 0.0,
            station: 0.0,
            segments: 1,
            offset: 0.0,
            interval: 10.0,
            queue: VecDeque::new(),
            default_elevation: 0.0,
            angles: (0.0, 0.0),
            description: None,
            unitless: 3,
            angle: 4,
        }
    }

    /// The prompt defaults with the drawing's precisions.
    pub fn with_precisions(mut self, document: &document::Document) -> Self {
        let p = document::classes::aec::civil::ambient_precision(document);
        self.unitless = p.unitless.map_or(3, |p| p as usize);
        self.angle = p.angle.map_or(4, |p| p as usize);
        self
    }

    /// Asks the next queued point, or goes back to where more are made.
    fn next(&mut self) -> CmdResult {
        self.step = if !self.queue.is_empty() {
            Step::Description
        } else {
            match self.kind {
                Kind::StationOffset => Step::Station,
                Kind::Along => Step::Distance,
                _ => Step::Object,
            }
        };
        CmdResult::NeedPoint
    }

    fn queue_and_ask(&mut self, points: Vec<DVec3>) -> CmdResult {
        self.queue.extend(points.into_iter().map(|p| (p, None)));
        self.next()
    }

    /// A polyline's vertices with the elevation each point takes: the one
    /// asked first (manual) or the polyline's own (automatic).
    fn polyline_vertices(&self, e: &EntityType) -> Option<Vec<(DVec3, Option<f64>)>> {
        let points: Vec<DVec3> = match e {
            EntityType::LwPolyline(p) => p.vertices.iter().map(|v| DVec3::new(v.location.x, v.location.y, p.elevation)).collect(),
            EntityType::Polyline2D(p) => p.vertices.iter().map(|v| DVec3::new(v.location.x, v.location.y, p.elevation)).collect(),
            EntityType::Polyline3D(p) => p.vertices.iter().map(|v| DVec3::new(v.position.x, v.position.y, v.position.z)).collect(),
            _ => return None,
        };
        let manual = self.kind == Kind::PolylineManual;
        Some(points.into_iter().map(|p| (DVec3::new(p.x, p.y, 0.0), Some(if manual { self.default_elevation } else { p.z }))).collect())
    }

    /// The ends of a line and an arc's end, start and centre, in the order
    /// the reference writes them.
    fn automatic_points(e: &EntityType) -> Vec<DVec3> {
        match e {
            EntityType::Line(l) => vec![DVec3::new(l.start.x, l.start.y, 0.0), DVec3::new(l.end.x, l.end.y, 0.0)],
            EntityType::Arc(a) => {
                let at = |angle: f64| DVec3::new(a.center.x + a.radius * angle.cos(), a.center.y + a.radius * angle.sin(), 0.0);
                vec![at(a.end_angle), at(a.start_angle), DVec3::new(a.center.x, a.center.y, 0.0)]
            }
            _ => Vec::new(),
        }
    }

    /// Divide: the `segments + 1` points from end to end.
    fn divided(&self) -> Vec<DVec3> {
        let Some(path) = &self.path else { return Vec::new() };
        let n = self.segments.max(1);
        (0..=n).map(|i| path.at(path.length() * f64::from(i) / f64::from(n), self.offset)).collect()
    }

    /// Measure: every interval from the starting station up to the ending
    /// one; the starting station is the path's start.
    fn measured(&self) -> Vec<DVec3> {
        let Some(path) = &self.path else { return Vec::new() };
        let mut out = Vec::new();
        let mut s = self.start_station;
        while s <= self.end_station + 1e-9 && out.len() < 100_000 {
            out.push(path.at(s - self.start_station, self.offset));
            s += self.interval;
        }
        out
    }

    /// A value typed at a numbered prompt (Enter keeps `default`).
    fn value(typed: &str, default: f64) -> Option<f64> {
        if typed.is_empty() {
            Some(default)
        } else {
            length(typed)
        }
    }

    /// The prompts that also take a point (the distance to a second one
    /// is the value; measured).
    fn takes_points(step: &Step) -> bool {
        matches!(step, Step::DefaultElevation | Step::StartStation | Step::EndStation | Step::Station | Step::Offset | Step::Interval | Step::Distance)
    }

    /// The value a numbered prompt offers; the distance offers none.
    fn default_of(&self, step: &Step) -> Option<f64> {
        Some(match step {
            Step::StartStation => self.start_station,
            Step::EndStation => self.end_station,
            Step::Station => self.station,
            Step::Offset => self.offset,
            Step::Interval => self.interval,
            _ => return None,
        })
    }

    /// The message a numbered prompt gives for text it cannot read.
    fn unreadable(step: &Step, typed: &str) -> CmdResult {
        match step {
            Step::Distance => CmdResult::ReportError(t("Requires numeric distance, second point, or option keyword.")),
            _ => CmdResult::ReportError(crate::tf!("Invalid characters found in input string '{}'.", typed).into_owned()),
        }
    }

    /// A value given at a numbered prompt (typed, or the distance between
    /// two points): the prompt's next step.
    fn apply(&mut self, step: Step, v: f64) -> CmdResult {
        match step {
            Step::DefaultElevation => {
                self.default_elevation = v;
                self.step = Step::Object;
            }
            Step::StartStation => {
                self.start_station = v;
                // The ending station offered is the path's far end.
                self.end_station = v + self.path.as_ref().map_or(0.0, Path::length);
                self.step = if self.kind == Kind::Measure { Step::EndStation } else { Step::Station };
            }
            Step::EndStation => {
                self.end_station = v;
                self.step = Step::Offset;
            }
            Step::Station => {
                self.station = v;
                self.step = Step::Offset;
            }
            Step::Offset => {
                self.offset = v;
                let points = match self.kind {
                    Kind::Divide => self.divided(),
                    Kind::Measure => {
                        self.step = Step::Interval;
                        return CmdResult::NeedPoint;
                    }
                    _ => match self.path.as_ref() {
                        Some(path) => vec![path.at(self.station - self.start_station, v)],
                        None => Vec::new(),
                    },
                };
                return self.queue_and_ask(points);
            }
            Step::Interval => {
                self.step = Step::Interval;
                if !(f64::EPSILON..=1e24).contains(&v) {
                    return CmdResult::ReportError(t(DISTANCE_RANGE));
                }
                self.interval = v;
                let points = self.measured();
                return self.queue_and_ask(points);
            }
            Step::Distance => {
                // Measured: a distance not above zero is refused and the
                // distance is asked again.
                self.step = Step::Distance;
                if !(f64::EPSILON..=1e24).contains(&v) {
                    return CmdResult::ReportError(t(DISTANCE_RANGE));
                }
                let Some(p) = self.path.as_ref().map(|path| path.at(v, 0.0)) else { return CmdResult::NeedPoint };
                return self.queue_and_ask(vec![p]);
            }
            other => self.step = other,
        }
        CmdResult::NeedPoint
    }
}

const DISTANCE_RANGE: &str = "Please enter a value greater than or equal to 2.220446E-16 and  less than or equal to 1.000000E+24";

impl CadCommand for ObjectPointCommand {
    fn point_field(&self) -> Option<crate::command::PointField> {
        match self.step {
            Step::Description => Some(crate::command::PointField::Description),
            Step::Elevation(_) => Some(crate::command::PointField::Elevation),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        self.kind.name()
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::DefaultElevation => t("Default Elevation <.>:"),
            Step::Object if self.kind == Kind::Resection => t("Specify first (backsight or reference) point:"),
            Step::Second(_) => t("Specify second point:"),
            Step::Third(..) => t("Specify third point:"),
            Step::FirstAngle(_) => crate::tf!("Specify the angle between the first and second point <{} (d)>:", format!("{:.*}", self.angle, self.angles.0)).into_owned(),
            Step::SecondAngle(_) => crate::tf!("Specify the angle between the first and third point <{} (d)>:", format!("{:.*}", self.angle, self.angles.1)).into_owned(),
            Step::Object if self.kind == Kind::Automatic => t("Select arcs, lines, lot lines, or feature lines:"),
            Step::Object if matches!(self.kind, Kind::PolylineManual | Kind::PolylineAuto) => t("Select a polyline object:"),
            Step::Object => t("Select an arc, line, polyline, lot line, or feature line:"),
            Step::StartStation => crate::tf!("Starting station <{}>:", format!("{:.*}", self.unitless, self.start_station)).into_owned(),
            Step::EndStation => crate::tf!("Ending station <{}>:", format!("{:.*}", self.unitless, self.end_station)).into_owned(),
            Step::Station => crate::tf!("Specify a desired station <{}>:", format!("{:.*}", self.unitless, self.station)).into_owned(),
            Step::Segments => crate::tf!("Enter the number of segments <{}>:", self.segments).into_owned(),
            Step::Offset => crate::tf!("Specify an offset <{}>:", format!("{:.*}", self.unitless, self.offset)).into_owned(),
            Step::Interval => crate::tf!("Enter an interval <{}>:", format!("{:.*}", self.unitless, self.interval)).into_owned(),
            Step::Distance => t("Specify a distance:"),
            Step::Description => crate::tf!("Enter a point description <{}>:", self.description.as_deref().unwrap_or(".")).into_owned(),
            Step::Elevation(_) => t("Specify a point elevation <.>:"),
            Step::ValuePoint(ref inner, _) => match self.default_of(inner) {
                Some(d) => crate::tf!("Specify second point <{}>:", format!("{:.*}", self.unitless, d)).into_owned(),
                // The default elevation offers none (".").
                None if matches!(**inner, Step::DefaultElevation) => t("Specify second point <.>:"),
                None => t("Specify second point:"),
            },
        }
    }

    /// A typed coordinate at a station, offset, interval or distance prompt
    /// is a point (the start of a two-point distance).
    fn point_step_accepts_keywords(&self) -> bool {
        Self::takes_points(&self.step) || matches!(self.step, Step::ValuePoint(..))
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Object | Step::Second(_) | Step::Third(..) => InputKind::Point,
            _ => InputKind::FreeText,
        }
    }

    fn groups_undo(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::Object) && !matches!(self.kind, Kind::Automatic | Kind::Resection)
    }

    fn on_entity_pick(&mut self, _handle: Handle, pick: DVec3) -> CmdResult {
        if matches!(self.kind, Kind::PolylineManual | Kind::PolylineAuto) {
            if let Some(points) = self.picked.take().and_then(|e| self.polyline_vertices(&e)) {
                self.queue.extend(points);
            }
            return self.next();
        }
        let Some(picked) = self.picked.take() else { return CmdResult::NeedPoint };
        // Measured on a COGO point: an object without a path is refused.
        let Some(curve) = entity_curve(&picked) else {
            return CmdResult::ReportError(t("ERROR: Invalid selection set!"));
        };
        let len = curve.length();
        let start = flat(curve.point_at_distance(0.0));
        let end = flat(curve.point_at_distance(len));
        let pick = DVec3::new(pick.x, pick.y, 0.0);
        // Stations run from the end nearest the pick (the end on a tie).
        let reversed = pick.distance(start) >= pick.distance(end);
        if self.kind == Kind::OnObject {
            return self.queue_and_ask(vec![start, end]);
        }
        self.path = Some(Path { curve, reversed });
        self.end_station = len;
        self.step = match self.kind {
            Kind::Along => Step::Distance,
            Kind::Divide => Step::Segments,
            _ => Step::StartStation,
        };
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let pt = DVec3::new(pt.x, pt.y, 0.0);
        match self.step.clone() {
            Step::Object if self.kind == Kind::Resection => {
                self.step = Step::Second(pt);
                CmdResult::NeedPoint
            }
            Step::Second(a) => {
                self.step = Step::Third(a, pt);
                CmdResult::NeedPoint
            }
            Step::Third(a, b) => {
                self.step = Step::FirstAngle([a, b, pt]);
                CmdResult::NeedPoint
            }
            Step::Object => CmdResult::NeedPoint,
            Step::ValuePoint(inner, a) => self.apply(*inner, a.truncate().distance(pt.truncate())),
            step if Self::takes_points(&step) => {
                self.step = Step::ValuePoint(Box::new(step), pt);
                CmdResult::NeedPoint
            }
            _ => CmdResult::ReportError(t("Invalid input")),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        let bad = Some(CmdResult::ReportError(t("Invalid input")));
        match self.step.clone() {
            // Measured: a word at the resection's first point, at its second
            // and third, and at an object prompt.
            Step::Object if self.kind == Kind::Resection => return Some(CmdResult::ReportError(t("Point or option keyword required."))),
            Step::Second(_) | Step::Third(..) => return Some(CmdResult::ReportError(t("2D point or option keyword required."))),
            // A typed coordinate picks the object there.
            Step::Object if self.kind != Kind::Automatic && !typed.is_empty() && crate::entities::coord_parse::parse_coord(typed).is_none() => {
                return Some(CmdResult::ReportError(format!("{}\n{}", t("*Invalid selection*"), t("Expects a single object."))));
            }
            Step::Object => return None,
            Step::FirstAngle(p) => match Self::value(typed, self.angles.0) {
                Some(a) => {
                    self.angles.0 = a;
                    self.step = Step::SecondAngle(p);
                }
                None => return bad,
            },
            Step::SecondAngle(p) => match Self::value(typed, self.angles.1) {
                Some(b) => {
                    self.angles.1 = b;
                    return Some(match resection(p, self.angles.0, b) {
                        Ok(at) => self.queue_and_ask(vec![at]),
                        Err(why) => {
                            self.step = Step::Object;
                            CmdResult::ReportError(format!("{}
{}", t("Resection point is unsolvable"), t(why)))
                        }
                    });
                }
                None => return bad,
            },
            // "." or Enter: no elevation given, the vertices take 0 (measured).
            Step::DefaultElevation => match typed {
                "" | "." => {
                    self.default_elevation = 0.0;
                    self.step = Step::Object;
                }
                _ => match length(typed) {
                    Some(z) => {
                        self.default_elevation = z;
                        self.step = Step::Object;
                    }
                    None => return Some(Self::unreadable(&Step::DefaultElevation, typed)),
                },
            },
            Step::ValuePoint(inner, _) => {
                return Some(match (typed.is_empty(), length(typed)) {
                    // Enter takes the prompt's own value; without one the
                    // prompt is asked again.
                    (true, _) => match self.default_of(&inner) {
                        Some(d) => self.apply(*inner, d),
                        None if matches!(*inner, Step::DefaultElevation) => self.apply(*inner, 0.0),
                        None => {
                            self.step = *inner;
                            CmdResult::NeedPoint
                        }
                    },
                    (false, Some(v)) => self.apply(*inner, v),
                    (false, None) => Self::unreadable(&inner, typed),
                });
            }
            // Measured: Enter at the distance goes back to the object.
            Step::Distance if typed.is_empty() => self.step = Step::Object,
            step @ (Step::StartStation | Step::EndStation | Step::Station | Step::Offset | Step::Interval | Step::Distance) => {
                let default = self.default_of(&step).unwrap_or(0.0);
                return Some(match Self::value(typed, default) {
                    Some(v) => self.apply(step, v),
                    None => Self::unreadable(&step, typed),
                });
            }
            // Measured: zero and negative counts, then text, decimals and
            // points.
            Step::Segments => match if typed.is_empty() {
                Some(i64::from(self.segments))
            } else {
                whole(typed)
            } {
                Some(n) if n > 0 => {
                    self.segments = u32::try_from(n).unwrap_or(u32::MAX);
                    self.step = Step::Offset;
                }
                Some(_) => return Some(CmdResult::ReportError(t("A positive value is required"))),
                None => return Some(CmdResult::ReportError(t("'Generic Integer' validation error.  Please enter an integer."))),
            },
            Step::Description => {
                let d = match typed {
                    "" => self.description.clone(),
                    "." => None,
                    t => Some(t.to_string()),
                };
                self.description = d.clone();
                // A polyline vertex already has its elevation.
                if let Some(&(at, Some(z))) = self.queue.front() {
                    self.queue.pop_front();
                    self.next();
                    return Some(CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation: Some(z), echo: false, then: None }));
                }
                self.step = Step::Elevation(d);
            }
            Step::Elevation(d) => {
                let elevation = match typed {
                    "" | "." => None,
                    _ => match length(typed) {
                        Some(z) => Some(z),
                        None => return bad,
                    },
                };
                let (at, _) = self.queue.pop_front()?;
                self.next();
                return Some(CmdResult::Edit(DocumentEdit::AddCogoPoint { position: at, description: d, elevation, echo: false, then: None }));
            }
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Object if self.kind == Kind::Automatic && !self.picked_set.is_empty() => {
                // The drawing's order: the reference writes older objects first.
                let mut set = std::mem::take(&mut self.picked_set);
                set.sort_by_key(|(h, _)| h.value());
                let points = set.iter().flat_map(|(_, e)| Self::automatic_points(e)).collect();
                self.queue_and_ask(points)
            }
            Step::Object => CmdResult::Done,
            _ => self.on_text_input("").unwrap_or(CmdResult::NeedPoint),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        // Each Esc goes back one prompt (measured: desired station →
        // starting station → object, distance → object); the points in
        // progress are dropped.
        self.queue.clear();
        self.step = match (self.kind, &self.step) {
            (_, Step::Object | Step::DefaultElevation) => return CmdResult::Cancel,
            (_, Step::ValuePoint(inner, _)) if matches!(**inner, Step::DefaultElevation) => return CmdResult::Cancel,
            (Kind::StationOffset, Step::Station) => Step::StartStation,
            (Kind::StationOffset, Step::Offset | Step::Description | Step::Elevation(_)) => Step::Station,
            (Kind::Along, Step::Description | Step::Elevation(_)) => Step::Distance,
            _ => Step::Object,
        };
        CmdResult::ReportMessage(t("*Cancel*"))
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for ObjectPointCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, Step::Object) && self.kind == Kind::Automatic
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        // The set keeps growing until Enter, as the reference's does.
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for ObjectPointCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.needs_entity_pick()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::SelectionEntities for ObjectPointCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.picked_set = entities.into_iter().map(|e| (e.handle, e.entity)).collect();
    }
}

impl crate::command::SelectionOptions for ObjectPointCommand {
    fn selection_entity_filter(&self) -> Option<fn(&EntityType) -> bool> {
        if self.kind == Kind::Automatic {
            Some(|e| matches!(e, EntityType::Line(_) | EntityType::Arc(_)))
        } else {
            None
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "CREATEPTSTATIONOFFSETOBJ",
        "CREATEPTALONGLNCURVESPIR",
        "CREATEPTONLINECURVESPIRAL",
        "CREATEPOINTAUTOMATIC",
        "CREATEPOINTDIVIDEOBJECT",
        "CREATEPOINTMEASUREOBJECT",
        "CREATEPTPLYLINECTRVERTMAN",
        "CREATEPTPLYLNCTRVERTAUTO",
        "CREATEPOINTRESECTION",
    ]
});

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    fn line() -> EntityType {
        EntityType::Line(Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(100.0, 0.0, 0.0)))
    }

    fn points(c: &mut ObjectPointCommand, inputs: &[&str]) -> Vec<DVec3> {
        inputs
            .iter()
            .filter_map(|i| match c.on_text_input(i) {
                Some(CmdResult::Edit(DocumentEdit::AddCogoPoint { position, .. })) => Some(position),
                _ => None,
            })
            .collect()
    }

    fn picked(kind: Kind, at: f64) -> ObjectPointCommand {
        let mut c = ObjectPointCommand::new(kind);
        if let Some(c) = c.pick_injection_mut() { c.inject_picked_entity(line()); }
        c.on_entity_pick(Handle::NULL, DVec3::new(at, 0.0, 0.0));
        c
    }

    #[test]
    fn resection_finds_the_measured_station() {
        // Measured: (0,0), (100,0), (50,70) under 223.602819° and
        // 111.801409° (clockwise from the first) → (50,20); the
        // counter-clockwise pair has no solution.
        let p = [DVec3::ZERO, DVec3::new(100.0, 0.0, 0.0), DVec3::new(50.0, 70.0, 0.0)];
        let s = resection(p, 223.602819, 111.801409).unwrap();
        assert!((s.x - 50.0).abs() < 1e-4 && (s.y - 20.0).abs() < 1e-4);
        assert_eq!(resection(p, 136.397181, 248.198591), Err("A solution does not exist."));
        assert_eq!(resection(p, 0.0, 0.0), Err("Points 1 and 2 are colinear."));
    }

    #[test]
    fn object_points_land_where_measured() {
        // Station/offset picked at the middle (a tie: from the end): 25, 5 →
        // (75,5); 60, -5 → (40,-5).
        let mut c = picked(Kind::StationOffset, 50.0);
        assert_eq!(points(&mut c, &["", "25", "5", "", "", "60", "-5", "", ""]), vec![DVec3::new(75.0, 5.0, 0.0), DVec3::new(40.0, -5.0, 0.0)]);
        // Along from the end nearest the pick.
        let mut c = picked(Kind::Along, 10.0);
        assert_eq!(points(&mut c, &["30", "", "", "60", "", ""]), vec![DVec3::new(30.0, 0.0, 0.0), DVec3::new(60.0, 0.0, 0.0)]);
        // Divide in 4: five points end to end.
        let mut c = picked(Kind::Divide, 10.0);
        let p = points(&mut c, &["4", "", "", "", "", "", "", "", "", "", "", ""]);
        assert_eq!(p.iter().map(|p| p.x).collect::<Vec<_>>(), vec![0.0, 25.0, 50.0, 75.0, 100.0]);
        // Measure every 30 from 0 to 100: 0, 30, 60, 90.
        let mut c = picked(Kind::Measure, 10.0);
        let p = points(&mut c, &["", "", "", "30", "", "", "", "", "", "", "", ""]);
        assert_eq!(p.iter().map(|p| p.x).collect::<Vec<_>>(), vec![0.0, 30.0, 60.0, 90.0]);
        // From the far end: stations 10..70 every 25, offset 2 → x 100, 75, 50 at y 2.
        let mut c = picked(Kind::Measure, 90.0);
        let p = points(&mut c, &["10", "70", "2", "25", "", "", "", "", "", ""]);
        assert_eq!(p, vec![DVec3::new(100.0, 2.0, 0.0), DVec3::new(75.0, 2.0, 0.0), DVec3::new(50.0, 2.0, 0.0)]);
    }
}
