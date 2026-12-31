use super::super::Message;
use crate::scene::pick::selection_state::MenuPlacement;
mod cursor_menus;
mod measurement;
mod mtext_editor;
mod mtext_menu;
mod mtext_preview;
#[cfg(test)]
mod mtext_tests;
mod mtext_toolbar;
mod placement;
mod qselect;
use crate::app::measurement_labels::{
    place_angles, place_labels, right_angle_mark, ScreenAngle, ScreenLabel,
};
use crate::t;
use crate::ui::popup::context_menu::{
    ContextMenu, MenuIcon, MenuItem, MenuRow, MENU_PAD_TOP, MENU_ROW_H,
};
use crate::ui::popup::quad_menu::{QuadMsg, QuadPanel, QuadUi};
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
use iced::advanced::layout;
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget;
use iced::advanced::{Layout, Shell, Widget};
use iced::widget::{
    button, checkbox, column, container, mouse_area, row, scrollable, stack, text, text_input,
    Space,
};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Rectangle, Size, Theme, Vector,
};
use crate::app::update::qselect::QSelectMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::TableMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::ContextMenuMsg;
use mtext_preview::*;
use placement::*;

pub(super) use cursor_menus::{viewport_context_menu_overlay, viewport_quad_overlay};
pub(super) use measurement::{
    area_marks_overlay, grip_tip_overlay, measurement_labels_overlay, measurement_overlay,
};
pub(in crate::app) use mtext_editor::MTEXT_EDITOR_WRITING_WIDTH;
#[cfg(test)]
use mtext_editor::MTEXT_EDITOR_MIN_SIZE;
pub(super) use mtext_editor::{
    editor_angle, level_on_screen, mtext_editor_overlay, mtext_inplace_overlay,
    table_cell_editor_overlay, InplaceShown, MTEXT_READABLE_BELOW_PX, MTEXT_READABLE_PX,
};
pub(in crate::app) use mtext_preview::{MTEXT_PREVIEW_EM_PX, MTEXT_PREVIEW_PAD};
pub(super) use placement::{position_canvas_overlay, position_canvas_overlay_near_cursor};
pub(in crate::app) use placement::{
    position_box_near_cursor, position_canvas_overlay_clamped, Side,
};
pub(super) use qselect::{qselect_tool_content, qselect_tool_title};

/// Widget id for the MText editor's text area (focused when Edit mode opens).
pub(in crate::app) const MTEXT_TEXT_ID: &str = "mtext_editor_text";

/// Widget id for the in-place TEXT editor's input (focused when it opens).
pub(in crate::app) const TEXT_INLINE_ID: &str = "text_inline_input";

/// In-place single-line TEXT editor: a plain text-entry box (no formatting
/// toolbar), anchored at the insertion-point click. Enter commits; Esc cancels.
pub(super) fn text_inline_overlay(
    ed: &super::super::text_inline::TextInlineState,
    canvas: (f32, f32),
) -> Element<'_, Message> {
    // The box grows with the text's on-screen size, up to the canvas width.
    let (cw, ch) = canvas;
    let field_w = (240.0 * ed.font_px / 13.0).min((cw - 20.0).max(240.0));
    let field = text_input(t!("Text").as_ref(), &ed.value)
        .id(iced::widget::Id::new(TEXT_INLINE_ID))
        .on_input(|v0| Message::TextInline(TextInlineMsg::Input(v0)))
        .on_submit(Message::TextInline(TextInlineMsg::Ok))
        .padding(6)
        .size(ed.font_px)
        .width(iced::Length::Fixed(field_w));

    let panel = container(field)
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            }
        })
        .padding(4);

    // Keep the box on-screen so its field stays clickable at the edges.
    let panel_w = field_w + 20.0;
    let panel_h = ed.font_px * 1.3 + 29.0;
    let anchor = iced::Point::new(
        (ed.screen_anchor.x - 6.0).clamp(0.0, (cw - panel_w).max(0.0)),
        (ed.screen_anchor.y - panel_h * 0.4).clamp(0.0, (ch - panel_h).max(0.0)),
    );
    position_canvas_overlay(anchor, panel.into())
}
