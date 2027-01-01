//! Ordered picks for the three ellipse tools. In this editor ELLIPSE_ARC
//! starts at the centre, whereas ELLIPSE starts at an end of the first axis.
use super::{canvas, chrome, mouse, Message, Point, Rectangle, Renderer, Theme, PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::ui::ribbon) enum EllipseGuide {
    Center,
    Ends,
    Arc,
}

impl EllipseGuide {
    pub(in crate::ui::ribbon) fn for_command(command: &str) -> Option<Self> {
        match crate::ui::cui::xml::plain_line(command) {
            "ELLIPSE_CENTER" => Some(Self::Center),
            "ELLIPSE" | "ELLIPSE_AXIS" => Some(Self::Ends),
            "ELLIPSE_ARC" => Some(Self::Arc),
            _ => None,
        }
    }
}

impl canvas::Program<Message> for EllipseGuide {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let center = Point::new(bounds.width * 0.5, bounds.height * 0.5);
        let point = |angle: f32| {
            let (x, y) = (76.0 * angle.cos(), 35.0 * angle.sin());
            let (s, c) = 0.23_f32.sin_cos();
            Point::new(center.x + x * c - y * s, center.y - y * c - x * s)
        };
        let axis = |a, b| canvas::Path::line(a, b);
        let (left, right, top) = (point(PI), point(0.0), point(PI * 0.5));
        let base = if *self == Self::Ends { left } else { center };
        let helper = canvas::Stroke::default()
            .with_width(1.0)
            .with_color(chrome::muted(theme));
        frame.stroke(&axis(base, right), helper.clone());
        frame.stroke(&axis(center, top), helper);
        let arc = *self == Self::Arc;
        let (a, b) = if arc { (0.72, 4.10) } else { (0.0, TAU) };
        let curve = canvas::Path::new(|path| {
            path.move_to(point(a));
            for i in 1..=96 {
                path.line_to(point(a + (b - a) * i as f32 / 96.0));
            }
            if !arc {
                path.close();
            }
        });
        frame.stroke(
            &curve,
            canvas::Stroke::default()
                .with_color(chrome::accent(theme))
                .with_width(1.8),
        );
        let mut mark = |n: u8, p: Point, dx: f32, dy: f32| {
            let ink = chrome::success(theme);
            frame.fill(&canvas::Path::circle(p, 4.2), chrome::panel(theme));
            frame.fill(&canvas::Path::circle(p, 2.8), ink);
            frame.fill_text(canvas::Text {
                content: n.to_string(),
                position: Point::new(p.x + dx, p.y + dy),
                size: iced::Pixels(13.0),
                color: chrome::text(theme),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        };
        if *self == Self::Ends {
            mark(1, base, -12.0, 0.0);
        } else {
            mark(1, base, -7.0, 12.0);
        }
        mark(2, right, 12.0, 0.0);
        mark(3, top, -2.0, -13.0);
        if arc {
            mark(4, point(a), 10.0, -9.0);
            mark(5, point(b), -6.0, 12.0);
        }
        vec![frame.into_geometry()]
    }
}
