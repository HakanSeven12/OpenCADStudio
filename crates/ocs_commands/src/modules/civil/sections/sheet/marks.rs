//! What crosses a section besides its surfaces, in the section's own frame
//! (offset across, negative to the left, and level): the strings (named
//! lines) with the level they have where they cross, the pipes and services
//! cut by the section's upright plane, and the outlines of bodies kept to
//! the section's width.
//!
//! A pipe is a cylinder about its centre line: the plane cuts it in an
//! ellipse, a circle when the pipe crosses square and level, wider when it
//! crosses skew or steep. It is drawn true here; the sheet's vertical
//! exaggeration then stretches it as it stretches everything.

use glam::DVec3;

use super::table::level_at;
use crate::modules::civil::quick_profile::{crossings_of, Linework};
use crate::modules::civil::sections::section::Section;

/// Points round a pipe's cut.
const ROUND: usize = 48;

/// A line the sections may cross, as the drawing gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct StringLine {
    /// The surface it belongs to: its definition holds it, or it is on a
    /// layer picked for it.
    pub surface: String,
    pub name: String,
    pub description: Option<String>,
    /// Its points in plan and level.
    pub points: Vec<[f64; 3]>,
    /// A line drawn flat at level 0: where it crosses has no level.
    pub flat: bool,
}

/// Where a string crosses a section.
#[derive(Clone, Debug, PartialEq)]
pub struct StringCrossing {
    pub offset: f64,
    /// The string's own level there; none for a flat line.
    pub level: Option<f64>,
    pub name: String,
    pub description: Option<String>,
    pub surface: String,
}

/// The plan line of `section` as a path, and the offset of its start.
fn path(section: &Section) -> [[f64; 2]; 2] {
    section.ends
}

/// Where `strings` cross `section`, left to right.
pub fn strings_across(section: &Section, strings: &[StringLine]) -> Vec<StringCrossing> {
    let path = path(section);
    let mut out = Vec::new();
    for s in strings {
        let l = Linework { handle: document::Handle::new(0), label: String::new(), points: s.points.clone(), flat: s.flat };
        let mut here: Vec<StringCrossing> = crossings_of(&path, &l)
            .into_iter()
            .map(|c| StringCrossing { offset: c.chainage - section.left, level: c.elevation, name: s.name.clone(), description: s.description.clone(), surface: s.surface.clone() })
            .collect();
        // Through a vertex the line crosses once, though both segments
        // meeting there find it.
        here.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        here.dedup_by(|a, b| (a.offset - b.offset).abs() < 1e-6);
        out.extend(here);
    }
    out.sort_by(|a, b| a.offset.total_cmp(&b.offset).then_with(|| a.name.cmp(&b.name)));
    out
}

/// How far the string's level at a crossing is from its surface there;
/// none when either has no level.
pub fn off_surface(section: &Section, c: &StringCrossing) -> Option<f64> {
    let surface = section.lines.iter().find(|l| l.name.eq_ignore_ascii_case(&c.surface))?;
    Some(c.level? - level_at(surface, c.offset)?)
}

/// Which level of a pipe its text gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// The inside bottom.
    Invert,
    Centre,
    Top,
}

/// A straight pipe: its centre line from `a` to `b`.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe {
    pub name: String,
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// Inside and outside diameters, where they are known.
    pub inner: Option<f64>,
    pub outer: Option<f64>,
    /// The level its text gives.
    pub said: Said,
}

/// A pipe where the section's plane cuts it.
#[derive(Clone, Debug, PartialEq)]
pub struct PipeCut {
    pub name: String,
    /// Its centre line's offset and level.
    pub offset: f64,
    pub level: f64,
    /// The outside and the inside cut, each a closed ring of (offset,
    /// level); empty for a pipe whose size is not known.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// The level its text gives, and which one it is.
    pub said: (Said, f64),
}

impl PipeCut {
    /// Its size is not known: it is marked as a point.
    pub fn size_unknown(&self) -> bool {
        self.rings.is_empty()
    }
}

/// Where `section`'s upright plane cuts `pipe`; none when the pipe does not
/// cross the section line within its width, or runs along it.
pub fn pipe_across(section: &Section, pipe: &Pipe) -> Option<PipeCut> {
    let [l, r] = path(section);
    let (a, b) = (DVec3::from(pipe.a), DVec3::from(pipe.b));
    let along = [r[0] - l[0], r[1] - l[1]];
    let width = along[0].hypot(along[1]);
    let e = [b.x - a.x, b.y - a.y];
    let den = along[0] * e[1] - along[1] * e[0];
    if width == 0.0 || den.abs() < 1e-12 * width * e[0].hypot(e[1]).max(1e-12) {
        return None;
    }
    let f = [a.x - l[0], a.y - l[1]];
    let u = (f[0] * e[1] - f[1] * e[0]) / den;
    let t = (f[0] * along[1] - f[1] * along[0]) / den;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    let centre = a + (b - a) * t;
    let offset = u * width - section.left;
    let across = DVec3::new(along[0] / width, along[1] / width, 0.0);
    let normal = DVec3::new(-across.y, across.x, 0.0);
    let d = (b - a).normalize_or_zero();
    let dn = normal.dot(d);
    if dn.abs() < 1e-9 {
        return None;
    }
    // Two directions square to the pipe: across it level, and the other.
    let level_side = d.cross(DVec3::Z);
    let e1 = if level_side.length() > 1e-9 { level_side.normalize() } else { DVec3::X };
    let e2 = d.cross(e1);
    let ring = |radius: f64| -> Vec<[f64; 2]> {
        (0..ROUND)
            .map(|k| {
                let phi = std::f64::consts::TAU * k as f64 / ROUND as f64;
                let p = centre + (e1 * phi.cos() + e2 * phi.sin()) * radius;
                // Along the pipe onto the plane.
                let q = p - d * (normal.dot(p - centre) / dn);
                [offset + across.dot(q - centre), q.z]
            })
            .collect()
    };
    let rings: Vec<Vec<[f64; 2]>> = [pipe.outer, pipe.inner].into_iter().flatten().filter(|v| *v > 0.0).map(|v| ring(v / 2.0)).collect();
    let half = |v: Option<f64>| v.filter(|v| *v > 0.0).map(|v| v / 2.0);
    let level = match pipe.said {
        Said::Centre => centre.z,
        Said::Invert => centre.z - half(pipe.inner).or(half(pipe.outer)).unwrap_or(0.0),
        Said::Top => centre.z + half(pipe.outer).or(half(pipe.inner)).unwrap_or(0.0),
    };
    Some(PipeCut { name: pipe.name.clone(), offset, level: centre.z, rings, said: (pipe.said, level) })
}

/// The part of a ring (closed) or a line (open) between offsets `low` and
/// `high`: a closed ring is cut back to that band, an open line is split
/// where it leaves it.
pub fn clip(points: &[[f64; 2]], closed: bool, low: f64, high: f64) -> Vec<Vec<[f64; 2]>> {
    let cross = |p: [f64; 2], q: [f64; 2], x: f64| [x, p[1] + (q[1] - p[1]) * (x - p[0]) / (q[0] - p[0])];
    if closed {
        let mut ring = points.to_vec();
        for (edge, keep) in [(low, true), (high, false)] {
            let inside = |p: [f64; 2]| if keep { p[0] >= edge } else { p[0] <= edge };
            let mut out = Vec::with_capacity(ring.len() + 2);
            for k in 0..ring.len() {
                let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
                match (inside(p), inside(q)) {
                    (true, true) => out.push(q),
                    (true, false) => out.push(cross(p, q, edge)),
                    (false, true) => {
                        out.push(cross(p, q, edge));
                        out.push(q);
                    }
                    (false, false) => {}
                }
            }
            ring = out;
            if ring.is_empty() {
                return Vec::new();
            }
        }
        return if ring.len() >= 3 { vec![ring] } else { Vec::new() };
    }
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut run: Vec<[f64; 2]> = Vec::new();
    for w in points.windows(2) {
        let (p, q) = (w[0], w[1]);
        let dx = q[0] - p[0];
        let (t0, t1) = if dx.abs() < 1e-15 {
            if p[0] >= low && p[0] <= high { (0.0, 1.0) } else { (1.0, 0.0) }
        } else {
            let (ta, tb) = ((low - p[0]) / dx, (high - p[0]) / dx);
            (ta.min(tb).max(0.0), ta.max(tb).min(1.0))
        };
        if t0 > t1 {
            if run.len() >= 2 {
                out.push(std::mem::take(&mut run));
            }
            run.clear();
            continue;
        }
        let at = |t: f64| [p[0] + dx * t, p[1] + (q[1] - p[1]) * t];
        let (a, b) = (at(t0), at(t1));
        if run.last().is_none_or(|l| (l[0] - a[0]).abs() > 1e-12 || (l[1] - a[1]).abs() > 1e-12) {
            if run.len() >= 2 {
                out.push(std::mem::take(&mut run));
            }
            run = vec![a];
        }
        run.push(b);
    }
    if run.len() >= 2 {
        out.push(run);
    }
    out
}
