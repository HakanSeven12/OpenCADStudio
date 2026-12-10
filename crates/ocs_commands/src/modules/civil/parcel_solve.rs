//! Where the parcel layout tools' attached lot lines go (Slide Line,
//! Swing Line and Free Form): the cut through a parcel that gives the
//! smallest new parcel the layout parameters allow, measured on a 600 x
//! 300 parcel with the default parameters (minimum area 43560, minimum
//! frontage 100 at an offset of 150, minimum width 150, depth 150 to
//! 1500): a slide line at 90 degrees along the full bottom cuts at 150,
//! 300 and 450 (the width at the offset binds, area 45000); at 60 degrees
//! it runs from (63.40, 0) to (236.60, 300) — 150 wide at the offset; a
//! swing line about (100, 300) meets the frontage at (200, 0).

use glam::DVec2;

/// The Parcel Sizing and Automatic Layout parameters the tools solve with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizing {
    pub min_area: f64,
    pub min_frontage: f64,
    pub frontage_at_offset: bool,
    pub frontage_offset: f64,
    pub min_width: f64,
    pub min_depth: f64,
    pub use_max_depth: bool,
    pub max_depth: f64,
    pub automatic: bool,
}

impl Default for Sizing {
    fn default() -> Self {
        Sizing { min_area: 43560.0, min_frontage: 100.0, frontage_at_offset: true, frontage_offset: 150.0, min_width: 150.0, min_depth: 150.0, use_max_depth: true, max_depth: 1500.0, automatic: true }
    }
}

pub fn area(poly: &[DVec2]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i].perp_dot(poly[(i + 1) % n])).sum::<f64>().abs() / 2.0
}

/// The part of `poly` on the side of the line through `p` that `n` points
/// to (Sutherland–Hodgman; the area of a clipped simple polygon is exact).
pub fn clip(poly: &[DVec2], p: DVec2, n: DVec2) -> Vec<DVec2> {
    let side = |q: DVec2| (q - p).dot(n);
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            out.push(a + (b - a) * (sa / (sa - sb)));
        }
    }
    out
}

/// The length of the line through `p` along `d` inside `poly`.
pub fn chord(poly: &[DVec2], p: DVec2, d: DVec2) -> f64 {
    let d = d.normalize();
    let mut ts: Vec<f64> = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = b - a;
        let den = d.perp_dot(e);
        if den.abs() < 1e-15 {
            continue;
        }
        let u = d.perp_dot(p - a) / den;
        if (0.0..1.0).contains(&u) {
            ts.push(e.perp_dot(p - a) / den);
        }
    }
    ts.sort_by(f64::total_cmp);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| c[1] - c[0]).sum()
}

/// Where the ray from `p` along `d` first leaves through `poly`'s
/// boundary (past `p` itself).
pub fn exit(poly: &[DVec2], p: DVec2, d: DVec2) -> Option<DVec2> {
    let d = d.normalize();
    let scale = 1e-9 * (1.0 + poly.iter().map(|q| q.length()).fold(0.0, f64::max));
    let mut best: Option<f64> = None;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = b - a;
        let den = d.perp_dot(e);
        if den.abs() < 1e-15 {
            continue;
        }
        let t = e.perp_dot(a - p) / -den;
        let u = d.perp_dot(a - p) / -den;
        if t > scale && (-1e-12..=1.0 + 1e-12).contains(&u) && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best.map(|t| p + d * t)
}

/// The frontage the tools measure along: from its start along its
/// direction, with the side the parcel lies on.
#[derive(Debug, Clone, Copy)]
pub struct Frontage {
    pub start: DVec2,
    pub end: DVec2,
}

impl Frontage {
    fn dir(&self) -> DVec2 {
        (self.end - self.start).normalize()
    }
    fn len(&self) -> f64 {
        self.start.distance(self.end)
    }
    fn at(&self, s: f64) -> DVec2 {
        self.start + self.dir() * s
    }
    /// The side of the frontage the parcel lies on.
    fn inward(&self, poly: &[DVec2]) -> DVec2 {
        let left = self.dir().perp();
        let probe = self.at(self.len() / 2.0);
        let c = poly.iter().copied().sum::<DVec2>() / poly.len().max(1) as f64;
        if (c - probe).dot(left) >= 0.0 { left } else { -left }
    }
}

/// How far a parcel `piece` cut off the frontage between stations `from`
/// and `to` is past each parameter it has to meet (negative: short of it);
/// `None` when the cut leaves no parcel.
fn margins(piece: &[DVec2], f: &Frontage, inward: DVec2, frontage: f64, s: &Sizing) -> Option<Vec<f64>> {
    if piece.len() < 3 {
        return None;
    }
    let width = chord(piece, f.start + inward * s.frontage_offset, f.dir());
    let need = if s.frontage_at_offset { s.min_width.max(s.min_frontage) } else { s.min_width };
    let depth = piece.iter().map(|q| (*q - f.start).dot(inward)).fold(0.0, f64::max);
    let mut m = vec![area(piece) - s.min_area, width - need, depth - s.min_depth];
    if !s.frontage_at_offset {
        m.push(frontage - s.min_frontage);
    }
    if s.use_max_depth {
        m.push(s.max_depth - depth);
    }
    Some(m)
}

fn fits(piece: &[DVec2], f: &Frontage, inward: DVec2, frontage: f64, s: &Sizing) -> bool {
    margins(piece, f, inward, frontage, s).is_some_and(|m| m.iter().all(|v| *v + 1e-9 >= 0.0))
}

/// The smallest station past `from` whose cut (a line through the
/// frontage there, along `dir_at(station)`) leaves a fitting parcel
/// behind it; `None` when no station up to the frontage's end does.
fn solve(poly: &[DVec2], f: &Frontage, from: Option<(f64, DVec2)>, s: &Sizing, dir_at: &dyn Fn(f64) -> DVec2) -> Option<f64> {
    let inward = f.inward(poly);
    let ahead = |d: DVec2| {
        let n = d.perp();
        if n.dot(f.dir()) >= 0.0 { n } else { -n }
    };
    let piece = |t: f64| {
        let behind = clip(poly, f.at(t), -ahead(dir_at(t)));
        match from {
            Some((s0, d0)) => clip(&behind, f.at(s0), ahead(d0)),
            None => behind,
        }
    };
    let s0 = from.map_or(0.0, |x| x.0);
    let ok = |t: f64| fits(&piece(t), f, inward, t - s0, s);
    let len = f.len();
    if !ok(len) {
        return None;
    }
    let (mut lo, mut hi) = (s0, len);
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if ok(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
        if hi - lo < 1e-12 * (1.0 + len) {
            break;
        }
    }
    // The station bisection lands on is the one where the parameter that
    // binds there is just met: a linear step through it between the two
    // ends of the bracket puts the cut on it exactly (measured: cuts at
    // 150 and 300, not 149.9999999994). `fits` takes a parameter short
    // by its tolerance, so the bracket can end just short of that station
    // and the step lands a little past `hi`.
    let m = |t: f64| margins(&piece(t), f, inward, t - s0, s);
    if let (Some(a), Some(b)) = (m(lo), m(hi)) {
        if let Some(k) = (0..b.len()).filter(|&k| a[k] < 0.0).min_by(|&x, &y| b[x].total_cmp(&b[y])) {
            let t = lo - a[k] * (hi - lo) / (b[k] - a[k]);
            if t.is_finite() && t >= lo && t - hi <= 1e-6 * (1.0 + len) && ok(t) {
                return Some(t);
            }
        }
    }
    Some(hi)
}

/// The rest of the parcel ahead of the cut at `t` meets the area and width
/// the parameters ask (its frontage is the rest of the parcel's, not the
/// picked frontage's: measured, a frontage of 200 cut at 150 keeps the
/// rest of a 600-wide parcel).
fn remainder_fits(poly: &[DVec2], f: &Frontage, t: f64, d: DVec2, s: &Sizing) -> bool {
    let n = d.perp();
    let n = if n.dot(f.dir()) >= 0.0 { n } else { -n };
    let rest = clip(poly, f.at(t), n);
    let inward = f.inward(poly);
    rest.len() >= 3 && area(&rest) + 1e-9 >= s.min_area && chord(&rest, f.start + inward * s.frontage_offset, f.dir()) + 1e-9 >= s.min_width
}

/// A cut through `poly`: from the frontage at `from` to the boundary.
fn cut(poly: &[DVec2], from: DVec2, d: DVec2) -> Option<(DVec2, DVec2)> {
    exit(poly, from, d).map(|to| (from, to))
}

/// Slide lines across `poly` (a parcel's outline) off the frontage, at
/// `angle` (radians, counterclockwise from the frontage's direction):
/// each the first station past the last that leaves a fitting parcel
/// behind it, while the rest still fits (Automatic Mode; one cut with it
/// off). Empty when there is no solution.
pub fn slide_lines(poly: &[DVec2], f: &Frontage, angle: f64, s: &Sizing) -> Vec<(DVec2, DVec2)> {
    let d = DVec2::from_angle(angle).rotate(f.dir());
    let mut out = Vec::new();
    let mut from: Option<(f64, DVec2)> = None;
    while let Some(t) = solve(poly, f, from, s, &|_| d) {
        if t >= f.len() - 1e-9 || (!out.is_empty() && !remainder_fits(poly, f, t, d, s)) {
            break;
        }
        match cut(poly, f.at(t), d) {
            Some(c) => out.push(c),
            None => break,
        }
        if !s.automatic {
            break;
        }
        from = Some((t, d));
    }
    out
}

/// A swing line through `swing`: the first station whose line to the
/// swing point leaves a fitting parcel behind it, run from the frontage
/// through the swing point to the boundary.
pub fn swing_line(poly: &[DVec2], f: &Frontage, swing: DVec2, s: &Sizing) -> Option<(DVec2, DVec2)> {
    let t = solve(poly, f, None, s, &|t| swing - f.at(t))?;
    let at = f.at(t);
    cut(poly, at, swing - at)
}

/// The nearest point to `p` on the polyline `ring` (closed), with the
/// direction of the segment it lies on.
pub fn nearest_on(ring: &[DVec2], p: DVec2) -> Option<(DVec2, DVec2)> {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let e = b - a;
            let t = if e.length_squared() == 0.0 { 0.0 } else { ((p - a).dot(e) / e.length_squared()).clamp(0.0, 1.0) };
            (a + e * t, e)
        })
        .min_by(|x, y| x.0.distance(p).total_cmp(&y.0.distance(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Vec<DVec2> {
        vec![DVec2::new(0.0, 0.0), DVec2::new(600.0, 0.0), DVec2::new(600.0, 300.0), DVec2::new(0.0, 300.0)]
    }

    #[test]
    fn slide_lines_match_the_measured_cuts() {
        let f = Frontage { start: DVec2::ZERO, end: DVec2::new(600.0, 0.0) };
        let cuts = slide_lines(&rect(), &f, std::f64::consts::FRAC_PI_2, &Sizing::default());
        let xs: Vec<f64> = cuts.iter().map(|c| c.0.x).collect();
        assert_eq!(xs.len(), 3);
        for (x, want) in xs.iter().zip([150.0, 300.0, 450.0]) {
            assert!((x - want).abs() < 1e-9, "{xs:?}");
        }
        let f = Frontage { start: DVec2::ZERO, end: DVec2::new(200.0, 0.0) };
        let cuts = slide_lines(&rect(), &f, 60f64.to_radians(), &Sizing::default());
        assert_eq!(cuts.len(), 1);
        assert!((cuts[0].0.x - 63.397_459_621_5).abs() < 1e-6 && (cuts[0].1.x - 236.602_540_378_4).abs() < 1e-6, "{cuts:?}");
    }

    #[test]
    fn swing_line_meets_the_frontage_where_measured() {
        let f = Frontage { start: DVec2::ZERO, end: DVec2::new(300.0, 0.0) };
        let (a, b) = swing_line(&rect(), &f, DVec2::new(100.0, 300.0), &Sizing::default()).unwrap();
        assert!((a.x - 200.0).abs() < 1e-6 && (b - DVec2::new(100.0, 300.0)).length() < 1e-6, "{a} {b}");
        let (a, _) = swing_line(&rect(), &f, DVec2::new(50.0, 300.0), &Sizing::default()).unwrap();
        assert!((a.x - 250.0).abs() < 1e-6);
    }
}
