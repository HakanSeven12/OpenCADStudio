//! A plugin's flat list row (API v92), in a dialog and in both dock panel
//! styles.

use iced::widget::{button, column, container, mouse_area, text};
use iced::{Element, Length, Theme};
use ocs_plugin_api::dialog::{RowIcon, RowMark};

use super::*;
use crate::ui::{icons, kit};
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};

/// The deepest indent a list row is drawn with: a deeper one would leave its
/// title no room in a narrow panel.
const DEEPEST: u16 = 6;

/// The parts of a list row that report a press.
enum Part {
    Row,
    Triangle,
    Mark(bool),
    Button,
}

/// The message a press on `part` of the row `id` sends, from a dialog
/// (`panel` `None`) or a dock panel.
fn press(panel: Option<&str>, id: &str, part: Part) -> Message {
    let id = id.to_string();
    match (panel.map(str::to_string), part) {
        (Some(panel), Part::Row) => {
            Message::PluginPanel(PluginPanelMsg::ButtonClick(panel, id, None))
        }
        (Some(panel), Part::Mark(on)) => {
            Message::PluginPanel(PluginPanelMsg::BoolToggle(panel, id, on))
        }
        (Some(panel), Part::Triangle) => Message::PluginPanel(PluginPanelMsg::RowPart(panel, id, "toggle")),
        (Some(panel), Part::Button) => Message::PluginPanel(PluginPanelMsg::RowPart(panel, id, "button")),
        (None, Part::Row) => Message::PluginDialog(PluginDialogMsg::ButtonClick(id, None)),
        (None, Part::Mark(on)) => Message::PluginDialog(PluginDialogMsg::RowMark(id, on)),
        (None, Part::Triangle) => dialog_part(id, "toggle"),
        (None, Part::Button) => dialog_part(id, "button"),
    }
}

fn dialog_part(id: String, action: &str) -> Message {
    Message::PluginDialog(PluginDialogMsg::ControlEvent(id, action.to_string(), None))
}

/// The [`DialogControl::ListRow`] `control` with its mark `on`, in a dialog
/// (`panel` `None`) or a dock panel. A cut title or note shows whole in a
/// tooltip, unless the plugin gave the row a tooltip of its own (`has_tip`).
pub(crate) fn list_row<'a>(
    panel: Option<&str>,
    control: &'a DialogControl,
    on: bool,
    has_tip: bool,
    is_disabled: bool,
) -> Element<'a, Message> {
    let DialogControl::ListRow {
        id,
        title,
        detail,
        detail_style,
        mark,
        note,
        button,
        icon,
        tree,
        heads_group,
    } = control
    else {
        return column![].into();
    };
    let message = |part| (!is_disabled).then(|| press(panel, id, part));
    let mut row = kit::tree_row(title)
        .depth(tree.depth.min(DEEPEST))
        .muted(is_disabled)
        .tip_when_cut(!has_tip);
    if let Some(open) = tree.expanded {
        row = row.fold(open, press(panel, id, Part::Triangle));
    }
    if let Some(mark) = mark {
        row = row.icon(mark_cell(*mark, on, message(Part::Mark(!on))));
    }
    if let Some(note) = note {
        row = row.note(note);
    }
    if panel.is_some() {
        row = row.wraps();
    }
    if let Some(detail) = detail {
        let size = if panel.is_some() { ui_text::UI_SMALL } else { ui_text::UI };
        row = row.detail(in_text_style(
            text(detail).size(size).line_height(ui_text::line()),
            *detail_style,
        ));
        if panel.is_some() {
            row = row.air(km::ROW_AIR);
        }
    } else {
        row = row.line_h(km::TOOL_H);
    }
    if *heads_group {
        row = row.heads_group();
    }
    if let Some(caption) = button {
        let press = message(Part::Button);
        row = match (icon, panel) {
            (Some(icon), _) => row.action(kit::row_action(row_icon(*icon), caption, press)),
            (None, Some(_)) => row.button(kit::row_button(caption, press)),
            (None, None) => {
                row.button(kit::row_button(caption, press).style(dialog_row_button_style))
            }
        };
    }
    if let Some(click) = message(Part::Row) {
        row = row.on_press(click);
    }
    row.view()
}

fn row_icon<'a>(icon: RowIcon) -> Element<'a, Message> {
    let art: &'static [u8] = match icon {
        RowIcon::Add => include_bytes!("../../../../../../assets/icons/ui/plus.svg"),
        RowIcon::ZoomTo => include_bytes!("../../../../../../assets/icons/zoom_ext.svg"),
        RowIcon::Stop => include_bytes!("../../../../../../assets/icons/ui/close.svg"),
        RowIcon::Again => include_bytes!("../../../../../../assets/icons/ui/refresh.svg"),
    };
    icons::tinted(art, km::ROW_ICON, chrome::tab_text)
}

/// A row's button in a dialog, in the colours of the dialog's own buttons:
/// the palettes' button is nearly white, as a light dialog is.
fn dialog_row_button_style(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = button_style(false)(theme, status);
    if status == button::Status::Disabled {
        style.text_color = chrome::muted(theme);
    }
    style
}

/// The mark of a row, `on` or not, in the kit's square cell of a toggle: a
/// press beside the small check box still toggles it.
fn mark_cell<'a>(mark: RowMark, on: bool, toggle: Option<Message>) -> Element<'a, Message> {
    let eye = if on { icons::EYE } else { icons::EYE_OFF };
    match (mark, &toggle) {
        (RowMark::Eye(_), Some(_)) => {
            let tip = if on { crate::t!("Hide") } else { crate::t!("Show") };
            let cell = kit::toggle_cell(icons::semantic(eye, km::ROW_ICON), toggle);
            kit::tooltip(cell, tip, kit::TipPosition::Bottom)
        }
        (RowMark::Eye(_), None) => {
            kit::toggle_cell(icons::semantic_disabled(eye, km::ROW_ICON), None)
        }
        (RowMark::Check(_), _) => {
            let check = container(kit::form::check_box(on, toggle.clone()))
                .center(Length::Fixed(km::ROW_H));
            match toggle {
                Some(toggle) => mouse_area(check)
                    .on_press(toggle)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .into(),
                None => check.into(),
            }
        }
    }
}

/// The controls that show, one under another and `gap` apart; list rows
/// that follow one another touch, as in the host's lists.
pub(crate) fn stacked<'a>(
    controls: &'a [DialogControl],
    hidden: &HashSet<String>,
    gap: f32,
    view: impl Fn(&'a DialogControl) -> Element<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let views = grouped(controls, hidden, view).into_iter();
    views.fold(column![].spacing(gap), |stack, (_, view)| stack.push(view))
}

/// The controls that show, each with its view. List rows that follow one
/// another are one view, under the first of them.
pub(crate) fn grouped<'a>(
    controls: &'a [DialogControl],
    hidden: &HashSet<String>,
    view: impl Fn(&'a DialogControl) -> Element<'a, Message>,
) -> Vec<(&'a DialogControl, Element<'a, Message>)> {
    let shown: Vec<_> = controls
        .iter()
        .filter(|control| !control.id().is_some_and(|id| hidden.contains(id)))
        .collect();
    let is_row = |control: &DialogControl| matches!(control, DialogControl::ListRow { .. });
    shown
        .chunk_by(|above, below| is_row(above) && is_row(below))
        .map(|group| match group {
            [control] => (*control, view(control)),
            rows => (rows[0], column(rows.iter().map(|row| view(row))).into()),
        })
        .collect()
}
