//! Construction steps in the ARC flyout. Numbered crosses are picks, boxed
//! values are example numeric inputs, and the arrow follows the new arc.
use super::{Color, Message, Point, Rectangle, Renderer, Size, Theme, canvas, mouse};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum ArcGuide {
    Three,
    StartCenterEnd,
    StartCenterAngle,
    StartCenterLength,
    StartEndAngle,
    StartEndDirection,
    StartEndRadius,
    CenterStartEnd,
    CenterStartAngle,
    CenterStartLength,
    Continue,
}

impl ArcGuide {
    pub(super) fn for_command(command: &str) -> Option<Self> {
        use ArcGuide::*;
        Some(match crate::ui::cui::xml::plain_line(command) {
            "ARC" | "ARC_3P" => Three,
            "ARC_SCE" => StartCenterEnd,
            "ARC_SCA" => StartCenterAngle,
            "ARC_SCL" => StartCenterLength,
            "ARC_SEA" => StartEndAngle,
            "ARC_SED" => StartEndDirection,
            "ARC_SER" => StartEndRadius,
            "ARC_CSE" => CenterStartEnd,
            "ARC_CSA" => CenterStartAngle,
            "ARC_CSL" => CenterStartLength,
            "ARC_CONT" => Continue,
            _ => return None,
        })
    }

    fn diagram(self, d: &mut Diagram) {
        use ArcGuide::*;
        match self {
            Three => {
                let arc = Circle::new(136., 120., 98.);
                d.arc(arc, 9., 159.);
                d.pick(1, arc.at(9.), 13., 3.);
                d.pick(2, arc.at(112.), -8., -14.);
                d.pick(3, arc.at(159.), -13., 4.);
            }
            Continue => {
                // A horizontal line and the arc share a tangent at the join.
                let arc = Circle::new(139., 51., 66.);
                d.line(Point::new(24., 117.), arc.at(-90.), AUX, 2.);
                d.arc(arc, -90., 28.);
                d.dot(arc.at(-90.));
                d.pick(1, arc.at(28.), 14., 0.);
            }
            StartEndDirection => {
                let arc = Circle::new(123., 127., 101.);
                let (s, e) = (arc.at(10.), arc.at(158.));
                let tangent = Circle { c: s, r: 85. }.at(100.);
                d.line(s, tangent, AUX, 1.2);
                d.arrow(tangent, 100., AUX);
                d.arc(arc, 10., 158.);
                d.pick(1, s, 13., 1.);
                d.pick(2, e, -13., 1.);
                d.pick(3, Circle { c: s, r: 65. }.at(100.), 14., 0.);
            }
            StartEndRadius => {
                let arc = Circle::new(130., 122., 100.);
                let (s, e) = (arc.at(20.), arc.at(160.));
                d.line(arc.c, arc.at(90.), AUX, 1.);
                d.dot(arc.c);
                d.arrow(arc.at(90.), 90., AUX);
                d.arc(arc, 20., 160.);
                d.pick(1, s, 13., 2.);
                d.pick(2, e, -13., 2.);
                d.value(130., 73., "R50");
            }
            StartCenterEnd | CenterStartEnd | StartCenterAngle | CenterStartAngle
            | StartEndAngle | StartCenterLength | CenterStartLength => {
                let center_first =
                    matches!(self, CenterStartEnd | CenterStartAngle | CenterStartLength);
                let angle = matches!(self, StartCenterAngle | CenterStartAngle | StartEndAngle);
                // Drawing scale 2:1. For length, an 80-unit chord spans the
                // two points on a circle of radius 50 at offsets (±40,30).
                let arc = Circle::new(130., 121., 100.);
                let a = if angle {
                    30.
                } else {
                    0.6_f32.asin().to_degrees()
                };
                let (s, e) = (arc.at(a), arc.at(180. - a));
                d.line(arc.c, s, AUX, 1.);
                d.line(arc.c, e, AUX, 1.);
                d.arc(arc, a, 180. - a);
                d.pick(if center_first { 2 } else { 1 }, s, 14., -2.);
                if self == StartEndAngle {
                    d.dot(arc.c);
                    d.pick(2, e, -14., -2.);
                } else {
                    d.pick(if center_first { 1 } else { 2 }, arc.c, 0., 14.);
                }
                if angle {
                    let inner = Circle { c: arc.c, r: 32. };
                    d.curve(inner, 30., 150., AUX, 1.1);
                    d.arrow(inner.at(150.), 240., AUX);
                    d.value(130., 62., "120°");
                } else if matches!(self, StartCenterLength | CenterStartLength) {
                    d.line(s, e, AUX, 1.1);
                    d.arrow(s, 0., AUX);
                    d.arrow(e, 180., AUX);
                    d.value(130., 61., "80");
                } else {
                    d.pick(3, e, -14., -2.);
                }
            }
        }
    }
}

const ARC: Color = Color::from_rgb(0.88, 0.10, 0.14);
const PICK: Color = Color::from_rgb(0.0, 0.49, 0.14);
const AUX: Color = Color::from_rgb(0.29, 0.34, 0.39);

#[derive(Clone, Copy)]
struct Circle {
    c: Point,
    r: f32,
}

impl Circle {
    fn new(x: f32, y: f32, r: f32) -> Self {
        Self {
            c: Point::new(x, y),
            r,
        }
    }

    fn at(self, degrees: f32) -> Point {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Point::new(self.c.x + self.r * cos, self.c.y - self.r * sin)
    }
}

struct Diagram<'a>(&'a mut canvas::Frame);

impl Diagram<'_> {
    fn line(&mut self, a: Point, b: Point, ink: Color, width: f32) {
        self.0.stroke(
            &canvas::Path::line(a, b),
            canvas::Stroke::default().with_color(ink).with_width(width),
        );
    }

    fn dot(&mut self, p: Point) {
        self.0.fill(&canvas::Path::circle(p, 2.6), AUX);
    }

    fn arrow(&mut self, tip: Point, direction: f32, ink: Color) {
        let base = Circle { c: tip, r: 8.5 };
        let head = canvas::Path::new(|p| {
            p.move_to(tip);
            p.line_to(base.at(direction + 159.));
            p.line_to(base.at(direction - 159.));
            p.close();
        });
        self.0.fill(&head, ink);
    }

    fn curve(&mut self, circle: Circle, a: f32, b: f32, ink: Color, width: f32) {
        let path = canvas::Path::new(|path| {
            path.move_to(circle.at(a));
            for i in 1..=64 {
                path.line_to(circle.at(a + (b - a) * i as f32 / 64.));
            }
        });
        self.0.stroke(
            &path,
            canvas::Stroke::default().with_width(width).with_color(ink),
        );
    }

    fn arc(&mut self, circle: Circle, a: f32, b: f32) {
        self.curve(circle, a, b, ARC, 1.8);
        let t = a + (b - a) * 0.77;
        self.arrow(circle.at(t), t + 88., ARC);
    }

    fn label(&mut self, x: f32, y: f32, label: &str, ink: Color, size: f32) {
        self.0.fill_text(canvas::Text {
            content: label.into(),
            position: Point::new(x, y),
            size: iced::Pixels(size),
            color: ink,
            font: iced::Font {
                weight: iced::font::Weight::Bold,
                ..Default::default()
            },
            align_x: iced::alignment::Horizontal::Center.into(),
            align_y: iced::alignment::Vertical::Center,
            ..Default::default()
        });
    }

    fn pick(&mut self, n: u8, p: Point, dx: f32, dy: f32) {
        self.0.fill(&canvas::Path::circle(p, 4.), Color::WHITE);
        for dy in [-4.3, 4.3] {
            self.line(
                Point::new(p.x - 4.3, p.y - dy),
                Point::new(p.x + 4.3, p.y + dy),
                PICK,
                2.,
            );
        }
        self.label(p.x + dx, p.y + dy, &n.to_string(), PICK, 15.);
    }

    fn value(&mut self, x: f32, y: f32, text: &str) {
        self.0.fill_rectangle(
            Point::new(x - 40., y - 11.),
            Size::new(64., 22.),
            Color::WHITE,
        );
        self.0.stroke(
            &canvas::Path::rectangle(Point::new(x - 21., y - 10.), Size::new(42., 20.)),
            canvas::Stroke::default().with_color(AUX).with_width(1.),
        );
        self.label(x - 31., y, "3", PICK, 15.);
        self.label(x, y, text, AUX, 13.);
    }
}

impl canvas::Program<Message> for ArcGuide {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
        frame.scale((bounds.width / 260.).min(bounds.height / 148.));
        self.diagram(&mut Diagram(&mut frame));
        vec![frame.into_geometry()]
    }
}
