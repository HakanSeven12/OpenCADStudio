//! Annotation / viewport scale status menu.

use crate::t;
use iced::widget::{container, text_input};
use iced::Element;

use crate::ui::message::Message;
use crate::ui::statusbar::status_menu::Entry;
use crate::ui::style::scale_manager::ScaleManagerMsg;
use crate::ui::messages::StatusBarMsg;

/// - `is_model`: true = model space (dispatches SetAnnotationScale), false = paper space (SetViewportScale).
/// - `current_anno_scale`: current annotation_scale from Scene (used to highlight active row in model space).
/// - `viewport_scale`: current effective vp scale, view_height-first (used to highlight in paper space).
/// - `file_scales`: scale list read from the drawing (`ACAD_SCALELIST`). Only
///   scales actually stored in the file are shown; the picker never injects
///   scales of its own.
/// - `custom`: text of the field that takes a scale of the user's own (paper space).
pub fn menu_entries<'a>(
    is_model: bool,
    current_scale_name: &str,
    viewport_scale: Option<f64>,
    file_scales: &[(String, f32, f64)],
    custom: &'a str,
) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry<'a>> = file_scales
        .iter()
        .map(|(label, _anno_scale, vp_scale)| {
            let vp_scale = *vp_scale;
            let active = if is_model {
                label.eq_ignore_ascii_case(current_scale_name)
            } else {
                label.eq_ignore_ascii_case(current_scale_name)
                    || (current_scale_name.is_empty()
                        && viewport_scale
                            .map(|vs| (vs - vp_scale).abs() < 0.001 * vp_scale.max(0.001))
                            .unwrap_or(false))
            };
            let msg = if is_model {
                Message::StatusBar(StatusBarMsg::SetAnnotationScale(label.clone()))
            } else {
                Message::StatusBar(StatusBarMsg::SetViewportScale(label.clone()))
            };
            Entry::close(scale_row(label.clone(), active, msg))
        })
        .collect();

    if !is_model {
        let field = text_input(t!("Custom…").as_ref(), custom)
            .on_input(|v| Message::StatusBar(StatusBarMsg::ViewportScaleInput(v)))
            .on_submit(Message::StatusBar(StatusBarMsg::SubmitViewportScale))
            .size(11)
            .padding([2, 6]);
        entries.push(Entry::stay(container(field).padding([5, 10])));
    }
    entries.push(Entry::close(manage_row()));
    entries
}

/// A scale, the current one checked: a kit menu item.
fn scale_row(label: String, active: bool, msg: Message) -> Element<'static, Message> {
    crate::ui::kit::menu::entry(
        crate::ui::kit::menu::Item::new(label, msg).mark(crate::ui::kit::menu::Mark::Check(active)),
    )
}

/// Manage..., after a separator.
fn manage_row() -> Element<'static, Message> {
    use crate::ui::kit::menu::{entry, Item};
    iced::widget::column![
        entry(Item::Separator),
        entry(Item::new(t!("Manage..."), Message::ScaleManager(ScaleManagerMsg::Open))),
    ]
    .into()
}
