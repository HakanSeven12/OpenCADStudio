//! SHRINKWRAP's command line, for scripts, and the picks its panel steps
//! aside for; bare, the command opens the panel.
//!
//! `SHRINKWRAP [MODE OUTSIDE|HOLES] [GAP <width>] [AT <x>,<y> ...]
//! [OBJECT <handle> ...] [SMALLEST <area>] [HEIGHTS YES|NO] [TEXTS YES|NO]
//! [NAME "<name>"] [LAYER "<layer>"]`. Without OBJECT it takes what is selected. MODE
//! OUTSIDE draws one closed line around each group of objects, MODE HOLES one
//! in each empty space between them, or with AT only in the spaces those
//! points lie in.

use crate::command::{CadCommand, CmdResult, InputKind, SelectionEntity};
use crate::modules::civil::conform::{number, words};
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::shrink_wrap::{shrink_wrap, WrapArc, WrapError, WrapMode, WrapOutline, WrapPath, Wrapped};

pub const NAME: &str = "SHRINKWRAP";

/// What a SHRINKWRAP asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub mode: WrapMode,
    /// The widest opening crossed straight, in drawing units.
    pub gap: f64,
    /// Holes of a smaller area are left.
    pub smallest: f64,
    /// 3D polylines at the objects' elevations, not flat ones.
    pub heights: bool,
    /// Texts count too, by the box around each; otherwise they are left out.
    pub texts: bool,
    pub name: Option<String>,
    pub layer: Option<String>,
    pub objects: Vec<Handle>,
}

impl Default for Request {
    fn default() -> Self {
        Request { mode: WrapMode::Outside, gap: 1.0, smallest: 0.0, heights: false, texts: false, name: None, layer: None, objects: Vec::new() }
    }
}

/// A length or area typed for `keyword`: a number from 0.
pub fn size(keyword: &str, text: &str) -> Result<f64, String> {
    number(keyword, text).and_then(|v| if v >= 0.0 { Ok(v) } else { Err(format!("{keyword} cannot be negative.")) })
}

/// Reads a SHRINKWRAP line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut request = Request::default();
    let mut at = Vec::new();
    let mut rest = words(command_text)?.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let word = value.to_ascii_uppercase();
        match key.as_str() {
            "MODE" => {
                request.mode = match word.as_str() {
                    "OUTSIDE" => WrapMode::Outside,
                    "HOLES" => WrapMode::Holes,
                    _ => return Err(format!("MODE is OUTSIDE or HOLES, not \"{value}\".")),
                }
            }
            "GAP" => request.gap = size("GAP", &value)?,
            "SMALLEST" => request.smallest = size("SMALLEST", &value)?,
            "AT" => match value.split(',').map(|v| number("AT", v)).collect::<Result<Vec<_>, _>>()?.as_slice() {
                [x, y] | [x, y, _] => at.push([*x, *y]),
                _ => return Err(format!("AT is a point <x>,<y>, not \"{value}\".")),
            },
            "OBJECT" => request.objects.push(u64::from_str_radix(value.trim(), 16).map(Handle::new).map_err(|_| format!("OBJECT is an object's handle, not \"{value}\"."))?),
            "HEIGHTS" | "TEXTS" => {
                let on = match word.as_str() {
                    "YES" => true,
                    "NO" => false,
                    _ => return Err(format!("{key} is YES or NO, not \"{value}\".")),
                };
                if key == "TEXTS" {
                    request.texts = on;
                } else {
                    request.heights = on;
                }
            }
            "NAME" => request.name = Some(value),
            "LAYER" => request.layer = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\": MODE, GAP, AT, OBJECT, SMALLEST, HEIGHTS, TEXTS, NAME or LAYER.")),
        }
    }
    if !at.is_empty() {
        request.mode = WrapMode::HolesAt(at);
    }
    Ok(request)
}

/// How far, in drawing units, an arc's chords may be from it. The outlines
/// get the arc itself back.
const SAGITTA: f64 = 0.0005;

/// Chords per radian of a circle of `radius`.
fn chords(radius: f64) -> f64 {
    (radius / (8.0 * SAGITTA)).sqrt().clamp(16.0, 400.0)
}

/// The lines of one object as paths; none for an object that is no line or
/// point (a text, a block, a surface), whose drawn lines the caller takes.
pub fn paths(doc: &document::Document, entity: &EntityType) -> Option<Vec<WrapPath>> {
    use ocs_geom::geom2d::{Curve, Line};
    use ocs_geom::space::PlanarCurve;
    if let EntityType::Point(p) = entity {
        return Some(vec![WrapPath { points: vec![[p.location.x, p.location.y, p.location.z]], arcs: Vec::new() }]);
    }
    let Some(planar) = crate::entities::curve::entity_curve(entity) else {
        let points = crate::modules::civil::quick_profile::object_points(doc, entity)?;
        return Some(vec![WrapPath { points, arcs: Vec::new() }]);
    };
    // Seen square on, a circle is a circle.
    let level = planar.plane.normal().is_some_and(|n| n[2].abs() > 1.0 - 1e-12);
    let pieces = match planar.curve.segments() {
        pieces if pieces.is_empty() => vec![planar.curve.clone()],
        pieces => pieces,
    };
    let path = |piece: Curve| {
        let round = match &piece {
            Curve::Ray(_) | Curve::XLine(_) => return None,
            Curve::Circle(c) => Some((c.centre, c.radius)),
            Curve::Arc(a) => Some((a.centre, a.radius)),
            _ => None,
        };
        let step = round.map_or(64.0, |(_, radius)| chords(radius));
        let points = PlanarCurve::new(planar.plane, piece).tessellate(step);
        let arc = round.filter(|_| level).map(|(centre, radius)| {
            let c = PlanarCurve::new(planar.plane, Curve::Line(Line { start: centre, end: centre })).point_at(0.0);
            WrapArc { center: [c[0], c[1]], radius }
        });
        Some(WrapPath { arcs: vec![arc; points.len()], points })
    };
    Some(pieces.into_iter().filter_map(path).collect())
}

/// The outlines `request` asks for around `paths`.
pub fn wrap(paths: &[WrapPath], request: &Request) -> Result<Wrapped, String> {
    shrink_wrap(paths, request.gap, &request.mode, request.smallest).map_err(|e| {
        match e {
            WrapError::Empty => crate::t!("the objects have no lines or points."),
            WrapError::TooMany => crate::t!("too many points: select fewer objects."),
            WrapError::Unreadable => crate::t!("a coordinate cannot be read."),
        }
        .into_owned()
    })
}

/// The points of an outline with its arcs as chords, the first not repeated.
pub fn outline_points(outline: &WrapOutline) -> Vec<[f64; 3]> {
    let n = outline.corners.len();
    let mut points = Vec::with_capacity(n);
    for (k, (a, bulge)) in outline.corners.iter().enumerate() {
        points.push(*a);
        if *bulge == 0.0 {
            continue;
        }
        let b = outline.corners[(k + 1) % n].0;
        let sweep = 4.0 * bulge.atan();
        let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
        let along = chord / 2.0 / (sweep / 2.0).tan();
        let (dx, dy) = ((b[0] - a[0]) / chord, (b[1] - a[1]) / chord);
        let centre = [(a[0] + b[0]) / 2.0 - dy * along, (a[1] + b[1]) / 2.0 + dx * along];
        let (x, y) = (a[0] - centre[0], a[1] - centre[1]);
        let steps = (sweep.abs() * chords(x.hypot(y))).ceil().max(1.0) as usize;
        for j in 1..steps {
            let t = j as f64 / steps as f64;
            let (sin, cos) = (sweep * t).sin_cos();
            points.push([centre[0] + x * cos - y * sin, centre[1] + x * sin + y * cos, a[2] + (b[2] - a[2]) * t]);
        }
    }
    points
}

/// Hands a pick back to the panel: `OBJECTS <handles>` or `POINTS
/// <x>,<y> ...`; alone, the panel comes back unchanged.
pub const PICKED: &str = "_SHRINKWRAP_PICKED";

/// What the panel asks to have picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Objects,
    /// Points in the spaces to fill.
    Points,
}

/// The pick the panel steps aside for, ended by Enter.
pub struct WrapPickCommand {
    pick: Pick,
    objects: Vec<Handle>,
    points: Vec<[f64; 2]>,
}

impl WrapPickCommand {
    pub fn new(pick: Pick) -> Self {
        WrapPickCommand { pick, objects: Vec::new(), points: Vec::new() }
    }
}

impl CadCommand for WrapPickCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.pick {
            Pick::Objects => crate::t!("Select the objects to wrap, then press Enter:").into_owned(),
            Pick::Points if self.points.is_empty() => crate::t!("Click inside the spaces to fill, then press Enter (nothing clicked: all of them):").into_owned(),
            Pick::Points => crate::tf!("{} clicked. Click inside more spaces or press Enter:", self.points.len()).into_owned(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.pick == Pick::Points {
            self.points.push([pt.x, pt.y]);
        }
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(match self.pick {
            Pick::Objects => format!("{PICKED} OBJECTS{}", self.objects.iter().map(|h| format!(" {:X}", h.value())).collect::<String>()),
            Pick::Points => format!("{PICKED} POINTS{}", self.points.iter().map(|[x, y]| format!(" {x},{y}")).collect::<String>()),
        })
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(PICKED.into())
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        (self.pick == Pick::Objects).then_some(self as _)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        (self.pick == Pick::Objects).then_some(self as _)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        (self.pick == Pick::Objects).then_some(self as _)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        (self.pick == Pick::Objects).then_some(self as _)
    }
}

impl crate::command::SelectionGathering for WrapPickCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        // The set grows until Enter.
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for WrapPickCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.objects = entities.iter().map(|e| e.handle).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_line_is_read() {
        let r = parse(r#"SHRINKWRAP MODE HOLES GAP 0.5 OBJECT 2F OBJECT 30 SMALLEST 2 HEIGHTS yes TEXTS Yes NAME "PAD 1" LAYER "Edge of works""#).unwrap();
        assert_eq!((r.mode, r.gap, r.smallest, r.heights, r.texts), (WrapMode::Holes, 0.5, 2.0, true, true));
        assert_eq!((r.objects, r.name.as_deref(), r.layer.as_deref()), (vec![Handle::new(0x2F), Handle::new(0x30)], Some("PAD 1"), Some("Edge of works")));
        assert!(!parse("SHRINKWRAP GAP 1").unwrap().texts);
        assert_eq!(parse("SHRINKWRAP AT 5,6 AT 7,8.5").unwrap().mode, WrapMode::HolesAt(vec![[5.0, 6.0], [7.0, 8.5]]));
        for bad in ["SHRINKWRAP GAP -1", "SHRINKWRAP GAP", "SHRINKWRAP MODE IN", "SHRINKWRAP OBJECT xyz", "SHRINKWRAP AT 5", "SHRINKWRAP HEIGHTS 3", "SHRINKWRAP TIGHT 1"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_outlines_arc_becomes_chords_on_its_own_side() {
        // A half circle from (1, 0) over (0, 1) to (-1, 0), closed straight.
        let o = WrapOutline { corners: vec![([1.0, 0.0, 2.0], 1.0), ([-1.0, 0.0, 4.0], 0.0)], area: 0.0, bridges: 0 };
        let p = outline_points(&o);
        assert!(p.len() > 20 && p.iter().all(|p| (p[0].hypot(p[1]) - 1.0).abs() < 1e-9 && p[1] >= -1e-9));
        let middle = p.iter().min_by(|a, b| a[0].abs().total_cmp(&b[0].abs())).unwrap();
        assert!((middle[2] - 3.0).abs() < 0.05);
    }
}
