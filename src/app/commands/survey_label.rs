//! SURVEYLABEL (#4549): label the vertices of the selected polylines the way
//! a survey plan does. Every vertex gets a small circle and a `number-height`
//! label, every side an aligned dimension, and a closed polyline its area
//! inside, as `E(1,2,…,n)=area`. The sizes follow the text height times the
//! current annotation scale, so the labels read the same at every scale.

use document::entities::{Circle, Text};
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;
use iced::Task;

use crate::app::{Message, OpenCADStudio};

/// A polyline's vertices in world coordinates and whether it is closed;
/// `None` for anything else. A 2D polyline must lie in plan.
fn vertices(entity: &EntityType) -> Option<(Vec<DVec3>, bool)> {
    match entity {
        EntityType::LwPolyline(p) if p.normal.z > 1.0 - 1e-9 => Some((
            p.vertices
                .iter()
                .map(|v| DVec3::new(v.location.x, v.location.y, p.elevation))
                .collect(),
            p.is_closed,
        )),
        EntityType::Polyline2D(p) if p.normal.z > 1.0 - 1e-9 => Some((
            p.vertices
                .iter()
                .map(|v| DVec3::new(v.location.x, v.location.y, p.elevation))
                .collect(),
            p.is_closed(),
        )),
        EntityType::Polyline3D(p) => Some((
            p.vertices
                .iter()
                .map(|v| DVec3::new(v.position.x, v.position.y, v.position.z))
                .collect(),
            p.flags.closed,
        )),
        _ => None,
    }
}

/// Twice the signed plan area (positive counter-clockwise).
fn signed_area2(points: &[DVec3]) -> f64 {
    (0..points.len())
        .map(|k| {
            let (a, b) = (points[k], points[(k + 1) % points.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum()
}

/// The labels of one polyline: circles, vertex texts, side dimensions and
/// the area text of a closed one. `size` is the text height in drawing units.
pub(crate) fn survey_labels(points: &[DVec3], closed: bool, size: f64, decimals: usize, area_unit: &str) -> Vec<EntityType> {
    let mut out = Vec::new();
    let n = points.len();
    if n < 2 {
        return out;
    }
    let text = |value: String, at: DVec3, height: f64| {
        let mut text = Text::with_value(value, Vector3::new(at.x, at.y, at.z));
        text.height = height;
        EntityType::Text(Box::new(text))
    };
    for (k, p) in points.iter().enumerate() {
        let mut circle = Circle::new();
        circle.center = Vector3::new(p.x, p.y, p.z);
        circle.radius = size * 0.4;
        out.push(EntityType::Circle(circle));
        out.push(text(format!("{}-{:.decimals$}", k + 1, p.z), *p + DVec3::new(size * 0.6, size * 0.6, 0.0), size));
    }
    // Dimension lines go outside a closed polygon: left of each side for
    // a clockwise one, right for a counter-clockwise one.
    let outward = if closed && signed_area2(points) > 0.0 { -1.0 } else { 1.0 };
    let sides = if closed && n > 2 { n } else { n - 1 };
    for k in 0..sides {
        let (a, b) = (points[k], points[(k + 1) % n]);
        let along = (b - a).truncate();
        if along.length() < 1e-12 {
            continue;
        }
        let left = DVec3::new(-along.y, along.x, 0.0).normalize() * outward;
        let mid = (a + b) * 0.5 + left * size * 2.0;
        out.push(crate::modules::annotate::aligned_dim::aligned_dimension_entity(a, b, mid, None));
    }
    if closed && n > 2 {
        let area = signed_area2(points).abs() * 0.5;
        let centre = points.iter().copied().sum::<DVec3>() / n as f64;
        let names: Vec<String> = (1..=n).map(|k| k.to_string()).collect();
        let mut label = text(format!("E({})={area:.2}{area_unit}", names.join(",")), centre, size);
        if let EntityType::Text(t) = &mut label {
            t.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
            t.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
            t.alignment_point = Some(t.insertion_point);
        }
        out.push(label);
    }
    out
}

impl OpenCADStudio {
    fn survey_label_apply(&mut self, i: usize, value: &str) {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let base = value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|h| h.is_finite() && *h > 0.0)
            .unwrap_or(doc.header.text_height);
        let size = base * f64::from(scene.display_settings.annotation_scale).max(1e-9);
        let decimals = usize::from(doc.header.linear_unit_precision.clamp(0, 8) as u8);
        // Metres (INSUNITS 6) give square metres; other units stay unnamed.
        let unit = if doc.header.insertion_units == 6 { " m²" } else { "" };
        let mut made = Vec::new();
        let mut count = 0;
        for handle in scene.selected_handles_in_order() {
            let Some((points, closed)) = doc.get_entity(handle).and_then(vertices) else {
                continue;
            };
            count += 1;
            made.extend(survey_labels(&points, closed, size, decimals, unit));
        }
        if made.is_empty() {
            self.command_line.push_error("SURVEYLABEL  Select polylines.");
            return;
        }
        self.push_undo_snapshot(i, "SURVEYLABEL");
        for entity in made {
            self.commit_entity_handle(entity);
        }
        self.command_line
            .push_output(&format!("SURVEYLABEL  {count} polyline(s) labelled."));
    }
}

fn start_survey_label(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::{CadCommand, SelectThenValueCommand};
    let has_selection = !app.tabs[i].scene.selected_entities().is_empty();
    let command = SelectThenValueCommand::new(
        "SURVEYLABEL",
        "SURVEYLABEL  Text height <TEXTSIZE>:",
        has_selection,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SURVEYLABEL"],
    start_survey_label
));

fn start_survey_label_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let value = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    app.survey_label_apply(i, value);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SURVEYLABEL ",
    start: start_survey_label_apply,
});

/// SURVEYSYMBOLS: define the survey point symbols the drawing lacks, so
/// the Blocks palette and -INSERT offer them.
fn start_survey_symbols(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::entities::survey_symbols::{ensure_survey_symbol, SYMBOLS};
    let missing: Vec<&str> = SYMBOLS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| app.tabs[i].scene.session.document.block_records.get(name).is_none())
        .collect();
    if missing.is_empty() {
        app.command_line
            .push_output("SURVEYSYMBOLS  The drawing has every survey symbol already.");
        return Some(app.finish_dispatch(command_text));
    }
    app.push_undo_snapshot(i, "SURVEYSYMBOLS");
    for name in &missing {
        ensure_survey_symbol(&mut app.tabs[i].scene.session.document, name);
    }
    app.command_line.push_output(&format!(
        "SURVEYSYMBOLS  Added {}. Insert them from the Blocks palette or with -INSERT.",
        missing.join(", ")
    ));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SURVEYSYMBOLS"],
    start_survey_symbols
));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_square_gets_four_vertices_four_sides_and_its_area() {
        let square = [
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::new(10.0, 0.0, 1.0),
            DVec3::new(10.0, 10.0, 1.0),
            DVec3::new(0.0, 10.0, 1.0),
        ];
        let made = survey_labels(&square, true, 1.0, 2, " m²");
        let count = |f: fn(&EntityType) -> bool| made.iter().filter(|e| f(e)).count();
        assert_eq!(count(|e| matches!(e, EntityType::Circle(_))), 4);
        assert_eq!(count(|e| matches!(e, EntityType::Dimension(_))), 4);
        let texts: Vec<&str> = made
            .iter()
            .filter_map(|e| match e {
                EntityType::Text(t) => Some(t.value.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts[0], "1-1.00");
        assert_eq!(texts[4], "E(1,2,3,4)=100.00 m²");
        // Counter-clockwise: the first side's dimension line lies below it.
        let Some(EntityType::Dimension(dim)) = made.iter().find(|e| matches!(e, EntityType::Dimension(_))) else {
            panic!()
        };
        assert!(dim.base().definition_point.y < 0.0);
    }
}
