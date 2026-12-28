//! A plugin's popup (API v79): a trigger control that opens a popup of
//! controls over its dialog or panel.

use iced::widget::{column, container};
use iced::{Background, Border, Element, Length, Theme};

use super::*;

/// The popup's width when the plugin names none.
const DEFAULT_WIDTH: f32 = 240.0;

/// `trigger` in place, with `content` in a popup under it while `open`. A
/// message from the trigger toggles the popup instead of reaching the
/// plugin; a click outside the popup or Escape closes it.
pub(crate) fn popup<'a>(
    trigger: Element<'a, Message>,
    content: Vec<Element<'a, Message>>,
    open: bool,
    width: Option<f32>,
    toggle: impl Fn(bool) -> Message,
) -> Element<'a, Message> {
    // Built only while it is open, so that a scrolled list starts at its top
    // each time.
    let content = if open { content } else { Vec::new() };
    let flip = toggle(!open);
    let trigger = trigger.map(move |_| flip.clone());
    let content = container(column(content).spacing(6))
        .padding(6)
        .width(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            border: Border {
                color: theme.palette().background.strong.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });
    crate::ui::drop_down_fit::drop_down_fit_start(
        iced_aw::DropDown::new(trigger, content, open)
            .width(Length::Fixed(width.unwrap_or(DEFAULT_WIDTH).max(1.0)))
            .alignment(iced_aw::drop_down::Alignment::Bottom)
            .offset(2.0)
            .on_dismiss(toggle(false)),
    )
}

/// The ids of the popups among `controls`, at any depth.
pub fn popup_ids(controls: &[DialogControl]) -> Vec<String> {
    let mut out = Vec::new();
    for control in controls {
        match control {
            DialogControl::Popup { id, controls, .. } => {
                out.push(id.clone());
                out.extend(popup_ids(controls));
            }
            DialogControl::Row { controls, .. }
            | DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. }
            | DialogControl::Fields { controls, .. }
            | DialogControl::Tabs {
                pages: controls, ..
            } => out.extend(popup_ids(controls)),
            _ => {}
        }
    }
    out
}

impl<'a> FormControlView<'a> {
    /// The popup `id` of a dialog or a form panel.
    pub(super) fn popup(
        &self,
        id: &'a str,
        controls: &'a [DialogControl],
        width: Option<f32>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let Some((trigger, content)) = controls.split_first() else {
            return column![].into();
        };
        let trigger = self.view_control_inner(trigger, is_disabled);
        let open = !is_disabled && self.bool_values.get(id).copied().unwrap_or(false);
        let content = content
            .iter()
            .map(|control| self.view_control_inner(control, is_disabled))
            .collect();
        let panel = self.panel_id.map(str::to_string);
        let id = id.to_string();
        popup(trigger, content, open, width, move |open| match &panel {
            Some(panel) => {
                Message::PluginPanel(PluginPanelMsg::BoolToggle(panel.clone(), id.clone(), open))
            }
            None => Message::PluginDialog(PluginDialogMsg::BoolToggle(id.clone(), open)),
        })
    }
}
