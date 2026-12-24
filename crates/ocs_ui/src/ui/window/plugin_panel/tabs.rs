//! A plugin's tab strip (API v57) in a palette-style dock panel.

use iced::widget::{button, column, container, responsive, row, text};
use iced::{Background, Element, Fill, Length};

use super::*;
use crate::ui::style::text_metrics;

/// The height of a tab above its line.
const TAB_H: f32 = 26.0;

impl PluginPanelState {
    /// The tab strip `id`: one button per label over the full width, equally
    /// wide while every label fits, the selected one bold on an accent line,
    /// and the selected tab's page under them. Picking a tab sends a choice
    /// selection, so the plugin hears it like a radio group.
    pub(super) fn palette_tabs<'a>(
        &'a self,
        id: &'a str,
        labels: &'a [String],
        pages: &'a [DialogControl],
        default_index: usize,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let selected = self.choice_values.get(id).copied().unwrap_or(default_index);
        let needs: Vec<f32> = labels
            .iter()
            .map(|label| text_metrics::width(label, ui_text::UI, true) + 2.0 * km::CELL_PAD_X)
            .collect();
        let tab = move |index: usize, portion: u16| -> Element<'a, Message> {
            let label = &labels[index];
            let is_selected = index == selected;
            let mut caption = text(label.as_str())
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .wrapping(iced::widget::text::Wrapping::None);
            if is_selected {
                caption = caption.font(iced::Font::DEFAULT.weight(iced::font::Weight::Bold));
            }
            let pick = button(container(caption).center(Fill).clip(true))
                .padding([0.0, km::CELL_PAD_X])
                .width(Fill)
                .height(TAB_H)
                .style(move |theme: &Theme, status| tab_style(theme, status, is_selected))
                .on_press_maybe((!is_disabled).then(|| {
                    Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                        self.def.id.clone(),
                        id.to_string(),
                        index,
                        label.clone(),
                    ))
                }));
            let line = container(Space::new().width(Fill).height(km::TAB_LINE)).style(move |theme: &Theme| {
                container::Style {
                    background: Some(Background::Color(if is_selected {
                        chrome::accent(theme)
                    } else {
                        chrome::surface_raised(theme)
                    })),
                    ..Default::default()
                }
            });
            column![pick, line].width(Length::FillPortion(portion)).into()
        };
        let strip = responsive(move |size| -> Element<'a, Message> {
            let shares = portions(&needs, size.width).into_iter().enumerate();
            row(shares.map(|(index, portion)| tab(index, portion))).into()
        })
        .height(TAB_H + km::TAB_LINE);
        column![strip]
            .extend(
                pages
                    .get(selected)
                    .map(|page| self.view_field_item(page, is_disabled)),
            )
            .spacing(km::TOOL_GAP)
            .width(Fill)
            .into()
    }
}

/// How the tabs share `width`: equally while every label fits in an equal
/// part, else in proportion to what each needs, so a long one is not cut
/// while a short one has room to spare.
fn portions(needs: &[f32], width: f32) -> Vec<u16> {
    let equal = width / needs.len().max(1) as f32;
    if needs.iter().all(|need| *need <= equal) {
        return vec![1; needs.len()];
    }
    needs.iter().map(|need| need.ceil().max(1.0) as u16).collect()
}

fn tab_style(theme: &Theme, status: button::Status, is_selected: bool) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: (hovered && !is_selected).then(|| Background::Color(chrome::hover(theme))),
        text_color: if is_selected || hovered {
            chrome::strong(theme)
        } else {
            chrome::tab_text(theme)
        },
        ..Default::default()
    }
}

#[cfg(test)]
#[test]
fn tabs_are_equally_wide_until_a_label_would_be_cut() {
    assert_eq!(portions(&[60.0, 95.0], 200.0), [1, 1]);
    assert_eq!(portions(&[60.0, 95.0], 180.0), [60, 95]);
}
