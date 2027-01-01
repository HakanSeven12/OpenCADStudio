//! The Test Block tab's dynamic parameter panel.

use super::*;
use iced::widget::column;

/// Width of the floating Test Block widget panel, including its padding.
pub(super) const TEST_WIDGET_PANEL_W: f32 = 202.0;

const TEST_WIDGET_ROW_H: f32 = 26.0;

const TEST_WIDGET_ROW_GAP: f32 = 6.0;

const TEST_WIDGET_PAD: f32 = 6.0;

/// Height of the floating Test Block widget panel for the rows it shows.
pub(super) fn test_block_widgets_height(widgets: &crate::app::visibility::TestBlockWidgets) -> f32 {
    let rows = widgets.visibility.is_some() as usize + widgets.lookup.is_some() as usize;
    if rows == 0 {
        return 0.0;
    }
    TEST_WIDGET_PAD * 2.0
        + rows as f32 * TEST_WIDGET_ROW_H
        + (rows - 1) as f32 * TEST_WIDGET_ROW_GAP
}

/// Floating lists for the Test Block window: the current visibility state
/// and lookup value stay on screen instead of living only on a grip of the
/// selected reference.
pub(super) fn test_block_widgets_panel<'a>(
    widgets: &crate::app::visibility::TestBlockWidgets,
) -> Element<'a, Message> {
    let mut col = column![].spacing(TEST_WIDGET_ROW_GAP);
    if let Some(widget) = &widgets.visibility {
        col = col.push(test_block_widget_picker(
            widget,
            "test-block-visibility",
            |v0| Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(v0)),
        ));
    }
    if let Some(widget) = &widgets.lookup {
        col = col.push(test_block_widget_picker(
            widget,
            "test-block-lookup",
            |v0| Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(v0)),
        ));
    }
    container(col)
        .padding(TEST_WIDGET_PAD)
        .width(iced::Length::Fixed(TEST_WIDGET_PANEL_W))
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn test_block_widget_picker<'a>(
    widget: &crate::app::visibility::TestWidget,
    id: &'static str,
    on_pick: fn(usize) -> Message,
) -> Element<'a, Message> {
    let labels = widget.items.clone();
    container(
        crate::ui::dropdown_list::pick_list(
            widget.current,
            (0..widget.items.len()).collect::<Vec<_>>(),
            move |idx: &usize| labels.get(*idx).cloned().unwrap_or_default(),
        )
        .on_select(on_pick)
        .placeholder(widget.label.clone())
        .text_size(12)
        .padding([4, 6])
        .width(Fill),
    )
    .id(iced::widget::Id::new(id))
    .into()
}
