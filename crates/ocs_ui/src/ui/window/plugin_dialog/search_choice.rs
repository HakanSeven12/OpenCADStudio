//! A plugin dropdown the user filters by typing (API v60): the host's own
//! searchable list (`combo_box`), as its layer field uses.

use iced::widget::{column, combo_box, text};

use super::*;

/// The typed filter and the list of each searchable dropdown, by control
/// id, kept with the options it was built from.
#[derive(Debug, Clone, Default)]
pub struct SearchChoices(HashMap<String, (Vec<String>, combo_box::State<ChoiceOption>)>);

/// Two sets are alike when they list the same options; the typed filter is
/// transient view state.
impl PartialEq for SearchChoices {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .all(|(id, (options, _))| other.0.get(id).is_some_and(|(o, _)| o == options))
    }
}

impl SearchChoices {
    /// The states of the `searchable` dropdowns found in `controls`.
    pub fn build<'c>(
        controls: impl IntoIterator<Item = &'c [DialogControl]>,
        searchable: &[String],
        dynamic: &HashMap<String, Vec<String>>,
    ) -> Self {
        let mut choices = Self::default();
        choices.refresh(controls, searchable, dynamic);
        choices
    }

    /// Rebuilds the state of each dropdown whose options changed (a
    /// plugin's `options` update); the others keep their typed filter.
    pub fn refresh<'c>(
        &mut self,
        controls: impl IntoIterator<Item = &'c [DialogControl]>,
        searchable: &[String],
        dynamic: &HashMap<String, Vec<String>>,
    ) {
        for controls in controls {
            for id in searchable {
                let Some(options) = dynamic.get(id).or_else(|| choice_options(controls, id)) else {
                    continue;
                };
                if self.0.get(id).is_some_and(|(o, _)| o == options) {
                    continue;
                }
                let state = combo_box::State::new(choice_list(options));
                self.0.insert(id.clone(), (options.clone(), state));
            }
        }
    }

    /// The state of the searchable dropdown `id`, if it is one.
    pub fn get(&self, id: &str) -> Option<&combo_box::State<ChoiceOption>> {
        self.0.get(id).map(|(_, state)| state)
    }
}

/// The options of the `Choice` control `id` in `controls`.
fn choice_options<'c>(controls: &'c [DialogControl], id: &str) -> Option<&'c Vec<String>> {
    controls.iter().find_map(|c| match c {
        DialogControl::Choice {
            id: cid, options, ..
        } if cid == id => Some(options),
        DialogControl::Row { controls: sub, .. }
        | DialogControl::Column { controls: sub, .. }
        | DialogControl::Sized { controls: sub, .. }
        | DialogControl::Scroll { controls: sub, .. }
        | DialogControl::Fields { controls: sub, .. }
        | DialogControl::Tabs { pages: sub, .. }
        | DialogControl::Popup { controls: sub, .. } => choice_options(sub, id),
        _ => None,
    })
}

fn choice_list(options: &[String]) -> Vec<ChoiceOption> {
    options
        .iter()
        .enumerate()
        .map(|(index, label)| ChoiceOption {
            index,
            label: label.clone(),
        })
        .collect()
}

/// The searchable dropdown `id`'s field, if it is one and enabled: the
/// selected option shown, the list filtered as the user types, a pick
/// sending `on_pick`; `hint` shows while the user's typed filter is empty
/// and nothing is selected.
pub(crate) fn search_field<'a>(
    choices: &'a SearchChoices,
    id: &str,
    hint: &str,
    selected: usize,
    is_disabled: bool,
    invalid: bool,
    on_pick: impl Fn(ChoiceOption) -> Message + 'static,
) -> Option<combo_box::ComboBox<'a, ChoiceOption, Message>> {
    // A disabled dropdown is drawn as a plain one, which refuses picks.
    if is_disabled {
        return None;
    }
    let entry = choices.0.get(id)?;
    let current = entry.0.get(selected).map(|label| ChoiceOption {
        index: selected,
        label: label.clone(),
    });
    Some(
        combo_box(&entry.1, hint, current.as_ref(), on_pick)
            .input_style(marked_input(crate::ui::kit::combo_style, invalid))
            .menu_style(crate::ui::kit::pick_menu_style)
            .width(Fill),
    )
}

impl<'a> FormControlView<'a> {
    /// The dropdown `id` as a searchable field, if the plugin made it one.
    pub(super) fn search_choice(
        &self,
        id: &'a str,
        label: &'a str,
        is_disabled: bool,
    ) -> Option<Element<'a, Message>> {
        let selected = self.choice_values.get(id).copied().unwrap_or(0);
        let pid = self.panel_id.map(str::to_string);
        let cid = id.to_string();
        let field = search_field(
            self.search_choices,
            id,
            self.hint(id),
            selected,
            is_disabled,
            self.marks.is_invalid(id),
            move |opt| match &pid {
                Some(p) => Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                    p.clone(),
                    cid.clone(),
                    opt.index,
                    opt.label,
                )),
                None => {
                    Message::PluginDialog(PluginDialogMsg::ChoiceSelect(cid.clone(), opt.index))
                }
            },
        )?;
        Some(
            column![text(label).size(11), field.padding([3, 6]).size(12)]
                .spacing(4)
                .width(Fill)
                .into(),
        )
    }
}
