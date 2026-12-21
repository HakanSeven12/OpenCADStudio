//! Top view stays north-up even when the elevation or section reverses.
use super::{send, Event, IfcPlanDialog, Message};
use iced::widget::{canvas, Action};
use iced::{mouse, Color, Point, Rectangle, Size};
pub(super) struct Locator<'a>(pub &'a IfcPlanDialog);
#[derive(Default)]
pub struct Drag(Option<Handle>);

#[derive(Clone, Copy)]
enum Handle {
    Line { cut: bool, delta: f64 },
    Rotate { initial: f64, bearing: f64 },
}

// All distances here are in screen pixels. Both arrows point to the
// visible half of the section, including after a reversal.
fn bearing(p: Point, bounds: Rectangle) -> Option<f64> {
    let x = f64::from(p.x - bounds.width * 0.5);
    let y = f64::from(bounds.height * 0.5 - p.y);
    (x.hypot(y) > 5.).then(|| y.atan2(x).to_degrees())
}

fn wings(height: f32, width: f32, cut: f32) -> [f32; 2] {
    let r = height.min(width) * 0.5;
    let u = ((r - 9.).powi(2) - cut.powi(2))
        .max(0.)
        .sqrt()
        .clamp(18., 49.);
    [-u, u]
}

impl canvas::Program<Message> for Locator<'_> {
    type State = Drag;
    fn update(
        &self,
        drag: &mut Drag,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        use mouse::{Button, Event as Mouse};
        let dialog = self.0;
        if dialog.pending {
            drag.0 = None;
            return None;
        }
        let v = dialog.vertical?;
        let (cut, d) = dialog.elevations()?;
        let [x, y] = v.right();
        let unit = 2. * dialog.radius / f64::from(bounds.height.min(bounds.width).max(1.));
        let offset = |p: Point| {
            (f64::from(p.x - bounds.width / 2.) * y + f64::from(p.y - bounds.height / 2.) * x)
                * unit
        };
        let change = match event {
            canvas::Event::Mouse(Mouse::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let t = offset(p);
                let u =
                    (p.x - bounds.width / 2.) * x as f32 - (p.y - bounds.height / 2.) * y as f32;
                let a = (cut / unit) as f32;
                if wings(bounds.height, bounds.width, a)
                    .iter()
                    .any(|w| (u - *w).abs() <= 11.)
                    && (-24.0..=6.0).contains(&((t - cut) / unit))
                {
                    drag.0 = Some(Handle::Rotate {
                        initial: v.angle,
                        bearing: bearing(p, bounds)?,
                    });
                    return Some(Action::request_redraw().and_capture());
                }
                let top = !v.elevation && (t - cut).abs() <= (t - cut + d).abs();
                let delta = if top { cut - t } else { cut - d - t };
                let delta = if delta.abs() < unit * 8. { delta } else { 0. };
                drag.0 = Some(Handle::Line { cut: top, delta });
                if top {
                    Event::MoveCut((t + delta).clamp(dialog.span[0], dialog.span[1]))
                } else {
                    Event::MoveBottom((t + delta).min(cut - 0.01))
                }
            }
            canvas::Event::Mouse(Mouse::CursorMoved { position }) => {
                let p = cursor.land().position().unwrap_or(*position);
                let p = Point::new(p.x - bounds.x, p.y - bounds.y);
                match drag.0? {
                    Handle::Rotate {
                        initial,
                        bearing: start,
                    } => {
                        let angle = initial + bearing(p, bounds)? - start;
                        Event::Rotate((angle * 10.).round().rem_euclid(3600.) / 10.)
                    }
                    Handle::Line { cut: top, delta } => {
                        let t = offset(p) + delta;
                        if top {
                            Event::MoveCut(t.clamp(dialog.span[0], dialog.span[1]))
                        } else {
                            Event::MoveBottom(t.min(cut - 0.01))
                        }
                    }
                }
            }
            canvas::Event::Mouse(Mouse::ButtonReleased(Button::Left))
            | canvas::Event::Window(iced::window::Event::Unfocused)
                if drag.0.take().is_some() =>
            {
                Event::Release
            }
            _ => return None,
        };
        Some(Action::publish(send(change)).and_capture())
    }
    fn mouse_interaction(
        &self,
        drag: &Drag,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if drag.0.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Drag,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, b.size());
        let Some(v) = self.0.vertical else {
            return vec![];
        };
        let Some((cut, depth)) = self.0.elevations() else {
            return vec![];
        };
        let [x, y] = v.right().map(|t| t as f32);
        let s = b.height.min(b.width) / (2. * self.0.radius as f32);
        let pt = |u: f32, h: f32| {
            Point::new(b.width / 2. + x * u + y * h, b.height / 2. - y * u + x * h)
        };
        let a = cut as f32 * s;
        let bottom = (cut - depth) as f32 * s;
        let orange = Color::from_rgb8(255, 181, 99);
        let blue = Color::from_rgb8(89, 200, 248);
        let stroke = |c, w| canvas::Stroke::default().with_color(c).with_width(w);
        f.fill(
            &canvas::Path::new(|p| {
                p.move_to(pt(-b.width, a));
                p.line_to(pt(b.width, a));
                p.line_to(pt(b.width, bottom));
                p.line_to(pt(-b.width, bottom));
                p.close();
            }),
            Color::from_rgba8(55, 172, 244, 0.2),
        );
        for (h, c) in [(bottom, blue), (a, orange)] {
            f.stroke(
                &canvas::Path::line(pt(-b.width, h), pt(b.width, h)),
                stroke(c, 1.8),
            );
            if h != a || !v.elevation {
                f.fill(&canvas::Path::circle(pt(0., h), 4.), c);
            }
        }
        for u in wings(b.height, b.width, a) {
            let disk = canvas::Path::circle(pt(u, a - 11.), 8.);
            f.fill(&disk, Color::from_rgb8(21, 32, 45));
            f.stroke(&disk, stroke(orange, 1.4));
            f.stroke(
                &canvas::Path::line(pt(u, a - 6.), pt(u, a - 15.)),
                stroke(orange, 2.),
            );
            for dx in [-4., 4.] {
                f.stroke(
                    &canvas::Path::line(pt(u, a - 15.), pt(u + dx, a - 11.)),
                    stroke(orange, 1.8),
                );
            }
        }
        f.fill_rectangle(
            Point::new(b.width - 18., 10.),
            Size::new(1., 13.),
            Color::WHITE,
        );
        f.fill_text(canvas::Text {
            content: "+Y".to_owned(),
            position: Point::new(b.width - 26., 0.),
            size: 10.into(),
            color: Color::WHITE,
            ..Default::default()
        });
        vec![f.into_geometry()]
    }
}
