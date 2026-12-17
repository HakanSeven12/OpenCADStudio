//! ADDLEGEND (#4549): a legend of what model space draws with — one row per
//! linetype in use (other than Continuous) with a sample line, and one row
//! per block in use with a scaled sample of it, each named beside its sample.
//! Sizes follow the text height times the current annotation scale.

use document::entities::{Insert, Line, Text};
use document::types::Vector3;
use document::EntityType;
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::command::{PromptAnswers, PromptStep, ScriptPromptCommand};

fn parse_xy(text: &str) -> Option<[f64; 2]> {
    let mut parts = text.split(',');
    Some([parts.next()?.trim().parse().ok()?, parts.next()?.trim().parse().ok()?])
}

fn flow(answers: &[String]) -> PromptStep {
    let mut q = PromptAnswers::new(answers);
    match q.text(crate::t!("ADDLEGEND  Specify the top left corner of the legend:").into_owned(), None) {
        Ok(at) if parse_xy(&at).is_some() => PromptStep::Run(format!("ADDLEGEND {at}")),
        Ok(_) => PromptStep::Retry("Invalid point."),
        Err(step) => step,
    }
}

/// The linetypes model space draws with (an object's own, or its layer's when
/// ByLayer), Continuous left out, and the blocks it inserts, by name.
pub(crate) fn legend_contents(doc: &document::Document) -> (Vec<(String, String)>, Vec<String>) {
    let model = doc.block_records.get("*Model_Space").map(|record| record.handle);
    let mut linetypes = std::collections::BTreeSet::new();
    let mut blocks = std::collections::BTreeSet::new();
    for entity in doc.entities() {
        let common = entity.common();
        if Some(common.owner_handle) != model {
            continue;
        }
        let name = if common.linetype.eq_ignore_ascii_case("ByLayer") || common.linetype.is_empty() {
            doc.layers.get(&common.layer).map(|layer| layer.line_type.clone()).unwrap_or_default()
        } else {
            common.linetype.clone()
        };
        if !name.is_empty() && !["CONTINUOUS", "BYBLOCK", "BYLAYER"].contains(&name.to_ascii_uppercase().as_str()) {
            linetypes.insert(name);
        }
        if let EntityType::Insert(insert) = entity {
            let xref = doc
                .block_records
                .get(&insert.block_name)
                .is_some_and(|b| b.flags.is_xref || b.flags.is_xref_overlay);
            if !insert.block_name.starts_with('*') && !xref {
                blocks.insert(insert.block_name.clone());
            }
        }
    }
    // The words of a description, without the drawn pattern after them
    // ("Center ____ _ ____" → "Center"): the legend draws the sample.
    let described = |text: &str| {
        let words = [" _", " -", " .", " \u{b7}", "_"]
            .iter()
            .filter_map(|cut| text.find(cut))
            .min()
            .map_or(text, |end| &text[..end]);
        words.trim().to_string()
    };
    let linetypes = linetypes
        .into_iter()
        .map(|name| {
            let description = doc
                .line_types
                .iter()
                .find(|lt| lt.name.eq_ignore_ascii_case(&name))
                .map(|lt| described(&lt.description))
                .unwrap_or_default();
            // A description that only repeats the name adds nothing.
            let description = if description.eq_ignore_ascii_case(&name) { String::new() } else { description };
            (name, description)
        })
        .collect();
    (linetypes, blocks.into_iter().collect())
}

impl OpenCADStudio {
    fn legend_apply(&mut self, i: usize, at: [f64; 2]) {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let size = doc.header.text_height * f64::from(scene.display_settings.annotation_scale).max(1e-9);
        let (linetypes, blocks) = legend_contents(doc);
        if linetypes.is_empty() && blocks.is_empty() {
            self.command_line
                .push_error("ADDLEGEND  Model space uses no linetypes or blocks to list.");
            return;
        }
        let row = size * 3.0;
        let sample = size * 12.0;
        let text = |value: &str, x: f64, y: f64, height: f64| {
            let mut t = Text::with_value(value.to_string(), Vector3::new(x, y, 0.0));
            t.height = height;
            t.vertical_alignment = document::entities::TextVerticalAlignment::Middle;
            t.alignment_point = Some(t.insertion_point);
            EntityType::Text(t)
        };
        // (entity, keeps its own appearance)
        let mut made: Vec<(EntityType, bool)> = vec![(text("LEGEND", at[0], at[1] - row * 0.5, size * 1.4), false)];
        let mut y = at[1] - row * 1.5;
        for (name, description) in &linetypes {
            let mut line = Line::new();
            line.start = Vector3::new(at[0], y, 0.0);
            line.end = Vector3::new(at[0] + sample, y, 0.0);
            line.common.linetype = name.clone();
            made.push((EntityType::Line(line), true));
            let label = if description.is_empty() { name.clone() } else { format!("{name}  {description}") };
            made.push((text(&label, at[0] + sample + size * 2.0, y, size), false));
            y -= row;
        }
        for name in &blocks {
            // The sample fits the row's height, centred on the sample span.
            let probe = Insert::new(name.clone(), Vector3::new(0.0, 0.0, 0.0));
            let fitted = crate::entities::bounds::insert_world_bounds(doc, &probe).and_then(|b| {
                let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
                let scale = (sample / w.max(1e-12)).min(row * 0.8 / h.max(1e-12));
                let centre = ((b.min.x + b.max.x) * 0.5, (b.min.y + b.max.y) * 0.5);
                (w.max(h) > 1e-12 && scale.is_finite()).then_some((scale, centre))
            });
            let Some((scale, centre)) = fitted else {
                continue;
            };
            let mut insert = Insert::new(
                name.clone(),
                Vector3::new(at[0] + sample * 0.5 - centre.0 * scale, y - centre.1 * scale, 0.0),
            );
            insert.set_scale_unchecked(scale, scale, scale);
            made.push((EntityType::Insert(insert), true));
            let label = match doc.block_records.get(name).map(|b| b.description.trim()) {
                Some(description) if !description.is_empty() && !description.eq_ignore_ascii_case(name) => {
                    format!("{name}  {description}")
                }
                _ => name.clone(),
            };
            made.push((text(&label, at[0] + sample + size * 2.0, y, size), false));
            y -= row;
        }
        let count = linetypes.len() + blocks.len();
        self.push_undo_snapshot(i, "ADDLEGEND");
        for (entity, keep) in made {
            if keep {
                self.commit_entity_handle_keep_appearance(entity, false);
            } else {
                self.commit_entity_handle(entity);
            }
        }
        self.command_line
            .push_output(&format!("ADDLEGEND  {count} row(s)."));
    }
}

fn start_legend(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest).trim();
    if let Some(at) = parse_xy(rest) {
        app.legend_apply(i, at);
        return Some(Task::none());
    }
    use crate::command::CadCommand;
    let command = ScriptPromptCommand::new("ADDLEGEND", Box::new(flow));
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["ADDLEGEND"], start_legend));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ADDLEGEND ",
    start: start_legend,
});
