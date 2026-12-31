//! Transition curves: the only place their shapes are worked out.
//!
//! Every shape has one law. Most give the curvature along the curve,
//! `k(s) = k0 + (k1 - k0) f(s / L)`, and so run between any two radii.
//! The others are given as an offset `y(x)` from the tangent at their
//! straight end, and so run only from or to a straight. A shape whose law
//! is not known here is kept by its code and is never worked out as
//! another shape.
//!
//! A new shape needs a law here and nothing else: the report, the set-out
//! table and the reading of a drawing ask this module for every number.

use std::f64::consts::PI;
use std::fmt;

/// The shape of a transition, with the code a drawing stores for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Curvature in proportion to the length along it (256).
    Clothoid,
    /// `y'' = (1 - cos(pi x / X)) / (2R)` from the straight, with
    /// `X = L - (1/3 - 3/(2 pi^2)) / 8 * L^3 / R^2` (257).
    SineHalfWave,
    /// `y = x^3 / (6 R X)` from the straight, with `X + X^3 / (40 R^2) = L` (258).
    JapaneseCubic,
    /// Curvature `3t^2 - 2t^3` of the change, `t` the part of the length (259).
    Bloss,
    /// `y = x^3 / (6 R L)` from the straight, out to a length along the
    /// curve of `L` (260).
    CubicParabola,
    /// Curvature `t - sin(2 pi t) / (2 pi)` of the change (261).
    Sinusoidal,
    /// Curvature `2t^2` of the change to half way, then `1 - 2(1-t)^2` (262).
    Biquadratic,
    /// A code whose law is not known here.
    Unknown(i32),
}

/// How a shape is defined.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Law {
    /// The curvature changes along the length.
    Along(Change),
    /// An offset from the tangent at the straight end.
    Offset,
}

/// How the curvature changes along the length of a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Even,
    Bloss,
    Sinusoidal,
    Biquadratic,
}

impl Change {
    /// The part of the change of curvature reached at `t` of the length.
    fn part(self, t: f64) -> f64 {
        match self {
            Change::Even => t,
            Change::Bloss => 3.0 * t * t - 2.0 * t.powi(3),
            Change::Sinusoidal => t - (2.0 * PI * t).sin() / (2.0 * PI),
            Change::Biquadratic => if t <= 0.5 { 2.0 * t * t } else { 1.0 - 2.0 * (1.0 - t).powi(2) },
        }
    }

    /// The integral of [`part`](Self::part) from 0 to `t`.
    fn integral(self, t: f64) -> f64 {
        match self {
            Change::Even => t * t / 2.0,
            Change::Bloss => t.powi(3) - t.powi(4) / 2.0,
            Change::Sinusoidal => t * t / 2.0 + ((2.0 * PI * t).cos() - 1.0) / (4.0 * PI * PI),
            Change::Biquadratic => {
                if t <= 0.5 {
                    2.0 * t.powi(3) / 3.0
                } else {
                    // 1/12 to half way, then t - 1/2 less the part not
                    // yet turned: 2/3 ((1-t)^3 - 1/8).
                    1.0 / 12.0 + (t - 0.5) + 2.0 / 3.0 * ((1.0 - t).powi(3) - 0.125)
                }
            }
        }
    }
}

impl Shape {
    /// Every shape whose law is known.
    pub const KNOWN: [Shape; 7] = [
        Shape::Clothoid,
        Shape::SineHalfWave,
        Shape::JapaneseCubic,
        Shape::Bloss,
        Shape::CubicParabola,
        Shape::Sinusoidal,
        Shape::Biquadratic,
    ];

    /// The shape a drawing's code stands for.
    pub fn from_code(code: i32) -> Shape {
        match code {
            256 => Shape::Clothoid,
            257 => Shape::SineHalfWave,
            258 => Shape::JapaneseCubic,
            259 => Shape::Bloss,
            260 => Shape::CubicParabola,
            261 => Shape::Sinusoidal,
            262 => Shape::Biquadratic,
            other => Shape::Unknown(other),
        }
    }

    /// The code a drawing stores for the shape.
    pub fn code(self) -> i32 {
        match self {
            Shape::Clothoid => 256,
            Shape::SineHalfWave => 257,
            Shape::JapaneseCubic => 258,
            Shape::Bloss => 259,
            Shape::CubicParabola => 260,
            Shape::Sinusoidal => 261,
            Shape::Biquadratic => 262,
            Shape::Unknown(code) => code,
        }
    }

    /// The name of the shape in a report.
    pub fn name(self) -> String {
        match self {
            Shape::Clothoid => "clothoid".into(),
            Shape::SineHalfWave => "sine half-wave".into(),
            Shape::JapaneseCubic => "Japanese cubic".into(),
            Shape::Bloss => "Bloss".into(),
            Shape::CubicParabola => "cubic parabola".into(),
            Shape::Sinusoidal => "sinusoidal".into(),
            Shape::Biquadratic => "biquadratic".into(),
            Shape::Unknown(code) => format!("unknown ({code})"),
        }
    }

    /// Whether the shape runs between two radii, not only from or to a straight.
    pub fn between_radii(self) -> bool {
        matches!(self.law(), Some(Law::Along(_)))
    }

    fn law(self) -> Option<Law> {
        Some(match self {
            Shape::Clothoid => Law::Along(Change::Even),
            Shape::Bloss => Law::Along(Change::Bloss),
            Shape::Sinusoidal => Law::Along(Change::Sinusoidal),
            Shape::Biquadratic => Law::Along(Change::Biquadratic),
            Shape::SineHalfWave | Shape::JapaneseCubic | Shape::CubicParabola => Law::Offset,
            Shape::Unknown(_) => return None,
        })
    }
}

/// The coefficient `a` of the sine half-wave's `X = L - a L^3 / R^2`.
const SINE_HALF_WAVE_X: f64 = (1.0 / 3.0 - 1.5 / (PI * PI)) / 8.0;

/// Why a transition cannot be worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransitionError {
    /// The shape's law is not known here.
    UnknownShape(i32),
    /// The shape is given from a straight, and neither end is straight.
    BetweenTwoRadii(Shape),
    /// Both ends are straight: the shape given from a straight needs a radius.
    NoRadius(Shape),
    /// The length is not a positive number.
    BadLength(f64),
    /// A number is not a real number.
    NotFinite,
    /// The length is too long for the radius in this shape.
    TooLong(Shape),
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransitionError::UnknownShape(code) => write!(f, "the transition shape {code} is not known"),
            TransitionError::BetweenTwoRadii(shape) => {
                write!(f, "a {} transition runs from or to a straight, not between two radii", shape.name())
            }
            TransitionError::NoRadius(shape) => write!(f, "a {} transition needs a radius at one end", shape.name()),
            TransitionError::BadLength(length) => write!(f, "the transition length {length} is not a positive number"),
            TransitionError::NotFinite => write!(f, "a number of the transition is not a real number"),
            TransitionError::TooLong(shape) => write!(f, "the {} transition is too long for its radius", shape.name()),
        }
    }
}

impl std::error::Error for TransitionError {}

/// A place on a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// East and north.
    pub point: [f64; 2],
    /// The direction of travel, in radians counter-clockwise from east.
    pub heading: f64,
    /// The curvature, positive turning left.
    pub curvature: f64,
}

/// A transition placed in the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// The shape.
    pub shape: Shape,
    /// The length its law is given with: along the curve, except where the
    /// shape's law says otherwise (the sine half-wave and the Japanese cubic
    /// run a little past or short of it).
    pub length: f64,
    /// The curvature its law starts from, positive turning left.
    pub k_start: f64,
    /// The curvature its law runs to, positive turning left.
    pub k_end: f64,
    /// East and north of its start.
    pub start: [f64; 2],
    /// The direction of travel at its start, in radians counter-clockwise from east.
    pub heading: f64,
    /// The law of its shape.
    law: Law,
    /// For a shape given from a straight: where along the tangent it ends.
    x_end: f64,
    /// For a shape given from a straight: its length along the curve.
    arc: f64,
}

impl Transition {
    /// A transition of `shape` and `length` from `start` on `heading`, its
    /// curvature running from `k_start` to `k_end` (positive to the left).
    pub fn new(
        shape: Shape,
        length: f64,
        k_start: f64,
        k_end: f64,
        start: [f64; 2],
        heading: f64,
    ) -> Result<Transition, TransitionError> {
        let Some(law) = shape.law() else {
            return Err(TransitionError::UnknownShape(shape.code()));
        };
        if ![length, k_start, k_end, start[0], start[1], heading].iter().all(|v| v.is_finite()) {
            return Err(TransitionError::NotFinite);
        }
        if length <= 0.0 {
            return Err(TransitionError::BadLength(length));
        }
        let mut made = Transition { shape, length, k_start, k_end, start, heading, law, x_end: 0.0, arc: length };
        if let Law::Offset = law {
            let k = match (k_start == 0.0, k_end == 0.0) {
                (true, false) => k_end,
                (false, true) => k_start,
                (true, true) => return Err(TransitionError::NoRadius(shape)),
                (false, false) => return Err(TransitionError::BetweenTwoRadii(shape)),
            };
            let radius = 1.0 / k.abs();
            made.x_end = match shape {
                Shape::SineHalfWave => {
                    if 3.0 * SINE_HALF_WAVE_X * length * length >= radius * radius {
                        return Err(TransitionError::TooLong(shape));
                    }
                    length - SINE_HALF_WAVE_X * length.powi(3) / (radius * radius)
                }
                Shape::JapaneseCubic => {
                    // X + X^3 / (40 R^2) = L rises with X: Newton from L.
                    let mut x = length;
                    for _ in 0..100 {
                        let step = (x + x.powi(3) / (40.0 * radius * radius) - length) / (1.0 + 3.0 * x * x / (40.0 * radius * radius));
                        x -= step;
                        if step.abs() <= 1e-15 * length {
                            break;
                        }
                    }
                    x
                }
                _ => {
                    // The cubic parabola ends where its length along the curve is L.
                    let mut x = length;
                    for _ in 0..100 {
                        let step = (made.offset_arc(x) - length) / (1.0 + made.offset_slope(x).powi(2)).sqrt();
                        x -= step;
                        if step.abs() <= 1e-15 * length {
                            break;
                        }
                    }
                    x
                }
            };
            made.arc = made.offset_arc(made.x_end);
        }
        Ok(made)
    }

    /// The radius of the shapes given from a straight.
    fn offset_radius(&self) -> f64 {
        1.0 / if self.k_start == 0.0 { self.k_end } else { self.k_start }.abs()
    }

    /// The offset from the tangent at the straight end, `x` along it.
    fn offset_y(&self, x: f64) -> f64 {
        let r = self.offset_radius();
        let big_x = self.x_end;
        match self.shape {
            Shape::JapaneseCubic => x.powi(3) / (6.0 * r * big_x),
            Shape::CubicParabola => x.powi(3) / (6.0 * r * self.length),
            _ => (x * x / 2.0 - big_x * big_x / (PI * PI) * (1.0 - (PI * x / big_x).cos())) / (2.0 * r),
        }
    }

    /// The slope `y'` of the offset.
    fn offset_slope(&self, x: f64) -> f64 {
        let r = self.offset_radius();
        let big_x = self.x_end;
        match self.shape {
            Shape::JapaneseCubic => x * x / (2.0 * r * big_x),
            Shape::CubicParabola => x * x / (2.0 * r * self.length),
            _ => (x - big_x / PI * (PI * x / big_x).sin()) / (2.0 * r),
        }
    }

    /// The second derivative `y''` of the offset.
    fn offset_bend(&self, x: f64) -> f64 {
        let r = self.offset_radius();
        let big_x = self.x_end;
        match self.shape {
            Shape::JapaneseCubic => x / (r * big_x),
            Shape::CubicParabola => x / (r * self.length),
            _ => (1.0 - (PI * x / big_x).cos()) / (2.0 * r),
        }
    }

    /// The length along the curve from the straight end out to `x`.
    fn offset_arc(&self, x: f64) -> f64 {
        integrate(|u| (1.0 + self.offset_slope(u).powi(2)).sqrt(), 0.0, x)
    }

    /// The `x` at a length `u` along the curve from the straight end.
    fn offset_x_at(&self, u: f64) -> f64 {
        let mut x = u.min(self.x_end);
        for _ in 0..50 {
            let step = (self.offset_arc(x) - u) / (1.0 + self.offset_slope(x).powi(2)).sqrt();
            x -= step;
            if step.abs() <= 1e-14 * (1.0 + u) {
                break;
            }
        }
        x
    }

    /// The same transition started at `start` on `heading`.
    pub fn placed(&self, start: [f64; 2], heading: f64) -> Transition {
        Transition { start, heading, ..*self }
    }

    /// The transition's length along the curve.
    pub fn arc_length(&self) -> f64 {
        self.arc
    }

    /// The place at a length `s` along the curve from the start.
    pub fn at(&self, s: f64) -> Place {
        let s = s.clamp(0.0, self.arc);
        match self.law {
            Law::Along(change) => {
                let (k0, k1, length) = (self.k_start, self.k_end, self.length);
                let heading = |d: f64| self.heading + k0 * d + (k1 - k0) * length * change.integral(d / length);
                // Split at half way, where the biquadratic changes its law.
                let half = (length / 2.0).min(s);
                let mut x = integrate(|d| heading(d).cos(), 0.0, half);
                let mut y = integrate(|d| heading(d).sin(), 0.0, half);
                if s > half {
                    x += integrate(|d| heading(d).cos(), half, s);
                    y += integrate(|d| heading(d).sin(), half, s);
                }
                Place {
                    point: [self.start[0] + x, self.start[1] + y],
                    heading: heading(s),
                    curvature: k0 + (k1 - k0) * change.part(s / length),
                }
            }
            Law::Offset => {
                let inward = self.k_start == 0.0;
                let turn = if inward { self.k_end } else { self.k_start }.signum();
                let local = |u: f64| {
                    let x = self.offset_x_at(u);
                    let slope = self.offset_slope(x);
                    let bend = self.offset_bend(x) / (1.0 + slope * slope).powf(1.5);
                    (x, self.offset_y(x), slope.atan(), bend)
                };
                let rotate = |p: (f64, f64), angle: f64| {
                    let (c, si) = (angle.cos(), angle.sin());
                    (p.0 * c - p.1 * si, p.0 * si + p.1 * c)
                };
                if inward {
                    let (x, y, angle, bend) = local(s);
                    let (dx, dy) = rotate((x, turn * y), self.heading);
                    Place {
                        point: [self.start[0] + dx, self.start[1] + dy],
                        heading: self.heading + turn * angle,
                        curvature: turn * bend,
                    }
                } else {
                    // Walked back from its straight end, which is turned
                    // the other way.
                    let (x_far, y_far, angle_far, _) = local(self.arc);
                    let heading_end = self.heading + turn * angle_far;
                    let back = heading_end + PI;
                    let (fx, fy) = rotate((x_far, -turn * y_far), back);
                    let end = [self.start[0] - fx, self.start[1] - fy];
                    let (x, y, angle, bend) = local(self.arc - s);
                    let (dx, dy) = rotate((x, -turn * y), back);
                    Place {
                        point: [end[0] + dx, end[1] + dy],
                        heading: heading_end - turn * angle,
                        curvature: turn * bend,
                    }
                }
            }
        }
    }

    /// The direction at a length `s` along a shape given along the curve,
    /// without working out the place: none for a shape given from a
    /// straight.
    pub fn heading_at(&self, s: f64) -> Option<f64> {
        let Law::Along(change) = self.law else { return None };
        let s = s.clamp(0.0, self.arc);
        Some(self.heading + self.k_start * s + (self.k_end - self.k_start) * self.length * change.integral(s / self.length))
    }

    /// The place at the end.
    pub fn end(&self) -> Place {
        self.at(self.arc)
    }

    /// The turn from start to end, positive to the left.
    pub fn turn(&self) -> f64 {
        self.end().heading - self.heading
    }

    /// The radius of the curve itself at each end: none where it is straight.
    pub fn end_radii(&self) -> (Option<f64>, Option<f64>) {
        let radius = |k: f64| (k.abs() > 1e-15).then(|| 1.0 / k.abs());
        (radius(self.at(0.0).curvature), radius(self.end().curvature))
    }

    /// The parameter A of a clothoid: `A^2 = L / (change of curvature)`.
    pub fn parameter_a(&self) -> Option<f64> {
        let change = (self.k_end - self.k_start).abs();
        (self.shape == Shape::Clothoid && change > 0.0).then(|| (self.length / change).sqrt())
    }

    /// Where the curved end stands from the straight end, along the tangent
    /// there (X) and square to it towards the curve (Y), with the shift of
    /// the circle it joins and its tangent extension (X less R sin of the
    /// turn). None between two radii, where neither end is straight.
    pub fn from_straight(&self) -> Option<FromStraight> {
        let inward = self.k_start == 0.0 && self.k_end != 0.0;
        let outward = self.k_end == 0.0 && self.k_start != 0.0;
        if !inward && !outward {
            return None;
        }
        let (straight, curved) = if inward { (self.at(0.0), self.end()) } else { (self.end(), self.at(0.0)) };
        let k = if inward { self.k_end } else { self.k_start };
        let direction = if inward { straight.heading } else { straight.heading + PI };
        let (dx, dy) = (curved.point[0] - straight.point[0], curved.point[1] - straight.point[1]);
        let along = dx * direction.cos() + dy * direction.sin();
        let across = (-dx * direction.sin() + dy * direction.cos()).abs();
        let turn = self.turn().abs();
        let radius = 1.0 / k.abs();
        Some(FromStraight {
            x: along,
            y: across,
            shift: across - radius * (1.0 - turn.cos()),
            tangent_extension: along - radius * turn.sin(),
        })
    }
}

/// A transition measured from its straight end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FromStraight {
    /// Along the tangent at the straight end.
    pub x: f64,
    /// Square to that tangent, towards the curve.
    pub y: f64,
    /// How far the circle it joins stands in from the tangent.
    pub shift: f64,
    /// From the straight end along the tangent to opposite the circle's centre.
    pub tangent_extension: f64,
}

/// The integral of `f` over `[a, b]`: five-point Gauss-Legendre on panels
/// of at most a metre.
fn integrate(f: impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    const X: [f64; 5] = [-0.906_179_845_938_664, -0.538_469_310_105_683_1, 0.0, 0.538_469_310_105_683_1, 0.906_179_845_938_664];
    const W: [f64; 5] = [0.236_926_885_056_189_1, 0.478_628_670_499_366_5, 0.568_888_888_888_888_9, 0.478_628_670_499_366_5, 0.236_926_885_056_189_1];
    if b <= a {
        return 0.0;
    }
    let panels = ((b - a).ceil() as usize).clamp(4, 100_000);
    let h = (b - a) / panels as f64;
    (0..panels)
        .map(|i| {
            let c = a + (i as f64 + 0.5) * h;
            X.iter().zip(W).map(|(x, w)| w * f(c + x * h / 2.0)).sum::<f64>() * h / 2.0
        })
        .sum()
}
