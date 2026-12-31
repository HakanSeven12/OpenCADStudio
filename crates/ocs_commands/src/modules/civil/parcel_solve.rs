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

/// The frontage the tools measure along: the parcel's boundary from the
/// start point to the end point, one way round. `walk` is the whole
/// boundary from the start that way, the frontage first (ending at
/// `len`), then the rest back to the start; `inward` turns a direction
/// along it into the parcel.
#[derive(Debug, Clone)]
pub struct Frontage {
    walk: Vec<DVec2>,
    /// The arc length at each point of `walk`.
    at_len: Vec<f64>,
    /// The length of the whole walk.
    total: f64,
    len: f64,
    ccw: bool,
}

impl Frontage {
    /// The frontage on `ring` (counterclockwise) from the point nearest `a`
    /// to the point nearest `b`. Measured: it runs the way round whose
    /// first step from the start points nearer the pointer (`toward`, the
    /// end point without one) — the same two points the other way round
    /// take the rest of the boundary.
    pub fn along(ring: &[DVec2], a: DVec2, b: DVec2, toward: Option<DVec2>) -> Option<Frontage> {
        let n = ring.len();
        if n < 3 {
            return None;
        }
        let near = |p: DVec2| {
            (0..n)
                .map(|i| {
                    let (u, v) = (ring[i], ring[(i + 1) % n]);
                    let e = v - u;
                    let t = if e.length_squared() == 0.0 { 0.0 } else { ((p - u).dot(e) / e.length_squared()).clamp(0.0, 1.0) };
                    (i, t, u + e * t)
                })
                .min_by(|x, y| x.2.distance(p).total_cmp(&y.2.distance(p)))
        };
        let (ia, ta, pa) = near(a)?;
        let (ib, tb, pb) = near(b)?;
        if pa.distance(pb) < 1e-9 {
            return None;
        }
        // The boundary from `pa` one way round back to `pa`, with `pb` on it.
        let walk_of = |ccw: bool| -> (Vec<DVec2>, usize) {
            let mut w = vec![pa];
            let mut mark = 0;
            // Positions along the ring as (edge, t); walk edge by edge.
            let key = |i: usize, t: f64| i as f64 + t;
            let (ka, kb) = (key(ia, ta), key(ib, tb));
            let span = |k: f64| if ccw { (k - ka).rem_euclid(n as f64) } else { (ka - k).rem_euclid(n as f64) };
            let sb = span(kb);
            let mut corners: Vec<(f64, DVec2)> = (0..n).map(|i| (span(i as f64), ring[i])).filter(|(s, _)| *s > 1e-12).collect();
            corners.push((sb, pb));
            corners.sort_by(|x, y| x.0.total_cmp(&y.0));
            for (s, p) in corners {
                if w.last().is_some_and(|q: &DVec2| q.distance(p) < 1e-12) {
                    if s == sb {
                        mark = w.len() - 1;
                    }
                    continue;
                }
                w.push(p);
                if s == sb {
                    mark = w.len() - 1;
                }
            }
            w.push(pa);
            (w, mark)
        };
        let first = |w: &[DVec2]| w.windows(2).map(|s| s[1] - s[0]).find(|d| d.length() > 1e-12).map(|d| d.normalize());
        let (wc, mc) = walk_of(true);
        let (wr, mr) = walk_of(false);
        let aim = toward.map(|t| t - pa).filter(|d| d.length() > 1e-9).unwrap_or(pb - pa).normalize();
        let gap = |w: &[DVec2]| first(w).map_or(f64::INFINITY, |d| d.angle_to(aim).abs());
        let (walk, mark, ccw) = if gap(&wr) < gap(&wc) - 1e-12 { (wr, mr, false) } else { (wc, mc, true) };
        let mut total = 0.0;
        let mut at_len = vec![total];
        for s in walk.windows(2) {
            total += s[0].distance(s[1]);
            at_len.push(total);
        }
        Some(Frontage { len: at_len[mark], walk, at_len, total, ccw })
    }

    /// The frontage's length.
    pub fn len(&self) -> f64 {
        self.len
    }
    fn total(&self) -> f64 {
        self.total
    }
    pub fn start(&self) -> DVec2 {
        self.walk[0]
    }
    /// The frontage as a polyline.
    pub fn path(&self) -> Vec<DVec2> {
        self.span(0.0, self.len)
    }
    /// The edge of the walk at arc length `s`: at a corner, the one after it.
    fn edge(&self, s: f64) -> usize {
        let k = self.at_len.partition_point(|l| *l <= s + 1e-9).saturating_sub(1);
        let mut k = k.min(self.walk.len() - 2);
        while k + 1 < self.walk.len() - 1 && self.at_len[k + 1] - self.at_len[k] < 1e-12 {
            k += 1;
        }
        k
    }
    pub fn at(&self, s: f64) -> DVec2 {
        let s = s.clamp(0.0, self.total());
        let k = self.at_len.partition_point(|l| *l <= s).saturating_sub(1).min(self.walk.len() - 2);
        let l = self.at_len[k + 1] - self.at_len[k];
        if l <= 0.0 {
            return self.walk[k];
        }
        self.walk[k] + (self.walk[k + 1] - self.walk[k]) * ((s - self.at_len[k]) / l)
    }
    /// The direction of the boundary at `s` (at a corner, the edge after it).
    pub fn dir(&self, s: f64) -> DVec2 {
        let k = self.edge(s);
        (self.walk[k + 1] - self.walk[k]).normalize_or_zero()
    }
    /// The side of `d` (a direction along the walk) the parcel lies on.
    pub fn inward(&self, d: DVec2) -> DVec2 {
        if self.ccw { d.perp() } else { -d.perp() }
    }
    /// The arc length on the walk of the point on it nearest `p`.
    pub fn arc_of(&self, p: DVec2) -> f64 {
        (0..self.walk.len() - 1)
            .map(|k| {
                let (a, b) = (self.walk[k], self.walk[k + 1]);
                let e = b - a;
                let t = if e.length_squared() == 0.0 { 0.0 } else { ((p - a).dot(e) / e.length_squared()).clamp(0.0, 1.0) };
                ((a + e * t).distance(p), self.at_len[k] + t * (self.at_len[k + 1] - self.at_len[k]))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map_or(0.0, |x| x.1)
    }
    /// The walk from `s0` to `s1` (`s0 <= s1`), both ends included.
    fn span(&self, s0: f64, s1: f64) -> Vec<DVec2> {
        let mut out = vec![self.at(s0)];
        for (k, p) in self.walk.iter().enumerate() {
            if self.at_len[k] > s0 + 1e-12 && self.at_len[k] < s1 - 1e-12 {
                out.push(*p);
            }
        }
        out.push(self.at(s1));
        out
    }
    /// Where the line from the frontage at `s` along `d` leaves the parcel,
    /// as an arc length on the walk; `None` when it leaves through the
    /// frontage itself (measured: the tools only cut to the rest of the
    /// boundary).
    fn exit(&self, s: f64, d: DVec2) -> Option<f64> {
        let p = self.at(s);
        let d = d.normalize_or_zero();
        if d == DVec2::ZERO {
            return None;
        }
        let scale = 1e-9 * (1.0 + self.walk.iter().map(|q| q.length()).fold(0.0, f64::max));
        let mut best: Option<(f64, f64)> = None;
        for k in 0..self.walk.len() - 1 {
            let (a, b) = (self.walk[k], self.walk[k + 1]);
            let e = b - a;
            let den = d.perp_dot(e);
            if den.abs() < 1e-15 {
                continue;
            }
            let t = e.perp_dot(a - p) / -den;
            let u = d.perp_dot(a - p) / -den;
            if t > scale && (-1e-12..=1.0 + 1e-12).contains(&u) && best.is_none_or(|x| t < x.0) {
                best = Some((t, self.at_len[k] + u.clamp(0.0, 1.0) * (self.at_len[k + 1] - self.at_len[k])));
            }
        }
        let (_, u) = best?;
        (u >= self.len - 1e-9 && u <= self.total() + 1e-9).then_some(u.min(self.total()))
    }
}

/// A cut through the parcel: from the frontage at `s` to the boundary at
/// `u` (arc lengths on the walk).
#[derive(Debug, Clone, Copy)]
struct Cut {
    s: f64,
    u: f64,
}

/// The part of the parcel between two cuts (`from` before `to` along the
/// frontage); without `from`, the part behind `to`.
fn piece(f: &Frontage, from: Option<Cut>, to: Cut) -> Vec<DVec2> {
    let (s0, u0) = from.map_or((0.0, f.total()), |c| (c.s, c.u));
    if to.u > u0 + 1e-9 {
        return Vec::new();
    }
    let mut p = f.span(s0, to.s);
    p.extend(f.span(to.u, u0));
    p.dedup_by(|a, b| a.distance(*b) < 1e-12);
    if matches!(p[..], [first, .., last] if first.distance(last) < 1e-12) {
        p.pop();
    }
    p
}

/// The part of the parcel ahead of a cut.
fn rest(f: &Frontage, from: Cut) -> Vec<DVec2> {
    let mut p = f.span(from.s, from.u);
    p.dedup_by(|a, b| a.distance(*b) < 1e-12);
    p
}

/// How far a parcel `piece` whose frontage runs from `s0` for `frontage`
/// is past each parameter it has to meet (negative: short of it); `None`
/// when there is no parcel. The width is taken at the frontage offset
/// along the frontage where the parcel's starts; the depth (measured)
/// is the least distance into the parcel from the first stretch of its
/// frontage as long as the minimum width: a cut at 135 degrees along a
/// 600 x 300 parcel with minimum width 10 and depth 150 comes at 160.
fn margins(piece: &[DVec2], f: &Frontage, s0: f64, frontage: f64, s: &Sizing) -> Option<Vec<f64>> {
    if piece.len() < 3 || area(piece) <= 1e-12 {
        return None;
    }
    let u = f.dir(s0);
    let n = f.inward(u);
    // The legs the parcel's frontage turns onto (measured: past a corner
    // the width is the least of the legs' — a frontage up a side then
    // along the top, with no depth asked for, cuts at the minimum width).
    let corners: Vec<f64> = (0..f.walk.len())
        .map(|k| f.at_len[k])
        .filter(|l| *l > s0 + 1e-9 && *l < s0 + frontage - 1e-9)
        .filter(|l| f.dir(*l).angle_to(f.dir(*l - 1e-6)).abs() > 1e-9)
        .collect();
    let width = std::iter::once(s0)
        .chain(corners.iter().copied())
        .map(|l| chord(piece, f.at(l) + f.inward(f.dir(l)) * s.frontage_offset, f.dir(l)))
        .fold(f64::INFINITY, f64::min);
    let need = if s.frontage_at_offset { s.min_width.max(s.min_frontage) } else { s.min_width };
    let reach = s.min_width.min(frontage).max(0.0);
    let samples = 16;
    let mut depth = f64::INFINITY;
    for i in 0..=samples {
        let q = f.at(s0 + reach * i as f64 / samples as f64);
        let d = exit(piece, q, n).map_or(0.0, |e| e.distance(q));
        depth = depth.min(d);
    }
    // A frontage that turns a corner before the parcel's end (measured on
    // a 600 x 300 parcel, its frontage up a side from (600, 50) then along
    // the top, cuts at 90 degrees): no depth is asked for when the minimum
    // depth is past the first leg's length (251 against 250: the cut comes
    // at the minimum width); otherwise the depth is also taken from the
    // frontage point halfway between the end of the minimum width and the
    // parcel's frontage end, counting the first leg from where the
    // boundary behind the start leaves its line (W = max(d, 2d - 300 + w),
    // whatever the start's height and the frontage offset). The rest of
    // the parcel is measured the same way along its own frontage.
    if let Some(leg) = corners.first().map(|l| l - s0) {
        if s.min_depth > leg + 1e-9 {
            depth = depth.max(s.min_depth);
        } else {
            let start = f.at(s0);
            let behind = piece
                .iter()
                .rev()
                .find(|p| p.distance(start) > 1e-9)
                .filter(|p| (start - **p).normalize().dot(u) > 1.0 - 1e-9)
                .map_or(0.0, |p| p.distance(start));
            let mid = (behind + frontage + s.min_width) / 2.0 - behind;
            if mid > leg && mid < frontage {
                let q = f.at(s0 + mid);
                depth = depth.min(exit(piece, q, n).map_or(0.0, |e| e.distance(q)));
            }
        }
    }
    let mut m = vec![area(piece) - s.min_area, width - need, depth - s.min_depth];
    if !s.frontage_at_offset {
        m.push(frontage - s.min_frontage);
    }
    if s.use_max_depth {
        m.push(s.max_depth - depth);
    }
    Some(m)
}

fn fits(piece: &[DVec2], f: &Frontage, s0: f64, frontage: f64, s: &Sizing) -> bool {
    margins(piece, f, s0, frontage, s).is_some_and(|m| m.iter().all(|v| *v + 1e-9 >= 0.0))
}

/// The first station past `from` whose cut (along `dir_at(station)`)
/// leaves a fitting parcel behind it; `None` when none up to the
/// frontage's end does.
fn solve(f: &Frontage, from: Option<Cut>, s: &Sizing, dir_at: &dyn Fn(f64) -> DVec2) -> Option<Cut> {
    let s0 = from.map_or(0.0, |c| c.s);
    let cut = |t: f64| f.exit(t, dir_at(t)).map(|u| Cut { s: t, u });
    let ok = |t: f64| cut(t).is_some_and(|c| fits(&piece(f, from, c), f, s0, t - s0, s));
    let len = f.len();
    // Measured: the station can be the start itself (a cut from the
    // start that leaves the parcel behind it).
    if from.is_none() && ok(s0) {
        return cut(s0);
    }
    // The first sample that fits, then the edge of the fitting stretch
    // before it (the corners are samples: cuts that leave through the
    // frontage end there).
    let mut samples: Vec<f64> = (1..=512).map(|i| s0 + (len - s0) * i as f64 / 512.0).collect();
    samples.extend(f.at_len.iter().copied().filter(|l| *l > s0 && *l < len));
    samples.sort_by(f64::total_cmp);
    let first = samples.iter().position(|t| ok(*t))?;
    let (mut lo, mut hi) = (if first == 0 { s0 } else { samples[first - 1] }, samples[first]);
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
    // 150 and 300, not 149.9999999994).
    let m = |t: f64| cut(t).and_then(|c| margins(&piece(f, from, c), f, s0, t - s0, s));
    if let (Some(a), Some(b)) = (m(lo), m(hi)) {
        if let Some(k) = (0..b.len()).filter(|&k| a[k] < 0.0).min_by(|&x, &y| b[x].total_cmp(&b[y])) {
            let t = lo - a[k] * (hi - lo) / (b[k] - a[k]);
            if t.is_finite() && t >= lo && t - hi <= 1e-6 * (1.0 + len) && ok(t) {
                return cut(t);
            }
        }
    }
    cut(hi)
}

/// The rest of the parcel ahead of a cut meets the parameters, the first
/// cut's as well (measured: a frontage of 200 cut at 150 keeps the rest of
/// a 600-wide parcel — the rest's frontage is not asked for; up a side and
/// along the top, minimum width 140 and depth 240, no cut leaves a rest
/// deep enough, so there is no solution).
fn remainder_fits(f: &Frontage, c: Cut, s: &Sizing) -> bool {
    let r = rest(f, c);
    let open = Sizing { frontage_at_offset: true, min_frontage: 0.0, use_max_depth: false, ..*s };
    fits(&r, f, c.s, f.len() - c.s, &open)
}

/// Slide lines across the parcel off the frontage at `angle` (radians,
/// counterclockwise from the frontage's direction where each line
/// starts): each the first station past the last that leaves a fitting
/// parcel behind it, while the rest still fits (Automatic Mode; one cut
/// with it off). Empty when there is no solution.
pub fn slide_lines(f: &Frontage, angle: f64, s: &Sizing) -> Vec<(DVec2, DVec2)> {
    let turn = DVec2::from_angle(angle);
    slide(f, s, &|t| turn.rotate(f.dir(t)))
}

/// Slide lines along a direction given outright (a bearing or azimuth).
pub fn slide_lines_along(f: &Frontage, d: DVec2, s: &Sizing) -> Vec<(DVec2, DVec2)> {
    slide(f, s, &|_| d)
}

fn slide(f: &Frontage, s: &Sizing, dir_at: &dyn Fn(f64) -> DVec2) -> Vec<(DVec2, DVec2)> {
    let mut out = Vec::new();
    let mut from: Option<Cut> = None;
    while let Some(c) = solve(f, from, s, dir_at) {
        // The first cut's rest is checked only on a frontage that turns a
        // corner past it (measured there); on a straight frontage a slanted
        // cut leaves a rest with no depth at its start, and the measured
        // 60-degree cut on a frontage of 200 keeps its one parcel.
        let turns = f.dir(c.s).angle_to(f.dir(f.len() - 1e-6)).abs() > 1e-9;
        if c.s >= f.len() - 1e-9 || ((!out.is_empty() || turns) && !remainder_fits(f, c, s)) {
            break;
        }
        out.push((f.at(c.s), f.at(c.u)));
        if !s.automatic {
            break;
        }
        from = Some(c);
    }
    out
}

/// The parcels solved lines part the frontage into: for each, the
/// stretch of the frontage it fronts (`s0..s1`) and its outline, the
/// rest of the parcel last.
pub fn pieces(f: &Frontage, lines: &[(DVec2, DVec2)]) -> Vec<(f64, f64, Vec<DVec2>)> {
    let mut cuts: Vec<Cut> = lines.iter().map(|(a, b)| Cut { s: f.arc_of(*a), u: f.arc_of(*b) }).collect();
    cuts.sort_by(|x, y| x.s.total_cmp(&y.s));
    let mut out = Vec::new();
    let mut from: Option<Cut> = None;
    for c in cuts {
        out.push((from.map_or(0.0, |x| x.s), c.s, piece(f, from, c)));
        from = Some(c);
    }
    if let Some(c) = from {
        out.push((c.s, f.len(), rest(f, c)));
    }
    out
}

/// A swing line through `swing`: the first station whose line to the
/// swing point leaves a fitting parcel behind it, run from the frontage
/// through the swing point to the boundary.
pub fn swing_line(f: &Frontage, swing: DVec2, s: &Sizing) -> Option<(DVec2, DVec2)> {
    let c = solve(f, None, s, &|t| swing - f.at(t))?;
    Some((f.at(c.s), f.at(c.u)))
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

    fn along(a: (f64, f64), b: (f64, f64)) -> Frontage {
        Frontage::along(&rect(), DVec2::new(a.0, a.1), DVec2::new(b.0, b.1), None).unwrap()
    }

    #[test]
    fn slide_lines_match_the_measured_cuts() {
        let cuts = slide_lines(&along((0.0, 0.0), (600.0, 0.0)), std::f64::consts::FRAC_PI_2, &Sizing::default());
        let xs: Vec<f64> = cuts.iter().map(|c| c.0.x).collect();
        assert_eq!(xs.len(), 3);
        for (x, want) in xs.iter().zip([150.0, 300.0, 450.0]) {
            assert!((x - want).abs() < 1e-9, "{xs:?}");
        }
        let cuts = slide_lines(&along((0.0, 0.0), (200.0, 0.0)), 60f64.to_radians(), &Sizing::default());
        assert_eq!(cuts.len(), 1);
        assert!((cuts[0].0.x - 63.397_459_621_5).abs() < 1e-6 && (cuts[0].1.x - 236.602_540_378_4).abs() < 1e-6, "{cuts:?}");
    }

    #[test]
    fn swing_line_meets_the_frontage_where_measured() {
        let f = along((0.0, 0.0), (300.0, 0.0));
        let (a, b) = swing_line(&f, DVec2::new(100.0, 300.0), &Sizing::default()).unwrap();
        assert!((a.x - 200.0).abs() < 1e-6 && (b - DVec2::new(100.0, 300.0)).length() < 1e-6, "{a} {b}");
        let (a, _) = swing_line(&f, DVec2::new(50.0, 300.0), &Sizing::default()).unwrap();
        assert!((a.x - 250.0).abs() < 1e-6);
    }

    /// Measured on a 600 x 300 parcel: the frontage runs the way round the
    /// pointer shows from its start; the depth is taken from the first
    /// stretch of the frontage as long as the minimum width.
    #[test]
    fn frontage_way_round_and_depth_match_the_measured_cuts() {
        let clean = Sizing { min_area: 1.0, min_frontage: 10.0, frontage_offset: 50.0, min_width: 10.0, min_depth: 150.0, use_max_depth: false, automatic: false, ..Sizing::default() };
        let cuts = slide_lines(&along((0.0, 0.0), (600.0, 0.0)), 135f64.to_radians(), &clean);
        assert!((cuts[0].0.x - 160.0).abs() < 1e-6, "{cuts:?}");
        let s = Sizing { min_frontage: 140.0, ..clean };
        let cuts = slide_lines(&along((0.0, 0.0), (600.0, 0.0)), 135f64.to_radians(), &s);
        assert!((cuts[0].0.x - 190.0).abs() < 1e-6, "{cuts:?}");
        // The pointer past the far corner: from (600, 0) the frontage goes
        // up the side, so the cut at 90 degrees comes down off the top.
        let ring = rect();
        let f = Frontage::along(&ring, DVec2::new(600.0, 0.0), DVec2::new(0.0, 0.0), Some(DVec2::new(682.0, 18.0))).unwrap();
        assert!((f.len() - 1200.0).abs() < 1e-9);
        let s = Sizing { min_depth: 100.0, ..clean };
        let cuts = slide_lines(&f, std::f64::consts::FRAC_PI_2, &s);
        assert!((cuts[0].0 - DVec2::new(500.0, 300.0)).length() < 1e-6 && (cuts[0].1 - DVec2::new(500.0, 0.0)).length() < 1e-6, "{cuts:?}");
        // From the middle of a side down to the bottom: the cut from the
        // start itself leaves the top half behind it.
        let f = Frontage::along(&ring, DVec2::new(0.0, 150.0), DVec2::new(300.0, 0.0), Some(DVec2::new(682.0, 18.0))).unwrap();
        let s = Sizing { min_width: 100.0, min_depth: 50.0, ..clean };
        let cuts = slide_lines(&f, std::f64::consts::FRAC_PI_2, &s);
        assert!((cuts[0].0 - DVec2::new(0.0, 150.0)).length() < 1e-6 && (cuts[0].1 - DVec2::new(600.0, 150.0)).length() < 1e-6, "{cuts:?}");
    }

    /// Measured: from (600, 50) up the side and along the top, cuts at 90
    /// degrees, minimum width w and depth d — the first parcel's width.
    #[test]
    fn a_frontage_round_a_corner_takes_the_measured_widths() {
        let ring = rect();
        let f = Frontage::along(&ring, DVec2::new(600.0, 50.0), DVec2::new(0.0, 0.0), Some(DVec2::new(630.0, 200.0))).unwrap();
        let clean = Sizing { min_area: 1.0, min_frontage: 10.0, frontage_offset: 50.0, use_max_depth: false, automatic: false, ..Sizing::default() };
        for (w, d, want) in [(140.0, 150.0, Some(150.0)), (140.0, 175.0, Some(190.0)), (140.0, 220.0, Some(280.0)), (70.0, 249.0, Some(268.0)), (180.0, 200.0, Some(280.0)), (70.0, 251.0, Some(70.0)), (140.0, 240.0, None), (220.0, 200.0, None)] {
            let cuts = slide_lines(&f, std::f64::consts::FRAC_PI_2, &Sizing { min_width: w, min_depth: d, ..clean });
            assert_eq!(cuts.first().map(|c| ((600.0 - c.0.x) * 1e3).round() / 1e3), want, "w {w} d {d}: {cuts:?}");
        }
    }
}
