//! What makes a subassembly differ from its shape in the assembly: the
//! superelevation it takes, the lines its width runs to and the ground its
//! slopes stop at. The rules are *measured* on the sections the host
//! application stored for the kinds of subassembly named here.

use crate::path::Placed;
use crate::section::{Link, Point, Shape};

/// What lies around a corridor: the lines and surfaces its targets name.
/// Offsets are to the right of the baseline, on the line square to it at
/// `at`.
pub trait Site {
    /// Where the target line crosses the section.
    fn offsets(&self, target: u64, at: &Placed) -> Vec<f64>;
    /// Where the target line crosses the section, and its elevation there:
    /// (offset, elevation). Nothing for a line without elevations.
    fn levels(&self, target: u64, at: &Placed) -> Vec<[f64; 2]>;
    /// The surface along the section from offset `from` to `to`: runs of
    /// (offset, elevation) in that order, one for each unbroken stretch.
    fn ground(&self, surface: u64, at: &Placed, from: f64, to: f64) -> Vec<Vec<[f64; 2]>>;
}

/// A site with nothing on it.
pub struct Bare;

impl Site for Bare {
    fn offsets(&self, _target: u64, _at: &Placed) -> Vec<f64> {
        Vec::new()
    }
    fn levels(&self, _target: u64, _at: &Placed) -> Vec<[f64; 2]> {
        Vec::new()
    }
    fn ground(&self, _surface: u64, _at: &Placed, _from: f64, _to: f64) -> Vec<Vec<[f64; 2]>> {
        Vec::new()
    }
}

/// A slope by station: straight between the stations it is given at, and
/// unchanged before the first and after the last (measured).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Slopes(Vec<(f64, f64)>);

impl Slopes {
    pub fn new(mut at: Vec<(f64, f64)>) -> Self {
        at.retain(|(s, v)| s.is_finite() && v.is_finite());
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self(at)
    }

    pub fn at(&self, station: f64) -> Option<f64> {
        let next = self.0.partition_point(|(s, _)| *s <= station);
        match (next.checked_sub(1).map(|i| self.0[i]), self.0.get(next)) {
            (Some(a), Some(b)) => Some(a.1 + (b.1 - a.1) * (station - a.0) / (b.0 - a.0)),
            (Some(a), None) => Some(a.1),
            (None, b) => b.map(|b| b.1),
        }
    }
}

/// The lines a width may run to, or an edge take its level from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reach {
    pub lines: Vec<u64>,
    /// The farthest of those that cross the section, else the nearest.
    pub farthest: bool,
}

impl Reach {
    /// The offset of the line to run to from offset `from`, on either side
    /// of it (measured).
    fn offset(&self, scene: &Scene<'_>, from: f64) -> Option<f64> {
        let lines = self.lines.iter();
        let found = lines.flat_map(|l| scene.site.offsets(*l, scene.at));
        self.pick(found.map(|o| [o, 0.0]), from).map(|p| p[0])
    }

    /// The elevation, from the baseline's, of the line to take the level of
    /// at offset `from`.
    fn level(&self, scene: &Scene<'_>, from: f64) -> Option<f64> {
        let lines = self.lines.iter();
        let found = lines.flat_map(|l| scene.site.levels(*l, scene.at));
        self.pick(found, from).map(|p| p[1] - scene.base)
    }

    fn pick(&self, found: impl Iterator<Item = [f64; 2]>, from: f64) -> Option<[f64; 2]> {
        let by = |a: &[f64; 2], b: &[f64; 2]| (a[0] - from).abs().total_cmp(&(b[0] - from).abs());
        if self.farthest {
            found.max_by(by)
        } else {
            found.min_by(by)
        }
    }
}

/// Two strings whose slope across the road a strip carries on at.
#[derive(Debug, Clone, PartialEq)]
pub struct Between {
    pub lines: [u64; 2],
}

/// Why two strings give no slope at a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSlope {
    /// The string does not cross the section, or has no levels there.
    Missing(u64),
    /// They cross nearer to each other than [`APART`].
    Together,
}

/// Strings that cross nearer than this give no slope: at 0.1 apart a
/// millimetre of level is already 1 %.
pub const APART: f64 = 0.1;

impl Between {
    /// The slope from the first crossing to the second, rising to the right
    /// positive: the change of level over the change of offset, so the order
    /// of the two does not matter. Of the crossings of each string, the one
    /// nearest to offset `from`, as targets take them.
    pub fn slope(&self, site: &dyn Site, at: &Placed, from: f64) -> Result<f64, NoSlope> {
        let crossing = |line: u64| {
            let found = site.levels(line, at).into_iter().filter(|p| p[0].is_finite() && p[1].is_finite());
            found.min_by(|a, b| (a[0] - from).abs().total_cmp(&(b[0] - from).abs())).ok_or(NoSlope::Missing(line))
        };
        let (a, b) = (crossing(self.lines[0])?, crossing(self.lines[1])?);
        let run = b[0] - a[0];
        if run.abs() < APART {
            return Err(NoSlope::Together);
        }
        Ok((b[1] - a[1]) / run)
    }
}

/// A stretch of a [`Face`] and the point it ends at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Step {
    /// Outwards, never negative.
    pub run: f64,
    pub rise: f64,
    pub point: Vec<String>,
    pub link: Vec<String>,
}

/// A slope that stops at the ground: a berm, then slopes with a bench
/// after each. Only the slopes stop at the ground; a bench is whole, and the
/// next slope starts only where the ground is still beyond it (measured).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Face {
    /// Up through ground above (cut), else down to ground below (fill): the
    /// ground at the berm's end against the point the berm starts at, not
    /// the one it ends at (measured).
    pub cut: bool,
    pub start: Vec<String>,
    pub berm: Option<Step>,
    /// Each slope with the codes of its point on the ground, and the bench
    /// after it.
    pub slopes: Vec<(Step, Vec<String>, Option<Step>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fit {
    /// A strip between an inner and an outer edge: its top takes `slope`,
    /// its outer edge moves to `reach`. Where a line of `level` crosses the
    /// section, the top falls or rises to that line's elevation at the outer
    /// edge instead. With `between`, the top takes the slope of the two
    /// strings over `slope`; where they give none, the assembly's own.
    Strip {
        slope: Option<Slopes>,
        reach: Option<Reach>,
        level: Option<Reach>,
        between: Option<Between>,
    },
    /// A link to a surface at an offset from the baseline, or at `slope`
    /// where the surface is not.
    ToSurface {
        surface: u64,
        reach: Option<Reach>,
        offset: f64,
        slope: f64,
    },
    /// Slopes to a surface, towards `side`; without one that fits only the
    /// point they start at is left.
    Daylight {
        surface: u64,
        side: f64,
        faces: Vec<Face>,
        start: Vec<String>,
    },
}

/// Offsets nearer than this are one.
const NEAR: f64 = 1e-6;

/// Where a subassembly is applied.
pub(crate) struct Scene<'a> {
    pub site: &'a dyn Site,
    pub station: f64,
    pub at: &'a Placed,
    /// The baseline's elevation.
    pub base: f64,
}

impl Scene<'_> {
    /// [`Site::ground`] with elevations from the baseline.
    fn ground(&self, surface: u64, from: f64, to: f64) -> Vec<Vec<[f64; 2]>> {
        let mut runs = self.site.ground(surface, self.at, from, to);
        for p in runs.iter_mut().flatten() {
            p[1] -= self.base;
        }
        runs
    }

    fn ground_at(&self, surface: u64, offset: f64) -> Option<f64> {
        let runs = self.ground(surface, offset - 0.01, offset + 0.01);
        runs.iter()
            .flat_map(|r| r.windows(2))
            .find(|w| w[0][0] <= offset && offset <= w[1][0])
            .map(|w| height(w[0], w[1], offset))
    }
}

fn height(a: [f64; 2], b: [f64; 2], x: f64) -> f64 {
    if (b[0] - a[0]).abs() < f64::EPSILON {
        return a[1];
    }
    a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
}

/// The inner and the outer edge of a strip: the partner on the inner edge of
/// each point on the outer one. `None` for a shape that is no strip, whose
/// points lie on two verticals, the outer ones linked to the inner ones.
pub fn strip_edges(shape: &Shape) -> Option<(f64, Vec<(usize, usize)>)> {
    let width = shape
        .points
        .iter()
        .map(|p| p.offset)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))?;
    let inner = |i: usize| shape.points[i].offset.abs() < NEAR;
    let outer = |i: usize| (shape.points[i].offset - width).abs() < NEAR;
    if width.abs() < NEAR || !(0..shape.points.len()).all(|i| inner(i) || outer(i)) {
        return None;
    }
    let pairs = (0..shape.points.len()).filter(|i| outer(*i)).map(|o| {
        let link = shape.links.iter().find_map(|l| match l.members[..] {
            [a, b] if a == o && inner(b) => Some(b),
            [a, b] if b == o && inner(a) => Some(a),
            _ => None,
        });
        link.map(|i| (o, i))
    });
    Some((width, pairs.collect::<Option<Vec<_>>>()?))
}

impl Fit {
    /// The shape of the subassembly hung at `from` (offset, elevation),
    /// measured from the baseline. `shape` is the assembly's, measured from
    /// `from`.
    pub(crate) fn apply(&self, shape: &Shape, from: (f64, f64), scene: &Scene<'_>) -> Shape {
        match self {
            Fit::Strip { slope, reach, level, between } => strip(shape, from, scene, slope, reach, level, between),
            Fit::ToSurface {
                surface,
                reach,
                offset,
                slope,
            } => {
                let to = reach.as_ref().and_then(|r| r.offset(scene, 0.0));
                let to = to.unwrap_or(*offset);
                let mut out = shape.moved(from);
                if let Some(p) = out.points.get_mut(1) {
                    p.offset = to;
                    p.elevation = scene
                        .ground_at(*surface, to)
                        .unwrap_or(from.1 + (to - from.0).abs() * slope);
                }
                out
            }
            Fit::Daylight {
                surface,
                side,
                faces,
                start,
            } => faces
                .iter()
                .find_map(|f| f.apply(from, *side, *surface, scene))
                .unwrap_or_else(|| Shape {
                    points: vec![Point {
                        offset: from.0,
                        elevation: from.1,
                        codes: start.clone(),
                    }],
                    ..Shape::default()
                }),
        }
    }
}

fn strip(
    shape: &Shape,
    from: (f64, f64),
    scene: &Scene<'_>,
    slope: &Option<Slopes>,
    reach: &Option<Reach>,
    level: &Option<Reach>,
    between: &Option<Between>,
) -> Shape {
    let mut out = shape.moved(from);
    let Some((width, pairs)) = strip_edges(shape) else {
        return out;
    };
    let to = reach.as_ref().and_then(|r| r.offset(scene, from.0));
    let to = to.unwrap_or(from.0 + width);
    let wide = (to - from.0).abs();
    let fall = |o: usize, i: usize| {
        (shape.points[o].elevation - shape.points[i].elevation) / width.abs()
    };
    let top = pairs.first().map_or(0.0, |(o, i)| fall(*o, *i));
    let level = level.as_ref().and_then(|l| l.level(scene, to));
    let held = level.zip(pairs.first()).filter(|_| wide > NEAR);
    let held = held.map(|(l, (_, i))| (l - out.points[*i].elevation) / wide);
    // Turned from left to right into outwards for the side of the strip.
    let side = if width < 0.0 { -1.0 } else { 1.0 };
    let strings = between.as_ref().map(|b| b.slope(scene.site, scene.at, from.0).ok().map(|s| s * side));
    let tilt = match (held, strings) {
        (Some(h), _) => Some(h),
        (None, Some(s)) => s,
        (None, None) => slope.as_ref().and_then(|s| s.at(scene.station)),
    };
    for (o, i) in pairs {
        let own = fall(o, i);
        // A course with a slope of its own keeps it (measured).
        let takes = tilt.filter(|_| (own - top).abs() < 1e-9).unwrap_or(own);
        out.points[o].offset = to;
        out.points[o].elevation = out.points[i].elevation + wide * takes;
    }
    out
}

impl Face {
    fn apply(
        &self,
        from: (f64, f64),
        side: f64,
        surface: u64,
        scene: &Scene<'_>,
    ) -> Option<Shape> {
        let mut out = Shape::default();
        let mut at = [from.0, from.1];
        let put = |out: &mut Shape, p: [f64; 2], codes: &[String], link: Option<&[String]>| {
            out.points.push(Point {
                offset: p[0],
                elevation: p[1],
                codes: codes.to_vec(),
            });
            if let Some(codes) = link {
                let n = out.points.len();
                out.links.push(Link {
                    members: vec![n - 2, n - 1],
                    codes: codes.to_vec(),
                });
            }
        };
        put(&mut out, at, &self.start, None);
        let beyond = |p: [f64; 2]| {
            let ground = scene.ground_at(surface, p[0])?;
            Some((ground - p[1]).abs() > NEAR && (ground > p[1]) == self.cut)
        };
        let over = self.berm.as_ref().map_or(0.0, |b| side * b.run);
        if !beyond([at[0] + over, at[1]])? {
            return None;
        }
        if let Some(berm) = &self.berm {
            at = berm.from(at, side);
            put(&mut out, at, &berm.point, Some(&berm.link));
        }
        for (slope, end, bench) in &self.slopes {
            let to = slope.from(at, side);
            // Only the ground that goes on from here is met.
            let runs = scene.ground(surface, at[0], to[0]);
            let hit = runs.first().and_then(|r| first_crossing(r, at, to, side));
            if let Some(hit) = hit {
                put(&mut out, hit, end, Some(&slope.link));
                return Some(out);
            }
            if beyond(at) != Some(true) {
                return Some(out);
            }
            put(&mut out, to, &slope.point, Some(&slope.link));
            at = to;
            if let Some(bench) = bench {
                at = bench.from(at, side);
                put(&mut out, at, &bench.point, Some(&bench.link));
            }
        }
        None
    }
}

impl Step {
    fn from(&self, at: [f64; 2], side: f64) -> [f64; 2] {
        [at[0] + side * self.run, at[1] + self.rise]
    }
}

/// Where the segment `a`..`b`, run towards `side`, first meets the ground.
fn first_crossing(ground: &[[f64; 2]], a: [f64; 2], b: [f64; 2], side: f64) -> Option<[f64; 2]> {
    let (near, far) = (a[0] * side, b[0] * side);
    for w in ground.windows(2) {
        let (from, to) = ((w[0][0] * side).max(near), (w[1][0] * side).min(far));
        if to <= from {
            continue;
        }
        let over = |x: f64| height(w[0], w[1], x * side) - height(a, b, x * side);
        let (u, v) = (over(from), over(to));
        if u == 0.0 && from > near + NEAR {
            return Some([from * side, height(a, b, from * side)]);
        }
        if u * v < 0.0 || (v == 0.0 && u != 0.0) {
            let x = (from + (to - from) * u / (u - v)) * side;
            return Some([x, height(a, b, x)]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level ground, and a line at a fixed offset for each target.
    struct Flat(f64);

    impl Site for Flat {
        fn offsets(&self, target: u64, _at: &Placed) -> Vec<f64> {
            vec![target as f64, -(target as f64)]
        }
        /// Each line is as high above 100 as it is far from the baseline.
        fn levels(&self, target: u64, at: &Placed) -> Vec<[f64; 2]> {
            let found = self.offsets(target, at).into_iter();
            found.map(|o| [o, 100.0 + o / 10.0]).collect()
        }
        fn ground(&self, _s: u64, _at: &Placed, from: f64, to: f64) -> Vec<Vec<[f64; 2]>> {
            vec![vec![[from, self.0], [to, self.0]]]
        }
    }

    const AT: Placed = Placed {
        point: [0.0, 0.0],
        direction: [1.0, 0.0],
    };

    fn scene(site: &dyn Site) -> Scene<'_> {
        Scene {
            site,
            station: 50.0,
            at: &AT,
            base: 100.0,
        }
    }

    /// A lane 3.5 wide falling 2 %, on a course that rises 1 %.
    fn lane(side: f64) -> Shape {
        let at = |offset, elevation| Point {
            offset,
            elevation,
            codes: Vec::new(),
        };
        let link = |a, b| Link {
            members: vec![a, b],
            codes: Vec::new(),
        };
        let w = 3.5 * side;
        Shape {
            points: vec![at(0.0, 0.0), at(w, -0.07), at(0.0, -0.5), at(w, -0.465)],
            links: vec![link(0, 1), link(0, 2), link(2, 3), link(3, 1)],
            areas: Vec::new(),
        }
    }

    fn places(shape: &Shape) -> Vec<[f64; 2]> {
        let round = |v: f64| (v * 1e6).round() / 1e6;
        let points = shape.points.iter();
        points.map(|p| [round(p.offset), round(p.elevation)]).collect()
    }

    #[test]
    fn a_strip_takes_the_slope_and_the_width() {
        let fit = Fit::Strip {
            slope: Some(Slopes::new(vec![(100.0, 0.06), (0.0, 0.02)])),
            reach: Some(Reach {
                lines: vec![7, 6],
                farthest: false,
            }),
            level: None,
            between: None,
        };
        // Hung at offset -1, the line at -6 is 5 away. Only the top tilts.
        let made = fit.apply(&lane(-1.0), (-1.0, 0.1), &scene(&Flat(0.0)));
        assert_eq!(
            places(&made),
            [[-1.0, 0.1], [-6.0, 0.3], [-1.0, -0.4], [-6.0, -0.35]]
        );
    }

    #[test]
    fn a_strip_no_line_crosses_keeps_its_width() {
        let fit = Fit::Strip {
            slope: None,
            reach: Some(Reach {
                lines: vec![5],
                farthest: false,
            }),
            level: None,
            between: None,
        };
        assert_eq!(fit.apply(&lane(1.0), (0.0, 0.0), &scene(&Bare)), lane(1.0));
    }

    #[test]
    fn an_edge_takes_the_level_of_a_line() {
        let line = |n, farthest| Some(Reach { lines: n, farthest });
        let made = |reach, level, site: &dyn Site| {
            let slope = Some(Slopes::new(vec![(0.0, 0.06)]));
            let fit = Fit::Strip { slope, reach, level, between: None };
            places(&fit.apply(&lane(1.0), (1.0, 0.1), &scene(site)))
        };
        let flat = Flat(0.0);
        // The edge at 4.5 rises to line 5, 0.5 above the baseline, whatever
        // the superelevation; the course below keeps its own slope.
        let own = [[1.0, 0.1], [4.5, 0.5], [1.0, -0.4], [4.5, -0.365]];
        assert_eq!(made(None, line(vec![5], false), &flat), own);
        // With a width of its own to line 6; of two lines, the nearest to
        // the edge or the farthest.
        let edge = |found: Vec<[f64; 2]>| found[1];
        assert_eq!(edge(made(line(vec![6], false), line(vec![5], false), &flat)), [6.0, 0.5]);
        assert_eq!(edge(made(None, line(vec![2, 5], false), &flat)), [4.5, 0.5]);
        assert_eq!(edge(made(None, line(vec![2, 5], true), &flat)), [4.5, -0.5]);
        // Where no line is, the superelevation.
        assert_eq!(edge(made(None, line(vec![5], false), &Bare)), [4.5, 0.31]);
    }

    fn face(cut: bool) -> Face {
        let rise = if cut { 1.0 } else { -1.0 };
        let step = |run, up| Step {
            run,
            rise: up,
            ..Step::default()
        };
        let end = || vec!["Daylight".to_string()];
        Face {
            cut,
            berm: Some(step(1.0, -0.5)),
            slopes: vec![
                (step(4.0, 4.0 * rise), end(), Some(step(2.0, 0.0))),
                (step(4.0, 4.0 * rise), end(), None),
            ],
            ..Face::default()
        }
    }

    #[test]
    fn slopes_stop_at_the_ground() {
        let fit = Fit::Daylight {
            surface: 1,
            side: -1.0,
            faces: vec![face(true), face(false)],
            start: Vec::new(),
        };
        // Ground 5 above the baseline: a whole slope, a bench, then 1 more.
        let cut = fit.apply(&Shape::default(), (0.0, 0.0), &scene(&Flat(105.0)));
        let want = [[0.0, 0.0], [-1.0, -0.5], [-5.0, 3.5], [-7.0, 3.5], [-8.5, 5.0]];
        assert_eq!(places(&cut), want);
        assert_eq!(cut.links.len(), 4);
        assert_eq!(cut.points[4].codes, ["Daylight"]);
        let fill = fit.apply(&Shape::default(), (0.0, 0.0), &scene(&Flat(98.0)));
        assert_eq!(places(&fill), [[0.0, 0.0], [-1.0, -0.5], [-2.5, -2.0]]);
        // Ground between the fill's start and the end of its berm: a fill
        // that is only its berm.
        let berm = fit.apply(&Shape::default(), (0.0, 0.0), &scene(&Flat(99.7)));
        assert_eq!(places(&berm), [[0.0, 0.0], [-1.0, -0.5]]);
        // Out of reach, or with no ground: only where it starts.
        for site in [&Flat(500.0) as &dyn Site, &Bare] {
            let left = fit.apply(&Shape::default(), (2.0, 1.0), &scene(site));
            assert_eq!(places(&left), [[2.0, 1.0]]);
        }
    }

    #[test]
    fn a_link_ends_on_the_surface() {
        let fit = Fit::ToSurface {
            surface: 1,
            reach: None,
            offset: -3.0,
            slope: 0.25,
        };
        let shape = lane(-1.0);
        let on = fit.apply(&shape, (0.0, 0.0), &scene(&Flat(102.0)));
        assert_eq!(places(&on)[1], [-3.0, 2.0]);
        let off = fit.apply(&shape, (0.0, 0.0), &scene(&Bare));
        assert_eq!(places(&off)[1], [-3.0, 0.75]);
    }

    /// Strings each listed as (offset, elevation) where they cross.
    struct Strings(Vec<(u64, Vec<[f64; 2]>)>);

    impl Site for Strings {
        fn offsets(&self, target: u64, at: &Placed) -> Vec<f64> {
            self.levels(target, at).into_iter().map(|p| p[0]).collect()
        }
        fn levels(&self, target: u64, _at: &Placed) -> Vec<[f64; 2]> {
            self.0.iter().filter(|(n, _)| *n == target).flat_map(|(_, p)| p.clone()).collect()
        }
        fn ground(&self, _s: u64, _at: &Placed, _from: f64, _to: f64) -> Vec<Vec<[f64; 2]>> {
            Vec::new()
        }
    }

    /// A strip with the two strings `lines`, a superelevation of +6 % and
    /// an elevation target `level`, hung at offset 1 or -1, 0.1 above the
    /// baseline: its points (outer edge of the top is the second).
    fn carried(side: f64, lines: [u64; 2], level: Option<u64>, site: &dyn Site) -> Vec<[f64; 2]> {
        let fit = Fit::Strip {
            slope: Some(Slopes::new(vec![(0.0, 0.06)])),
            reach: None,
            level: level.map(|n| Reach { lines: vec![n], farthest: false }),
            between: Some(Between { lines }),
        };
        places(&fit.apply(&lane(side), (side, 0.1), &scene(site)))
    }

    #[test]
    fn a_strip_carries_on_at_the_slope_between_two_strings() {
        // Right: string 1 at offset 4, 100.10; string 2 at 7, 100.16.
        // Slope 0.06 / 3 = 2 % rising to the right, so rising outwards.
        // The edge at 1 + 3.5 = 4.5 is 0.1 + 3.5 x 0.02 = 0.17; the course
        // below keeps its own 1 %: -0.4 + 3.5 x 0.01 = -0.365.
        let right = Strings(vec![(1, vec![[4.0, 100.10]]), (2, vec![[7.0, 100.16]])]);
        let want = [[1.0, 0.1], [4.5, 0.17], [1.0, -0.4], [4.5, -0.365]];
        assert_eq!(carried(1.0, [1, 2], None, &right), want);
        assert_eq!(carried(1.0, [2, 1], None, &right), want, "either order");
        // Left, the same strings mirrored: offset -4 at 100.10, -7 at
        // 100.16. Left to right the slope is 0.06 / -3 = -2 %: rising to
        // the left, outwards again.
        let left = Strings(vec![(1, vec![[-4.0, 100.10]]), (2, vec![[-7.0, 100.16]])]);
        let mirrored = [[-1.0, 0.1], [-4.5, 0.17], [-1.0, -0.4], [-4.5, -0.365]];
        assert_eq!(carried(-1.0, [1, 2], None, &left), mirrored);
        assert_eq!(carried(-1.0, [2, 1], None, &left), mirrored);
        // Falling outwards on the right: 100.16 at 4, 100.10 at 7, -2 %:
        // 0.1 - 0.07 = 0.03.
        let falling = Strings(vec![(1, vec![[4.0, 100.16]]), (2, vec![[7.0, 100.10]])]);
        assert_eq!(carried(1.0, [1, 2], None, &falling)[1], [4.5, 0.03]);
    }

    #[test]
    fn a_level_target_wins_over_two_strings_and_they_over_superelevation() {
        // Line 3 at offset 4.5, 100.50: the edge goes to 0.5 whatever the
        // two strings say.
        let site = Strings(vec![(1, vec![[4.0, 100.10]]), (2, vec![[7.0, 100.16]]), (3, vec![[4.5, 100.5]])]);
        assert_eq!(carried(1.0, [1, 2], Some(3), &site)[1], [4.5, 0.5]);
        // Without line 3 at this section, the two strings: 0.17, not the
        // superelevation's 0.1 + 3.5 x 0.06 = 0.31.
        assert_eq!(carried(1.0, [1, 2], Some(4), &site)[1], [4.5, 0.17]);
    }

    #[test]
    fn two_strings_that_give_no_slope_leave_the_assembly_s() {
        // The assembly's own -2 %: 0.1 - 0.07 = 0.03, never the
        // superelevation's 0.31.
        let own = [4.5, 0.03];
        let one = Strings(vec![(1, vec![[4.0, 100.10]])]);
        assert_eq!(carried(1.0, [1, 2], None, &one)[1], own, "string 2 does not reach");
        let together = Strings(vec![(1, vec![[4.0, 100.10]]), (2, vec![[4.05, 100.30]])]);
        assert_eq!(carried(1.0, [1, 2], None, &together)[1], own, "5 cm apart");
        let same = Strings(vec![(1, vec![[4.0, 100.10]]), (2, vec![[4.0, 100.30]])]);
        assert_eq!(carried(1.0, [1, 2], None, &same)[1], own, "at the same offset");
        assert_eq!(Between { lines: [1, 2] }.slope(&one, &AT, 1.0), Err(NoSlope::Missing(2)));
        assert_eq!(Between { lines: [1, 2] }.slope(&same, &AT, 1.0), Err(NoSlope::Together));
    }

    #[test]
    fn of_several_crossings_the_one_nearest_the_inner_edge_counts() {
        // String 1 crosses at 4 (100.10) and at 20 (105.0); string 2 at 7
        // (100.16) and at -9 (90.0). Nearest the inner edge at 1: 4 and 7.
        let site = Strings(vec![(1, vec![[20.0, 105.0], [4.0, 100.10]]), (2, vec![[-9.0, 90.0], [7.0, 100.16]])]);
        assert_eq!(carried(1.0, [1, 2], None, &site)[1], [4.5, 0.17]);
        assert_eq!(Between { lines: [1, 2] }.slope(&site, &AT, 1.0).map(|s| (s * 1e9).round() / 1e9), Ok(0.02));
    }
}
