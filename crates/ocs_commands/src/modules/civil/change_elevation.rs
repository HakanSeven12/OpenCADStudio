//! CHANGEELEVATION: the level of any mix of objects changed to a surface's,
//! to a typed level, or up and down by a value. This module reads the
//! command line and works out what happens to each object; the application
//! carries it out. Bare, the command opens its window.
//!
//! `CHANGEELEVATION SURFACE "<surface>" [HEIGHT <h>] [VERTICES ON|OFF]
//! [TOLERANCE <t>] [CROSSINGS ON|OFF] | LEVEL <z> | RAISE <d>
//! [OBJECT <handle> ...] [COPY "<layer>"] [REPORT ONLY]
//! [FILE "<report.txt>"]`. Without OBJECT it works on the selection. Levels
//! are world Z throughout.

use super::conform::{number, words};
use crate::entities::civil::engine_tin_of;
use crate::entities::curve::ocs_plane;
use document::classes::aec::civil as c3d;
use document::entities::{EntityCommon, ExtendedEntityData, Polyline3D, Vertex3DPolyline};
use document::types::Vector3;
use document::{EntityType, Handle};
use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const NAME: &str = "CHANGEELEVATION";

/// An arc's chords are no farther than this from it unless typed otherwise.
pub const TOLERANCE: f64 = 0.01;

/// Levels closer than this are one level (drawing units).
const SAME: f64 = 1e-9;

/// What to do to the levels.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// To the surface's level plus `height`; `vertices` adds a vertex where
    /// a line crosses the surface's triangles.
    Surface { surface: String, height: f64, vertices: bool, tolerance: f64 },
    /// To this level.
    Level(f64),
    /// Up (or down, negative) by this much.
    Raise(f64),
}

/// What a CHANGEELEVATION asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub way: Way,
    /// Empty: the selection.
    pub objects: Vec<Handle>,
    /// Keep the objects and put the changed copies on this layer.
    pub copy: Option<String>,
    /// Change nothing; save the report.
    pub report_only: bool,
    /// Save a report here.
    pub file: Option<String>,
    /// List in the report where lines cross the surface's triangles.
    pub crossings: bool,
}

/// Reads a CHANGEELEVATION line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let mut rest = words(command_text)?.into_iter().skip(1);
    let (mut surface, mut height, mut vertices, mut tolerance) = (None, None, None, None);
    let (mut level, mut raise) = (None, None);
    let (mut objects, mut copy, mut report_only, mut file) = (Vec::new(), None, false, None);
    let mut crossings = None;
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        match key.as_str() {
            "SURFACE" => surface = Some(value),
            "HEIGHT" => height = Some(number(&key, &value)?),
            "VERTICES" => vertices = Some(on_off(&key, &value)?),
            "CROSSINGS" => crossings = Some(on_off(&key, &value)?),
            "TOLERANCE" => {
                let t = number(&key, &value)?;
                if t <= 0.0 {
                    return Err("TOLERANCE is more than zero.".to_string());
                }
                tolerance = Some(t);
            }
            "LEVEL" => level = Some(number(&key, &value)?),
            "RAISE" => raise = Some(number(&key, &value)?),
            "OBJECT" => objects.push(u64::from_str_radix(value.trim(), 16).map(Handle::new).map_err(|_| format!("OBJECT is an object's handle, not \"{value}\"."))?),
            "COPY" => copy = Some(value.trim().to_string()).filter(|l| !l.is_empty()),
            "REPORT" if value.eq_ignore_ascii_case("ONLY") => report_only = true,
            "FILE" => file = Some(value),
            _ => return Err(format!("Unknown option \"{keyword}\": SURFACE, HEIGHT, VERTICES, TOLERANCE, CROSSINGS, LEVEL, RAISE, OBJECT, COPY, REPORT ONLY or FILE.")),
        }
    }
    let of_surface = height.is_some() || vertices.is_some() || tolerance.is_some() || crossings.is_some();
    let way = match (surface, level, raise) {
        (Some(surface), None, None) => Way::Surface { surface, height: height.unwrap_or(0.0), vertices: vertices.unwrap_or(true), tolerance: tolerance.unwrap_or(TOLERANCE) },
        (None, Some(z), None) if !of_surface => Way::Level(z),
        (None, None, Some(d)) if !of_surface => Way::Raise(d),
        _ => return Err("Give one of SURFACE, LEVEL or RAISE (HEIGHT, VERTICES, TOLERANCE and CROSSINGS go with SURFACE).".to_string()),
    };
    let crossings = crossings.unwrap_or(false);
    if crossings && !report_only && file.is_none() {
        return Err("CROSSINGS needs a report (FILE or REPORT ONLY).".to_string());
    }
    Ok(Request { way, objects, copy, report_only, file, crossings })
}

fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_uppercase().as_str() {
        "ON" => Ok(true),
        "OFF" => Ok(false),
        _ => Err(format!("{key} is ON or OFF, not \"{value}\".")),
    }
}

/// What an object is changed to.
#[derive(Debug)]
pub enum Change {
    /// Nothing to do.
    None,
    /// The whole object moves this far up.
    Move(f64),
    /// The same object with new levels (a polyline that had to become a 3D
    /// polyline keeps its handle).
    Replace(Box<EntityType>),
    /// A feature line's new points.
    Feature(Vec<c3d::FeatureLineVertex>),
    /// A COGO point's new position.
    Cogo(Box<c3d::CogoPoint>),
}

/// Why an object was left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Locked,
    /// A surface: SURFACERAISE moves those.
    Surface,
    Unsupported,
    /// An arc or circle in a tilted plane cannot lie at one level.
    Tilted,
    /// Nothing to measure from (a COGO point without a level).
    NoLevel,
    /// A fitted or smoothed polyline.
    Smoothed,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Locked => "on a locked layer",
            Why::Surface => "a surface (use SURFACERAISE)",
            Why::Unsupported => "not a supported object",
            Why::Tilted => "lies in a tilted plane",
            Why::NoLevel => "has no level",
            Why::Smoothed => "a smoothed polyline",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Has (or, report only, would have) its new level.
    Changed,
    /// Some of it is over the surface; the rest keeps its levels.
    Partly,
    /// Not over the surface at all.
    Off,
    Skipped(Why),
}

/// One point of an object in the report: where it is, its level now, and
/// the level it is compared with or gets (`None` off the surface). The point
/// is one of its own, or (`crossing`) a place it crosses the surface's
/// triangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub at: Option<[f64; 2]>,
    pub level: Option<f64>,
    pub other: Option<f64>,
    pub crossing: bool,
}

#[derive(Debug)]
pub struct Item {
    pub handle: Handle,
    pub kind: &'static str,
    /// Point number or name, block name, feature line name; empty when the
    /// object has none of those.
    pub name: String,
    pub layer: String,
    pub status: Status,
    pub change: Change,
    pub rows: Vec<Row>,
}

/// The surface named `name`, its handle and triangulation.
fn surface_named(doc: &document::Document, name: &str) -> Result<(Handle, ocs_tin::Tin), String> {
    super::quick_profile::surfaces(doc)
        .into_iter()
        .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
        .map(|(h, _, tin)| (h, engine_tin_of(&tin)))
        .ok_or_else(|| crate::tf!("no surface named \"{}\".", name).into_owned())
}

/// The surface being read: its level at a point, and its edges across a
/// plan segment.
struct Ground {
    at: ocs_tin::analysis::Elevations,
    cut: ocs_tin::cut::TriangleCut,
}

impl Ground {
    fn new(tin: &ocs_tin::Tin) -> Result<Self, String> {
        Ok(Ground { at: tin.elevations(), cut: tin.cutter().map_err(|e| e.0)? })
    }
}

enum Target<'a> {
    Surface { ground: &'a Ground, height: f64, vertices: bool, tolerance: f64 },
    Level(f64),
    Raise(f64),
}

impl Target<'_> {
    /// The level a point at `p` (its level now `z`) gets, `None` off the
    /// surface.
    fn of(&self, x: f64, y: f64, z: f64) -> Option<f64> {
        match self {
            Target::Surface { ground, height, .. } => ground.at.at(x, y).map(|g| g + height),
            Target::Level(level) => Some(*level),
            Target::Raise(by) => Some(z + by),
        }
    }
}

/// A line as its vertices (in its own plane), with the bulge of the segment
/// starting at each.
struct Path {
    xy: Vec<[f64; 2]>,
    /// World levels; unused where `plane` gives them.
    z: Vec<f64>,
    bulge: Vec<f64>,
    closed: bool,
    plane: Option<ocs_geom::space::Plane>,
}

impl Path {
    fn segments(&self) -> usize {
        match self.closed {
            true => self.xy.len(),
            false => self.xy.len().saturating_sub(1),
        }
    }

    /// The angle segment `k` sweeps, counterclockwise positive.
    fn sweep(&self, k: usize) -> f64 {
        4.0 * self.bulge[k].atan()
    }

    /// The centre and radius of the arc segment `k`.
    fn arc(&self, k: usize) -> Option<([f64; 2], f64)> {
        let (a, b, bulge) = (self.xy[k], self.xy[(k + 1) % self.xy.len()], self.bulge[k]);
        if bulge.abs() <= 1e-12 {
            return None;
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        let f = (1.0 - bulge * bulge) / (4.0 * bulge);
        let c = [(a[0] + b[0]) / 2.0 - d[1] * f, (a[1] + b[1]) / 2.0 + d[0] * f];
        Some((c, (a[0] - c[0]).hypot(a[1] - c[1])))
    }

    /// The world point a fraction `t` along segment `k`, at its level now.
    fn at(&self, k: usize, t: f64) -> [f64; 3] {
        let n = (k + 1) % self.xy.len();
        let (a, b) = (self.xy[k], self.xy[n]);
        let p = match self.arc(k) {
            Some((c, r)) if t > 0.0 && t < 1.0 => {
                let angle = (a[1] - c[1]).atan2(a[0] - c[0]) + t * self.sweep(k);
                [c[0] + r * angle.cos(), c[1] + r * angle.sin()]
            }
            _ => [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])],
        };
        match &self.plane {
            Some(plane) => plane.point_at(p),
            None => [p[0], p[1], self.z[k] + t * (self.z[n] - self.z[k])],
        }
    }

    fn vertex(&self, k: usize) -> [f64; 3] {
        match &self.plane {
            Some(plane) => plane.point_at(self.xy[k]),
            None => [self.xy[k][0], self.xy[k][1], self.z[k]],
        }
    }

    /// The chords segment `k` is cut into: none farther than `tolerance`
    /// from it, and never more than a right angle each.
    fn chords(&self, k: usize, tolerance: f64) -> usize {
        let Some((_, r)) = self.arc(k) else { return 1 };
        let half = (1.0 - tolerance / r).clamp(-1.0, 1.0).acos().min(TAU / 8.0);
        ((self.sweep(k).abs() / (2.0 * half)).ceil() as usize).clamp(1, 10_000)
    }
}

/// A point to be put into segment `k`, a fraction `t` along it.
#[derive(Clone, Copy)]
struct Insert {
    k: usize,
    t: f64,
    /// Where it is, at the level it gets.
    at: [f64; 3],
}

/// A line's new levels.
struct Levels {
    /// The level each vertex gets (its own where it is off the surface).
    vertex: Vec<f64>,
    /// Points where the line crosses the surface's triangles.
    crossings: Vec<Insert>,
    /// Points along its arcs, for a polyline that cannot keep them.
    chords: Vec<Insert>,
    status: Status,
    rows: Vec<Row>,
}

impl Levels {
    /// Whether every point of the line comes to one level.
    fn flat(&self) -> bool {
        let first = self.vertex[0];
        self.vertex.iter().copied().chain(self.crossings.iter().chain(&self.chords).map(|i| i.at[2])).all(|z| (z - first).abs() <= SAME)
    }

    /// The new vertices in order: crossings, and chord points when `chords`.
    fn points(&self, path: &Path, chords: bool) -> Vec<Vector3> {
        let mut out = Vec::new();
        for k in 0..path.xy.len() {
            let p = path.vertex(k);
            out.push(Vector3::new(p[0], p[1], self.vertex[k]));
            if k >= path.segments() {
                continue;
            }
            let mut inside: Vec<&Insert> = self.crossings.iter().chain(self.chords.iter().filter(|_| chords)).filter(|i| i.k == k).collect();
            inside.sort_by(|a, b| a.t.total_cmp(&b.t));
            for i in inside {
                let last = out[out.len() - 1];
                if (last.x - i.at[0]).hypot(last.y - i.at[1]) > 1e-6 {
                    out.push(Vector3::new(i.at[0], i.at[1], i.at[2]));
                }
            }
        }
        out
    }
}

fn levels(path: &Path, target: &Target) -> Result<Levels, String> {
    let n = path.xy.len();
    let mut rows = Vec::with_capacity(n);
    let mut vertex = Vec::with_capacity(n);
    let (mut crossings, mut chords) = (Vec::new(), Vec::new());
    // Every crossing, for the report: the line gets them only when asked.
    let mut passed: Vec<Insert> = Vec::new();
    let (mut on, mut off) = (0, 0);
    // Levels the surface gives at a segment's ends, for a vertex the point
    // lookup misses by rounding (on the surface's very edge).
    let mut at_end: Vec<Option<f64>> = vec![None; n];
    let tolerance = match target {
        Target::Surface { tolerance, .. } => *tolerance,
        _ => TOLERANCE,
    };
    let mut hole = false;
    if let Target::Surface { ground, height, vertices: add, .. } = target {
        for k in 0..path.segments() {
            let pieces = path.chords(k, tolerance);
            let mut found = Vec::new();
            for c in 0..pieces {
                let (t0, t1) = (c as f64 / pieces as f64, (c + 1) as f64 / pieces as f64);
                let (a, b) = (path.at(k, t0), path.at(k, t1));
                let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                if length <= 1e-9 {
                    continue;
                }
                let hits = ground.cut.crossings(ocs_tin::Vector2::new(a[0], a[1]), ocs_tin::Vector2::new(b[0], b[1])).map_err(|e| e.0)?;
                for (f, z) in hits {
                    let t = t0 + f * (t1 - t0);
                    if f * length <= 1e-6 && c == 0 {
                        at_end[k] = Some(z + height);
                    } else if (1.0 - f) * length <= 1e-6 && c + 1 == pieces {
                        at_end[(k + 1) % n] = Some(z + height);
                    } else {
                        found.push((t, z));
                    }
                }
            }
            for (t, z) in found {
                let p = path.at(k, t);
                let level = ground.at.at(p[0], p[1]).unwrap_or(z) + height;
                passed.push(Insert { k, t, at: [p[0], p[1], level] });
            }
            if !add {
                continue;
            }
            crossings.extend(passed.iter().filter(|i| i.k == k).copied());
            // Off the surface between two points it crosses at: a hole, or
            // past the boundary.
            let mut marks: Vec<f64> = crossings.iter().filter(|i| i.k == k).map(|i| i.t).chain([0.0, 1.0]).collect();
            marks.sort_by(f64::total_cmp);
            hole |= marks.windows(2).any(|w| {
                let p = path.at(k, (w[0] + w[1]) / 2.0);
                w[1] - w[0] > 1e-9 && ground.at.at(p[0], p[1]).is_none()
            });
        }
    }
    for (k, at_end) in at_end.into_iter().enumerate() {
        let p = path.vertex(k);
        let new = target.of(p[0], p[1], p[2]).or(at_end);
        match new {
            Some(_) => on += 1,
            None => off += 1,
        }
        vertex.push(new.unwrap_or(p[2]));
        rows.push(Row { at: Some([p[0], p[1]]), level: Some(p[2]), other: new, crossing: false });
        let mut inside: Vec<&Insert> = passed.iter().filter(|i| i.k == k).collect();
        inside.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut last = [p[0], p[1]];
        for i in inside {
            if (last[0] - i.at[0]).hypot(last[1] - i.at[1]) > 1e-6 {
                last = [i.at[0], i.at[1]];
                rows.push(Row { at: Some(last), level: Some(path.at(k, i.t)[2]), other: Some(i.at[2]), crossing: true });
            }
        }
    }
    // Arcs as chords, between the ends' new levels where the surface gives
    // none.
    for k in 0..path.segments() {
        let pieces = path.chords(k, tolerance);
        for c in 1..pieces {
            let t = c as f64 / pieces as f64;
            let p = path.at(k, t);
            let between = vertex[k] + t * (vertex[(k + 1) % n] - vertex[k]);
            let level = match target {
                Target::Surface { ground, height, vertices: true, .. } => ground.at.at(p[0], p[1]).map_or(between, |z| z + height),
                _ => between,
            };
            chords.push(Insert { k, t, at: [p[0], p[1], level] });
        }
    }
    let status = match () {
        _ if on == 0 && crossings.is_empty() => Status::Off,
        _ if off > 0 || hole => Status::Partly,
        _ => Status::Changed,
    };
    Ok(Levels { vertex, crossings, chords, status, rows })
}

/// A 3D polyline through `points` in place of `old`, with its layer, colour,
/// linetype and extended data.
fn polyline3d(old: &EntityCommon, points: Vec<Vector3>, closed: bool) -> EntityType {
    let mut p = Polyline3D::from_points(points);
    if closed {
        p.close();
    }
    p.common = old.clone();
    // A vertex is on its polyline's layer.
    p.vertices.iter_mut().for_each(|v| v.layer = old.layer.clone());
    EntityType::Polyline3D(Box::new(p))
}

fn upright(normal: Vector3) -> bool {
    normal.x == 0.0 && normal.y == 0.0 && normal.z != 0.0
}

/// The rows and change of a planar line (2D polyline, arc, circle): kept as
/// it is with a new elevation while one level serves, else a 3D polyline.
fn planar(entity: &EntityType, path: Path, normal: Vector3, target: &Target) -> Result<(Status, Change, Vec<Row>), Why> {
    // Raising moves the plane, whatever way it faces.
    if let Target::Raise(by) = target {
        let rows = (0..path.xy.len()).map(|k| path.vertex(k)).map(|p| Row { at: Some([p[0], p[1]]), level: Some(p[2]), other: Some(p[2] + by), crossing: false }).collect();
        return Ok((Status::Changed, Change::Move(*by), rows));
    }
    let found = levels(&path, target).map_err(|_| Why::Unsupported)?;
    let arc_alone = matches!(entity, EntityType::Arc(_) | EntityType::Circle(_));
    if arc_alone && !upright(normal) && matches!(target, Target::Level(_)) {
        return Err(Why::Tilted);
    }
    if found.status == Status::Off {
        return Ok((Status::Off, Change::None, found.rows));
    }
    let change = if upright(normal) && found.flat() {
        // The object's own coordinates run the other way for a normal
        // pointing down.
        let elevation = found.vertex[0] * normal.z.signum();
        let mut new = entity.clone();
        match &mut new {
            EntityType::LwPolyline(p) => p.elevation = elevation,
            EntityType::Polyline2D(p) => {
                p.elevation = elevation;
                p.vertices.iter_mut().for_each(|v| v.location.z = elevation);
            }
            EntityType::Arc(a) => a.center.z = elevation,
            EntityType::Circle(c) => c.center.z = elevation,
            _ => return Err(Why::Unsupported),
        }
        match new == *entity {
            true => Change::None,
            false => Change::Replace(Box::new(new)),
        }
    } else {
        Change::Replace(Box::new(polyline3d(entity.common(), found.points(&path, true), path.closed)))
    };
    Ok((found.status, change, found.rows))
}

fn line_path(points: &[[f64; 3]], closed: bool) -> Path {
    Path { xy: points.iter().map(|p| [p[0], p[1]]).collect(), z: points.iter().map(|p| p[2]).collect(), bulge: vec![0.0; points.len()], closed, plane: None }
}

/// The path of a 2D polyline, arc or circle, in its own plane.
fn planar_path(entity: &EntityType) -> Option<(Path, Vector3)> {
    let (xy, bulge, closed, normal, elevation): (Vec<[f64; 2]>, Vec<f64>, bool, Vector3, f64) = match entity {
        EntityType::LwPolyline(p) => (p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect(), p.vertices.iter().map(|v| v.bulge).collect(), p.is_closed, p.normal, p.elevation),
        EntityType::Polyline2D(p) => (p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect(), p.vertices.iter().map(|v| v.bulge).collect(), p.is_closed(), p.normal, p.elevation),
        EntityType::Arc(a) => {
            let sweep = match (a.end_angle - a.start_angle).rem_euclid(TAU) {
                0.0 => TAU,
                s => s,
            };
            let at = |angle: f64| [a.center.x + a.radius * angle.cos(), a.center.y + a.radius * angle.sin()];
            (vec![at(a.start_angle), at(a.start_angle + sweep)], vec![(sweep / 4.0).tan(), 0.0], false, a.normal, a.center.z)
        }
        EntityType::Circle(c) => (vec![[c.center.x + c.radius, c.center.y], [c.center.x - c.radius, c.center.y]], vec![1.0, 1.0], true, c.normal, c.center.z),
        _ => return None,
    };
    if xy.len() < 2 {
        return None;
    }
    let z = vec![0.0; xy.len()];
    Some((Path { xy, z, bulge, closed, plane: Some(ocs_plane(normal, elevation)) }, normal))
}

/// An object at one point: it moves up or down, to the level the target
/// gives at `at`.
fn single(at: [f64; 3], target: &Target) -> (Status, Change, Vec<Row>) {
    let new = target.of(at[0], at[1], at[2]);
    let row = Row { at: Some([at[0], at[1]]), level: Some(at[2]), other: new, crossing: false };
    match new {
        None => (Status::Off, Change::None, vec![row]),
        Some(z) if z == at[2] => (Status::Changed, Change::None, vec![row]),
        Some(z) => (Status::Changed, Change::Move(z - at[2]), vec![row]),
    }
}

fn world(p: Vector3, normal: Vector3) -> [f64; 3] {
    let (x, y, z) = crate::entities::transform::ocs_point_to_wcs((p.x, p.y, p.z), (normal.x, normal.y, normal.z));
    [x, y, z]
}

/// A feature line's new points: the old ones at their new levels, and an
/// elevation point wherever it crosses the surface's triangles.
fn feature_line(vertices: &[c3d::FeatureLineVertex], target: &Target) -> Result<(Status, Change, Vec<Row>), Why> {
    let path = Path {
        xy: vertices.iter().map(|v| [v.point.x, v.point.y]).collect(),
        z: vertices.iter().map(|v| v.point.z).collect(),
        bulge: vertices.iter().map(|v| v.bulge).collect(),
        closed: false,
        plane: None,
    };
    let found = levels(&path, target).map_err(|_| Why::Unsupported)?;
    if found.status == Status::Off {
        return Ok((Status::Off, Change::None, found.rows));
    }
    let mut out = Vec::with_capacity(vertices.len() + found.crossings.len());
    for (k, old) in vertices.iter().enumerate() {
        let mut here = *old;
        here.point.z = found.vertex[k];
        let mut inside: Vec<&Insert> = found.crossings.iter().filter(|i| i.k == k).collect();
        if inside.is_empty() {
            out.push(here);
            continue;
        }
        inside.sort_by(|a, b| a.t.total_cmp(&b.t));
        // An arc's parts share its sweep.
        let sweep = path.sweep(k);
        let part = |from: f64, to: f64| ((to - from) * sweep / 4.0).tan();
        here.bulge = part(0.0, inside[0].t);
        out.push(here);
        for (j, i) in inside.iter().enumerate() {
            let next = inside.get(j + 1).map_or(1.0, |n| n.t);
            out.push(c3d::FeatureLineVertex { point: Vector3::new(i.at[0], i.at[1], i.at[2]), bulge: part(i.t, next), elevation_point: true });
        }
    }
    let same = out.len() == vertices.len() && out.iter().zip(vertices).all(|(a, b)| a.point.z == b.point.z);
    Ok((found.status, if same { Change::None } else { Change::Feature(out) }, found.rows))
}

/// One object other than a COGO point or feature line.
fn entity_change(entity: &EntityType, target: &Target) -> Result<(Status, Change, Vec<Row>), Why> {
    use EntityType as E;
    match entity {
        E::Point(p) => Ok(single([p.location.x, p.location.y, p.location.z], target)),
        E::Insert(i) => Ok(single(world(i.insert_point, i.normal), target)),
        E::Text(t) => Ok(single(world(t.insertion_point, t.normal), target)),
        E::AttributeDefinition(a) => Ok(single(world(a.insertion_point, a.normal), target)),
        E::MText(t) => Ok(single([t.insertion_point.x, t.insertion_point.y, t.insertion_point.z], target)),
        E::Line(l) => {
            let ends = [[l.start.x, l.start.y, l.start.z], [l.end.x, l.end.y, l.end.z]];
            let path = line_path(&ends, false);
            if let Target::Raise(by) = target {
                let rows = ends.map(|p| Row { at: Some([p[0], p[1]]), level: Some(p[2]), other: Some(p[2] + by), crossing: false });
                return Ok((Status::Changed, Change::Move(*by), rows.to_vec()));
            }
            let found = levels(&path, target).map_err(|_| Why::Unsupported)?;
            if found.status == Status::Off {
                return Ok((Status::Off, Change::None, found.rows));
            }
            let new = if found.crossings.is_empty() || found.flat() {
                let mut new = l.clone();
                (new.start.z, new.end.z) = (found.vertex[0], found.vertex[1]);
                E::Line(new)
            } else {
                polyline3d(&l.common, found.points(&path, false), false)
            };
            let change = if new == *entity { Change::None } else { Change::Replace(Box::new(new)) };
            Ok((found.status, change, found.rows))
        }
        E::Polyline3D(p) => {
            let points: Vec<[f64; 3]> = p.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect();
            if points.is_empty() {
                return Err(Why::Unsupported);
            }
            if let Target::Raise(by) = target {
                let rows = points.iter().map(|p| Row { at: Some([p[0], p[1]]), level: Some(p[2]), other: Some(p[2] + by), crossing: false }).collect();
                return Ok((Status::Changed, Change::Move(*by), rows));
            }
            if p.flags.spline_fit || p.smooth_type != Default::default() {
                return Err(Why::Smoothed);
            }
            let path = line_path(&points, p.is_closed() && points.len() > 2);
            let found = levels(&path, target).map_err(|_| Why::Unsupported)?;
            if found.status == Status::Off {
                return Ok((Status::Off, Change::None, found.rows));
            }
            let mut new = p.clone();
            let mut vertices = Vec::with_capacity(p.vertices.len() + found.crossings.len());
            for (k, old) in p.vertices.iter().enumerate() {
                let mut v = old.clone();
                v.position.z = found.vertex[k];
                vertices.push(v);
                let mut inside: Vec<&Insert> = found.crossings.iter().filter(|i| i.k == k).collect();
                inside.sort_by(|a, b| a.t.total_cmp(&b.t));
                for i in inside {
                    let mut v = Vertex3DPolyline::new(Vector3::new(i.at[0], i.at[1], i.at[2]));
                    v.layer = old.layer.clone();
                    v.flags = old.flags;
                    vertices.push(v);
                }
            }
            new.vertices = vertices;
            let new = E::Polyline3D(new);
            let change = if new == *entity { Change::None } else { Change::Replace(Box::new(new)) };
            Ok((found.status, change, found.rows))
        }
        E::LwPolyline(_) | E::Polyline2D(_) | E::Arc(_) | E::Circle(_) => {
            if let E::Polyline2D(p) = entity {
                if p.smooth_surface != Default::default() && !matches!(target, Target::Raise(_)) {
                    return Err(Why::Smoothed);
                }
            }
            let (path, normal) = planar_path(entity).ok_or(Why::Unsupported)?;
            planar(entity, path, normal, target)
        }
        E::Spline(s) if matches!(target, Target::Level(_)) => {
            let Target::Level(z) = target else { return Err(Why::Unsupported) };
            let rows = s.control_points.iter().map(|p| Row { at: Some([p.x, p.y]), level: Some(p.z), other: Some(*z), crossing: false }).collect();
            let mut new = s.clone();
            new.control_points.iter_mut().chain(new.fit_points.iter_mut()).for_each(|p| p.z = *z);
            (new.begin_tangent.z, new.end_tangent.z) = (0.0, 0.0);
            new.normal = Vector3::UNIT_Z;
            Ok((Status::Changed, Change::Replace(Box::new(E::Spline(new))), rows))
        }
        E::Ellipse(e) if matches!(target, Target::Level(_)) => {
            if !upright(e.normal) || e.major_axis.z != 0.0 {
                return Err(Why::Tilted);
            }
            Ok(single([e.center.x, e.center.y, e.center.z], target))
        }
        // Raising or lowering works for whatever moves.
        _ => match target {
            Target::Raise(by) => {
                let mut moved = entity.clone();
                crate::entities::dispatch::apply_transform(&mut moved, &crate::entities::transform::EntityTransform::Translate(glam::DVec3::new(0.0, 0.0, *by)));
                let solid = matches!(entity, E::Solid3D(_) | E::Region(_) | E::Body(_) | E::Surface(_));
                if moved == *entity && !solid && *by != 0.0 {
                    return Err(Why::Unsupported);
                }
                Ok((Status::Changed, Change::Move(*by), vec![Row { at: None, level: None, other: None, crossing: false }]))
            }
            _ => Err(Why::Unsupported),
        },
    }
}

fn arch(entity: &EntityType) -> Option<&document::classes::ToolsetEntity> {
    let EntityType::Extended(x) = entity else { return None };
    let ExtendedEntityData::Civil(a) = &x.data else { return None };
    Some(a)
}

fn kind_of(entity: &EntityType) -> &'static str {
    use EntityType as E;
    match entity {
        E::Point(_) => "Point",
        E::Insert(_) => "Block",
        E::Text(_) => "Text",
        E::MText(_) => "Multiline text",
        E::AttributeDefinition(_) => "Attribute",
        E::Line(_) => "Line",
        E::LwPolyline(_) | E::Polyline2D(_) => "Polyline",
        E::Polyline3D(_) => "3D polyline",
        E::Arc(_) => "Arc",
        E::Circle(_) => "Circle",
        E::Ellipse(_) => "Ellipse",
        E::Spline(_) => "Spline",
        E::Solid3D(_) => "3D solid",
        _ => match arch(entity).map(|a| a.dxf_name.as_str()) {
            Some("AECC_COGO_POINT") => "COGO point",
            Some("AECC_FEATURE_LINE") => "Feature line",
            Some("AECC_TIN_SURFACE" | "AECC_GRID_SURFACE") => "Surface",
            _ => "Object",
        },
    }
}

/// What one object's new levels are worked out from.
enum Job {
    /// Known already: left alone.
    Skip(Why),
    Entity(Box<EntityType>),
    Feature(Vec<c3d::FeatureLineVertex>),
    Cogo(Box<c3d::CogoPoint>),
}

/// Everything the work needs, copied out of the drawing, so it can run away
/// from it.
pub struct Prepared {
    way: Way,
    surface: Option<ocs_tin::Tin>,
    jobs: Vec<(Item, Job)>,
}

impl Prepared {
    /// The objects there are to work out.
    pub fn total(&self) -> usize {
        self.jobs.len()
    }

    /// What happens to each object, `done` counting them; nothing once
    /// `stop` is set. An error when the surface cannot be used.
    pub fn run(self, done: &AtomicUsize, stop: &AtomicBool) -> Result<Vec<Item>, String> {
        let ground = self.surface.as_ref().map(Ground::new).transpose()?;
        let target = match self.way {
            Way::Surface { height, vertices, tolerance, .. } => Target::Surface { ground: ground.as_ref().ok_or("no surface")?, height, vertices, tolerance },
            Way::Level(z) => Target::Level(z),
            Way::Raise(d) => Target::Raise(d),
        };
        let mut out = Vec::with_capacity(self.jobs.len());
        for (mut item, job) in self.jobs {
            if stop.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            let found = match job {
                Job::Skip(why) => Err(why),
                Job::Entity(entity) => entity_change(&entity, &target),
                Job::Feature(vertices) => feature_line(&vertices, &target),
                Job::Cogo(point) => cogo(&point, &target),
            };
            (item.status, item.change, item.rows) = found.unwrap_or_else(|why| (Status::Skipped(why), Change::None, Vec::new()));
            out.push(item);
            done.fetch_add(1, Ordering::Relaxed);
        }
        Ok(out)
    }
}

/// Copies out of the drawing what working out `handles` needs; `locked` says
/// which lie on a locked layer. An error when there is no such surface.
pub fn prepare(doc: &document::Document, handles: &[Handle], way: &Way, locked: &dyn Fn(Handle) -> bool) -> Result<Prepared, String> {
    let surface = match way {
        Way::Surface { surface, .. } => Some(surface_named(doc, surface)?.1),
        _ => None,
    };
    let points: HashMap<u32, c3d::CogoPoint> = c3d::cogo_points(doc).into_iter().map(|p| (p.number, p)).collect();
    let mut seen = HashSet::new();
    let mut jobs = Vec::with_capacity(handles.len());
    for &handle in handles {
        let Some(entity) = doc.get_entity(handle) else { continue };
        if !seen.insert(handle) {
            continue;
        }
        let mut name = match entity {
            EntityType::Insert(i) => i.block_name.clone(),
            _ => String::new(),
        };
        let job = if locked(handle) {
            Job::Skip(Why::Locked)
        } else if let Some(a) = arch(entity) {
            match a.dxf_name.as_str() {
                "AECC_COGO_POINT" => match a.cogo_point_number().and_then(|n| points.get(&n)) {
                    Some(p) => {
                        name = p.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| p.number.to_string());
                        Job::Cogo(Box::new(p.clone()))
                    }
                    None => Job::Skip(Why::Unsupported),
                },
                "AECC_FEATURE_LINE" => {
                    name = a.feature_line_name().map(|n| n.0).unwrap_or_default();
                    c3d::feature_line_vertices(doc, handle).map_or(Job::Skip(Why::Unsupported), Job::Feature)
                }
                "AECC_TIN_SURFACE" | "AECC_GRID_SURFACE" => Job::Skip(Why::Surface),
                _ => Job::Skip(Why::Unsupported),
            }
        } else {
            Job::Entity(Box::new(entity.clone()))
        };
        let item = Item { handle, kind: kind_of(entity), name, layer: entity.common().layer.clone(), status: Status::Off, change: Change::None, rows: Vec::new() };
        jobs.push((item, job));
    }
    Ok(Prepared { way: way.clone(), surface, jobs })
}

/// What happens to each of the objects `handles`, in one go.
pub fn plan(doc: &document::Document, handles: &[Handle], way: &Way, locked: &dyn Fn(Handle) -> bool) -> Result<Vec<Item>, String> {
    prepare(doc, handles, way, locked)?.run(&AtomicUsize::new(0), &AtomicBool::new(false))
}

fn cogo(p: &c3d::CogoPoint, target: &Target) -> Result<(Status, Change, Vec<Row>), Why> {
    let at = [p.position.x, p.position.y];
    let level = (p.position.z != c3d::NO_ELEVATION).then_some(p.position.z);
    if level.is_none() && matches!(target, Target::Raise(_)) {
        return Err(Why::NoLevel);
    }
    let new = target.of(at[0], at[1], level.unwrap_or(0.0));
    let row = Row { at: Some(at), level, other: new, crossing: false };
    Ok(match new {
        None => (Status::Off, Change::None, vec![row]),
        Some(z) if Some(z) == level => (Status::Changed, Change::None, vec![row]),
        Some(z) => {
            let mut p = p.clone();
            p.position.z = z;
            (Status::Changed, Change::Cogo(Box::new(p)), vec![row])
        }
    })
}

/// How many of `handles` build the surface named `surface`: its breaklines,
/// contours and drawing objects, or a point of one of its point groups.
pub fn building(doc: &document::Document, surface: &str, handles: &[Handle]) -> usize {
    let Ok((surface, _)) = surface_named(doc, surface) else { return 0 };
    let Some(definitions) = doc.get_entity(surface).and_then(arch).and_then(|a| a.tin_definitions()).map(|(d, _)| d) else { return 0 };
    let sources: HashSet<u64> = definitions.iter().flat_map(|d| d.sources.iter().copied()).collect();
    let numbers: HashSet<u32> = sources
        .iter()
        .filter_map(|h| match doc.objects.get(&Handle::new(*h)) {
            Some(document::objects::ObjectType::Civil(o)) if o.dxf_name == "AECC_POINT_PG" => Some(o.point_group_numbers()),
            _ => None,
        })
        .flatten()
        .collect();
    handles.iter().filter(|h| sources.contains(&h.value()) || doc.get_entity(**h).and_then(arch).and_then(|a| a.cogo_point_number()).is_some_and(|n| numbers.contains(&n))).count()
}

inventory::submit!(crate::command::CommandRegistration { names: &["CHANGEELEVATION"] });

#[cfg(test)]
#[path = "change_elevation_tests.rs"]
mod tests;
