//! Visual style status menu: the styles the viewport controls bar offers, for
//! when that bar is hidden (#3181).

use iced::widget::{button, container, row, text, Space};
use iced::{Background, Element, Fill, Theme};

use document::entities::ViewportRenderMode;

use crate::modules::view::visual_style::VISUAL_STYLES;
use crate::t;
use crate::ui::message::Message;
use crate::ui::messages::RenderMenuMsg;
use crate::ui::statusbar::status_menu::Entry;

/// The menu's style rows: each style's label, whether it is the current one,
/// and the mode a click sets.
pub fn style_rows(current: ViewportRenderMode) -> Vec<(&'static str, bool, ViewportRenderMode)> {
    VISUAL_STYLES
        .iter()
        .map(|style| (style.label, style.mode == current, style.mode))
        .collect()
}

pub fn menu_entries(current: ViewportRenderMode) -> Vec<Entry<'static>> {
    let mut entries: Vec<Entry<'static>> = style_rows(current)
        .into_iter()
        .map(|(label, active, mode)| {
            Entry::close(style_row(
                label,
                active,
                Message::RenderMenu(RenderMenuMsg::SetRenderMode(mode)),
            ))
        })
        .collect();
    entries.push(Entry::stay(divider()));
    entries.push(Entry::close(
        button(text(t!("Visual Styles Manager...")).size(11))
            .on_press(Message::Command("VISUALSTYLES".into()))
            .style(button::subtle)
            .width(Fill)
            .padding([4, 10]),
    ));
    entries
}

fn style_row(label: &'static str, active: bool, msg: Message) -> Element<'static, Message> {
    let content = row![
        crate::ui::icons::themed_check_cell(active),
        text(t!(label)).size(11),
    ]
    .spacing(6)
    .align_y(iced::Center);

    button(content)
        .on_press(msg)
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}

fn divider() -> Element<'static, Message> {
    container(Space::new().height(1))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        })
        .width(Fill)
        .padding([0, 4])
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_is_offered_and_only_the_current_one_is_checked() {
        let rows = style_rows(ViewportRenderMode::HiddenLine);
        assert_eq!(rows.len(), VISUAL_STYLES.len());
        let checked: Vec<_> = rows.iter().filter(|(_, active, _)| *active).collect();
        assert_eq!(checked.len(), 1);
        assert_eq!(checked[0].2, ViewportRenderMode::HiddenLine);
        assert_eq!(checked[0].0, "Hidden Line");
        // Two rows more: the divider and the manager.
        assert_eq!(
            menu_entries(ViewportRenderMode::HiddenLine).len(),
            VISUAL_STYLES.len() + 2
        );
    }
}
