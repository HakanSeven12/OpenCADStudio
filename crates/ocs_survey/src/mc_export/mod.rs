//! Machine-control export: one design (TIN surfaces and named lines) as a
//! LandXML 1.2 file ([`landxml`]) and a matching DXF ([`dxf`]), the two
//! formats machine-control upload pages accept and convert, and the lines
//! as a 12da text archive ([`da12`]) for the controller's design folder.
//!
//! [`prepare`] checks the design first and reports what it changed,
//! instead of handing an importer something it refuses: every name set and
//! unique, no zero-area or broken triangle, no point no triangle uses, no
//! line with fewer than two points, and each surface's edge traced into
//! closed boundaries.
//!
//! Coordinates are `[east, north, level]` in drawing units throughout;
//! LandXML writes them northing first, as its schema says.

pub mod da12;
pub mod dxf;
pub mod landxml;

use std::collections::{BTreeMap, HashMap};

/// A named 3D line: a feature line, a 3D polyline, a breakline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub name: String,
    /// The layer it is drawn on.
    pub layer: String,
    pub points: Vec<[f64; 3]>,
    /// The last point joins back to the first.
    pub closed: bool,
    /// The line carries a string name of its own (from a 12da or a DXF):
    /// it is written as it is, also when other lines have the same name.
    pub own_name: bool,
}

/// A TIN surface: its points and the triangles over them (indices into
/// `points`), with the breaklines it was built from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    pub name: String,
    pub layer: String,
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[usize; 3]>,
    pub breaklines: Vec<Line>,
}

/// The drawing's linear unit, as the files state it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    #[default]
    Metre,
    Foot,
    UsSurveyFoot,
}

/// What one export writes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Design {
    /// The design's name (the LandXML project and linework group).
    pub name: String,
    pub units: Units,
    pub surfaces: Vec<Surface>,
    pub lines: Vec<Line>,
}

/// A surface ready to write: [`Surface`] with its edge traced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checked {
    pub surface: Surface,
    /// Closed loops of the surface's edge (first point repeated last), each
    /// with whether it is a hole inside another loop.
    pub boundaries: Vec<(Vec<[f64; 3]>, bool)>,
}

/// A design ready to write.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared {
    pub name: String,
    pub units: Units,
    pub surfaces: Vec<Checked>,
    pub lines: Vec<Line>,
}

/// What [`prepare`] changed or found, for the command line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    /// `(was, now)`: a name given to an unnamed item, or one made unique.
    pub renamed: Vec<(String, String)>,
    /// Triangles with no plan area (three points in a line, or on one spot).
    pub flat_faces: usize,
    /// Triangles pointing at a point that is not there, or twice at one.
    pub broken_faces: usize,
    /// Points no triangle uses (left out) and repeated points (merged).
    pub unused_points: usize,
    pub merged_points: usize,
    /// Lines left out: fewer than two points apart.
    pub short_lines: Vec<String>,
    /// Points with no number in them (left out of lines; their triangles
    /// are dropped).
    pub bad_points: usize,
    /// Edges of a surface that do not close into a loop.
    pub open_edges: usize,
}

impl Findings {
    /// Nothing to report.
    pub fn is_clean(&self) -> bool {
        *self == Findings::default()
    }
}

fn finite(p: &[f64; 3]) -> bool {
    p.iter().all(|v| v.is_finite())
}

/// Plan area of a triangle, doubled (signed: positive anticlockwise).
fn area2(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

/// Whether a triangle has no plan area to speak of: twice its area under a
/// millionth of its longest side squared (a sliver 0.5 um high on 1 m).
fn flat(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> bool {
    let d = |p: [f64; 3], q: [f64; 3]| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
    let longest = d(a, b).max(d(b, c)).max(d(c, a));
    longest == 0.0 || area2(a, b, c).abs() <= 1e-6 * longest
}

/// Gives every empty name `<kind> <n>` and makes repeats unique with
/// `_2`, `_3` ... (names compared ignoring case, as importers do). A name
/// marked as the item's own stays as it is: strings share names.
fn unique_names<'a>(names: impl Iterator<Item = (&'a mut String, bool)>, kind: &str, findings: &mut Findings) {
    let mut names: Vec<(&mut String, bool)> = names.collect();
    let mut taken: Vec<String> = names.iter().filter(|n| !n.0.trim().is_empty()).map(|n| n.0.trim().to_lowercase()).collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut unnamed = 0;
    for (name, own) in names.iter_mut() {
        if *own && !name.trim().is_empty() {
            continue;
        }
        let was = name.to_string();
        let trimmed = name.trim().to_string();
        let base = if trimmed.is_empty() {
            unnamed += 1;
            let mut n = unnamed;
            while taken.contains(&format!("{kind} {n}").to_lowercase()) {
                n += 1;
            }
            unnamed = n;
            format!("{kind} {n}")
        } else {
            trimmed
        };
        let count = seen.entry(base.to_lowercase()).or_insert(0);
        *count += 1;
        let mut now = base.clone();
        if *count > 1 {
            let mut k = *count;
            while taken.contains(&format!("{base}_{k}").to_lowercase()) {
                k += 1;
            }
            now = format!("{base}_{k}");
        }
        if now != was {
            findings.renamed.push((was, now.clone()));
        }
        taken.push(now.to_lowercase());
        **name = now;
    }
}

/// A line's points without bad numbers or repeats; `None` when fewer than
/// two are left.
fn clean_line(line: &Line, findings: &mut Findings) -> Option<Line> {
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(line.points.len());
    for p in &line.points {
        if !finite(p) {
            findings.bad_points += 1;
            continue;
        }
        if points.last().is_some_and(|q| q[0] == p[0] && q[1] == p[1]) {
            continue;
        }
        points.push(*p);
    }
    let mut closed = line.closed;
    if points.len() > 2 && points.first().map(|p| [p[0], p[1]]) == points.last().map(|p| [p[0], p[1]]) {
        points.pop();
        closed = true;
    }
    if points.len() < 2 {
        findings.short_lines.push(line.name.clone());
        return None;
    }
    let closed = closed && points.len() > 2;
    Some(Line { points, closed, ..line.clone() })
}

/// The surface with repeated points merged, unused points and bad or flat
/// triangles dropped.
fn clean_surface(surface: &Surface, findings: &mut Findings) -> Surface {
    // Merge points at the same spot (bit for bit): the first one stays.
    let mut first: HashMap<[u64; 3], usize> = HashMap::new();
    let mut same: Vec<usize> = Vec::with_capacity(surface.points.len());
    for (i, p) in surface.points.iter().enumerate() {
        let key = p.map(f64::to_bits);
        let at = *first.entry(key).or_insert(i);
        if at != i {
            findings.merged_points += 1;
        }
        same.push(at);
    }
    let mut faces = Vec::with_capacity(surface.faces.len());
    for f in &surface.faces {
        if f.iter().any(|&v| v >= surface.points.len()) {
            findings.broken_faces += 1;
            continue;
        }
        let f = f.map(|v| same[v]);
        if f[0] == f[1] || f[1] == f[2] || f[0] == f[2] {
            findings.broken_faces += 1;
            continue;
        }
        let [a, b, c] = f.map(|v| surface.points[v]);
        if !(finite(&a) && finite(&b) && finite(&c)) {
            findings.bad_points += 1;
            continue;
        }
        if flat(a, b, c) {
            findings.flat_faces += 1;
            continue;
        }
        faces.push(f);
    }
    // Keep the used points, in their order.
    let mut used = vec![false; surface.points.len()];
    for f in &faces {
        for &v in f {
            used[v] = true;
        }
    }
    let mut new_index = vec![usize::MAX; surface.points.len()];
    let mut points = Vec::new();
    for (i, p) in surface.points.iter().enumerate() {
        if used[i] {
            new_index[i] = points.len();
            points.push(*p);
        } else if same[i] == i {
            findings.unused_points += 1;
        }
    }
    let faces = faces.into_iter().map(|f| f.map(|v| new_index[v])).collect();
    let mut breaklines = Vec::new();
    for b in &surface.breaklines {
        if let Some(b) = clean_line(b, findings) {
            breaklines.push(b);
        }
    }
    Surface { points, faces, breaklines, ..surface.clone() }
}

/// The surface's edge as closed loops of point indices (first repeated
/// last), and how many edges would not close.
pub fn edge_loops(faces: &[[usize; 3]]) -> (Vec<Vec<usize>>, usize) {
    let mut uses: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for f in faces {
        for k in 0..3 {
            let (a, b) = (f[k], f[(k + 1) % 3]);
            *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let edges: Vec<(usize, usize)> = uses.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e).collect();
    let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (k, (a, b)) in edges.iter().enumerate() {
        at.entry(*a).or_default().push(k);
        at.entry(*b).or_default().push(k);
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    let mut open = 0;
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (first, mut here) = edges[start];
        let mut chain = vec![first, here];
        while here != first {
            let next = at[&here].iter().copied().find(|&k| !used[k]);
            let Some(k) = next else { break };
            used[k] = true;
            let (a, b) = edges[k];
            here = if a == here { b } else { a };
            chain.push(here);
        }
        if here == first {
            loops.push(chain);
        } else {
            open += chain.len() - 1;
        }
    }
    (loops, open)
}

/// Whether plan point `p` is inside the closed loop.
fn inside(p: [f64; 3], ring: &[[f64; 3]]) -> bool {
    let mut odd = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            odd = !odd;
        }
    }
    odd
}

/// The surface's boundaries: each closed loop of its edge, a hole when it
/// lies inside a larger loop.
fn boundaries(surface: &Surface, findings: &mut Findings) -> Vec<(Vec<[f64; 3]>, bool)> {
    let (loops, open) = edge_loops(&surface.faces);
    findings.open_edges += open;
    let rings: Vec<Vec<[f64; 3]>> = loops.into_iter().map(|l| l.into_iter().map(|v| surface.points[v]).collect()).collect();
    let area = |r: &[[f64; 3]]| r.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0;
    let mut out: Vec<(Vec<[f64; 3]>, bool)> = Vec::new();
    for (k, ring) in rings.iter().enumerate() {
        // A hole: a point of it (off the other loop) is inside a larger loop.
        let hole = rings.iter().enumerate().any(|(j, other)| {
            j != k && area(other) > area(ring) && ring.iter().find(|p| !other.contains(p)).is_some_and(|p| inside(*p, other))
        });
        out.push((ring.clone(), hole));
    }
    // Outer loops first, largest first.
    out.sort_by(|a, b| a.1.cmp(&b.1).then(area(&b.0).total_cmp(&area(&a.0))));
    out
}

/// Checks and tidies a design for writing; see the module header.
pub fn prepare(design: &Design) -> (Prepared, Findings) {
    let mut findings = Findings::default();
    let mut surfaces: Vec<Surface> = design.surfaces.iter().map(|s| clean_surface(s, &mut findings)).collect();
    unique_names(surfaces.iter_mut().map(|s| (&mut s.name, false)), "Surface", &mut findings);
    for s in &mut surfaces {
        unique_names(s.breaklines.iter_mut().map(|b| (&mut b.name, b.own_name)), "Breakline", &mut findings);
    }
    let mut lines: Vec<Line> = design.lines.iter().filter_map(|l| clean_line(l, &mut findings)).collect();
    unique_names(lines.iter_mut().map(|l| (&mut l.name, l.own_name)), "Line", &mut findings);
    let surfaces = surfaces
        .into_iter()
        .map(|surface| {
            let boundaries = boundaries(&surface, &mut findings);
            Checked { surface, boundaries }
        })
        .collect();
    (Prepared { name: design.name.clone(), units: design.units, surfaces, lines }, findings)
}

/// A line vertex with the bulge of the arc to the next vertex (0 for a
/// straight; positive turning left), as feature lines hold them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub point: [f64; 3],
    pub bulge: f64,
}

/// The line's points with each arc split into chords no farther than
/// `mid_ordinate` from it; the level runs evenly along each arc. Machine
/// importers take 3D lines as straight runs between points.
pub fn chords(vertices: &[Vertex], mid_ordinate: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(vertices.len());
    for (k, v) in vertices.iter().enumerate() {
        out.push(v.point);
        let Some(next) = vertices.get(k + 1) else { break };
        let (p, q) = (v.point, next.point);
        let chord = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
        if v.bulge.abs() < 1e-12 || chord == 0.0 || !v.bulge.is_finite() {
            continue;
        }
        let theta = 4.0 * v.bulge.atan();
        let radius = chord / (2.0 * (theta / 2.0).sin().abs());
        let step = if mid_ordinate > 0.0 && mid_ordinate < radius { 2.0 * (1.0 - mid_ordinate / radius).acos() } else { theta.abs() };
        let n = ((theta.abs() / step).ceil() as usize).clamp(1, 10_000);
        let (dx, dy) = ((q[0] - p[0]) / chord, (q[1] - p[1]) / chord);
        let along = chord / 2.0 / (theta / 2.0).tan();
        let centre = [(p[0] + q[0]) / 2.0 - dy * along, (p[1] + q[1]) / 2.0 + dx * along];
        let start = (p[1] - centre[1]).atan2(p[0] - centre[0]);
        for j in 1..n {
            let t = j as f64 / n as f64;
            let a = start + theta * t;
            out.push([centre[0] + radius * a.cos(), centre[1] + radius * a.sin(), p[2] + (q[2] - p[2]) * t]);
        }
    }
    out
}

/// `value` to `decimals` places without a `-0`.
pub(crate) fn fixed(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') {
        s.trim_start_matches('-').to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests;
