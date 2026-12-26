//! A plugin's tab strip (API v57) in a palette-style dock panel.

use iced::widget::{button, column, container, responsive, row, text};
use iced::{Background, Element, Fill, Length};

use super::*;
use crate::ui::style::text_metrics;

/// The height of a tab above its line.
const TAB_H: f32 = 26.0;

impl PluginPanelState {
    /// The body of a palette that ends in a tab strip: the page scrolls, and
    /// the strip stays in sight above it, with what stands over the strip and
    /// a search field at the top of the page. These take half the height at
    /// most, and scroll by themselves when that is too little.
    pub(super) fn page_under_its_tabs<'a>(&'a self) -> Option<Element<'a, Message>> {
        let (strip, above) = self.def.body().split_last()?;
        let DialogControl::Tabs { id, labels, pages, default_index } = strip else {
            return None;
        };
        if self.def.style != PanelStyle::Palette || self.hidden_controls.contains(id) {
            return None;
        }
        let selected = self.choice_values.get(id).copied().unwrap_or(*default_index);
        let page = pages.get(selected)?;
        let is_disabled = self.disabled_controls.contains(id);
        let part = move |all: &'a [DialogControl], shown: &'a [DialogControl], is_disabled: bool| {
            let view = move |c| self.in_stack(all, c, self.view_control_inner(c, is_disabled));
            stacked(shown, &self.hidden_controls, km::TOOL_GAP, view).width(Fill)
        };
        let (search, page): (_, Box<dyn Fn() -> Element<'a, Message> + 'a>) = match page {
            DialogControl::Column { controls, align_h: None, align_v: None }
                if matches!(controls.first(), Some(DialogControl::Text { label, .. }) if label.is_empty()) =>
            {
                let (search, rest) = controls.split_at(1);
                (search, Box::new(move || part(controls, rest, is_disabled).into()))
            }
            page => (&[][..], Box::new(move || self.view_field_item(page, is_disabled))),
        };
        let fields = !self.cell_errors.is_empty() || !self.kpis.is_empty();
        let area = responsive(move |size| {
            let inset = |part: iced::widget::Column<'a, Message>| container(part).padding(Padding::ZERO.top(km::TOOL_GAP));
            // One element for each part: a message that comes or goes above
            // the strip leaves the focus in the search field.
            let kept = column![
                part(above, above, false),
                self.tab_strip(id, labels, selected, is_disabled),
                part(search, search, is_disabled),
            ];
            let page = column![page()]
                .push(fields.then(|| host_edit_fields_view(&self.cell_errors, &self.kpis)))
                .spacing(km::TOOL_GAP);
            // A place of its own for each page: a tab starts at its top, not
            // where the tab before it was scrolled to.
            let mut page = Some(kit::scroll_area(inset(page)));
            let places = (0..pages.len()).map(|at| {
                page.take_if(|_| at == selected).unwrap_or_else(|| iced::widget::Space::new().into())
            });
            column![
                kit::scroll_area_up_to(inset(kept.spacing(km::TOOL_GAP)), size.height / 2.0),
                iced::widget::Column::with_children(places).width(Fill).height(Fill),
            ]
        });
        Some(area.into())
    }

    /// The tab strip `id`, and the selected tab's page under it.
    pub(super) fn palette_tabs<'a>(
        &'a self,
        id: &'a str,
        labels: &'a [String],
        pages: &'a [DialogControl],
        default_index: usize,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let selected = self.choice_values.get(id).copied().unwrap_or(default_index);
        column![self.tab_strip(id, labels, selected, is_disabled)]
            .extend(
                pages
                    .get(selected)
                    .map(|page| self.view_field_item(page, is_disabled)),
            )
            .spacing(km::TOOL_GAP)
            .width(Fill)
            .into()
    }

    /// One button per label over the full width, equally wide while every
    /// label fits, the selected one bold on an accent line. Picking a tab
    /// sends a choice selection, so the plugin hears it like a radio group.
    fn tab_strip<'a>(
        &'a self,
        id: &'a str,
        labels: &'a [String],
        selected: usize,
        is_disabled: bool,
    ) -> Element<'a, Message> {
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
        responsive(move |size| -> Element<'a, Message> {
            let shares = portions(&needs, size.width).into_iter().enumerate();
            row(shares.map(|(index, portion)| tab(index, portion))).into()
        })
        .height(TAB_H + km::TAB_LINE)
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
