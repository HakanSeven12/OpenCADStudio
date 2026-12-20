//! A height locator, not a second visibility pass. The model's XZ diagram is
//! built once. Both handles use exactly the same world-to-screen transform.
use super::{send, Event, IfcPlanDialog, Message};
use iced::widget::{canvas, Action};
use iced::{mouse, Color, Point, Rectangle, Size};

pub(super) struct Section<'a>(pub &'a IfcPlanDialog);

#[derive(Default)]
pub struct Drag {
    active: Option<(bool, f64)>,
}

struct Scale {
    high: f64,
    per_pixel: f64,
}
impl Scale {
    fn new(dialog: &IfcPlanDialog, height: f32) -> Self {
        let [lo, hi] = if let Some(g) = &dialog.preview.guide {
            g.range(dialog)
        } else {
            let z = dialog.reference_level().unwrap_or_default();
            [z - 2., z + 4.]
        };
        Self {
            high: hi,
            per_pixel: (hi - lo) / f64::from(height.max(1.)),
        }
    }
    fn y(&self, z: f64) -> f32 {
        ((self.high - z) / self.per_pixel) as f32
    }
    fn z(&self, y: f32) -> f64 {
        self.high - f64::from(y) * self.per_pixel
    }
}

impl canvas::Program<Message> for Section<'_> {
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
            drag.active = None;
            return None;
        }
        let (cut, d) = dialog.elevations()?;
        let scale = Scale::new(dialog, bounds.height);
        let change = match event {
            canvas::Event::Mouse(Mouse::ButtonPressed(Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let a = scale.y(cut).clamp(7., bounds.height.max(14.) - 7.);
                let b = scale.y(cut - d).clamp(7., bounds.height.max(14.) - 7.);
                let upper = if p.x < 26. {
                    true
                } else if p.x > bounds.width - 26. {
                    false
                } else {
                    (a - p.y).abs() <= (b - p.y).abs()
                };
                let y = if upper { a } else { b };
                let offset = if (y - p.y).abs() <= 7. {
                    scale.z(y) - scale.z(p.y)
                } else {
                    0.
                };
                drag.active = Some((upper, offset));
                if (y - p.y).abs() <= 7. {
                    return Some(Action::capture());
                }
                if upper {
                    Event::MoveCut(scale.z(p.y))
                } else {
                    Event::MoveBottom(scale.z(p.y))
                }
            }
            canvas::Event::Mouse(Mouse::CursorMoved { position }) => {
                let (upper, offset) = drag.active?;
                let p = cursor.land().position().unwrap_or(*position);
                let z = scale.z((p.y - bounds.y).clamp(0., bounds.height)) + offset;
                if upper {
                    Event::MoveCut(z)
                } else {
                    Event::MoveBottom(z)
                }
            }
            canvas::Event::Mouse(Mouse::ButtonReleased(Button::Left))
            | canvas::Event::Window(iced::window::Event::Unfocused)
                if drag.active.take().is_some() =>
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
        if drag.active.is_some()
            || (cursor.is_over(bounds) && self.0.elevations().is_some() && !self.0.pending)
        {
            mouse::Interaction::ResizingVertically
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        _: &Drag,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        if w < 48. || h < 16. {
            return vec![];
        }

        let scale = Scale::new(self.0, h);
        let line = |f: &mut canvas::Frame, x, y, w, c| {
            f.fill_rectangle(Point::new(x, y), Size::new(w, 1.), c)
        };
        if let Some(model) = &self.0.model {
            for s in &model.storeys {
                let y = scale.y(s.elevation);
                if (0.0..h).contains(&y) {
                    line(&mut f, 0., y, w, Color::from_rgba8(196, 214, 228, 0.2));
                }
            }
        }
        if let Some(z) = self.0.reference_level() {
            let y = scale.y(z);
            if (0.0..h).contains(&y) {
                for i in (0..w as usize).step_by(9) {
                    line(&mut f, i as f32, y, 5., Color::WHITE);
                }
            }
        }
        if let Some((cut, depth)) = self.0.elevations() {
            let a = scale.y(cut).clamp(7., h - 7.);
            let b = scale.y(cut - depth).clamp(7., h - 7.);
            let orange = Color::from_rgb8(255, 181, 99);
            let blue = Color::from_rgb8(89, 200, 248);
            f.fill_rectangle(
                Point::new(0., a),
                Size::new(w, b - a),
                Color::from_rgba8(55, 172, 244, 0.24),
            );
            for (x, y, c, z) in [(12., a, orange, cut), (w - 12., b, blue, cut - depth)] {
                let actual = scale.y(z);
                if actual < 0. || actual > h {
                    // Show an off-screen limit as a chevron, never a false line.
                    let sign = if actual < 0. { -1. } else { 1. };
                    let chevron = canvas::Path::new(|p| {
                        p.move_to(Point::new(x - 5., y - 3. * sign));
                        p.line_to(Point::new(x, y + 3. * sign));
                        p.line_to(Point::new(x + 5., y - 3. * sign));
                    });
                    f.stroke(
                        &chevron,
                        canvas::Stroke::default().with_width(2.5).with_color(c),
                    );
                    continue;
                }
                f.fill_rectangle(Point::new(0., y - 1.), Size::new(w, 2.), c);
                f.fill(&canvas::Path::circle(Point::new(x, y), 6.), c);
                for dy in [-1.5, 1.5] {
                    line(&mut f, x - 3., y + dy, 6., Color::from_rgb8(21, 32, 45));
                }
            }
            let y = a.min(h - 17.);
            let arrow = canvas::Path::new(|p| {
                p.move_to(Point::new(31., y));
                p.line_to(Point::new(31., y + 15.));
                p.move_to(Point::new(27., y + 11.));
                p.line_to(Point::new(31., y + 15.));
                p.line_to(Point::new(35., y + 11.));
            });
            f.stroke(
                &arrow,
                canvas::Stroke::default().with_width(2.).with_color(orange),
            );
        }
        vec![f.into_geometry()]
    }
}

// Iced sliders also publish changes from arrows and Ctrl+wheel, without a
// release event. Observe pointer starts without taking events from the slider.
pub(super) struct SliderPointer;
impl canvas::Program<Message> for SliderPointer {
    type State = bool;
    fn update(
        &self,
        held: &mut bool,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | canvas::Event::Touch(iced::touch::Event::FingerPressed { .. })
                if cursor.is_over(bounds) =>
            {
                *held = true;
                Some(Action::publish(send(Event::SliderPress)))
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | canvas::Event::Touch(
                iced::touch::Event::FingerLifted { .. } | iced::touch::Event::FingerLost { .. },
            ) => {
                *held = false;
                None
            }
            canvas::Event::Window(iced::window::Event::Unfocused) if *held => {
                *held = false;
                Some(Action::publish(send(Event::Release)))
            }
            _ => None,
        }
    }
    fn draw(
        &self,
        _: &bool,
        _: &iced::Renderer,
        _: &iced::Theme,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        vec![]
    }
}
