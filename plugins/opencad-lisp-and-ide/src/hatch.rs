//! HATCH in `entget` / `entmake` / `entmod`.
//!
//! The same group codes mean different things inside and outside a boundary
//! path, so the list is read in order instead of by group code.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::hatch::{
    BoundaryEdge, BoundaryPath, BoundaryPathFlags, CircularArcEdge, EllipticArcEdge, Hatch,
    HatchPatternLine, HatchPatternType, HatchStyleType, LineEdge, PolylineEdge, SplineEdge,
};
use ocs_plugin_api::host::codec::types::{Vector2, Vector3};
use ocs_plugin_api::host::Handle;
use std::f64::consts::TAU;

const POLYLINE_PATH: i64 = 2;

/// An ellipse edge keeps the parameter, its groups hold the angle. `value` stays in its turn.
fn same_turn(value: f64, reference: f64) -> f64 {
    value + ((reference - value) / TAU).round() * TAU
}

fn param_to_angle(param: f64, ratio: f64) -> f64 {
    same_turn((param.sin() * ratio).atan2(param.cos()), param)
}

fn angle_to_param(angle: f64, ratio: f64) -> f64 {
    same_turn((angle.sin() / ratio).atan2(angle.cos()), angle)
}

struct Reader<'a> {
    groups: &'a [(i16, DxfValue)],
    at: usize,
}

impl<'a> Reader<'a> {
    fn next_if(&mut self, code: i16) -> Option<&'a DxfValue> {
        let (found, value) = self.groups.get(self.at)?;
        if *found != code {
            return None;
        }
        self.at += 1;
        Some(value)
    }

    fn need(&mut self, code: i16) -> Result<&'a DxfValue, String> {
        let found = self.groups.get(self.at).map(|(c, _)| *c);
        self.next_if(code).ok_or_else(|| match found {
            Some(found) => format!("HATCH needs group {code} where the list has {found}"),
            None => format!("HATCH needs group {code} at the end of the list"),
        })
    }

    fn real(&mut self, code: i16) -> Result<f64, String> {
        dxf_to_f64(self.need(code)?)
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("HATCH group {code} must be a number"))
    }

    fn int(&mut self, code: i16) -> Result<i64, String> {
        dxf_to_i64(self.need(code)?).ok_or_else(|| format!("HATCH group {code} must be an integer"))
    }

    fn count(&mut self, code: i16) -> Result<usize, String> {
        let n = self.int(code)?;
        usize::try_from(n)
            .ok()
            .filter(|n| *n <= self.groups.len())
            .ok_or_else(|| format!("HATCH group {code} counts {n}, more than the list has"))
    }

    fn point(&mut self, code: i16) -> Result<Vector2, String> {
        match self.need(code)? {
            DxfValue::Point(p) if p[0].is_finite() && p[1].is_finite() => {
                Ok(Vector2::new(p[0], p[1]))
            }
            _ => Err(format!("HATCH group {code} must be a point")),
        }
    }

    fn edge(&mut self) -> Result<BoundaryEdge, String> {
        match self.int(72)? {
            1 => Ok(BoundaryEdge::Line(LineEdge {
                start: self.point(10)?,
                end: self.point(11)?,
            })),
            2 => Ok(BoundaryEdge::CircularArc(CircularArcEdge {
                center: self.point(10)?,
                radius: self.real(40)?,
                start_angle: self.real(50)?,
                end_angle: self.real(51)?,
                counter_clockwise: self.int(73)? != 0,
            })),
            3 => {
                let (center, major) = (self.point(10)?, self.point(11)?);
                let ratio = self.real(40)?;
                if ratio <= 0.0 {
                    return Err("HATCH ellipse edge needs a ratio (group 40) above 0".into());
                }
                Ok(BoundaryEdge::EllipticArc(EllipticArcEdge {
                    center,
                    major_axis_endpoint: major,
                    minor_axis_ratio: ratio,
                    start_angle: angle_to_param(self.real(50)?, ratio),
                    end_angle: angle_to_param(self.real(51)?, ratio),
                    counter_clockwise: self.int(73)? != 0,
                }))
            }
            4 => self.spline_edge(),
            other => Err(format!("HATCH edge type {other} (group 72) is not known")),
        }
    }

    fn spline_edge(&mut self) -> Result<BoundaryEdge, String> {
        let degree = self.int(94)? as i32;
        let (rational, periodic) = (self.int(73)? != 0, self.int(74)? != 0);
        let (knot_count, control_count) = (self.count(95)?, self.count(96)?);
        let knots = (0..knot_count)
            .map(|_| self.real(40))
            .collect::<Result<Vec<_>, _>>()?;
        let mut control_points = Vec::with_capacity(control_count);
        for _ in 0..control_count {
            let p = self.point(10)?;
            let weight = if rational { self.real(42)? } else { 1.0 };
            control_points.push(Vector3::new(p.x, p.y, weight));
        }
        let mut edge = SplineEdge {
            degree,
            rational,
            periodic,
            knots,
            control_points,
            fit_points: Vec::new(),
            start_tangent: Vector2::new(0.0, 0.0),
            end_tangent: Vector2::new(0.0, 0.0),
        };
        // The fit point count has the same group as the source count of the path. It is there
        // when a second count, the next edge or nothing but the path's own count follows.
        if self.has_fit_count() {
            for _ in 0..self.count(97)? {
                edge.fit_points.push(self.point(11)?);
            }
            if self.groups.get(self.at).is_some_and(|(c, _)| *c == 12) {
                edge.start_tangent = self.point(12)?;
                edge.end_tangent = self.point(13)?;
            }
        }
        Ok(BoundaryEdge::Spline(edge))
    }

    fn has_fit_count(&self) -> bool {
        let code = |n: usize| self.groups.get(self.at + n).map(|(c, _)| *c);
        code(0) == Some(97) && matches!(code(1), Some(97 | 11 | 72))
    }

    fn path(&mut self) -> Result<BoundaryPath, String> {
        let flags = self.int(92)?;
        let mut edges = Vec::new();
        if flags & POLYLINE_PATH != 0 {
            let has_bulge = self.int(72)? != 0;
            let is_closed = self.int(73)? != 0;
            let mut vertices = Vec::new();
            for _ in 0..self.count(93)? {
                let p = self.point(10)?;
                let bulge = match self.next_if(42).and_then(dxf_to_f64) {
                    Some(bulge) if has_bulge => bulge,
                    _ => 0.0,
                };
                vertices.push(Vector3::new(p.x, p.y, bulge));
            }
            edges.push(BoundaryEdge::Polyline(PolylineEdge {
                vertices,
                is_closed,
            }));
        } else {
            for _ in 0..self.count(93)? {
                edges.push(self.edge()?);
            }
        }
        let mut path = BoundaryPath::with_flags(BoundaryPathFlags::from_bits(flags as u32));
        path.edges = edges;
        if self.groups.get(self.at).is_some_and(|(c, _)| *c == 97) {
            for _ in 0..self.count(97)? {
                match self.need(330)? {
                    DxfValue::Handle(h) => path.boundary_handles.push(Handle::new(*h)),
                    _ => return Err("HATCH group 330 must be an entity name".into()),
                }
            }
        }
        Ok(path)
    }

    fn pattern_line(&mut self) -> Result<HatchPatternLine, String> {
        let angle = self.real(53)?;
        let base_point = Vector2::new(self.real(43)?, self.real(44)?);
        let offset = Vector2::new(self.real(45)?, self.real(46)?);
        let dash_lengths = (0..self.count(79)?)
            .map(|_| self.real(49))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(HatchPatternLine {
            angle,
            base_point,
            offset,
            dash_lengths,
        })
    }
}

/// What a list says; `None`: the list does not have the group.
#[derive(Default)]
struct Parsed {
    name: Option<String>,
    solid: Option<bool>,
    lines: Option<Vec<HatchPatternLine>>,
}

/// Reads the groups of the list into `h`, except for the pattern's name and lines.
fn read(h: &mut Hatch, elist: &[(i16, DxfValue)]) -> Result<Parsed, String> {
    let start = elist
        .iter()
        .position(|(_, v)| matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("AcDbHatch")))
        .map_or(0, |i| i + 1);
    let mut r = Reader {
        groups: elist,
        at: start,
    };
    let mut parsed = Parsed::default();
    while let Some((code, value)) = elist.get(r.at) {
        match (*code, value) {
            (10, DxfValue::Point(p)) => h.elevation = p[2],
            (210, DxfValue::Point(p)) => {
                let normal = Vector3::new(p[0], p[1], p[2]);
                let length = normal.length();
                if !length.is_finite() || length < 1e-12 {
                    return Err("HATCH normal (group 210) must not be 0".into());
                }
                h.normal = normal * (1.0 / length);
            }
            (2, DxfValue::Str(s)) => parsed.name = Some(s.trim().to_string()),
            (70, _) => parsed.solid = Some(r.int(70)? != 0),
            (71, _) => h.is_associative = r.int(71)? != 0,
            (91, _) => {
                h.paths = (0..r.count(91)?)
                    .map(|_| r.path())
                    .collect::<Result<Vec<_>, _>>()?;
            }
            (75, _) => h.style = style(r.int(75)?)?,
            (76, _) => h.pattern_type = pattern_type(r.int(76)?)?,
            (52, _) => h.pattern_angle = r.real(52)?,
            (41, _) => {
                h.pattern_scale = r.real(41)?;
                if h.pattern_scale <= 0.0 {
                    return Err("HATCH scale (group 41) must be above 0".into());
                }
            }
            (77, _) => h.is_double = r.int(77)? != 0,
            (78, _) => {
                parsed.lines = Some(
                    (0..r.count(78)?)
                        .map(|_| r.pattern_line())
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            (98, _) => {
                h.seed_points = (0..r.count(98)?)
                    .map(|_| r.point(10))
                    .collect::<Result<Vec<_>, _>>()?;
            }
            (450, _) if r.int(450)? != 0 && !h.gradient_color.enabled => {
                return Err("a gradient HATCH cannot be made from a list".into());
            }
            _ => {}
        }
        // The arms that read through `r` moved it already.
        if !matches!(*code, 70 | 71 | 91 | 75 | 76 | 52 | 41 | 77 | 78 | 98 | 450) {
            r.at += 1;
        }
    }
    Ok(parsed)
}

pub(super) fn style(n: i64) -> Result<HatchStyleType, String> {
    match n {
        0 => Ok(HatchStyleType::Normal),
        1 => Ok(HatchStyleType::Outer),
        2 => Ok(HatchStyleType::Ignore),
        _ => Err(format!("HATCH style {n} is not known")),
    }
}

pub(super) fn pattern_type(n: i64) -> Result<HatchPatternType, String> {
    match n {
        0 => Ok(HatchPatternType::UserDefined),
        1 => Ok(HatchPatternType::Predefined),
        2 => Ok(HatchPatternType::Custom),
        _ => Err(format!("HATCH pattern type {n} is not known")),
    }
}

/// Names the pattern. Without lines the host takes them from its pattern files.
pub(super) fn set_pattern(h: &mut Hatch, name: &str, lines: Vec<HatchPatternLine>) {
    h.is_solid = name.eq_ignore_ascii_case("SOLID");
    h.pattern.description.clear();
    if h.is_solid {
        h.pattern.name = "SOLID".into();
        h.pattern.lines.clear();
    } else {
        h.pattern.name = name.to_string();
        h.pattern.lines = lines;
    }
}

/// Builds a hatch from an `entmake` list.
pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<Hatch, String> {
    let mut h = Hatch::new();
    let parsed = read(&mut h, elist)?;
    let name = match parsed.name {
        _ if parsed.solid == Some(true) => "SOLID".to_string(),
        Some(name) if !name.is_empty() => name,
        _ => return Err("HATCH needs the name of its pattern (group 2)".into()),
    };
    let solid = name.eq_ignore_ascii_case("SOLID");
    if !solid && parsed.lines.is_none() {
        return Err("HATCH needs its pattern lines, or 0 of them (group 78)".into());
    }
    set_pattern(&mut h, &name, parsed.lines.unwrap_or_default());
    Ok(h)
}

/// Takes the groups of an `entmod` list into `h`. Groups the list does not have keep their
/// value; a list that makes no valid hatch changes nothing. The scale and the angle are numbers
/// here, the lines of the list stay as they are.
pub(super) fn apply(h: &mut Hatch, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    let geometry = [2, 10, 41, 52, 70, 71, 75, 76, 77, 78, 91, 98, 210];
    if !elist.iter().any(|(c, _)| geometry.contains(c)) {
        return Ok(());
    }
    let mut changed = h.clone();
    let parsed = read(&mut changed, elist)?;
    let renamed = parsed
        .name
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(&h.pattern.name));
    if let Some(name) = renamed {
        // The lines of the old pattern say nothing about the new one.
        let lines = parsed.lines.filter(|lines| *lines != h.pattern.lines);
        set_pattern(&mut changed, &name, lines.unwrap_or_default());
    } else if parsed.solid == Some(true) && !h.is_solid {
        set_pattern(&mut changed, "SOLID", Vec::new());
    } else if let Some(lines) = parsed.lines.filter(|_| !h.is_solid) {
        changed.pattern.lines = lines;
    }
    *h = changed;
    Ok(())
}

fn point(p: Vector2) -> DxfValue {
    DxfValue::Point([p.x, p.y, 0.0])
}

fn int(on: bool) -> DxfValue {
    DxfValue::Int(i64::from(on))
}

fn push_edge(edge: &BoundaryEdge, list: &mut Vec<(i16, DxfValue)>) {
    match edge {
        BoundaryEdge::Line(l) => list.extend([
            (72, DxfValue::Int(1)),
            (10, point(l.start)),
            (11, point(l.end)),
        ]),
        BoundaryEdge::CircularArc(a) => list.extend([
            (72, DxfValue::Int(2)),
            (10, point(a.center)),
            (40, DxfValue::Real(a.radius)),
            (50, DxfValue::Real(a.start_angle)),
            (51, DxfValue::Real(a.end_angle)),
            (73, int(a.counter_clockwise)),
        ]),
        BoundaryEdge::EllipticArc(e) => list.extend([
            (72, DxfValue::Int(3)),
            (10, point(e.center)),
            (11, point(e.major_axis_endpoint)),
            (40, DxfValue::Real(e.minor_axis_ratio)),
            (
                50,
                DxfValue::Real(param_to_angle(e.start_angle, e.minor_axis_ratio)),
            ),
            (
                51,
                DxfValue::Real(param_to_angle(e.end_angle, e.minor_axis_ratio)),
            ),
            (73, int(e.counter_clockwise)),
        ]),
        BoundaryEdge::Spline(s) => {
            list.extend([
                (72, DxfValue::Int(4)),
                (94, DxfValue::Int(i64::from(s.degree))),
                (73, int(s.rational)),
                (74, int(s.periodic)),
                (95, DxfValue::Int(s.knots.len() as i64)),
                (96, DxfValue::Int(s.control_points.len() as i64)),
            ]);
            list.extend(s.knots.iter().map(|k| (40, DxfValue::Real(*k))));
            for p in &s.control_points {
                list.push((10, DxfValue::Point([p.x, p.y, 0.0])));
                if s.rational {
                    list.push((42, DxfValue::Real(p.z)));
                }
            }
            list.push((97, DxfValue::Int(s.fit_points.len() as i64)));
            if !s.fit_points.is_empty() {
                list.extend(s.fit_points.iter().map(|p| (11, point(*p))));
                list.extend([(12, point(s.start_tangent)), (13, point(s.end_tangent))]);
            }
        }
        BoundaryEdge::Polyline(p) => {
            let has_bulge = p.vertices.iter().any(|v| v.z != 0.0);
            list.extend([
                (72, int(has_bulge)),
                (73, int(p.is_closed)),
                (93, DxfValue::Int(p.vertices.len() as i64)),
            ]);
            for v in &p.vertices {
                list.push((10, DxfValue::Point([v.x, v.y, 0.0])));
                if has_bulge {
                    list.push((42, DxfValue::Real(v.z)));
                }
            }
        }
    }
}

/// The groups of `entget` after the common ones.
pub(super) fn push_groups(h: &Hatch, list: &mut Vec<(i16, DxfValue)>) {
    list.extend([
        (100, DxfValue::Str("AcDbHatch".into())),
        (10, DxfValue::Point([0.0, 0.0, h.elevation])),
        (210, DxfValue::Point([h.normal.x, h.normal.y, h.normal.z])),
        (2, DxfValue::Str(h.pattern.name.clone())),
        (70, int(h.is_solid)),
        (71, int(h.is_associative)),
        (91, DxfValue::Int(h.paths.len() as i64)),
    ]);
    for path in &h.paths {
        let polyline = matches!(path.edges.as_slice(), [BoundaryEdge::Polyline(_)]);
        let mut flags = i64::from(path.flags.bits()) & !POLYLINE_PATH;
        if polyline {
            flags |= POLYLINE_PATH;
        }
        list.push((92, DxfValue::Int(flags)));
        if !polyline {
            list.push((93, DxfValue::Int(path.edges.len() as i64)));
        }
        for edge in &path.edges {
            push_edge(edge, list);
        }
        list.push((97, DxfValue::Int(path.boundary_handles.len() as i64)));
        list.extend(
            path.boundary_handles
                .iter()
                .map(|h| (330, DxfValue::Handle(h.value()))),
        );
    }
    list.extend([
        (75, DxfValue::Int(h.style as i64)),
        (76, DxfValue::Int(h.pattern_type as i64)),
    ]);
    if !h.is_solid {
        list.extend([
            (52, DxfValue::Real(h.pattern_angle)),
            (41, DxfValue::Real(h.pattern_scale)),
            (77, int(h.is_double)),
            (78, DxfValue::Int(h.pattern.lines.len() as i64)),
        ]);
        for line in &h.pattern.lines {
            list.extend([
                (53, DxfValue::Real(line.angle)),
                (43, DxfValue::Real(line.base_point.x)),
                (44, DxfValue::Real(line.base_point.y)),
                (45, DxfValue::Real(line.offset.x)),
                (46, DxfValue::Real(line.offset.y)),
                (79, DxfValue::Int(line.dash_lengths.len() as i64)),
            ]);
            list.extend(line.dash_lengths.iter().map(|d| (49, DxfValue::Real(*d))));
        }
    }
    list.push((98, DxfValue::Int(h.seed_points.len() as i64)));
    list.extend(h.seed_points.iter().map(|p| (10, point(*p))));
    if h.is_solid {
        let g = &h.gradient_color;
        list.extend([
            (450, int(g.enabled)),
            (451, DxfValue::Int(i64::from(g.reserved))),
            (460, DxfValue::Real(g.angle)),
            (461, DxfValue::Real(g.shift)),
            (452, int(g.is_single_color)),
            (462, DxfValue::Real(g.color_tint)),
            (453, DxfValue::Int(g.colors.len() as i64)),
        ]);
        list.extend(g.colors.iter().map(|c| (463, DxfValue::Real(c.value))));
        list.push((470, DxfValue::Str(g.name.clone())));
    }
}

#[cfg(test)]
#[path = "hatch_tests.rs"]
mod tests;
