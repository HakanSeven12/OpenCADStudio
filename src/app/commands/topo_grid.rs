//! TOPOGRID (#4549): a coordinate grid over a rectangle, as survey plans
//! carry it: a small cross at every grid node, a double frame round the
//! area, and the easting and northing of each grid line written between the
//! two frames. The grid spacing defaults to 10 cm on paper at the current
//! annotation scale; the sizes follow the text height the same way.

use document::entities::{Line, LwPolyline, Text};
use document::types::{Vector2, Vector3};
use document::EntityType;
use iced::Task;
use serde_json::json;

use crate::app::{Message, OpenCADStudio};
use crate::command::{PromptAnswers, PromptStep, ScriptPromptCommand};

pub(crate) fn parse_xy(text: &str) -> Option<[f64; 2]> {
    let mut parts = text.split(',');
    Some([parts.next()?.trim().parse().ok()?, parts.next()?.trim().parse().ok()?])
}

fn flow(answers: &[String]) -> PromptStep {
    let mut q = PromptAnswers::new(answers);
    let step = (|| -> Result<PromptStep, PromptStep> {
        let mut args = Vec::new();
        for prompt in [
            crate::t!("TOPOGRID  Specify first corner:"),
            crate::t!("TOPOGRID  Specify opposite corner:"),
        ] {
            let corner = q.text(prompt.into_owned(), None)?;
            if parse_xy(&corner).is_none() {
                return Err(PromptStep::Retry("Invalid point."));
            }
            args.push(corner);
        }
        let spacing = q.text(
            crate::t!("TOPOGRID  Grid spacing <10 cm on paper>:").into_owned(),
            Some("0".into()),
        )?;
        if !spacing.trim().parse::<f64>().is_ok_and(|v| v.is_finite() && v >= 0.0) {
            return Err(PromptStep::Retry("Invalid input."));
        }
        args.push(spacing);
        Ok(PromptStep::Run(format!("TOPOGRID {}", json!(args))))
    })();
    step.unwrap_or_else(|step| step)
}

/// The grid over `lo`–`hi`: node crosses every `spacing`, two frames `gap`
/// apart, and the coordinates between them; `size` is the text height.
pub(crate) fn topo_grid(lo: [f64; 2], hi: [f64; 2], spacing: f64, size: f64, decimals: usize) -> Vec<EntityType> {
    let mut out = Vec::new();
    let line = |a: [f64; 2], b: [f64; 2]| {
        let mut line = Line::new();
        line.start = Vector3::new(a[0], a[1], 0.0);
        line.end = Vector3::new(b[0], b[1], 0.0);
        EntityType::Line(line)
    };
    let frame = |lo: [f64; 2], hi: [f64; 2]| {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(lo[0], lo[1]),
            Vector2::new(hi[0], lo[1]),
            Vector2::new(hi[0], hi[1]),
            Vector2::new(lo[0], hi[1]),
        ]);
        p.is_closed = true;
        EntityType::LwPolyline(p)
    };
    let text = |value: String, at: [f64; 2], rotation: f64| {
        let mut t = Text::with_value(value, Vector3::new(at[0], at[1], 0.0));
        t.height = size;
        t.rotation = rotation;
        t.horizontal_alignment = document::entities::TextHorizontalAlignment::Center;
        t.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
        t.alignment_point = Some(t.insertion_point);
        EntityType::Text(Box::new(t))
    };
    let gap = size * 3.0;
    out.push(frame(lo, hi));
    out.push(frame([lo[0] - gap, lo[1] - gap], [hi[0] + gap, hi[1] + gap]));
    let steps = |from: f64, to: f64| {
        let first = (from / spacing).ceil() as i64;
        let last = (to / spacing).floor() as i64;
        (first..=last).map(move |k| k as f64 * spacing)
    };
    if steps(lo[0], hi[0]).count() * steps(lo[1], hi[1]).count() > 250_000 {
        return out;
    }
    let arm = size * 0.75;
    for x in steps(lo[0], hi[0]) {
        for y in steps(lo[1], hi[1]) {
            out.push(line([x - arm, y], [x + arm, y]));
            out.push(line([x, y - arm], [x, y + arm]));
        }
        out.push(text(format!("E {x:.decimals$}"), [x, lo[1] - gap * 0.5], 0.0));
        out.push(text(format!("E {x:.decimals$}"), [x, hi[1] + gap * 0.5], 0.0));
    }
    for y in steps(lo[1], hi[1]) {
        let quarter = std::f64::consts::FRAC_PI_2;
        out.push(text(format!("N {y:.decimals$}"), [lo[0] - gap * 0.5, y], quarter));
        out.push(text(format!("N {y:.decimals$}"), [hi[0] + gap * 0.5, y], quarter));
    }
    out
}

impl OpenCADStudio {
    fn topo_grid_apply(&mut self, i: usize, args: &[String]) {
        let (Some(a), Some(b)) = (
            args.first().and_then(|t| parse_xy(t)),
            args.get(1).and_then(|t| parse_xy(t)),
        ) else {
            self.command_line.push_error("TOPOGRID  Specify two corners.");
            return;
        };
        let lo = [a[0].min(b[0]), a[1].min(b[1])];
        let hi = [a[0].max(b[0]), a[1].max(b[1])];
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let anno = f64::from(scene.display_settings.annotation_scale).max(1e-9);
        // One paper millimetre in drawing units.
        let per_mm = match doc.header.insertion_units {
            1 => 1.0 / 25.4,
            2 => 1.0 / 304.8,
            5 => 0.1,
            6 => 0.001,
            _ => 1.0,
        };
        let typed = args.get(2).and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let spacing = if typed > 0.0 { typed } else { 100.0 * per_mm * anno };
        let size = doc.header.text_height * anno;
        if hi[0] - lo[0] < spacing * 1e-6 || hi[1] - lo[1] < spacing * 1e-6 || !spacing.is_finite() {
            self.command_line.push_error("TOPOGRID  The rectangle has no area.");
            return;
        }
        let decimals = usize::from(doc.header.linear_unit_precision.clamp(0, 8) as u8);
        let made = topo_grid(lo, hi, spacing, size, decimals);
        self.push_undo_snapshot(i, "TOPOGRID");
        for entity in made {
            self.commit_entity_handle(entity);
        }
        self.command_line
            .push_output(&format!("TOPOGRID  Grid spacing {spacing:.decimals$}."));
    }
}

fn start_topo_grid(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest).trim();
    if rest.is_empty() {
        use crate::command::CadCommand;
        let command = ScriptPromptCommand::new("TOPOGRID", Box::new(flow)).corner_at(1);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    let args: Vec<String> = serde_json::from_str(rest)
        .unwrap_or_else(|_| rest.split_whitespace().map(str::to_string).collect());
    app.topo_grid_apply(i, &args);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["TOPOGRID"], start_topo_grid));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TOPOGRID ",
    start: start_topo_grid,
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_marks_its_nodes_and_labels_its_lines() {
        let made = topo_grid([5.0, 5.0], [35.0, 25.0], 10.0, 1.0, 0);
        let frames = made.iter().filter(|e| matches!(e, EntityType::LwPolyline(_))).count();
        assert_eq!(frames, 2);
        // Nodes at x 10, 20, 30 and y 10, 20: two lines a cross.
        let ticks = made.iter().filter(|e| matches!(e, EntityType::Line(_))).count();
        assert_eq!(ticks, 3 * 2 * 2);
        let texts: Vec<&str> = made
            .iter()
            .filter_map(|e| match e {
                EntityType::Text(t) => Some(t.value.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 3 * 2 + 2 * 2);
        assert!(texts.contains(&"E 20") && texts.contains(&"N 10"));
    }
}
