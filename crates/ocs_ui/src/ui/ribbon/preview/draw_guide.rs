//! Construction steps for the Draw panel. Crosses mark picks, boxes are
//! typed values and grey lines show measurements or existing objects.
use super::{Color, Message, Point, Rectangle, Renderer, Size, Theme, canvas, mouse};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum DrawGuide {
    Line,
    Polyline,
    Radius,
    Diameter,
    TwoPoints,
    ThreePoints,
    TwoTangents,
    ThreeTangents,
    Arc(ArcGuide),
}

impl DrawGuide {
    pub(super) fn for_command(command: &str) -> Option<Self> {
        use DrawGuide::*;
        Some(match crate::ui::cui::xml::plain_line(command) {
            "LINE" => Line,
            "PLINE" => Polyline,
            "CIRCLE" => Radius,
            "CIRCLE_CD" => Diameter,
            "CIRCLE_2P" => TwoPoints,
            "CIRCLE_3P" => ThreePoints,
            "CIRCLE_TTR" => TwoTangents,
            "CIRCLE_TTT" => ThreeTangents,
            other => Arc(ArcGuide::for_command(other)?),
        })
    }

    fn diagram(self, d: &mut Diagram) {
        use DrawGuide::*;
        match self {
            Arc(guide) => guide.diagram(d),
            Line => {
                let points = [
                    Point::new(30., 104.),
                    Point::new(98., 39.),
                    Point::new(162., 99.),
                    Point::new(230., 34.),
                ];
                for pair in points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    d.line(a, b, INK, 1.8);
                    let v = b - a;
                    d.arrow(a + v * 0.6, (-v.y).atan2(v.x).to_degrees(), INK);
                }
                for (i, p) in points.into_iter().enumerate() {
                    d.pick(i as u8 + 1, p, 0., if i % 2 == 0 { 16. } else { -16. });
                }
            }
            Polyline => {
                // Line, tangent quarter circle, then back to line mode.
                let arc = Circle::new(107., 37., 72.);
                let (a, b) = (Point::new(27., 109.), Point::new(231., 37.));
                d.line(a, arc.at(-90.), INK, 1.8);
                d.arc(arc, -90., 0.);
                d.line(arc.at(0.), b, INK, 1.8);
                d.pick(1, a, 0., 16.);
                d.pick(2, arc.at(-90.), 0., 16.);
                d.pick(3, arc.at(0.), 0., -16.);
                d.pick(4, b, 0., -16.);
            }
            Radius | Diameter => {
                // The second pick measures R or the full diameter from the
                // center. In diameter mode it lies beyond the circumference.
                let diameter = self == Diameter;
                let circle = Circle::new(if diameter { 97. } else { 124. }, 74., 54.);
                let end = Point::new(circle.c.x + if diameter { 108. } else { 54. }, 74.);
                d.circle(circle);
                d.line(circle.c, end, AUX, 1.3);
                d.arrow(Point::new(end.x - 6., end.y), 0., AUX);
                d.label(end.x - 26., 59., if diameter { "Ø" } else { "R" }, AUX, 15.);
                d.pick(1, circle.c, -12., 12.);
                d.pick(2, end, 15., 0.);
            }
            TwoPoints => {
                let circle = Circle::new(130., 74., 54.);
                let (a, b) = (circle.at(210.), circle.at(30.));
                d.circle(circle);
                d.line(a, b, AUX, 1.2);
                d.dot(circle.c);
                d.pick(1, a, -15., 6.);
                d.pick(2, b, 15., -6.);
            }
            ThreePoints => {
                let circle = Circle::new(130., 77., 50.);
                d.circle(circle);
                d.pick(1, circle.at(217.), -14., 7.);
                d.pick(2, circle.at(323.), 14., 7.);
                d.pick(3, circle.at(90.), 0., -14.);
            }
            TwoTangents => {
                let circle = Circle::new(107., 68., 49.);
                let corner = Point::new(58., 117.);
                d.line(corner, Point::new(58., 12.), AUX, 1.7);
                d.line(corner, Point::new(220., 117.), AUX, 1.7);
                d.circle(circle);
                d.pick(1, circle.at(180.), -15., 0.);
                d.pick(2, circle.at(270.), 0., 15.);
                d.dot(circle.c);
                d.line(circle.c, circle.at(0.), AUX, 1.2);
                d.arrow(circle.at(0.), 0., AUX);
                d.value(210., 68., "30");
            }
            ThreeTangents => {
                // The incircle of a 3:4:5 triangle touches its hypotenuse
                // along the unit normal (3/5, -4/5) in screen coordinates.
                let (a, b, c) = (
                    Point::new(52., 125.),
                    Point::new(52., 8.),
                    Point::new(208., 125.),
                );
                for (start, end) in [(a, b), (a, c), (b, c)] {
                    d.line(start, end, AUX, 1.7);
                }
                let circle = Circle::new(91., 86., 39.);
                d.circle(circle);
                d.pick(1, circle.at(180.), -15., 0.);
                d.pick(2, circle.at(270.), 0., 12.);
                d.pick(3, circle.at(0.8_f32.asin().to_degrees()), 10., -13.);
            }
        }
    }
}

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
    fn for_command(command: &str) -> Option<Self> {
        use ArcGuide::*;
        Some(match command {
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

const INK: Color = Color::from_rgb(0.88, 0.10, 0.14);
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

    fn circle(&mut self, circle: Circle) {
        self.0.stroke(
            &canvas::Path::circle(circle.c, circle.r),
            canvas::Stroke::default().with_width(1.8).with_color(INK),
        );
    }

    fn arc(&mut self, circle: Circle, a: f32, b: f32) {
        self.curve(circle, a, b, INK, 1.8);
        let t = a + (b - a) * 0.77;
        self.arrow(circle.at(t), t + 88., INK);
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

impl canvas::Program<Message> for DrawGuide {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_buttons_and_cui_macros_have_distinct_guides() {
        let mut seen = Vec::new();
        for name in [
            "LINE",
            "PLINE",
            "CIRCLE",
            "CIRCLE_CD",
            "CIRCLE_2P",
            "CIRCLE_3P",
            "CIRCLE_TTR",
            "CIRCLE_TTT",
        ] {
            let guide = DrawGuide::for_command(name).unwrap();
            assert!(!seen.contains(&guide), "{name}");
            seen.push(guide);
            let cui = format!("^C^C_{name}");
            assert_eq!(DrawGuide::for_command(&cui), Some(guide));
            assert!(super::super::illustrated(&cui));
        }
        assert_eq!(DrawGuide::for_command("SPLINE"), None);
        assert_eq!(
            DrawGuide::for_command("CIRCLE_3P"),
            Some(DrawGuide::ThreePoints)
        );
        assert_eq!(
            DrawGuide::for_command("^C^C_ARC_3P"),
            Some(DrawGuide::Arc(ArcGuide::Three))
        );
    }
}
