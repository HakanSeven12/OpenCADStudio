//! What the colours stand for: the rows the window, the report and the drawing
//! share, and the legend in the drawing. In English, as the cut/fill map's.

use std::collections::BTreeMap;

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge, Text};
use document::types::{Color, Vector2, Vector3};
use document::EntityType;
use ocs_cloud_align::compare::Way;

use super::run::{Outcome, Painted, NOT_MEASURED};
use super::settings::class_text;
use crate::modules::civil::cutfill::bands::Side;
use crate::modules::civil::cutfill::label_text::{label_text, unit_name};

/// One colour with the distances it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Cut is where the cloud is above the surface, or outside the object.
    pub side: Side,
    pub colour: [u8; 3],
    /// The distances, in the unit chosen, plus above the surface.
    pub text: String,
    /// The points of this colour; none where the colours fade.
    pub count: Option<usize>,
}

impl Painted {
    /// Whether the colours fade: no limits and no step.
    pub fn fades(&self) -> bool {
        let r = &self.request;
        r.cut_limits.is_empty() && r.fill_limits.is_empty() && r.step.is_none()
    }

    /// A distance as it is shown, plus above the surface.
    pub fn text(&self, distance: f64) -> String {
        label_text(distance, &self.request.text_settings(1.0))
    }

    /// The unit it is shown in.
    pub fn unit(&self) -> &'static str {
        unit_name(&self.request.text_settings(1.0))
    }

    fn row_at(&self, distance: f64) -> Row {
        let class = &self.bands.classes()[self.class(distance)];
        Row { side: class.side, colour: self.colour(distance), text: self.text(distance), count: None }
    }

    /// The colours from the highest distance down.
    pub fn rows(&self) -> Vec<Row> {
        let (up, down) = (self.request.tolerance_down, self.request.tolerance_up);
        if self.fades() {
            let (low, high) = self.range;
            let mut at = Vec::new();
            if high > up {
                at.extend([high, (high + up) / 2.0]);
            }
            at.push(0.0);
            if low < -down {
                at.extend([(low - down) / 2.0, low]);
            }
            return at.into_iter().map(|d| self.row_at(d)).collect();
        }
        let classes = self.bands.classes().iter().zip(&self.counts);
        // Without a tolerance only an exact zero is within it.
        let shown = classes.filter(|(c, n)| c.side != Side::Within || c.upper > c.lower || **n > 0);
        shown
            .map(|(c, n)| {
                let (low, high) = (-c.upper, -c.lower);
                let text = match (low.is_finite(), high.is_finite()) {
                    (true, true) if low == high => self.text(low),
                    (true, true) => format!("{} .. {}", self.text(low), self.text(high)),
                    (true, false) => format!("> {}", self.text(low)),
                    _ => format!("< {}", self.text(high)),
                };
                Row { side: c.side, colour: [c.colour.red, c.colour.green, c.colour.blue], text, count: Some(*n) }
            })
            .collect()
    }
}

/// Where the cloud is, in words; `objects` when it is measured to IFC objects.
pub fn side_text(side: Side, objects: bool) -> &'static str {
    match (side, objects) {
        (Side::Cut, false) => "cloud above the surface",
        (Side::Cut, true) => "cloud outside the object: too much material",
        (Side::Within, _) => "within the tolerance",
        (Side::Fill, false) => "cloud below the surface",
        (Side::Fill, true) => "cloud inside the object: material missing",
    }
}

pub fn way_text(way: Way, objects: bool) -> &'static str {
    match way {
        Way::Square if objects => "to the nearest face, square to it",
        Way::Square => "square to the surface",
        Way::AlongNormal => "along the normals of the cloud",
        Way::Height => "height difference",
    }
}

/// The classes that were compared, with their names; none when all were.
pub fn classes_text(outcome: &Outcome, names: &BTreeMap<u8, String>) -> Option<String> {
    let used = outcome.classes.iter().filter(|c| c.used).map(|c| class_text(c.class, names));
    (outcome.left_out() > 0).then(|| used.collect::<Vec<_>>().join(", "))
}

/// The legend with its upper left corner at `at`; empty without distances.
pub fn draw(outcome: &Outcome, painted: &Painted, names: &BTreeMap<u8, String>, at: [f64; 2], height: f64) -> Vec<EntityType> {
    let Some(distances) = &outcome.distances else { return Vec::new() };
    let cloud = &outcome.view.name;
    let mut out = Vec::new();
    let mut y = at[1];
    let write = |value: String, x: f64, y: f64| {
        let mut text = Text::with_value(value, Vector3::new(x, y, 0.0));
        text.height = height;
        EntityType::Text(Box::new(text))
    };
    let mut lines = vec![format!("{cloud} - {}", distances.design.title()), format!("Distance in {}, {}", painted.unit(), way_text(distances.options.way, painted.objects))];
    if let Some(classes) = classes_text(outcome, names) {
        lines.push(format!("Classes: {classes}"));
    }
    if let Some(n) = &distances.numbers {
        lines.push(format!("Mean {}, spread {}, {}% within the tolerance", painted.text(n.mean), painted.text(n.spread).trim_start_matches('+'), share(painted.sides()[1], n.count)));
    }
    for line in lines {
        y -= height;
        out.push(write(line, at[0], y));
        y -= height * 0.8;
    }
    let width = height * 3.0;
    let mut row = |colour: [u8; 3], said: String| {
        let (top, bottom) = (y, y - height * 1.8);
        // a hatch: a solid is only an outline in the styles that show points
        let mut edge = PolylineEdge::new(Vec::new(), true);
        for (x, y) in [(at[0], bottom), (at[0] + width, bottom), (at[0] + width, top), (at[0], top)] {
            edge.add_vertex(Vector2::new(x, y), 0.0);
        }
        let mut boundary = BoundaryPath::external();
        boundary.flags.set_polyline(true);
        boundary.edges.push(BoundaryEdge::Polyline(edge));
        let mut square = Hatch::solid();
        square.add_path(boundary);
        square.common.color = Color::Rgb { r: colour[0], g: colour[1], b: colour[2] };
        out.push(EntityType::Hatch(Box::new(square)));
        out.push(write(said, at[0] + width + height, bottom + height * 0.4));
        y = bottom;
    };
    for r in painted.rows() {
        row(r.colour, format!("{}  {}", r.text, side_text(r.side, painted.objects)));
    }
    let said = match (distances.left.iter().any(|n| *n > 0), outcome.left_out() > 0) {
        (true, true) => "no distance, or left out by class",
        (true, false) => "no distance",
        (false, true) => "left out by class",
        (false, false) => return out,
    };
    row(NOT_MEASURED, said.to_string());
    out
}

/// A share in per cent, one decimal: never 0.0 or 100.0 when that is not all.
pub fn share(part: usize, whole: usize) -> String {
    let share = 100.0 * part as f64 / whole.max(1) as f64;
    match part {
        0 => "0".to_string(),
        n if n == whole => "100".to_string(),
        _ => format!("{:.1}", share.clamp(0.1, 99.9)),
    }
}
