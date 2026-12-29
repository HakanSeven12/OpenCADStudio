//! Drawing a mechanical annotation symbol (surface texture, welding) out of
//! plain lines, arcs, circles, solids and texts, in a frame of its own: an
//! origin and a rotation on the working plane.

use document::entities::{Arc, Circle, Line, Solid, Text};
use document::types::Vector3;
use document::EntityType;
use glam::DVec2;

use crate::command::WorkingPlane;

pub struct Sketch {
    origin: DVec2,
    rotation: f64,
    /// The text height the symbol is drawn to.
    pub h: f64,
    text_style: String,
    plane: WorkingPlane,
    pub entities: Vec<EntityType>,
}

impl Sketch {
    pub fn new(origin: DVec2, rotation: f64, h: f64, text_style: &str, plane: WorkingPlane) -> Self {
        Self { origin, rotation, h, text_style: text_style.to_string(), plane, entities: Vec::new() }
    }

    fn at(&self, x: f64, y: f64) -> Vector3 {
        let p = self.origin + DVec2::from_angle(self.rotation).rotate(DVec2::new(x, y));
        Vector3::new(p.x, p.y, 0.0)
    }

    fn push(&mut self, entity: EntityType) {
        self.entities.push(self.plane.place_entity(entity));
    }

    pub fn line(&mut self, a: [f64; 2], b: [f64; 2]) {
        let line = Line::from_points(self.at(a[0], a[1]), self.at(b[0], b[1]));
        self.push(EntityType::Line(line));
    }

    pub fn polyline(&mut self, points: &[[f64; 2]]) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1]);
        }
    }

    /// A dashed line from `a` to `b`, out of single dashes.
    pub fn dashed(&mut self, a: [f64; 2], b: [f64; 2]) {
        let (a, b) = (DVec2::from(a), DVec2::from(b));
        let length = a.distance(b);
        let (dash, gap) = (self.h, self.h * 0.5);
        let mut s = 0.0;
        while s < length {
            let e = (s + dash).min(length);
            let (p, q) = (a.lerp(b, s / length), a.lerp(b, e / length));
            self.line(p.into(), q.into());
            s = e + gap;
        }
    }

    pub fn circle(&mut self, center: [f64; 2], radius: f64) {
        let circle = Circle::from_center_radius(self.at(center[0], center[1]), radius);
        self.push(EntityType::Circle(circle));
    }

    /// An arc counter-clockwise from `start` to `end`, radians in the
    /// symbol's frame.
    pub fn arc(&mut self, center: [f64; 2], radius: f64, start: f64, end: f64) {
        let tau = std::f64::consts::TAU;
        let arc = Arc::from_center_radius_angles(
            self.at(center[0], center[1]),
            radius,
            (start + self.rotation).rem_euclid(tau),
            (end + self.rotation).rem_euclid(tau),
        );
        self.push(EntityType::Arc(arc));
    }

    /// A filled triangle.
    pub fn triangle(&mut self, a: [f64; 2], b: [f64; 2], c: [f64; 2]) {
        let (a, b, c) = (self.at(a[0], a[1]), self.at(b[0], b[1]), self.at(c[0], c[1]));
        self.push(EntityType::Solid(Box::new(Solid::new(a, b, c, c))));
    }

    /// A text of the symbol's height whose baseline starts at `at`.
    pub fn text(&mut self, value: &str, at: [f64; 2]) {
        let mut text = Text::with_value(value.to_string(), self.at(at[0], at[1]));
        text.height = self.h;
        text.rotation = self.rotation;
        text.style.clone_from(&self.text_style);
        self.push(EntityType::Text(Box::new(text)));
    }

    /// About how wide `value` is drawn: for laying the symbol out, not exact.
    pub fn width(&self, value: &str) -> f64 {
        value.chars().count() as f64 * self.h * 0.8
    }
}
