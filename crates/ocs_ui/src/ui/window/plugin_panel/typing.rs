//! What the user types in a panel while its plugin registers the panel again.
//!
//! A plugin builds its panel from the keys it has heard so far, so a panel it
//! registers while the user types shows a field as it was some keys ago. The
//! panel remembers the values each field had since the plugin last caught up.
//! A registration that shows one of them is behind and leaves the field alone;
//! any other value is the plugin's own and replaces what was typed.

use super::*;

/// The most values kept per field. More than a user enters while a plugin
/// answers one key, also when dragging a slider.
const MAX_VALUES: usize = 64;

/// The values the user gave each field, by control id: first the one the
/// plugin last showed, last the one in the field now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typing(HashMap<String, Vec<String>>);

impl Typing {
    fn entered(&mut self, id: &str, before: String, now: String) {
        let values = self.0.entry(id.to_string()).or_insert_with(|| vec![before]);
        values.push(now);
        if values.len() > MAX_VALUES {
            // The first stays: a plugin that never repeats what it hears
            // keeps showing that one.
            values.remove(1);
        }
    }

    /// The plugin set these fields itself: what was typed there is gone.
    pub(super) fn replaced_by(&mut self, updates: &HashMap<String, DialogValue>) {
        self.0.retain(|id, _| {
            !matches!(
                updates.get(id),
                Some(DialogValue::Text(_) | DialogValue::Number(_) | DialogValue::FilePath(_))
            )
        });
    }
}

impl PluginPanelState {
    /// The user made `value` the text or number of the field `id`.
    pub(super) fn enter_text(&mut self, id: &str, value: String) {
        let before = self.text_values.insert(id.to_string(), value.clone());
        self.typing.entered(id, before.unwrap_or_default(), value);
    }

    /// The user made `value` the path of the file or folder field `id`.
    pub(super) fn enter_path(&mut self, id: &str, value: String) {
        let before = self.file_values.insert(id.to_string(), value.clone());
        self.typing.entered(id, before.unwrap_or_default(), value);
    }

    /// The user went on to something else (a button, a list row, an object in
    /// the drawing): the next registration may empty a field or show another
    /// object's values.
    pub fn end_typing(&mut self) {
        self.typing.0.clear();
    }

    /// Takes over what the user was typing in the panel `before`, which this
    /// one replaces, with the cursor of its text areas.
    pub fn continue_typing(&mut self, before: Self) {
        for (id, mut values) in before.typing.0 {
            let Some(shown) = self
                .text_values
                .get_mut(&id)
                .or_else(|| self.file_values.get_mut(&id))
            else {
                continue;
            };
            let Some(heard) = values.iter().position(|value| value == shown) else {
                continue;
            };
            values.drain(..heard);
            if let [_, .., now] = values.as_slice() {
                shown.clone_from(now);
                self.typing.0.insert(id, values);
            }
        }
        self.text_areas.take_over(before.text_areas, &self.text_values);
    }
}

/// Whether `msg` is the user still filling in fields, or only looking around
/// in the panel.
pub(super) fn goes_on_typing(msg: &PluginPanelMsg) -> bool {
    use PluginPanelMsg as Msg;
    matches!(
        msg,
        Msg::TextChange(..)
            | Msg::FileTextChange(..)
            | Msg::TextAreaAction(..)
            | Msg::SliderChange(..)
            | Msg::SectionToggle(..)
            | Msg::TableSort(..)
            | Msg::CadColorToggle(..)
            | Msg::HostPickerOpen(..)
            | Msg::HostTableFetchNext(..)
            | Msg::HostTableCellDraft(..)
            | Msg::TableCellChange(..)
            | Msg::TableCellDraft { .. }
            | Msg::SurfacePointer { .. }
    )
}
