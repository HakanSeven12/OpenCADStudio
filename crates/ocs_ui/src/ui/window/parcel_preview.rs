//! The previews of the parcel and marker style windows: three lots of
//! different sizes side by side, a broken lot boundary with a marker at
//! each corner, and a ground section the lot boundaries cross. Each is
//! drawn in the style's own colours, with what the style hides left out.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Theme, Vector};

use crate::ui::message::Message;
use crate::ui::window::parcel_dialogs::{MarkerDesign, StyleDesign, StyleRow, STYLE_COLORS};

/// How a lot's area is filled.
#[derive(Debug, Clone, PartialEq)]
pub enum FillKind {
    Solid,
    /// The pattern's line families, in drawing units.
    Families(Vec<Family>),
}

/// One family of parallel hatch lines (a pattern line), in drawing units.
#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    /// Radians, counter-clockwise.
    pub angle: f32,
    /// A point the first line passes through.
    pub origin: (f32, f32),
    /// The step to the next line: along the line and across it.
    pub shift: f32,
    pub spacing: f32,
    /// Dashes (positive), gaps (negative) and dots (zero); empty is a
    /// continuous line.
    pub dashes: Vec<f32>,
}

/// The drawing units the preview spans across its shorter side when nothing
/// else sets its scale.
const PREVIEW_UNITS: f32 = 50.0;

/// The preview's pixels per drawing unit: one scale for the pattern and the
/// fill band, so they keep their proportion. The pattern's widest repeat
/// takes about 8 px (several lines across a lot), its closest lines at
/// least 3 px apart; a band takes at least 7 px (the lines crossing it
/// along the boundary read as strokes, not dots) and at most a fifth of the preview.
fn preview_scale(unit: f32, fill: Option<&FillKind>, band: Option<f32>) -> f32 {
    let spacings: Vec<f32> = match fill {
        Some(FillKind::Families(f)) => f.iter().map(|f| f.spacing.abs()).filter(|s| *s > 1e-6).collect(),
        _ => Vec::new(),
    };
    let mut k = match spacings.iter().copied().fold(None, |m: Option<f32>, s| Some(m.map_or(s, |m| m.max(s)))) {
        Some(widest) => 8.0 / widest,
        None => unit / PREVIEW_UNITS,
    };
    if let Some(tightest) = spacings.iter().copied().fold(None, |m: Option<f32>, s| Some(m.map_or(s, |m| m.min(s)))) {
        k = k.max(3.0 / tightest);
    }
    if let Some(b) = band.filter(|b| *b > 1e-6) {
        k = k.max(7.0 / b).min(unit * 0.2 / b);
    }
    k
}

/// A parcel style as the lots preview draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParcelLook {
    /// The lot lines' colour, `None` while they are hidden.
    pub segments: Option<Option<Color>>,
    /// The area fill's colour and kind, `None` while it is hidden.
    pub fill: Option<(Option<Color>, FillKind)>,
    /// Only a band this wide (drawing units) along the boundary is filled
    /// (Observe fill distance).
    pub band: Option<f32>,
}

/// A marker style as the previews draw its marker.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerLook {
    /// `None` draws in the theme's text colour.
    pub color: Option<Color>,
    pub visible: bool,
    /// 0 a point, 1 the custom marker, 2 a block, 3 a vertical line.
    pub kind: u8,
    /// The custom marker: 0 dot, 1 blank, 2 plus, 3 x, 4 vertical line.
    pub custom: u8,
    pub circle: bool,
    pub square: bool,
    /// Radians.
    pub rotation: f32,
    /// The marker's half size in pixels at the preview's base size.
    pub radius: f32,
}

/// The colour a component row draws in: a named or index colour, a
/// true colour, or its layer's; `None` for white and by-block (the theme's
/// text colour, so it shows on a light theme too).
fn row_color(d: &StyleDesign, r: &StyleRow) -> Option<Color> {
    let rgb = |(r, g, b): (u8, u8, u8)| Color::from_rgb8(r, g, b);
    let aci = |i: u8| if i == 7 { None } else { crate::ui::color_select::math::aci_rgb(i).map(rgb) };
    let k = STYLE_COLORS.iter().position(|c| crate::t!(*c) == r.color.as_str());
    match k {
        Some(0) => d.layer_colors.iter().find(|l| l.0 == r.layer).and_then(|l| if l.1 == (255, 255, 255) { None } else { Some(rgb(l.1)) }),
        Some(1) => None,
        Some(k) => aci(k as u8 - 1),
        None => match r.color.split(',').map(|v| v.trim().parse::<u8>()).collect::<Result<Vec<_>, _>>() {
            Ok(v) if v.len() == 3 => Some(rgb((v[0], v[1], v[2]))),
            Ok(v) if v.len() == 1 => aci(v[0]),
            _ => None,
        },
    }
}

/// An angle as the hatch rows show it (degrees, d'" , grads, radians),
/// in radians.
fn angle_radians(s: &str) -> f32 {
    // Bearings and the drawing's own convention read as typed entries do.
    if let Some(v) = crate::entities::common::parse_angle(s) {
        return v as f32;
    }
    let s = s.trim();
    let num = |v: &str| v.trim().parse::<f32>().ok();
    if let Some(v) = s.strip_suffix('r').and_then(num) {
        return v;
    }
    if let Some(v) = s.strip_suffix('g').and_then(num) {
        return (v * 0.9).to_radians();
    }
    if let Some((d, rest)) = s.split_once('d') {
        let (m, rest) = rest.split_once('\'').unwrap_or((rest, ""));
        let sec = rest.trim_end_matches('"');
        let deg = num(d).unwrap_or(0.0) + num(m).unwrap_or(0.0) / 60.0 + num(sec).unwrap_or(0.0) / 3600.0;
        return deg.to_radians();
    }
    num(s).unwrap_or(0.0).to_radians()
}

/// A parcel style's look in the plan view.
pub fn parcel_look(d: &StyleDesign) -> ParcelLook {
    let plan = d.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let segments = plan.first().filter(|r| r.visible).map(|r| row_color(d, r));
    let fill = plan.get(1).filter(|r| r.visible).map(|r| (row_color(d, r), fill_kind(d.hatch.first().and_then(|h| h.first()))));
    let number = |v: &str| v.trim().trim_end_matches(['m', '\'']).trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    let band = if d.observe_fill { Some(number(&d.fill_distance).unwrap_or(0.0)) } else { None };
    ParcelLook { segments, fill, band }
}

/// A hatch row's fill: solid, the catalog pattern's line families turned
/// by the row's angle and scaled by its scale, or the user-defined single
/// lines at the row's spacing.
fn fill_kind(h: Option<&crate::ui::window::parcel_dialogs::StyleHatchRow>) -> FillKind {
    let Some(h) = h else {
        return FillKind::Families(vec![Family { angle: std::f32::consts::FRAC_PI_4, origin: (0.0, 0.0), shift: 0.0, spacing: 3.0, dashes: Vec::new() }]);
    };
    let angle = angle_radians(&h.angle);
    let scale = h.scale.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.0);
    if h.pattern == crate::t!("user single") {
        return FillKind::Families(vec![Family { angle, origin: (0.0, 0.0), shift: 0.0, spacing: scale, dashes: Vec::new() }]);
    }
    let Some(entry) = crate::scene::model::hatch_patterns::find(&h.pattern) else {
        return FillKind::Families(vec![Family { angle, origin: (0.0, 0.0), shift: 0.0, spacing: scale, dashes: Vec::new() }]);
    };
    if entry.pat_lines.is_empty() {
        return FillKind::Solid;
    }
    let (sin, cos) = angle.sin_cos();
    FillKind::Families(
        entry
            .pat_lines
            .iter()
            .map(|l| Family {
                angle: l.angle_deg.to_radians() + angle,
                origin: ((l.x0 * cos - l.y0 * sin) * scale, (l.x0 * sin + l.y0 * cos) * scale),
                shift: l.dx * scale,
                spacing: l.dy * scale,
                dashes: l.dashes.iter().map(|v| v * scale).collect(),
            })
            .collect(),
    )
}

/// The pieces of the line from `t0` to `t1` (pixels along it, from the
/// line's own start) that a dash pattern (pixels) draws.
fn dash_pieces(t0: f32, t1: f32, dashes: &[f32]) -> Vec<(f32, f32)> {
    let period: f32 = dashes.iter().map(|d| d.abs()).sum();
    if dashes.is_empty() || period < 0.5 {
        return vec![(t0, t1)];
    }
    let mut out = Vec::new();
    // The period the run starts in.
    let mut start = (t0 / period).floor() * period;
    while start < t1 && out.len() < 2000 {
        let mut at = start;
        for d in dashes {
            let (a, b) = (at, at + d.abs().max(if *d == 0.0 { 1.0 } else { 0.0 }));
            if *d >= 0.0 && b > t0 && a < t1 {
                out.push((a.max(t0), b.min(t1)));
            }
            at += d.abs();
        }
        start += period;
    }
    out
}

/// A marker style's look (its plan marker component).
pub fn marker_look(d: &StyleDesign) -> Option<MarkerLook> {
    let m: &MarkerDesign = d.shape.as_ref()?;
    let row = d.rows.first().and_then(|r| r.first());
    let first = |v: &str| v.split_whitespace().next().and_then(|v| v.trim_end_matches("mm").parse::<f32>().ok());
    // Each size option its own scale: drawing scale and absolute units a
    // steady size, relative to the screen a share of the view, fixed scale
    // the X factor.
    let radius = match m.size_type {
        1 => first(&m.size).map_or(6.0, |p| p * 0.6),
        3 => first(&m.fixed[0]).map_or(5.0, |f| 5.0 * f),
        2 => 6.5,
        _ => 5.0,
    }
    .clamp(2.5, 14.0);
    Some(MarkerLook {
        color: row.and_then(|r| row_color(d, r)),
        visible: row.is_none_or(|r| r.visible),
        kind: m.marker_type,
        custom: m.custom,
        circle: m.circle,
        square: m.square,
        rotation: first(&m.rotation).unwrap_or(0.0).to_radians(),
        radius,
    })
}

fn ink(theme: &Theme, c: Option<Color>) -> Color {
    c.unwrap_or(theme.palette().background.base.text)
}

fn muted(theme: &Theme) -> Color {
    crate::ui::style::readable::muted_text(theme)
}

fn backdrop(frame: &mut Frame, theme: &Theme, size: iced::Size) {
    frame.fill(&Path::rectangle(Point::ORIGIN, size), theme.palette().background.base.color);
}

fn label(frame: &mut Frame, theme: &Theme, at: Point, s: String, size: f32) {
    frame.fill_text(Text {
        content: s,
        position: at,
        color: muted(theme),
        size: iced::Pixels(size),
        align_x: iced::advanced::text::Alignment::Center,
        align_y: iced::alignment::Vertical::Center,
        ..Default::default()
    });
}

/// The part of the line through `p` along `dir` inside a convex polygon
/// (counter-clockwise on screen or not), as parameters along `dir`.
fn clip(poly: &[Point], p: Point, dir: Vector) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
    let n = poly.len();
    let area: f32 = (0..n).map(|i| poly[i].x * poly[(i + 1) % n].y - poly[(i + 1) % n].x * poly[i].y).sum();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        // The edge's inward normal.
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let (nx, ny) = if area > 0.0 { (-ey, ex) } else { (ey, -ex) };
        let num = (p.x - a.x) * nx + (p.y - a.y) * ny;
        let den = dir.x * nx + dir.y * ny;
        if den.abs() < 1e-9 {
            if num < 0.0 {
                return None;
            }
        } else {
            let t = -num / den;
            if den > 0.0 { lo = lo.max(t) } else { hi = hi.min(t) }
        }
    }
    (lo < hi).then_some((lo, hi))
}

/// A convex polygon moved inward by `d` along each edge.
fn inset(poly: &[Point], d: f32) -> Vec<Point> {
    let n = poly.len();
    let area: f32 = (0..n).map(|i| poly[i].x * poly[(i + 1) % n].y - poly[(i + 1) % n].x * poly[i].y).sum();
    let s = if area > 0.0 { 1.0 } else { -1.0 };
    let shifted = |i: usize| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let len = (ex * ex + ey * ey).sqrt().max(1e-6);
        let (nx, ny) = (-ey / len * s * d, ex / len * s * d);
        (Point::new(a.x + nx, a.y + ny), Vector::new(ex, ey))
    };
    (0..n)
        .map(|i| {
            let (p1, d1) = shifted((i + n - 1) % n);
            let (p2, d2) = shifted(i);
            let den = d1.x * d2.y - d1.y * d2.x;
            if den.abs() < 1e-9 {
                return p2;
            }
            let t = ((p2.x - p1.x) * d2.y - (p2.y - p1.y) * d2.x) / den;
            Point::new(p1.x + d1.x * t, p1.y + d1.y * t)
        })
        .collect()
}

fn polygon(poly: &[Point]) -> Path {
    Path::new(|b| {
        b.move_to(poly[0]);
        for p in &poly[1..] {
            b.line_to(*p);
        }
        b.close();
    })
}

/// Three lots of different sizes sharing their side lines, each with its
/// number in the middle.
#[derive(Debug, Clone)]
pub struct ParcelPreview(pub ParcelLook);

impl canvas::Program<Message> for ParcelPreview {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        backdrop(&mut frame, theme, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let at = |x: f32, y: f32| Point::new(w * x, h * y);
        let lots = [
            [at(0.06, 0.20), at(0.33, 0.12), at(0.36, 0.88), at(0.06, 0.88)],
            [at(0.33, 0.12), at(0.64, 0.22), at(0.64, 0.88), at(0.36, 0.88)],
            [at(0.64, 0.22), at(0.94, 0.34), at(0.90, 0.88), at(0.64, 0.88)],
        ];
        let unit = w.min(h);
        let k = preview_scale(unit, self.0.fill.as_ref().map(|f| &f.1), self.0.band);
        if let Some((color, kind)) = &self.0.fill {
            let c = ink(theme, *color);
            let band = self.0.band.map(|d| (d * k).clamp(1.5, unit * 0.2));
            for lot in &lots {
                let inner = band.map(|b| inset(lot, b));
                match kind {
                    FillKind::Solid => {
                        let path = Path::new(|b| {
                            for poly in std::iter::once(&lot[..]).chain(inner.as_deref()) {
                                b.move_to(poly[0]);
                                for p in &poly[1..] {
                                    b.line_to(*p);
                                }
                                b.close();
                            }
                        });
                        frame.fill(&path, canvas::Fill { style: canvas::Style::Solid(c.scale_alpha(0.35)), rule: canvas::fill::Rule::EvenOdd });
                    }
                    FillKind::Families(families) => {
                        let kh = k;
                        let centre = Point::new(w / 2.0, h / 2.0);
                        let stroke = Stroke::default().with_color(c.scale_alpha(0.8)).with_width(1.0);
                        for f in families {
                            if f.spacing.abs() < 1e-6 {
                                continue;
                            }
                            // Screen y points down: angles turn counter-clockwise as drawn.
                            let dir = Vector::new(f.angle.cos(), -f.angle.sin());
                            let across = Vector::new(-f.angle.sin(), -f.angle.cos());
                            let origin = centre + Vector::new(f.origin.0 * kh, -f.origin.1 * kh);
                            let step = dir * (f.shift * kh) + across * (f.spacing * kh);
                            let dashes: Vec<f32> = f.dashes.iter().map(|d| d * kh).collect();
                            // The lines that can cross the lot.
                            let dist = |p: &Point| ((p.x - origin.x) * across.x + (p.y - origin.y) * across.y) / (f.spacing * kh);
                            let (lo, hi) = lot.iter().map(dist).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
                            let (lo, hi) = (lo.min(hi).floor() as i32, lo.max(hi).ceil() as i32);
                            for n in lo..=hi.min(lo + 400) {
                                let p = origin + step * n as f32;
                                let Some((a, b)) = clip(lot, p, dir) else { continue };
                                let mut runs = vec![(a, b)];
                                if let Some((ia, ib)) = inner.as_deref().and_then(|i| clip(i, p, dir)) {
                                    runs = vec![(a, ia), (ib, b)];
                                }
                                for (a, b) in runs.into_iter().filter(|(a, b)| b > a) {
                                    for (a, b) in dash_pieces(a, b, &dashes) {
                                        frame.stroke(&Path::line(p + dir * a, p + dir * b.max(a + 0.8)), stroke);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(color) = self.0.segments {
            let stroke = Stroke::default().with_color(ink(theme, color)).with_width(1.6);
            for lot in &lots {
                frame.stroke(&polygon(lot), stroke);
            }
        }
        let size = (unit * 0.11).clamp(9.0, 15.0);
        for (k, lot) in lots.iter().enumerate() {
            let c = lot.iter().fold(Vector::new(0.0, 0.0), |s, p| s + Vector::new(p.x, p.y)) * 0.25;
            label(&mut frame, theme, Point::new(c.x, c.y), format!("{}", 101 + k), size);
        }
        vec![frame.into_geometry()]
    }
}

/// Draws a marker centred at `c`, `s` its half size.
fn marker(frame: &mut Frame, theme: &Theme, m: &MarkerLook, c: Point, s: f32) {
    if !m.visible {
        return;
    }
    let col = ink(theme, m.color);
    let stroke = Stroke::default().with_color(col).with_width(1.4);
    let (sin, cos) = m.rotation.sin_cos();
    // Turned counter-clockwise as drawn (screen y down).
    let p = |x: f32, y: f32| Point::new(c.x + x * cos + y * sin, c.y - x * sin + y * cos);
    let line = |frame: &mut Frame, a: (f32, f32), b: (f32, f32)| frame.stroke(&Path::line(p(a.0, a.1), p(b.0, b.1)), stroke);
    match m.kind {
        // A point: a small dot.
        0 => frame.fill(&Path::circle(c, 2.0), col),
        // A block: a small filled flag standing on the point.
        2 => {
            frame.fill(&Path::new(|b| {
                b.move_to(p(0.0, 0.0));
                b.line_to(p(0.0, -s * 1.6));
                b.line_to(p(s * 1.1, -s * 1.2));
                b.line_to(p(0.0, -s * 0.8));
                b.close();
            }), col);
        }
        3 => line(frame, (0.0, -s), (0.0, s)),
        _ => {
            match m.custom {
                0 => frame.fill(&Path::circle(c, 1.6), col),
                2 => {
                    line(frame, (-s, 0.0), (s, 0.0));
                    line(frame, (0.0, -s), (0.0, s));
                }
                3 => {
                    line(frame, (-s, -s), (s, s));
                    line(frame, (-s, s), (s, -s));
                }
                4 => line(frame, (0.0, -s), (0.0, s)),
                _ => {}
            }
            if m.circle {
                frame.stroke(&Path::circle(c, s), stroke);
            }
            if m.square {
                frame.stroke(&Path::new(|b| {
                    b.move_to(p(-s, -s));
                    b.line_to(p(s, -s));
                    b.line_to(p(s, s));
                    b.line_to(p(-s, s));
                    b.close();
                }), stroke);
            }
        }
    }
}

/// A lot whose boundary breaks at five corners, a marker on each.
#[derive(Debug, Clone)]
pub struct MarkerPreview(pub MarkerLook);

impl canvas::Program<Message> for MarkerPreview {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        backdrop(&mut frame, theme, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let corners = [(0.14, 0.78), (0.22, 0.24), (0.52, 0.34), (0.66, 0.14), (0.88, 0.48), (0.70, 0.84)].map(|(x, y)| Point::new(w * x, h * y));
        frame.stroke(&polygon(&corners), Stroke::default().with_color(muted(theme)).with_width(1.0));
        let s = self.0.radius * (w.min(h) / 110.0).clamp(1.0, 2.2);
        for c in corners {
            marker(&mut frame, theme, &self.0, c, s);
        }
        vec![frame.into_geometry()]
    }
}

/// A ground section: the ground line, the lot boundaries it crosses
/// dropped to the datum, the parcel segments' marker where each crosses.
#[derive(Debug, Clone)]
pub struct SectionPreview {
    /// `None`: no markers (the caption says so).
    pub marker: Option<MarkerLook>,
    pub caption: String,
}

impl canvas::Program<Message> for SectionPreview {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: iced::mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        backdrop(&mut frame, theme, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let faint = muted(theme).scale_alpha(0.35);
        for k in 1..4 {
            let y = h * 0.18 * k as f32 + h * 0.05;
            frame.stroke(&Path::line(Point::new(w * 0.04, y), Point::new(w * 0.96, y)), Stroke::default().with_color(faint).with_width(1.0));
        }
        let datum = h * 0.78;
        let ground = |x: f32| h * (0.52 - 0.14 * (x * 5.2).sin() * (1.0 - x * 0.4) + 0.08 * x);
        let path = Path::new(|b| {
            b.move_to(Point::new(w * 0.04, ground(0.04)));
            for i in 1..=40 {
                let x = 0.04 + 0.92 * i as f32 / 40.0;
                b.line_to(Point::new(w * x, ground(x)));
            }
        });
        frame.stroke(&path, Stroke::default().with_color(theme.palette().primary.base.color).with_width(1.6));
        frame.stroke(&Path::line(Point::new(w * 0.04, datum), Point::new(w * 0.96, datum)), Stroke::default().with_color(muted(theme)).with_width(1.0));
        let dash = Stroke { line_dash: canvas::LineDash { segments: &[3.0, 3.0], offset: 0 }, ..Stroke::default().with_color(muted(theme)).with_width(1.0) };
        let s = self.marker.as_ref().map_or(0.0, |m| m.radius * (w.min(h) / 110.0).clamp(1.0, 2.2));
        for x in [0.24, 0.47, 0.73] {
            let top = Point::new(w * x, ground(x));
            frame.stroke(&Path::line(top, Point::new(top.x, datum)), dash);
            if let Some(m) = &self.marker {
                marker(&mut frame, theme, m, top, s);
            }
        }
        if self.marker.is_none() {
            label(&mut frame, theme, Point::new(w / 2.0, h * 0.9), self.caption.clone(), 10.0);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_and_insets() {
        assert!((angle_radians("90") - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((angle_radians("28d30'0\"") - 28.5f32.to_radians()).abs() < 1e-5);
        assert!((angle_radians("1.5r") - 1.5).abs() < 1e-6);
        let sq = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0), Point::new(0.0, 10.0)];
        let i = inset(&sq, 2.0);
        assert!((i[0].x - 2.0).abs() < 1e-4 && (i[0].y - 2.0).abs() < 1e-4);
        assert_eq!(clip(&sq, Point::new(-5.0, 5.0), Vector::new(1.0, 0.0)), Some((5.0, 15.0)));
        assert_eq!(dash_pieces(0.0, 10.0, &[3.0, -2.0]), vec![(0.0, 3.0), (5.0, 8.0)]);
        assert_eq!(dash_pieces(1.0, 4.0, &[]), vec![(1.0, 4.0)]);
        // A 2-unit band with lines 8 units apart: the band is 7 px, the lines
        // 28 px apart (same proportion as in the drawing).
        let lines = FillKind::Families(vec![Family { angle: 0.0, origin: (0.0, 0.0), shift: 0.0, spacing: 8.0, dashes: Vec::new() }]);
        assert!((preview_scale(110.0, Some(&lines), Some(2.0)) - 3.5).abs() < 1e-6);
        assert!((preview_scale(110.0, Some(&lines), None) - 1.0).abs() < 1e-6);
    }
}
