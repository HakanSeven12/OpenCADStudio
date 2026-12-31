//! Shared colour selector: a dropdown-style button that opens a list of named
//! colours (each shown with its swatch) plus the full ACI palette. Used by the
//! properties panel and every style editor so colour selection looks and
//! behaves the same everywhere.

pub mod book;
pub mod drawing_colors;
pub mod editor;
pub mod eyedropper;
pub mod math;
pub mod picker;
pub mod widgets;

pub use math::nearest_aci;
pub use picker::{ColorPicker, ColorPickerMsg, Outcome, PICKER_SIZE};

use crate::ui::message::Message;
use crate::t;
use crate::ui::properties::acad_color_display;
use crate::ui::style::form::ROW_H;
use crate::ui::style::{chrome, text as ui_text};
use document::types::Color as AcadColor;
use iced::widget::{button, container, row, text};
use iced::{Background, Border, Color, Element, Length, Theme};

/// Which "logical" entries the colour list offers besides the standard ACI
/// colours.
#[derive(Clone, Copy, Default)]
pub struct ColorExtras {
    pub by_layer: bool,
    pub by_block: bool,
    pub none: bool,
    pub background: bool,
    /// The closed selector as a plain table cell: swatch and name, no
    /// button colour or arrow (the Layer manager's Color column).
    pub flat: bool,
    /// The closed selector as a list on the ribbon.
    pub ribbon: bool,
    /// Only the seven standard colours (no greys, no recent colours) before
    /// Select Color..., as a style dialog's colour list.
    pub standard_only: bool,
    /// The colour ByLayer stands for here, shown in its swatches; `None`
    /// keeps the neutral grey.
    pub by_layer_color: Option<Color>,
}

impl ColorExtras {
    fn swatch_color(&self, color: AcadColor) -> Color {
        self.by_layer_color
            .filter(|_| color == AcadColor::ByLayer)
            .unwrap_or_else(|| acad_color_display(color).0)
    }
}

thread_local! {
    static RECENT: std::cell::RefCell<Vec<AcadColor>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The active drawing's recently picked colours, newest first. The view
/// seeds it so every colour list offers them.
pub fn set_recent_colors(colors: &[AcadColor]) {
    RECENT.with(|recent| {
        let mut recent = recent.borrow_mut();
        if recent.as_slice() != colors {
            *recent = colors.to_vec();
        }
    });
}

/// Encode a colour as the ACI integer string the style editors store
/// (ByBlock=0, ByLayer=256, indexed 1-255). True colours are mapped to the
/// closest ACI entry because these fields cannot store RGB values.
pub fn color_to_aci_string(c: AcadColor) -> String {
    match c {
        AcadColor::ByBlock => "0".to_string(),
        AcadColor::ByLayer => "256".to_string(),
        AcadColor::None => "257".to_string(),
        AcadColor::Index(i) => i.to_string(),
        AcadColor::Rgb { r, g, b } => nearest_aci(r, g, b).to_string(),
    }
}

/// Decode an ACI integer string back into an `AcadColor`.
pub fn aci_string_to_color(s: &str) -> AcadColor {
    match s.trim().parse::<i16>().unwrap_or(256) {
        0 => AcadColor::ByBlock,
        256 => AcadColor::ByLayer,
        257 => AcadColor::None,
        n if (1..=255).contains(&n) => AcadColor::Index(n as u8),
        _ => AcadColor::ByLayer,
    }
}

/// Display name for a colour: the standard name for ACI 1-9 / ByLayer /
/// ByBlock, the index for any other palette colour and "R,G,B" for a true
/// colour, so the two kinds read apart (#1748).
pub fn color_display_name(c: AcadColor) -> String {
    let (_, label) = acad_color_display(c);
    if label == "Index" || label == "Custom" {
        match c {
            AcadColor::Index(i) => i.to_string(),
            AcadColor::Rgb { r, g, b } => format!("{r},{g},{b}"),
            _ => label.to_string(),
        }
    } else {
        t!(label).into_owned()
    }
}

/// A small colour square.
pub fn swatch<'a>(bg: Color) -> Element<'a, Message> {
    container(text("").width(13).height(13))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(bg.scale_alpha(chrome::opacity(theme)))),
            border: Border {
                color: chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            ..Default::default()
        })
        .width(13)
        .height(13)
        .into()
}

/// Build a colour selector.
///
/// * `current` — the currently selected colour (shown on the button).
/// * `open` — whether the colour list / palette is expanded.
/// * `extras` — whether ByLayer / ByBlock appear in the list.
/// * `on_select` — called with the chosen colour.
/// * `on_toggle` — opens / closes the list.
pub fn color_selector<'a>(
    current: AcadColor,
    open: bool,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_toggle: Message,
    on_more: Message,
) -> Element<'a, Message> {
    color_selector_with_name(current, None, open, extras, on_select, on_toggle, on_more)
}

pub fn color_selector_with_name<'a>(
    current: AcadColor,
    display_name: Option<&'a str>,
    open: bool,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_toggle: Message,
    on_more: Message,
) -> Element<'a, Message> {
    let cur_bg = extras.swatch_color(current);
    let cur_name = display_name
        .map(str::to_string)
        .unwrap_or_else(|| color_display_name(current));

    color_selector_with_indicator(
        ColorHead {
            indicator: swatch(cur_bg),
            name: cur_name,
            current: Some(current),
        },
        open,
        extras,
        on_select,
        on_toggle,
        on_more,
    )
}

/// Build the shared colour selector for a mixed selection.
pub fn color_selector_varies<'a>(
    open: bool,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_toggle: Message,
    on_more: Message,
) -> Element<'a, Message> {
    let indicator = container(text(crate::t!("?")).size(ui_text::UI_SMALL))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::hover(theme))),
            border: Border {
                color: chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: Some(chrome::strong(theme)),
            ..Default::default()
        })
        .width(13)
        .height(13)
        .align_x(iced::Center)
        .align_y(iced::Center);

    color_selector_with_indicator(
        ColorHead {
            indicator: indicator.into(),
            name: t!("Varies").into_owned(),
            current: None,
        },
        open,
        extras,
        on_select,
        on_toggle,
        on_more,
    )
}

/// What a closed colour selector shows, and the colour picked in its list.
struct ColorHead<'a> {
    indicator: Element<'a, Message>,
    name: String,
    current: Option<AcadColor>,
}

fn color_selector_with_indicator<'a>(
    head: ColorHead<'a>,
    open: bool,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_toggle: Message,
    on_more: Message,
) -> Element<'a, Message> {
    let ColorHead {
        indicator,
        name,
        current,
    } = head;
    let on_dismiss = on_toggle.clone();

    if extras.ribbon {
        let head = crate::ui::ribbon::widgets::list_box(
            vec![indicator],
            crate::ui::ribbon::widgets::list_label(name, false),
            open,
            Length::Fill,
        )
        .on_press(on_toggle);
        return color_popup(head, current, open, extras, on_select, on_more, on_dismiss);
    }

    // Closed button: current swatch + name + caret.
    let mut head_row = row![
        indicator,
        crate::ui::kit::one_line(text(name)).size(ui_text::UI),
        iced::widget::Space::new().width(Length::Fill),
    ]
    .spacing(5)
    .align_y(iced::Center);
    if !extras.flat || open {
        head_row = head_row.push(crate::ui::icons::themed_arrow_toggle(open, 9.0));
    }
    let mut head = button(head_row)
        .on_press(on_toggle)
        .padding([3, 6])
        .height(ROW_H)
        .width(Length::Fill);
    if extras.flat {
        // A cell of a table row: Tab passes over it.
        head = head
            .focusable(false)
            .style(|theme: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::Color(chrome::hover(theme))),
                text_color: chrome::text(theme),
                ..Default::default()
            });
    }

    color_popup(head, current, open, extras, on_select, on_more, on_dismiss)
}

/// The closed selector `head`, with the colour list under it while `open`.
fn color_popup<'a>(
    head: button::Button<'a, Message>,
    current: Option<AcadColor>,
    open: bool,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_more: Message,
    on_dismiss: Message,
) -> Element<'a, Message> {
    if !open {
        return head.into();
    }

    let popup = container(color_list_with_current(current, extras, on_select, on_more))
        .style(crate::ui::kit::menu::frame_style)
        .padding(crate::ui::style::kit_metrics::DROPDOWN_PAD);

    // `DropDown` keeps the popup outside the surrounding form layout and
    // handles viewport placement, Escape, and outside-click dismissal.
    // By omitting `.width(...)`, DropDown defaults to the exact pixel width
    // of the underlay (`head`), matching the value column width and aligning flush.
    // Inside a scrollable (Layer Manager rows) the list needs the real
    // visible area to flip above a field near the bottom edge.
    crate::ui::drop_down_fit::drop_down_fit(
        iced_aw::DropDown::new(head, popup, true)
            .alignment(iced_aw::drop_down::Alignment::Bottom)
            .offset(2.0)
            .on_dismiss(on_dismiss),
    )
}

/// The colour list shown inside a picker popup: named ACI colours (with
/// swatches) plus a "Select Color..." entry that opens the full palette window.
/// Shared by `color_selector` and the ribbon's colour overlay.
pub fn color_list<'a>(
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_more: Message,
) -> Element<'a, Message> {
    color_list_with_current(None, extras, on_select, on_more)
}

pub fn color_list_with_current<'a>(
    current: Option<AcadColor>,
    extras: ColorExtras,
    on_select: impl Fn(AcadColor) -> Message + 'a,
    on_more: Message,
) -> Element<'a, Message> {
    use crate::ui::dropdown_list::{DropdownList, DropdownRow};

    let mut rows: Vec<DropdownRow<'a, Message>> = Vec::new();
    let mut initial_selected: Option<usize> = None;

    let mut push_color = |color: AcadColor, label_str: String| {
        let bg = extras.swatch_color(color);
        let msg = on_select(color);
        if initial_selected.is_none() && current == Some(color) {
            initial_selected = Some(rows.len());
        }
        let is_current = current == Some(color);
        let el: Element<'a, Message> = button(
            row![
                swatch(bg),
                crate::ui::kit::one_line(text(label_str.clone())).size(ui_text::UI)
            ]
            .spacing(5)
            .align_y(iced::Center),
        )
        .on_press(msg.clone())
        .style(crate::ui::kit::dropdown_option_style(is_current))
        .padding([2.0, crate::ui::style::kit_metrics::DROPDOWN_ITEM_PAD_X])
        .width(Length::Fill)
        .into();
        rows.push(DropdownRow::item(el, label_str, msg));
    };

    if extras.none {
        let (_, name) = acad_color_display(AcadColor::None);
        push_color(AcadColor::None, t!(name).into_owned());
    }
    if extras.background {
        push_color(AcadColor::ByBlock, t!("Background").into_owned());
    }
    if extras.by_layer {
        let (_, name) = acad_color_display(AcadColor::ByLayer);
        push_color(AcadColor::ByLayer, t!(name).into_owned());
    }
    if extras.by_block {
        let (_, name) = acad_color_display(AcadColor::ByBlock);
        push_color(AcadColor::ByBlock, t!(name).into_owned());
    }
    let last = if extras.standard_only { 7u8 } else { 9 };
    for i in 1u8..=last {
        let color = AcadColor::Index(i);
        let (_, name) = acad_color_display(color);
        push_color(color, t!(name).into_owned());
    }
    // Colours picked recently beyond the nine standard ones.
    let recent = if extras.standard_only {
        Vec::new()
    } else {
        RECENT.with(|recent| recent.borrow().clone())
    };
    for color in recent
        .into_iter()
        .filter(|color| !matches!(color, AcadColor::Index(1..=9)))
    {
        push_color(color, color_display_name(color));
    }
    let more_label = t!("Select Color...").into_owned();
    rows.push(DropdownRow::item(
        button(text(more_label.clone()).size(ui_text::UI))
            .on_press(on_more.clone())
            .style(crate::ui::kit::dropdown_row_style)
            .padding([2.0, crate::ui::style::kit_metrics::DROPDOWN_ITEM_PAD_X])
            .width(Length::Fill),
        more_label,
        on_more,
    ));

    DropdownList::with_options(rows, Length::Shrink, Length::Fill, 1.0, 0.0)
        .selected(initial_selected)
        .into()
}

/// Render `base` inline with `popup` in an `iced_aw` dropdown.
pub fn drop_down_below<'a>(
    base: Element<'a, Message>,
    popup: Element<'a, Message>,
    popup_width: Option<Length>,
    popup_height: Length,
    on_dismiss: Message,
) -> Element<'a, Message> {
    editable_drop_down_below(base, popup, popup_width, popup_height, on_dismiss, true)
}

/// Keep the same widget tree while toggling an editable dropdown, preserving
/// its text input's focus, cursor and selection.
pub fn editable_drop_down_below<'a>(
    base: Element<'a, Message>,
    popup: Element<'a, Message>,
    popup_width: Option<Length>,
    popup_height: Length,
    on_dismiss: Message,
    expanded: bool,
) -> Element<'a, Message> {
    let dd = iced_aw::DropDown::new(base, popup, expanded)
        .height(popup_height)
        .alignment(iced_aw::drop_down::Alignment::Bottom)
        .offset(2.0)
        .on_dismiss(on_dismiss);
    // A list wider than its field starts at the field's left edge, as the
    // other lists do (they are as wide as their field).
    match popup_width {
        Some(w) => crate::ui::drop_down_fit::drop_down_fit_start(dd.width(w)),
        None => crate::ui::drop_down_fit::drop_down_fit(dd),
    }
}
