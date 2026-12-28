//! A plugin's text field of several lines (API v62): the host's text
//! editor, its text kept with the window's other text values.

use iced::widget::{column, text, text_editor};

use super::*;

/// Height of one line of a text area, at the form's text size.
const LINE_HEIGHT: f32 = 16.0;
/// The text area's padding, top and bottom alike.
const PAD_Y: f32 = 4.0;

/// The editor of each text area of a window, by control id.
#[derive(Debug, Clone, Default)]
pub struct TextAreas(HashMap<String, text_editor::Content>);

/// Two sets are alike when every area holds the same text; the cursor and
/// selection are transient view state.
impl PartialEq for TextAreas {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .all(|(id, content)| other.0.get(id).is_some_and(|o| o.text() == content.text()))
    }
}

impl TextAreas {
    /// An editor for each text area in `controls`, holding its text.
    pub fn build<'c>(
        controls: impl IntoIterator<Item = &'c [DialogControl]>,
        text_values: &HashMap<String, String>,
    ) -> Self {
        let mut areas = Self::default();
        for controls in controls {
            areas.add(controls, text_values);
        }
        areas
    }

    fn add(&mut self, controls: &[DialogControl], text_values: &HashMap<String, String>) {
        for control in controls {
            match control {
                DialogControl::TextArea { id, default, .. } => {
                    let value = text_values.get(id).unwrap_or(default);
                    self.0
                        .insert(id.clone(), text_editor::Content::with_text(value));
                }
                DialogControl::Row { controls: sub, .. }
                | DialogControl::Column { controls: sub, .. }
                | DialogControl::Sized { controls: sub, .. }
                | DialogControl::Scroll { controls: sub, .. }
                | DialogControl::Fields { controls: sub, .. }
                | DialogControl::Tabs { pages: sub, .. }
                | DialogControl::Popup { controls: sub, .. } => self.add(sub, text_values),
                _ => {}
            }
        }
    }

    /// Gives each area the text a plugin's update set, keeping an area
    /// whose text is unchanged as it is (cursor and all).
    pub fn sync(&mut self, text_values: &HashMap<String, String>) {
        for (id, content) in &mut self.0 {
            if let Some(value) = text_values.get(id).filter(|v| **v != content.text()) {
                *content = text_editor::Content::with_text(value);
            }
        }
    }

    /// Takes over the editors of `before` with this set's areas, cursor and
    /// all, and gives each its text in `text_values`.
    pub fn take_over(&mut self, mut before: Self, text_values: &HashMap<String, String>) {
        for (id, content) in &mut self.0 {
            if let Some(kept) = before.0.remove(id) {
                *content = kept;
            }
        }
        self.sync(text_values);
    }

    /// Applies the user's `action` to the area `id`; its new text when the
    /// action edited it.
    pub fn perform(&mut self, id: &str, action: text_editor::Action) -> Option<String> {
        let content = self.0.get_mut(id)?;
        let edit = action.is_edit();
        content.perform(action);
        edit.then(|| content.text())
    }

    fn content(&self, id: &str) -> Option<&text_editor::Content> {
        self.0.get(id)
    }
}

/// The editor of the text area `id`, `lines` tall: read-only while
/// `is_disabled`, `on_action` taking the user's edits otherwise.
pub(crate) fn text_area_field<'a>(
    areas: &'a TextAreas,
    id: &str,
    hint: &'a str,
    lines: u16,
    is_disabled: bool,
    invalid: bool,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> Option<Element<'a, Message>> {
    let content = areas.content(id)?;
    let mut editor = text_editor(content)
        .placeholder(hint)
        .size(12)
        .padding([PAD_Y, 6.0])
        .height(f32::from(lines.max(1)) * LINE_HEIGHT + 2.0 * PAD_Y)
        .style(move |theme: &Theme, status| {
            let mut style = crate::ui::style::form::editor_field_style(theme, status);
            mark_edge(theme, &mut style.border, invalid);
            style
        });
    if !is_disabled {
        editor = editor.on_action(on_action);
    }
    Some(editor.into())
}

impl<'a> FormControlView<'a> {
    /// A text area under its label.
    pub(super) fn text_area(
        &self,
        id: &'a str,
        label: &'a str,
        lines: u16,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let pid = self.panel_id.map(str::to_string);
        let cid = id.to_string();
        let field = text_area_field(
            self.text_areas,
            id,
            self.hint(id),
            lines,
            is_disabled,
            self.marks.is_invalid(id),
            move |action| match &pid {
                Some(p) => Message::PluginPanel(PluginPanelMsg::TextAreaAction(
                    p.clone(),
                    cid.clone(),
                    action,
                )),
                None => Message::PluginDialog(PluginDialogMsg::TextAreaAction(cid.clone(), action)),
            },
        );
        match field {
            Some(field) => column![text(label).size(11), field]
                .spacing(4)
                .width(Fill)
                .into(),
            None => text(label).size(11).into(),
        }
    }
}
