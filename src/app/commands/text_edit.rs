//! JUSTIFYTEXT, SCALETEXT and TEXTALIGN (Annotate > Text).

use super::keynotes::first_word;
use super::{AppCommandPrefix, AppCommandStart};
use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::annotate::text_edit::{
    align_anchor, align_positions, frame_size, in_the_drawing, is_text, justified, moved,
    parse_handles, scaled, text_align_setting, text_height, Justify, JustifyTextCommand,
    ScaleTextCommand, TextAlignCommand, TextFrame,
};
use crate::modules::draw::select::SelectObjectsCommand;
use document::{EntityType, Handle};
use iced::Task;

/// JUSTIFYTEXT and SCALETEXT: the prompt for the selected text, or the
/// question for it.
fn start_text_change(
    app: &mut OpenCADStudio,
    i: usize,
    name: &'static str,
    pending: &str,
) -> Option<Task<Message>> {
    let preselected = app.selected_text(i);
    if !preselected.is_empty() {
        return Some(app.start_text_prompt(i, name, preselected));
    }
    let command = SelectObjectsCommand::filtered(name, pending, "Select objects:", is_text);
    Some(app.start_count_command(i, Box::new(command)))
}

/// The text picked at `Select objects:` goes to the prompt of `name`.
fn change_selected_text(app: &mut OpenCADStudio, i: usize, name: &str) -> Option<Task<Message>> {
    let handles = app.selected_text(i);
    // Nothing selected ends the command quietly.
    if handles.is_empty() {
        return Some(Task::none());
    }
    Some(app.start_text_prompt(i, name, handles))
}

fn start_justifytext(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    start_text_change(app, i, "JUSTIFYTEXT", "_JUSTIFYTEXTSEL")
}

fn justifytext_selected(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    change_selected_text(app, i, "JUSTIFYTEXT")
}

/// `_JUSTIFYTEXTAPPLY <option> <handles>`.
fn justifytext_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let (option, list) = first_word(first_word(command_text).1);
    if let Some(j) = Justify::parse(option) {
        let handles = parse_handles(list);
        app.replace_texts(i, "JUSTIFYTEXT", &handles, |doc, e| justified(e, doc, j));
    }
    app.tabs[i].scene.session.deselect_all();
    Some(Task::none())
}

fn start_scaletext(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    start_text_change(app, i, "SCALETEXT", "_SCALETEXTSEL")
}

fn scaletext_selected(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    change_selected_text(app, i, "SCALETEXT")
}

fn scaletext_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.apply_scaletext(i, first_word(command_text).1);
    Some(Task::none())
}

fn start_textalign(app: &mut OpenCADStudio, _: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].scene.session.deselect_all();
    app.command_line
        .push_output(&TextAlignCommand::current_settings());
    Some(app.start_count_command(i, Box::new(TextAlignCommand::new())))
}

fn textalign_apply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.apply_textalign(i, first_word(command_text).1);
    Some(Task::none())
}

inventory::submit!(AppCommandStart::new(&["JUSTIFYTEXT"], start_justifytext));
inventory::submit!(AppCommandPrefix { prefix: "JUSTIFYTEXT ", start: start_justifytext });
inventory::submit!(super::AppCommandMatch {
    matches: |cmd| super::is_step(cmd, &["_JUSTIFYTEXTSEL"]),
    start: justifytext_selected,
});
inventory::submit!(AppCommandPrefix { prefix: "_JUSTIFYTEXTAPPLY ", start: justifytext_apply });
inventory::submit!(AppCommandStart::new(&["SCALETEXT"], start_scaletext));
inventory::submit!(AppCommandPrefix { prefix: "SCALETEXT ", start: start_scaletext });
inventory::submit!(super::AppCommandMatch {
    matches: |cmd| super::is_step(cmd, &["_SCALETEXTSEL"]),
    start: scaletext_selected,
});
inventory::submit!(AppCommandPrefix { prefix: "_SCALETEXTAPPLY ", start: scaletext_apply });
inventory::submit!(AppCommandStart::new(&["TEXTALIGN"], start_textalign));
inventory::submit!(AppCommandPrefix { prefix: "TEXTALIGN ", start: start_textalign });
inventory::submit!(AppCommandPrefix { prefix: "_TEXTALIGNAPPLY ", start: textalign_apply });

impl OpenCADStudio {
    /// The selected TEXT and MTEXT, in selection order.
    fn selected_text(&self, i: usize) -> Vec<Handle> {
        let scene = &self.tabs[i].scene;
        scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|h| scene.session.document.get_entity(*h).is_some_and(is_text))
            .collect()
    }

    fn start_text_prompt(&mut self, i: usize, name: &str, handles: Vec<Handle>) -> Task<Message> {
        let command: Box<dyn CadCommand> = if name == "JUSTIFYTEXT" {
            Box::new(JustifyTextCommand::new(handles))
        } else {
            let text_size = self.tabs[i].scene.session.document.header.text_height;
            Box::new(ScaleTextCommand::new(handles, text_size))
        };
        self.start_count_command(i, command)
    }

    /// Replace each of `handles` by what `change` makes of it, as one undo
    /// step; returns how many changed.
    pub(super) fn replace_texts(
        &mut self,
        i: usize,
        label: &str,
        handles: &[Handle],
        mut change: impl FnMut(&document::Document, &EntityType) -> Option<EntityType>,
    ) -> usize {
        let doc = &self.tabs[i].scene.session.document;
        let updates: Vec<(Handle, EntityType)> = handles
            .iter()
            .filter(|h| !self.tabs[i].scene.is_layer_locked(**h))
            .filter_map(|h| {
                let entity = doc.get_entity(*h)?;
                change(doc, entity).map(|new| (*h, new))
            })
            .collect();
        let changed: Vec<Handle> = updates.iter().map(|(h, _)| *h).collect();
        let mut updates = updates.into_iter();
        self.apply_property_op(i, label, &changed, |app, handle| {
            let Some((_, new)) = updates.next() else {
                return;
            };
            if let Some(entity) = app.tabs[i]
                .scene
                .session.document
                .entities_mut()
                .find(|e| e.common().handle == handle)
            {
                *entity = new;
            }
        });
        changed.len()
    }

    /// `_SCALETEXTAPPLY <base> <H|S|P|M> <value or text> <handles>`.
    fn apply_scaletext(&mut self, i: usize, rest: &str) {
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let [base, mode, value, list] = parts[..] else {
            return;
        };
        let base = match base {
            "Existing" => None,
            other => Justify::parse(other),
        };
        let handles = parse_handles(list);
        self.tabs[i].scene.session.deselect_all();
        let doc = &self.tabs[i].scene.session.document;
        // The height each object gets; `None` leaves it out.
        type Height<'a> = Box<dyn Fn(&document::Document, &EntityType) -> Option<f64> + 'a>;
        let target: Height<'_> = match mode {
            "H" => {
                let h = crate::entities::common::parse_typed_length(value).unwrap_or(0.0);
                Box::new(move |_, _| Some(h))
            }
            "S" => {
                let k = crate::entities::entry::parse_entry(
                    value,
                    crate::entities::entry::EntryKind::Scalar,
                )
                .unwrap_or(1.0);
                Box::new(move |_, e| text_height(e).map(|h| h * k))
            }
            "M" => {
                let source = parse_handles(value)
                    .first()
                    .and_then(|h| doc.get_entity(*h))
                    .and_then(text_height);
                let Some(h) = source else {
                    return;
                };
                Box::new(move |_, _| Some(h))
            }
            // Paper height: annotative objects only, at the current
            // annotation scale.
            "P" => {
                let h = crate::entities::common::parse_typed_length(value).unwrap_or(0.0);
                let scale = self.tabs[i].scene.creation_annotation_multiplier();
                let ignored = handles
                    .iter()
                    .filter_map(|h| doc.get_entity(*h))
                    .filter(|e| !crate::scene::annotative::is_annotative(doc, e))
                    .count();
                if ignored > 0 {
                    self.command_line.push_output(&crate::tr!(
                        "text-edit",
                        "non-annotative",
                        count = ignored.to_string()
                    ));
                }
                Box::new(move |doc, e| {
                    crate::scene::annotative::is_annotative(doc, e).then_some(h * scale)
                })
            }
            _ => return,
        };
        let n = self.replace_texts(i, "SCALETEXT", &handles, |doc, e| {
            let new_height = target(doc, e)?;
            let old = text_height(e).filter(|h| *h > 0.0)?;
            scaled(e, doc, base, new_height / old)
        });
        if n > 0 || mode != "P" {
            self.command_line.push_output(&crate::tr!(
                "text-edit",
                "changed",
                count = n.to_string()
            ));
        }
    }

    /// `_TEXTALIGNAPPLY {"handles", "target", "first", "second"}`.
    fn apply_textalign(&mut self, i: usize, rest: &str) {
        let Ok(request) = serde_json::from_str::<serde_json::Value>(rest) else {
            return;
        };
        let handles = parse_handles(request["handles"].as_str().unwrap_or(""));
        let target = request["target"]
            .as_str()
            .map(parse_handles)
            .and_then(|h| h.first().copied());
        let point = |v: &serde_json::Value| Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?]);
        let Some(second) = point(&request["second"]) else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let anchor_of = |h: Handle| {
            let e = doc.get_entity(h)?;
            let frame = TextFrame::of(e, doc)?;
            let j = align_anchor(text_align_setting());
            let (w, hgt) = frame_size(&frame);
            Some((in_the_drawing(e, frame.anchor(j))?, w, hgt))
        };
        // Aligning to a text starts the line at its anchor; that text stays.
        let first = match target {
            Some(t) => anchor_of(t).map(|(p, _, _)| p),
            None => point(&request["first"]),
        };
        let Some(first) = first else {
            return;
        };
        let movers: Vec<Handle> = handles.into_iter().filter(|h| Some(*h) != target).collect();
        let anchors: Vec<([f64; 2], f64, f64)> =
            movers.iter().filter_map(|h| anchor_of(*h)).collect();
        if anchors.len() != movers.len() {
            return;
        }
        let mut list = anchors.clone();
        let mut handles_in_order = movers.clone();
        if let Some(t) = target {
            if let Some(a) = anchor_of(t) {
                list.insert(0, a);
                handles_in_order.insert(0, t);
            }
        }
        let goals = align_positions(&list, first, second);
        let deltas: std::collections::HashMap<Handle, [f64; 2]> = handles_in_order
            .iter()
            .zip(list.iter().zip(goals))
            .map(|(h, ((from, _, _), to))| (*h, [to[0] - from[0], to[1] - from[1]]))
            .collect();
        self.replace_texts(i, "TEXTALIGN", &movers, |_, e| {
            let delta = deltas.get(&e.common().handle)?;
            moved(e, *delta)
        });
        self.tabs[i].scene.session.deselect_all();
    }
}
