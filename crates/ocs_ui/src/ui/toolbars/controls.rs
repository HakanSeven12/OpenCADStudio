//! A toolbar's controls: the lists of the ribbon (layer, colour, linetype,
//! lineweight, styles), on a toolbar. Docked at the left or right, a list
//! is a button that opens it.

use iced::Element;

use crate::ui::cui::{ButtonSize, ControlKind};
use crate::ui::message::Message;
use crate::ui::ribbon::QatBuiltin;
use crate::ui::style::toolbar_metrics as tm;

/// Draws control `kind` of toolbar `alias`, across (`false`) or as a
/// button (`true`, docked at a side). The app supplies it: the lists read
/// the drawing's state.
pub type ControlView<'a> =
    dyn Fn(ControlKind, Option<u16>, &str, bool) -> Element<'a, Message> + 'a;

/// The ribbon list a control shows, if it is one.
pub fn ribbon_list(kind: ControlKind) -> Option<QatBuiltin> {
    Some(match kind {
        ControlKind::Layer => QatBuiltin::LayerCombo,
        ControlKind::Color => QatBuiltin::Color,
        ControlKind::Linetype => QatBuiltin::Linetype,
        ControlKind::Lineweight => QatBuiltin::Lineweight,
        ControlKind::TextStyle => QatBuiltin::TextStyle,
        ControlKind::DimStyle => QatBuiltin::DimStyle,
        ControlKind::MleaderStyle => QatBuiltin::MleaderStyle,
        ControlKind::TableStyle => QatBuiltin::TableStyle,
        ControlKind::DimLayer => QatBuiltin::DimLayer,
        ControlKind::MleaderLayer => QatBuiltin::MleaderLayer,
        ControlKind::CenterLayer => QatBuiltin::CenterLayer,
        ControlKind::TextLayer => QatBuiltin::TextLayer,
        _ => return None,
    })
}

/// The lists the app fills from the drawing that a ribbon panel shows as a
/// list, and the name their key tip goes by.
pub const RIBBON_APP_LISTS: [(ControlKind, &str); 5] = [
    (ControlKind::NamedView, "NAMED_VIEW_LIST"),
    (ControlKind::Ucs, "UCS_LIST"),
    (ControlKind::VisualStyle, "VISUAL_STYLE_LIST"),
    (ControlKind::ViewportScale, "VIEWPORT_SCALE_LIST"),
    (ControlKind::SwitchWindows, "SWITCH_WINDOWS_LIST"),
];

/// The key tip name of `kind`, if it is one of [`RIBBON_APP_LISTS`].
pub fn ribbon_app_list(kind: ControlKind) -> Option<&'static str> {
    RIBBON_APP_LISTS
        .iter()
        .find(|(list, _)| *list == kind)
        .map(|(_, name)| *name)
}

/// The id of list `kind` on a ribbon panel.
pub fn ribbon_app_list_id(kind: ControlKind) -> String {
    control_id(kind, "ribbon")
}

/// How long a control is along its toolbar: a list across, a button down.
pub fn control_len(kind: ControlKind, width: Option<u16>, size: ButtonSize, vertical: bool) -> f32 {
    if vertical {
        return tm::button(size);
    }
    // The toolbar's own controls belong to the Quick Access Toolbar.
    if kind.qat_only() {
        return 0.0;
    }
    if let Some(width) = width {
        return f32::from(width);
    }
    own_len(kind).unwrap_or_default()
}

/// How wide a control is on a toolbar when none is set; `None` for one of
/// the Quick Access Toolbar's own.
pub fn own_len(kind: ControlKind) -> Option<f32> {
    match kind {
        kind if kind.qat_only() => None,
        ControlKind::Layer => Some(tm::LAYER_CONTROL_W),
        // The history lists are split buttons.
        ControlKind::UndoList | ControlKind::RedoList => Some(tm::HISTORY_CONTROL_W),
        _ => Some(tm::CONTROL_W),
    }
}

/// A list control the toolbar draws itself (named views, UCSs,
/// workspaces, viewport scales, visual styles, the plot style).
#[derive(Clone, Debug, Default)]
pub struct ListControl {
    /// Its id on its toolbar, `<kind>#<toolbar>`.
    pub id: String,
    /// What it shows when closed.
    pub shown: String,
    /// Its options: label, and the command line that picks it. Left empty
    /// while the list is closed: nothing but an open list reads them.
    pub items: Vec<(String, String)>,
    pub current: Option<usize>,
    /// Its picture as a button down a side.
    pub icon: Option<&'static [u8]>,
    /// Its name, the tip.
    pub tip: String,
    /// Greyed out (the plot style with colour-dependent plot styles).
    pub enabled: bool,
}

/// The name the control at `at` on `toolbar` goes by: the toolbar's alias
/// for the first copy of a control, `alias~n` for the n-th repeat, so each
/// copy opens its own list.
pub fn copy_alias(toolbar: &crate::ui::cui::Toolbar, at: usize) -> String {
    let repeat = toolbar.items.get(at).map_or(0, |item| {
        toolbar.items[..at]
            .iter()
            .filter(|held| *held == item)
            .count()
    });
    if repeat == 0 {
        toolbar.alias.clone()
    } else {
        format!("{}~{repeat}", toolbar.alias)
    }
}

/// The id of control `kind` on toolbar `toolbar`.
pub fn control_id(kind: ControlKind, toolbar: &str) -> String {
    format!("{}#{toolbar}", kind.key())
}

/// A list control, `width` px across, or a button opening its list when
/// `vertical`; `open` while its list shows.
pub fn list_control<'a>(
    list: ListControl,
    open: bool,
    width: f32,
    vertical: bool,
    size: ButtonSize,
) -> Element<'a, Message> {
    use iced::widget::{button, container};
    use iced::Length;

    let toggle = Message::Toolbars(super::Msg::ListToggle(list.id.clone()));
    let head: Element<'a, Message> = if vertical {
        let side = tm::button(size);
        let bytes = list.icon.unwrap_or_else(super::button::placeholder_icon);
        let face: Element<'a, Message> = crate::ui::icons::tool(bytes, tm::icon(size));
        let btn = button(
            container(face)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .padding(0)
        .width(Length::Fixed(side))
        .height(Length::Fixed(side))
        .style(crate::ui::kit::flat_button_style(open));
        let btn = if list.enabled {
            btn.on_press(toggle)
        } else {
            btn
        };
        crate::ui::kit::tooltip(btn, list.tip.clone(), crate::ui::kit::TipPosition::Right)
    } else {
        // The ribbon's list box; greyed, the value without a list.
        use crate::ui::ribbon::widgets::{list_box, list_label};
        let head = list_box(
            Vec::new(),
            list_label(list.shown.clone(), !list.enabled),
            open,
            width,
        )
        .on_press_maybe(list.enabled.then(|| toggle.clone()));
        crate::ui::kit::tooltip(head, list.tip.clone(), crate::ui::kit::TipPosition::Bottom)
    };
    list_under(head, list, open, width)
}

/// `head` with the options of `list` under it while `open`, at least
/// `width` px across.
pub fn list_under<'a>(
    head: Element<'a, Message>,
    list: ListControl,
    open: bool,
    width: f32,
) -> Element<'a, Message> {
    use super::Msg;
    use crate::ui::dropdown_list::DropdownList;
    if !list.enabled {
        return head;
    }
    let close = Message::Toolbars(Msg::ListClose);
    // The items are only built while the list is open (see `ListControl`).
    let open = open && !list.items.is_empty();
    let list_w =
        crate::ui::kit::dropdown_width(list.items.iter().map(|(label, _)| label.as_str()), width);
    let current = list.current;
    let rows = list
        .items
        .into_iter()
        .enumerate()
        .map(|(k, (label, command))| {
            crate::ui::kit::dropdown_option(
                label.clone(),
                label,
                Message::Toolbars(Msg::ListPick(command)),
                Some(k) == current,
            )
        })
        .collect();
    let rows = DropdownList::new(rows)
        .selected(current)
        .select_first_by_default(current.is_some())
        .on_escape(close.clone());
    crate::ui::kit::dropdown(head, rows, list_w, close, open)
}
