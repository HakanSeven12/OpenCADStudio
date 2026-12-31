//! The sample dimensions the Dimension Style window draws.

use super::*;

pub(super) fn preview_well<'a>(
    style: Option<DimStyle>,
    arrows: PreviewArrows,
    texts: &PreviewTexts,
    height: Length,
) -> Element<'a, Message> {
    let content: Element<'a, Message> = match style {
        Some(style) => canvas(DimPreview {
            arrows,
            style,
            texts: texts.clone(),
        })
        .width(Fill)
        .height(Fill)
        .into(),
        None => Space::new().into(),
    };
    container(content)
        .width(Fill)
        .height(height)
        .style(preview_style)
        .into()
}

/// The arrowhead names the preview draws at the first and second end and on
/// the leader.
#[derive(Clone, Default)]
pub struct PreviewArrows {
    pub first: String,
    pub second: String,
    pub leader: String,
}

struct DimPreview {
    style: DimStyle,
    arrows: PreviewArrows,
    texts: PreviewTexts,
}

fn aci_rgb(index: i16, true_color: Option<AcadColor>, fallback: Color) -> Color {
    style_color(index, true_color)
        .rgb()
        .map(|(r, g, b)| Color::from_rgb8(r, g, b))
        .unwrap_or(fallback)
}

fn thin(c: Color) -> canvas::Stroke<'static> {
    canvas::Stroke::default().with_color(c).with_width(1.0)
}

/// The sizes, arrows and colours the samples of a preview are drawn with.
struct PreviewPen<'a> {
    s: &'a DimStyle,
    t: &'a PreviewTexts,
    /// The style's size over the nominal one, and the pixels in a unit.
    k: f32,
    px: f32,
    text_h: f32,
    gap: f32,
    first: ArrowKind,
    second: ArrowKind,
    tick: bool,
    tick_first: bool,
    tick_second: bool,
    ink: Color,
    fill: Color,
    object: Color,
    dim_color: Color,
    ext_color: Color,
    text_color: Color,
}

impl PreviewPen<'_> {
    fn sz(&self, v: f64) -> f32 {
        (v.abs() as f32) * self.px
    }

    /// An edge of a sample part.
    fn line(&self, frame: &mut canvas::Frame, a: Point, b: Point) {
        frame.stroke(&canvas::Path::line(a, b), thin(self.object));
    }

    fn draw_text(&self, frame: &mut canvas::Frame, content: &str, at_p: Point, angle: f32) {
        let &Self { s, text_h, gap, ink, dim_color, text_color, .. } = self;
        let width = content.chars().count() as f32 * text_h * 0.6;
        if s.dimtfill != 0 || s.dimgap < 0.0 {
            let pad = gap.max(1.0);
            let rect = |frame: &mut canvas::Frame, fill: bool, color: Color| {
                frame.with_save(|f| {
                    f.translate(iced::Vector::new(at_p.x, at_p.y));
                    f.rotate(angle);
                    let path = canvas::Path::rectangle(
                        Point::new(-width * 0.5 - pad, -text_h * 0.5 - pad),
                        iced::Size::new(width + pad * 2.0, text_h + pad * 2.0),
                    );
                    if fill {
                        f.fill(&path, color);
                    } else {
                        f.stroke(&path, thin(color));
                    }
                });
            };
            if s.dimtfill == 1 {
                rect(frame, true, self.fill);
            } else if s.dimtfill == 2 {
                rect(frame, true, aci_rgb(s.dimtfillclr, s.dimtfillclr_true_color, ink));
            }
            if s.dimgap < 0.0 {
                rect(frame, false, dim_color);
            }
        }
        frame.with_save(|f| {
            f.translate(iced::Vector::new(at_p.x, at_p.y));
            f.rotate(angle);
            f.fill_text(canvas::Text {
                content: content.to_string(),
                position: Point::ORIGIN,
                color: text_color,
                size: iced::Pixels(text_h * 1.25),
                align_x: iced::advanced::text::Alignment::Center,
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        });
    }

    fn draw_arrow(&self, frame: &mut canvas::Frame, tip: Point, dir: (f32, f32), kind: &ArrowKind) {
        let &Self { s, tick, dim_color, .. } = self;
        // `dir` points from the tip back along the dimension line.
        let (dx, dy) = dir;
        let map = |a: f32, b: f32| Point::new(tip.x + dx * a - dy * b, tip.y + dy * a + dx * b);
        if tick {
            let t = self.sz(s.dimtsz);
            frame.stroke(&canvas::Path::line(map(-t * 0.7, t * 0.7), map(t * 0.7, -t * 0.7)), thin(dim_color).with_width(1.6));
            return;
        }
        match kind {
            ArrowKind::None => {}
            ArrowKind::Triangle { size, filled, size_mul } => {
                let a = size * size_mul;
                let path = canvas::Path::new(|p| {
                    p.move_to(map(0.0, 0.0));
                    p.line_to(map(a, a / 6.0));
                    p.line_to(map(a, -a / 6.0));
                    p.close();
                });
                if *filled {
                    frame.fill(&path, dim_color);
                } else {
                    frame.stroke(&path, thin(dim_color));
                }
            }
            ArrowKind::Open { size, half_angle } => {
                let b = size * half_angle.tan();
                frame.stroke(&canvas::Path::line(map(0.0, 0.0), map(*size, b)), thin(dim_color));
                frame.stroke(&canvas::Path::line(map(0.0, 0.0), map(*size, -b)), thin(dim_color));
            }
            ArrowKind::Dot { size, filled } | ArrowKind::Box_ { size, filled } => {
                let r = size * 0.5;
                let path = if matches!(kind, ArrowKind::Dot { .. }) {
                    canvas::Path::circle(tip, r)
                } else {
                    canvas::Path::new(|p| {
                        p.move_to(map(-r, -r));
                        p.line_to(map(r, -r));
                        p.line_to(map(r, r));
                        p.line_to(map(-r, r));
                        p.close();
                    })
                };
                if *filled {
                    frame.fill(&path, dim_color);
                } else {
                    frame.stroke(&path, thin(dim_color));
                }
            }
            ArrowKind::Tick { size, width } => {
                frame.stroke(
                    &canvas::Path::line(map(-size, *size), map(*size, -size)),
                    thin(dim_color).with_width(if *width > 0.0 { 2.4 } else { 1.0 }),
                );
            }
            ArrowKind::Origin { size, .. } => {
                frame.stroke(&canvas::Path::circle(tip, size * 0.5), thin(dim_color));
            }
            ArrowKind::Datum { size, filled } => {
                let path = canvas::Path::new(|p| {
                    p.move_to(map(0.0, size * 0.58));
                    p.line_to(map(0.0, -size * 0.58));
                    p.line_to(map(*size, 0.0));
                    p.close();
                });
                if *filled {
                    frame.fill(&path, dim_color);
                } else {
                    frame.stroke(&path, thin(dim_color));
                }
            }
            ArrowKind::Custom { size, .. } => {
                frame.stroke(&canvas::Path::circle(map(size * 0.5, 0.0), size * 0.5), thin(dim_color));
            }
        }
    }

    /// A linear dimension between two points of the part, its line
    /// `offset` away along the unit normal `n`.
    fn linear(
        &self,
        frame: &mut canvas::Frame,
        pa: Point,
        pb: Point,
        n: (f32, f32),
        offset: f32,
        content: &str,
    ) {
        let &Self { s, k, px, text_h, gap, tick_first, tick_second, dim_color, ext_color, .. } = self;
        let nn = (n.0, -n.1);
        let off = offset * k * px;
        let la = Point::new(pa.x + nn.0 * off, pa.y + nn.1 * off);
        let lb = Point::new(pb.x + nn.0 * off, pb.y + nn.1 * off);
        let exe = self.sz(s.dimexe);
        let exo = self.sz(s.dimexo);
        for (on, p, l) in [(!s.dimse1, pa, la), (!s.dimse2, pb, lb)] {
            if !on {
                continue;
            }
            let start = if s.dimfxlon {
                let len = self.sz(s.dimfxl);
                Point::new(l.x - nn.0 * len, l.y - nn.1 * len)
            } else {
                Point::new(p.x + nn.0 * exo, p.y + nn.1 * exo)
            };
            let end = Point::new(l.x + nn.0 * exe, l.y + nn.1 * exe);
            frame.stroke(&canvas::Path::line(start, end), thin(ext_color));
        }
        let len = ((lb.x - la.x).powi(2) + (lb.y - la.y).powi(2)).sqrt().max(1.0);
        let u = ((lb.x - la.x) / len, (lb.y - la.y) / len);
        let mid = Point::new((la.x + lb.x) * 0.5, (la.y + lb.y) * 0.5);
        let mut angle = u.1.atan2(u.0);
        if angle > std::f32::consts::FRAC_PI_2 || angle < -std::f32::consts::FRAC_PI_2 {
            angle += std::f32::consts::PI;
        }
        let horizontal_text = s.dimtih;
        let text_angle = if horizontal_text { 0.0 } else { angle };
        let width = content.chars().count() as f32 * text_h * 0.6;
        let above = s.dimtad != 0;
        let lift = if above { text_h * 0.5 + gap.max(1.0) } else { 0.0 };
        // Text above the line sits on its outer side.
        let text_at = Point::new(mid.x + nn.0 * lift, mid.y + nn.1 * lift);
        let break_half = if above { 0.0 } else { width * 0.5 + gap.max(2.0) };
        let ext_1 = if tick_first { self.sz(s.dimdle) } else { 0.0 };
        let ext_2 = if tick_second { self.sz(s.dimdle) } else { 0.0 };
        let p0 = Point::new(la.x - u.0 * ext_1, la.y - u.1 * ext_1);
        let p3 = Point::new(lb.x + u.0 * ext_2, lb.y + u.1 * ext_2);
        let m1 = Point::new(mid.x - u.0 * break_half, mid.y - u.1 * break_half);
        let m2 = Point::new(mid.x + u.0 * break_half, mid.y + u.1 * break_half);
        if !s.dimsd1 {
            frame.stroke(&canvas::Path::line(p0, m1), thin(dim_color));
        }
        if !s.dimsd2 {
            frame.stroke(&canvas::Path::line(m2, p3), thin(dim_color));
        }
        self.draw_arrow(frame, la, u, &self.first);
        self.draw_arrow(frame, lb, (-u.0, -u.1), &self.second);
        self.draw_text(frame, content, text_at, text_angle);
    }

    /// Draw `sample`; `at` is the place of a nominal point in its cell.
    fn sample(&self, frame: &mut canvas::Frame, sample: u8, at: impl Fn(f32, f32) -> Point) {
        let &Self { t, k, px, text_h, object, dim_color, .. } = self;
        match sample {
            // Linear: a plate with a hole, its lower edge dimensioned
            // underneath.
            0 => {
                let (a, b, c, d) = (at(6.0, 9.0), at(28.0, 9.0), at(28.0, 19.0), at(6.0, 19.0));
                for (from, to) in [(a, b), (b, c), (c, d), (d, a)] {
                    self.line(frame, from, to);
                }
                frame.stroke(&canvas::Path::circle(at(17.0, 14.0), 2.5 * k * px), thin(object));
                self.linear(frame, a, b, (0.0, -1.0), 5.0, &t.horizontal);
            }
            // Aligned: a falling edge, dimensioned on its upper side.
            1 => {
                let (a, b) = (at(8.0, 22.0), at(26.0, 8.0));
                self.line(frame, a, b);
                let len = (18.0_f32 * 18.0 + 14.0 * 14.0).sqrt();
                self.linear(frame, a, b, (14.0 / len, 18.0 / len), 5.0, &t.aligned);
            }
            // Radius: a circle, the leader from its centre rising through
            // the edge, the text at the leader's end.
            2 => {
                let c = at(12.0, 12.0);
                let r = 8.0 * k * px;
                frame.stroke(&canvas::Path::circle(c, r), thin(object));
                let dir = (30.0_f32.to_radians().cos(), -30.0_f32.to_radians().sin());
                let edge = Point::new(c.x + dir.0 * r, c.y + dir.1 * r);
                let reach = r + 6.0 * k * px;
                let out = Point::new(c.x + dir.0 * reach, c.y + dir.1 * reach);
                frame.stroke(&canvas::Path::line(c, out), thin(dim_color));
                self.draw_arrow(frame, edge, (-dir.0, -dir.1), &self.first);
                let width = t.radius.chars().count() as f32 * text_h * 0.6;
                self.draw_text(
                    frame,
                    &t.radius,
                    Point::new(out.x + width * 0.5 + 2.0, out.y),
                    0.0,
                );
            }
            // Angular: two edges from a corner, the arc between them.
            _ => {
                let v0 = at(6.0, 7.0);
                let (a1, a2) = (0.0_f32, 45.0_f32.to_radians());
                let arm = 22.0 * k * px;
                for angle in [a1, a2] {
                    self.line(frame, v0, Point::new(v0.x + arm * angle.cos(), v0.y - arm * angle.sin()));
                }
                let ar = 15.0 * k * px;
                frame.stroke(
                    &canvas::Path::new(|p| {
                        p.arc(canvas::path::Arc {
                            center: v0,
                            radius: ar,
                            start_angle: iced::Radians(-a2),
                            end_angle: iced::Radians(-a1),
                        });
                    }),
                    thin(dim_color),
                );
                let e1 = Point::new(v0.x + ar * a1.cos(), v0.y - ar * a1.sin());
                let e2 = Point::new(v0.x + ar * a2.cos(), v0.y - ar * a2.sin());
                // Each arrow points along the arc, away from the other end.
                self.draw_arrow(frame, e1, (-a1.sin(), -a1.cos()), &self.first);
                self.draw_arrow(frame, e2, (a2.sin(), a2.cos()), &self.second);
                let am = (a1 + a2) * 0.5;
                let outer = ar + text_h * 1.1;
                self.draw_text(
                    frame,
                    &t.angle,
                    Point::new(v0.x + outer * am.cos(), v0.y - outer * am.sin()),
                    0.0,
                );
            }
        }
    }
}

impl canvas::Program<Message> for DimPreview {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let s = &self.style;
        let ink = theme.palette().background.base.text;
        // Each sample is drawn to the style's text height, so the text keeps
        // its size in the well whatever the style's units. The samples a
        // family member is not for are left out (their texts are empty).
        let k = (s.dimtxt.abs().max(1e-9) / 2.5) as f32;
        let t = &self.texts;
        let samples: Vec<u8> = [
            (0u8, &t.horizontal),
            (1, &t.aligned),
            (2, &t.radius),
            (3, &t.angle),
        ]
        .into_iter()
        .filter(|(_, content)| !content.is_empty())
        .map(|(sample, _)| sample)
        .collect();
        if samples.is_empty() {
            return vec![frame.into_geometry()];
        }
        // Side by side, each in a cell of 34 × 30 nominal units at one scale.
        let (span_x, span_y) = (34.0_f32, 30.0_f32);
        let cell = bounds.width / samples.len() as f32;
        let px = (cell / span_x).min(bounds.height / span_y) / k;
        let oy = (bounds.height - span_y * k * px) * 0.5;
        let at = |cell_index: usize, x: f32, y: f32| {
            let ox = cell * cell_index as f32 + (cell - span_x * k * px) * 0.5;
            Point::new(ox + x * k * px, bounds.height - (oy + y * k * px))
        };
        let sz = |v: f64| (v.abs() as f32) * px;
        let arrow = sz(s.dimasz);
        let kind_of = |name: &str| arrow_from_block_name(Some(crate::entities::arrowheads::block_name(name)), arrow);
        let tick = s.dimtsz > 0.0;
        // DIMDLE runs the dimension line past each end drawn with a tick.
        let tick_name = |name: &str| matches!(name, "Oblique" | "Architectural tick");
        let pen = PreviewPen {
            s,
            t,
            k,
            px,
            text_h: sz(s.dimtxt).max(4.0),
            gap: sz(s.dimgap),
            first: kind_of(&self.arrows.first),
            second: if s.dimsah { kind_of(&self.arrows.second) } else { kind_of(&self.arrows.first) },
            tick,
            tick_first: tick || tick_name(&self.arrows.first),
            tick_second: tick
                || tick_name(if s.dimsah { &self.arrows.second } else { &self.arrows.first }),
            ink,
            fill: theme.palette().background.weak.color,
            // The sample parts take the theme's accent, so they read apart from
            // the dimension, extension and text colours the style sets.
            object: theme.palette().primary.base.color.scale_alpha(0.75),
            dim_color: aci_rgb(s.dimclrd, s.dimclrd_true_color, ink),
            ext_color: aci_rgb(s.dimclre, s.dimclre_true_color, ink),
            text_color: aci_rgb(s.dimclrt, s.dimclrt_true_color, ink),
        };
        for (cell_index, sample) in samples.iter().enumerate() {
            pen.sample(&mut frame, *sample, |x, y| at(cell_index, x, y));
        }
        vec![frame.into_geometry()]
    }
}
