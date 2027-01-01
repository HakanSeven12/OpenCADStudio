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

/// In-place single-line TEXT editor. Enter commits and Esc cancels.
pub(super) fn text_inline_overlay(
    ed: &super::super::text_inline::TextInlineState,
    canvas: (f32, f32),
) -> Element<'_, Message> {
    const INPUT_PAD: f32 = 6.0;
    const PANEL_PAD: f32 = 4.0;
    const MIN_FIELD_WIDTH: f32 = 240.0;

    let (cw, ch) = canvas;
    let text_width = crate::ui::style::text_metrics::measure(
        &ed.value,
        ed.font_px,
        false,
        iced::advanced::text::Shaping::Advanced,
    );
    let field_w = (text_width.max(ed.drawn_width_px) + 2.0 * INPUT_PAD + ed.font_px)
        .max(MIN_FIELD_WIDTH)
        .min((cw - 2.0 * PANEL_PAD).max(0.0));
    let field = text_input(t!("Text").as_ref(), &ed.value)
        .id(iced::widget::Id::new(TEXT_INLINE_ID))
        .on_input(|v0| Message::TextInline(TextInlineMsg::Input(v0)))
        .on_submit(Message::TextInline(TextInlineMsg::Ok))
        .padding(INPUT_PAD)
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
        .padding(PANEL_PAD);

    // Shift the box into view when the text starts close to a canvas edge.
    let panel_w = field_w + 2.0 * PANEL_PAD;
    let panel_h = ed.font_px * 1.3 + 2.0 * (PANEL_PAD + INPUT_PAD);
    let anchor = iced::Point::new(
        (ed.screen_anchor.x - PANEL_PAD - INPUT_PAD).clamp(0.0, (cw - panel_w).max(0.0)),
        (ed.screen_anchor.y - panel_h * 0.5).clamp(0.0, (ch - panel_h).max(0.0)),
    );
    position_canvas_overlay(anchor, panel.into())
}

#[cfg(test)]
#[test]
fn text_inline_overlay_fits_the_line_and_stays_on_canvas() {
    use super::super::text_inline::{TextEntityField, TextInlineState};
    use iced_test::{selector, simulator::Simulator};

    let canvas = (1200.0, 650.0);
    let field_bounds = |editor: &TextInlineState, (width, height)| {
        let mut ui = Simulator::with_size(
            Default::default(),
            Size::new(width, height),
            text_inline_overlay(editor, (width, height)),
        );
        ui.find(selector::id(TEXT_INLINE_ID))
            .expect("the inline input")
            .visible_bounds()
            .expect("the inline input is visible")
    };
    let mut editor = TextInlineState {
        pos: glam::DVec3::ZERO,
        value: "Nota".into(),
        height: 2.5,
        editing: None,
        field: TextEntityField::Text,
        creation: None,
        screen_anchor: iced::Point::new(80.0, 100.0),
        drawn_width_px: 0.0,
        font_px: 13.0,
        typed_keys: Default::default(),
    };

    let short = field_bounds(&editor, canvas);
    editor.value = "Cotas em milímetros. Vistas por projeção do modelo.".repeat(3);
    let long = field_bounds(&editor, canvas);
    assert!(long.width > 2.0 * short.width);
    assert!((long.x - short.x).abs() < 1.0);

    editor.drawn_width_px = 1040.0;
    let drawn = field_bounds(&editor, canvas);
    assert!(drawn.width >= editor.drawn_width_px);

    editor.screen_anchor = iced::Point::new(150.0, 180.0);
    let narrow = (180.0, 192.0);
    let clipped = field_bounds(&editor, narrow);
    assert!(clipped.width > 150.0);
    assert!(clipped.x >= 0.0 && clipped.x + clipped.width <= narrow.0);
    assert!(clipped.y >= 0.0 && clipped.y + clipped.height <= narrow.1);
}
