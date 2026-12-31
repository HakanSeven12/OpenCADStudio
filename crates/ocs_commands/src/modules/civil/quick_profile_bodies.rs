//! IFC objects and 3D bodies along a QUICKPROFILE line: where the upright
//! plane over each straight part of the line cuts them, as outlines at
//! chainage and level.
//!
//! Three kinds of body are cut:
//! - the objects of the attached IFC files, read again from their files (the
//!   drawing keeps only their plan lines) and cut by open-bim-drawing's
//!   upright section, in the file's own frame;
//! - the 3D solids of the drawing, cut exactly ([`ocs_solid::model::plane_section`]);
//! - the bodies of architectural objects (walls, doors, windows), cut
//!   through their faces.
//!
//! A body is looked at only when its box reaches the part. The pieces of a
//! body's cut are joined end to end into outlines; a hole is an outline of
//! its own. Where the pieces do not close, they are drawn as they are: no
//! edge is ever added. At a bend the two parts' pieces meet on the bend, so
//! a body across it still closes.

use glam::{DMat4, DVec2, DVec3};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

/// One outline: points at (chainage, level), closed when it comes round to
/// its first point (not repeated).
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
}

/// What one body leaves in the section.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyOutline {
    /// Its name, else its type.
    pub label: String,
    pub rings: Vec<Ring>,
}

/// What the cut found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BodyCut {
    pub bodies: Vec<BodyOutline>,
    /// IFC files and bodies of the drawing looked at.
    pub sources: usize,
    /// IFC files that could not be read, by name, with why.
    pub unread: Vec<String>,
    /// The lowest and highest level cut, for the chart's height.
    pub z: Option<(f64, f64)>,
}

/// An attached IFC file, as the drawing places it.
#[derive(Debug, Clone)]
pub struct IfcSource {
    /// The reference's name, said when its file cannot be read.
    pub name: String,
    /// The file, when it was found.
    pub path: Option<PathBuf>,
    /// From the reference's block (the file's coordinates in millimetres)
    /// to the drawing.
    pub to_drawing: DMat4,
}

/// A body of the drawing.
#[derive(Debug, Clone)]
pub enum Shape {
    Solid(ocs_solid::model::Brep),
    /// Flat faces as triangles, in drawing coordinates.
    Faces(Vec<[DVec3; 3]>),
}

#[derive(Debug, Clone)]
pub struct BodySource {
    /// Its type in words: "3D solid", "Wall" ...
    pub label: String,
    pub shape: Shape,
    /// Its box in drawing coordinates.
    pub low: DVec3,
    pub high: DVec3,
}

/// One straight part of the line in the drawing.
#[derive(Clone, Copy)]
struct Part {
    a: DVec2,
    /// Its direction, of length 1.
    u: DVec2,
    length: f64,
    /// The chainage at `a`.
    station: f64,
}

impl Part {
    fn chainage(&self, p: DVec3) -> f64 {
        self.station + (DVec2::new(p.x, p.y) - self.a).dot(self.u)
    }

    /// Whether the box `low`–`high` reaches the part (seen from above).
    fn reaches(&self, low: DVec2, high: DVec2, pad: f64) -> bool {
        let (low, high) = (low - DVec2::splat(pad), high + DVec2::splat(pad));
        let d = self.u * self.length;
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for k in 0..2 {
            let (p, lo, hi) = (self.a[k], low[k], high[k]);
            if d[k].abs() < 1e-15 {
                if p < lo || p > hi {
                    return false;
                }
                continue;
            }
            let (mut s, mut e) = ((lo - p) / d[k], (hi - p) / d[k]);
            if s > e {
                std::mem::swap(&mut s, &mut e);
            }
            t0 = t0.max(s);
            t1 = t1.min(e);
            if t0 > t1 {
                return false;
            }
        }
        true
    }
}

fn parts(path: &[[f64; 2]]) -> Vec<Part> {
    let mut out = Vec::new();
    let mut station = 0.0;
    for w in path.windows(2) {
        let (a, b) = (DVec2::from(w[0]), DVec2::from(w[1]));
        let length = a.distance(b);
        if length > 0.0 {
            out.push(Part { a, u: (b - a) / length, length, station });
        }
        station += length;
    }
    out
}

/// A piece of a cut at (chainage, level), kept to its part's chainages.
type Piece = [[f64; 2]; 2];

/// `p`–`q` (chainage, level) cut to the chainages `lo`..`hi`, if any is left.
fn clip(p: [f64; 2], q: [f64; 2], lo: f64, hi: f64) -> Option<Piece> {
    let (mut p, mut q) = (p, q);
    if p[0] > q[0] {
        std::mem::swap(&mut p, &mut q);
    }
    if q[0] < lo || p[0] > hi {
        return None;
    }
    let at = |c: f64| {
        let t = if q[0] == p[0] { 0.0 } else { (c - p[0]) / (q[0] - p[0]) };
        [c, p[1] + (q[1] - p[1]) * t]
    };
    let a = if p[0] < lo { at(lo) } else { p };
    let b = if q[0] > hi { at(hi) } else { q };
    (a != b).then_some([a, b])
}

/// Joins `pieces` end to end where their ends are within `tol`: closed
/// outlines, and runs that do not close as they are.
pub fn chain(pieces: &[Piece], tol: f64) -> Vec<Ring> {
    // Ends within `tol` are one point: the first one met stands for them.
    let cell = |p: [f64; 2]| ((p[0] / tol).floor() as i64, (p[1] / tol).floor() as i64);
    let mut grid: FxHashMap<(i64, i64), Vec<usize>> = FxHashMap::default();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut id = |p: [f64; 2], points: &mut Vec<[f64; 2]>| -> usize {
        let (cx, cy) = cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(ids) = grid.get(&(cx + dx, cy + dy)) {
                    if let Some(&k) = ids.iter().find(|&&k| (points[k][0] - p[0]).hypot(points[k][1] - p[1]) <= tol) {
                        return k;
                    }
                }
            }
        }
        points.push(p);
        grid.entry((cx, cy)).or_default().push(points.len() - 1);
        points.len() - 1
    };
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut seen: FxHashSet<(usize, usize)> = FxHashSet::default();
    for [p, q] in pieces {
        let (a, b) = (id(*p, &mut points), id(*q, &mut points));
        if a != b && seen.insert((a.min(b), a.max(b))) {
            edges.push((a, b));
        }
    }
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (k, &(a, b)) in edges.iter().enumerate() {
        at[a].push(k);
        at[b].push(k);
    }
    let mut used = vec![false; edges.len()];
    let mut rings = Vec::new();
    // Runs first from their loose ends, then what is left goes round.
    let starts: Vec<usize> = (0..points.len()).filter(|&v| at[v].len() % 2 == 1).chain(0..points.len()).collect();
    for start in starts {
        while let Some(&first) = at[start].iter().find(|&&k| !used[k]) {
            let mut ring = vec![start];
            let mut v = start;
            let mut next = Some(first);
            while let Some(k) = next {
                used[k] = true;
                v = if edges[k].0 == v { edges[k].1 } else { edges[k].0 };
                if v == start {
                    break;
                }
                ring.push(v);
                next = at[v].iter().copied().find(|&k| !used[k]);
            }
            let closed = v == start && ring.len() > 2;
            rings.push(Ring { points: ring.iter().map(|&k| points[k]).collect(), closed });
        }
    }
    rings
}

/// Where the upright plane over `part` cuts the triangles `faces`.
fn cut_faces(faces: &[[DVec3; 3]], part: &Part) -> Vec<Piece> {
    let n = DVec2::new(-part.u.y, part.u.x);
    let side = |p: DVec3| (DVec2::new(p.x, p.y) - part.a).dot(n);
    let mut out = Vec::new();
    for tri in faces {
        let d = tri.map(side);
        let mut hits: Vec<DVec3> = Vec::new();
        for k in 0..3 {
            let (i, j) = (k, (k + 1) % 3);
            if d[i] == 0.0 {
                hits.push(tri[i]);
            } else if (d[i] < 0.0) != (d[j] < 0.0) && d[j] != 0.0 {
                hits.push(tri[i] + (tri[j] - tri[i]) * (d[i] / (d[i] - d[j])));
            }
        }
        // A face lying in the plane is edged by its neighbours' cuts.
        if hits.len() == 2 {
            let at = |p: DVec3| [part.chainage(p), p.z];
            if let Some(piece) = clip(at(hits[0]), at(hits[1]), part.station, part.station + part.length) {
                out.push(piece);
            }
        }
    }
    out
}

/// Where the upright plane over `part` cuts `brep`, exactly; curves are
/// followed in short steps.
fn cut_solid(brep: &ocs_solid::model::Brep, part: &Part) -> Vec<Piece> {
    let normal = [-part.u.y, part.u.x, 0.0];
    let Ok(curves) = ocs_solid::model::plane_section(brep, [part.a.x, part.a.y, 0.0], normal) else { return Vec::new() };
    let mut out = Vec::new();
    for (curve, span) in curves {
        let steps = match curve {
            ocs_solid::model::r::Curve::Line { .. } => 1,
            // A circle in steps of at most 6 degrees.
            ocs_solid::model::r::Curve::Circle { .. } => ((span[1] - span[0]).abs() / 6f64.to_radians()).ceil().max(2.0) as usize,
            _ => 48,
        };
        let Some(points) = ocs_solid::geometry::points_on(&curve, span, steps) else { continue };
        for w in points.windows(2) {
            let at = |p: [f64; 3]| [part.chainage(DVec3::from(p)), p[2]];
            if let Some(piece) = clip(at(w[0]), at(w[1]), part.station, part.station + part.length) {
                out.push(piece);
            }
        }
    }
    out
}

/// A file read once, kept while a pallet needs it.
struct Loaded {
    model: ocs_io::ifc_plan::PlanModel,
    /// Each object's name, else its type, by STEP id.
    labels: HashMap<u32, String>,
}

type Stamp = (u64, Option<SystemTime>);

/// The files read, by their paths, with what they were when read.
type Models = Option<HashMap<PathBuf, (Stamp, Arc<Loaded>)>>;

static MODELS: Mutex<Models> = Mutex::new(None);

fn models() -> MutexGuard<'static, Models> {
    MODELS.lock().unwrap_or_else(|e| e.into_inner())
}

fn stamp(path: &Path) -> Option<Stamp> {
    // The path comes from a reference of the drawing.
    if !crate::servers::allowed(&path.to_string_lossy()) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The model of the IFC file at `path`, read once while it is unchanged.
fn loaded(path: &Path) -> Result<Arc<Loaded>, String> {
    let now = stamp(path).ok_or_else(|| "missing".to_string())?;
    if let Some((was, model)) = models().as_ref().and_then(|m| m.get(path)) {
        if *was == now {
            return Ok(model.clone());
        }
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let model = ocs_io::ifc_plan::load_model_for_source(&bytes, &label)?;
    let mut labels: HashMap<u32, String> = model.object_boxes().map(|(id, kind, _)| (id, type_words(kind))).collect();
    // Names where the file gives them; the types stand where it does not.
    if let Ok(index) = ocs_io::ifc_plan::semantics::read(&bytes, &label, &Default::default()) {
        if let Ok(elements) = index.elements(ocs_io::ifc_plan::semantics::StoreyScope::All) {
            for e in elements {
                if let Some(name) = e.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    labels.insert(e.identity.key.step_id(), name.to_string());
                }
            }
        }
    }
    let loaded = Arc::new(Loaded { model, labels });
    models().get_or_insert_with(HashMap::new).insert(path.to_path_buf(), (now, loaded.clone()));
    Ok(loaded)
}

/// Lets the files go: no pallet needs them.
pub fn release() {
    *models() = None;
}

/// How many files are kept.
pub fn kept() -> usize {
    models().as_ref().map_or(0, HashMap::len)
}

/// `IfcFlowSegment` as "Flow segment".
fn type_words(kind: &str) -> String {
    let bare = kind.strip_prefix("Ifc").or_else(|| kind.strip_prefix("IFC")).unwrap_or(kind);
    let mut out = String::new();
    for (i, c) in bare.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Where the parts cut the IFC file `source`, by object.
fn cut_ifc(source: &IfcSource, parts: &[Part], stop: &AtomicBool, bodies: &mut Vec<(String, Vec<Piece>)>) -> Result<(), String> {
    let Some(path) = &source.path else { return Err("missing".into()) };
    let file = loaded(path)?;
    let model = &file.model;
    let anchor = DVec3::from(model.anchor());
    // The block holds the file's coordinates in millimetres; the model's
    // own frame is in metres, less its anchor.
    let to_drawing = source.to_drawing * DMat4::from_scale(DVec3::splat(1000.0)) * DMat4::from_translation(anchor);
    let to_model = to_drawing.inverse();
    if !to_model.is_finite() {
        return Err("its placement cannot be undone".into());
    }
    // Upright in the drawing must be upright in the file.
    let up = to_model.transform_vector3(DVec3::Z);
    if up.x.abs() > 1e-9 * up.length() || up.y.abs() > 1e-9 * up.length() {
        return Err("it is tilted".into());
    }
    let boxes: Vec<(u32, [[f64; 3]; 2])> = model.object_boxes().map(|(id, _, b)| (id, b)).collect();
    let mut by_object: HashMap<u32, Vec<Piece>> = HashMap::new();
    for part in parts {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let a = to_model.transform_point3(DVec3::new(part.a.x, part.a.y, 0.0));
        let b = to_model.transform_point3(DVec3::new(part.a.x + part.u.x * part.length, part.a.y + part.u.y * part.length, 0.0));
        let (la, lb) = (DVec2::new(a.x, a.y), DVec2::new(b.x, b.y));
        let local = Part { a: la, u: (lb - la).normalize_or_zero(), length: la.distance(lb), station: 0.0 };
        if local.length <= 0.0 || !boxes.iter().any(|(_, bx)| local.reaches(DVec2::new(bx[0][0], bx[0][1]), DVec2::new(bx[1][0], bx[1][1]), 1e-6)) {
            continue;
        }
        for (ends, sources) in model.upright_cut([la.x, la.y], [local.u.x, local.u.y])? {
            // Back through the placement: along the local part, at its height.
            let at = |[along, height]: [f64; 2]| {
                let p = la + local.u * along;
                let d = to_drawing.transform_point3(DVec3::new(p.x, p.y, height - anchor.z));
                [part.chainage(d), d.z]
            };
            let (p, q) = (at(ends[0]), at(ends[1]));
            let Some(piece) = clip(p, q, part.station, part.station + part.length) else { continue };
            for id in sources {
                by_object.entry(id).or_default().push(piece);
            }
        }
    }
    let mut ids: Vec<u32> = by_object.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let label = file.labels.get(&id).cloned().unwrap_or_else(|| format!("#{id}"));
        bodies.push((label, by_object.remove(&id).unwrap_or_default()));
    }
    Ok(())
}

/// Cuts the IFC files and bodies along `path`. `tol` is how close two ends
/// must be to be joined, in drawing units. `None` when stopped.
pub fn cut(ifcs: &[IfcSource], solids: &[BodySource], path: &[[f64; 2]], tol: f64, stop: &AtomicBool) -> Option<BodyCut> {
    let parts = parts(path);
    let mut found = BodyCut { sources: ifcs.len() + solids.len(), ..BodyCut::default() };
    let mut pieces: Vec<(String, Vec<Piece>)> = Vec::new();
    for source in ifcs {
        if let Err(why) = cut_ifc(source, &parts, stop, &mut pieces) {
            found.unread.push(format!("{} ({why})", source.name));
        }
        if stop.load(Ordering::Relaxed) {
            return None;
        }
    }
    for body in solids {
        let mut cut = Vec::new();
        for part in parts.iter().filter(|p| p.reaches(DVec2::new(body.low.x, body.low.y), DVec2::new(body.high.x, body.high.y), tol)) {
            cut.extend(match &body.shape {
                Shape::Solid(brep) => cut_solid(brep, part),
                Shape::Faces(faces) => cut_faces(faces, part),
            });
        }
        if !cut.is_empty() {
            pieces.push((body.label.clone(), cut));
        }
        if stop.load(Ordering::Relaxed) {
            return None;
        }
    }
    for (label, cut) in pieces {
        let rings = chain(&cut, tol);
        for p in rings.iter().flat_map(|r| &r.points) {
            let (lo, hi) = found.z.unwrap_or((p[1], p[1]));
            found.z = Some((lo.min(p[1]), hi.max(p[1])));
        }
        found.bodies.push(BodyOutline { label, rings });
    }
    Some(found)
}

#[cfg(test)]
#[path = "quick_profile_bodies_tests.rs"]
mod tests;
