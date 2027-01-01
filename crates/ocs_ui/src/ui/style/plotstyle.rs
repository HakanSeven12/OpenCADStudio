//! Plot Style Table Editor window — fills the entire OS window.

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{field_style, hdivider, vsep};
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input, Space};
use iced::{Background, Border, Element, Theme};
use std::borrow::Cow;
use std::fmt;
use crate::ui::window::plot::PlotMsg;
use crate::ui::messages::ColorWindowMsg;

#[derive(Clone, Debug, PartialEq)]
struct PlotLineweightItem {
    index: u8,
    label: String,
}

impl fmt::Display for PlotLineweightItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.label)
    }
}

fn plot_lineweight_options() -> Vec<PlotLineweightItem> {
    let mut options = vec![PlotLineweightItem {
        index: 0,
        label: t!("Use object lineweight").into_owned(),
    }];

    options.extend(
        crate::io::plot_style::LW_TABLE
            .iter()
            .enumerate()
            // A style's number is one more than its entry: 0 is "object".
            .map(|(index, lw)| PlotLineweightItem {
                index: index as u8 + 1,
                label: format!("{lw:.2} mm"),
            }),
    );

    options
}

/// An edit of one property of the style the editor shows.
#[derive(Clone, Debug, PartialEq)]
pub enum PlotStyleEdit {
    Description(String),
    Dither(bool),
    Grayscale(bool),
    /// Physical pen number as typed; empty is automatic (0).
    Pen(String),
    /// Virtual pen number as typed; empty is automatic (0).
    VirtualPen(String),
    Linetype(u8),
    Adaptive(bool),
    EndStyle(u8),
    JoinStyle(u8),
    FillStyle(u8),
}

/// The plot linetypes a style can take, by their number in the table;
/// 31 keeps the object's own linetype.
pub const PLOT_LINETYPES: &[(u8, &str)] = &[
    (31, "Use object linetype"),
    (0, "Solid"),
    (1, "Dashed"),
    (2, "Dotted"),
    (3, "Dash Dot"),
    (4, "Short Dash"),
    (5, "Medium Dash"),
    (6, "Long Dash"),
    (7, "Short Dash X2"),
    (8, "Medium Dash X2"),
    (9, "Long Dash X2"),
    (10, "Medium Long Dash"),
    (11, "Medium Dash Short Dash Short Dash"),
    (12, "Long Dash Short Dash"),
    (13, "Long Dash Dot Dot"),
    (14, "Long Dash Dot"),
    (15, "Medium Dash Dot Short Dash Dot"),
    (16, "Sparse Dot"),
    (17, "ISO Dash"),
    (18, "ISO Dash Space"),
    (19, "ISO Long Dash Dot"),
    (20, "ISO Long Dash Double Dot"),
    (21, "ISO Long Dash Triple Dot"),
    (22, "ISO Dot"),
    (23, "ISO Long Dash Short Dash"),
    (24, "ISO Long Dash Double Short Dash"),
    (25, "ISO Dash Dot"),
    (26, "ISO Double Dash Dot"),
    (27, "ISO Dash Double Dot"),
    (28, "ISO Double Dash Double Dot"),
    (29, "ISO Dash Triple Dot"),
    (30, "ISO Double Dash Triple Dot"),
];

pub const END_STYLES: &[(u8, &str)] = &[
    (4, "Use object end style"),
    (0, "Butt"),
    (1, "Square"),
    (2, "Round"),
    (3, "Diamond"),
];

pub const JOIN_STYLES: &[(u8, &str)] = &[
    (5, "Use object join style"),
    (0, "Miter"),
    (1, "Bevel"),
    (2, "Round"),
    (3, "Diamond"),
];

pub const FILL_STYLES: &[(u8, &str)] = &[
    (73, "Use object fill style"),
    (64, "Solid"),
    (65, "Checkerboard"),
    (66, "Crosshatch"),
    (67, "Diamonds"),
    (68, "Horizontal Bars"),
    (69, "Slant Left"),
    (70, "Slant Right"),
    (71, "Square Dots"),
    (72, "Vertical Bars"),
];

/// A drop-down row for one of the numbered choices above.
fn choice_list<'a>(
    options: &'static [(u8, &'static str)],
    current: u8,
    edit: fn(u8) -> PlotStyleEdit,
) -> Element<'a, Message> {
    let items: Vec<PlotLineweightItem> = options
        .iter()
        .map(|&(index, label)| PlotLineweightItem {
            index,
            label: t!(label).into_owned(),
        })
        .collect();
    let selected = items.iter().find(|item| item.index == current).cloned();
    crate::ui::dropdown_list::pick_list(selected, items, |item| item.to_string())
        .on_select(move |item: PlotLineweightItem| {
            Message::Plot(PlotMsg::StylePanelEntryEdit(edit(item.index)))
        })
        .text_size(11)
        .padding([3, 5])
        .width(iced::Length::Fill)
        .into()
}

/// A named table's styles in the order the editor lists them: Normal first,
/// the rest by name.
pub fn named_style_order(table: &crate::io::plot_style::PlotStyleTable) -> Vec<String> {
    let mut names: Vec<String> = table.named_entries.keys().cloned().collect();
    names.sort_by_cached_key(|name| (name != "Normal", name.to_lowercase()));
    names
}

fn btn_s(accent: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, st| {
        let palette = theme.palette();
        let pair = match (accent, st) {
            (true, button::Status::Hovered | button::Status::Pressed) => palette.primary.strong,
            (false, button::Status::Hovered | button::Status::Pressed) => palette.background.strong,
            (true, _) => palette.primary.base,
            _ => palette.background.weak,
        };
        button::Style {
            background: Some(Background::Color(pair.color)),
            text_color: pair.text,
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Layer names bucketed by ACI (AutoCAD Color Index), index = ACI.
///
/// Pure function of `document.layers`: one entry per layer whose color is
/// `Color::Index(aci)` with `1 <= aci < 256`, each bucket sorted
/// case-insensitively. Extracted from `view_window` so the table can be
/// unit-tested and benched without building widgets. `pub` (not
/// `pub`) so the `cargo bench` harness (`benches/`, an external
/// crate) can measure it as `ui_plotstyle_layer_usage`.
pub fn build_layer_usage(document: &document::Document) -> Vec<Vec<String>> {
    let mut layer_usage = vec![Vec::<String>::new(); 256];

    for layer in document.layers.iter() {
        if let document::types::Color::Index(aci) = &layer.color {
            let index = *aci as usize;

            if index > 0 && index < layer_usage.len() {
                layer_usage[index].push(layer.name.clone());
            }
        }
    }

    for layers in &mut layer_usage {
        if layers.len() > 1 {
            layers.sort_by_cached_key(|name| name.to_ascii_lowercase());
        }
    }
    layer_usage
}

/// The ACI list, scrolled to follow its arrow keys.
pub fn aci_list_id() -> iced::widget::Id {
    iced::widget::Id::new("plot-style-aci-list")
}

/// The list of lineweights, on the one `lw_buf` names.
fn lineweight_list<'a>(lw_buf: &str) -> Element<'a, Message> {
    let lw_items = plot_lineweight_options();

    let current_lw_index = match lw_buf.trim().parse::<u8>() {
        Ok(255) | Err(_) => 0,
        Ok(n) => n,
    };

    let current_lw = lw_items
        .iter()
        .find(|item| item.index == current_lw_index)
        .cloned()
        .unwrap_or_else(|| lw_items[0].clone());

    crate::ui::dropdown_list::pick_list(Some(current_lw), lw_items, |item| item.to_string())
        .on_select(|item: PlotLineweightItem| Message::Plot(PlotMsg::StylePanelLwSet(item.index)))
        .text_size(11)
        .padding([3, 5])
        .width(iced::Length::Fill)
        .into()
}

/// What is typed in the editor's boxes.
#[derive(Clone, Copy)]
pub struct PlotStyleTyped<'a> {
    pub new_name: &'a str,
    pub color: &'a str,
    pub lineweight: &'a str,
    pub screening: &'a str,
}

pub fn view_window<'a>(
    document: &'a document::Document,
    table: Option<&'a crate::io::plot_style::PlotStyleTable>,
    selected_aci: u8,
    selected_named: Option<&'a str>,
    typed: PlotStyleTyped<'a>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let PlotStyleTyped {
        new_name: new_name_buf,
        color: color_buf,
        lineweight: lw_buf,
        screening: screen_buf,
    } = typed;
    let is_stb = table.is_some_and(|table| table.is_stb);
    let show_layer_usage = !is_stb;

    let layer_usage = if show_layer_usage {
        build_layer_usage(document)
    } else {
        Vec::new()
    };

    // ── Left: ACI list ────────────────────────────────────────────────────
    let aci_list = if is_stb {
        named_list(table, selected_named, new_name_buf, sizing)
    } else {
        aci_list(table, selected_aci, &layer_usage, sizing)
    };

    // ── Right: Edit panel ─────────────────────────────────────────────────
    let selected_layers = layer_usage
        .get(selected_aci as usize)
        .cloned()
        .unwrap_or_default();

    let selected_layers_text = if selected_layers.is_empty() {
        t!("(none)").into_owned()
    } else {
        selected_layers.join(", ")
    };
    let entry = table.and_then(|t| {
        if t.is_stb {
            t.named_entries.get(selected_named?)
        } else {
            t.aci_entries.get(selected_aci as usize)
        }
    });
    let (cur_color, cur_lw, cur_scr) = current_values(entry);

    let lbl = |s: Cow<'static, str>| text(s).size(11).style(muted_style);
    let edit_panel = scrollable(
        column![
            if is_stb {
                row![
                    text(t!("Style:")).size(11).style(muted_style).width(100),
                    text(selected_named.unwrap_or_default().to_string()).size(11),
                ]
            } else {
                row![
                    text(t!("ACI:")).size(11).style(muted_style).width(100),
                    text(format!("{selected_aci}")).size(11),
                ]
            }
            .spacing(8)
            .align_y(iced::Center),
            if show_layer_usage {
                container(
                    column![
                        text(format!("{}: {}", t!("Layers"), selected_layers.len()))
                            .size(10)
                            .style(muted_style),
                        text(selected_layers_text)
                            .size(10)
                            .width(iced::Length::Fill),
                    ]
                    .spacing(3),
                )
                .padding([5, 8])
                .width(iced::Length::Fill)
            } else {
                container(Space::new().height(0))
            },
            // ── Plot color ───────────────────────────────────────────────────
            lbl(t!("Plot color:")),
            plot_color_row(color_buf, if is_stb { 7 } else { selected_aci }),
            // ── Lineweight ───────────────────────────────────────────────────
            lbl(t!("Lineweight:")),
            lineweight_list(lw_buf),
            // ── Screening ────────────────────────────────────────────────────
            lbl(t!("Screening (0-100):")),
            // A whole number of percent: the box shows the check of the
            // shared number field.
            crate::ui::style::panel_look::number_checked(
                text_input("100", screen_buf)
                    .on_input(|v0| Message::Plot(PlotMsg::StylePanelScreenBuf(v0)))
                    .size(11)
                    .padding([4, 8]),
                screen_buf,
                crate::entities::entry::EntryKind::Count,
                field_style,
            ),
            entry_properties(entry),
            Space::new().height(8),
            // ── Current values ───────────────────────────────────────────────
            text(t!("Current values:")).size(10).style(muted_style),
            text(t!("  Color: %{cur_color}", cur_color = cur_color)).size(10),
            text(t!("  Lineweight: %{cur_lw}", cur_lw = cur_lw)).size(10),
            text(t!("  Screening: %{cur_scr}", cur_scr = cur_scr)).size(10),
            Space::new().height(12),
            hdivider(iced::Length::Fill),
            Space::new().height(8),
            if show_layer_usage {
                layers_using(selected_aci, &selected_layers)
            } else {
                container(Space::new().height(0))
            },
        ]
        .spacing(8)
        .padding([12, 12]),
    )
    .width(sizing.width)
    .height(sizing.height);

    let body = row![aci_list, vsep(sizing.height), edit_panel].height(sizing.height);

    container(column![toolbar(table, sizing), hdivider(sizing.width), body].spacing(0))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            ..Default::default()
        })
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

/// Load, save and clear, with the name of the loaded table.
fn toolbar<'a>(
    table: Option<&'a crate::io::plot_style::PlotStyleTable>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let table_name = table
        .map(|t| t.name.clone())
        .unwrap_or_else(|| t!("(no table loaded)").into_owned());
    container(
        row![
            button(text(t!("Load CTB/STB")).size(11))
                .on_press(Message::Plot(PlotMsg::StyleLoad))
                .style(btn_s(false))
                .padding([4, 10]),
            button(text(t!("Save")).size(11))
                .on_press(Message::Plot(PlotMsg::StylePanelSaveDirect))
                .style(btn_s(true))
                .padding([4, 14]),
            button(text(t!("Save As…")).size(11))
                .on_press(Message::Plot(PlotMsg::StylePanelSave))
                .style(btn_s(false))
                .padding([4, 10]),
            button(text(t!("Clear Table")).size(11))
                .on_press(Message::Plot(PlotMsg::StyleClear))
                .style(btn_s(false))
                .padding([4, 10]),
            Space::new().width(sizing.width),
            text(table_name).size(10).style(muted_style),
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        ..Default::default()
    })
    .width(sizing.width)
    .padding([5, 8])
    .into()
}

/// The 255 colours of a colour table, with the number of layers in each.
fn aci_list<'a>(
    table: Option<&'a crate::io::plot_style::PlotStyleTable>,
    selected_aci: u8,
    layer_usage: &[Vec<String>],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let aci_items: Vec<Element<'_, Message>> = (1u8..=255)
        .map(|aci| {
            let usage_count = layer_usage.get(aci as usize).map(Vec::len).unwrap_or(0);
            aci_row(table, aci, aci == selected_aci, usage_count, sizing)
        })
        .collect();

    // The list reports its scroll, so the arrow keys keep the colour in view.
    let aci_scroll = scrollable(column(aci_items).spacing(1))
        .id(aci_list_id())
        .on_scroll(|viewport| {
            Message::Plot(PlotMsg::StyleListScrolled(
                crate::ui::list_keys::ListView::from_viewport(viewport),
            ))
        })
        .height(sizing.height);
    container(
    column![
        row![
            text(t!("ACI Color Index"))
                .size(10)
                .style(muted_style)
                .width(iced::Length::Fill),
            text(t!("Layers")).size(10).style(muted_style).width(42),
        ]
        .align_y(iced::Center),
        container(aci_scroll)
            .style(|theme: &Theme| {
                let palette = theme.palette();
                container::Style {
                    background: Some(Background::Color(palette.background.weak.color)),
                    border: Border {
                        color: palette.background.neutral.color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }
            })
            .width(sizing.width)
            .height(sizing.height)
            .padding(2),
    ]
    .spacing(4)
    .height(sizing.height),
    )
    .width(280)
    .height(sizing.height)
    .padding(iced::Padding {
        top: 12.0,
        right: 8.0,
        bottom: 12.0,
        left: 12.0,
    })
    .into()
}

/// Colour `aci` of the list: its swatch, what `table` sets for it and the
/// number of layers that have it.
fn aci_row<'a>(
    table: Option<&'a crate::io::plot_style::PlotStyleTable>,
    aci: u8,
    is_sel: bool,
    usage_count: usize,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let usage_label = if usage_count > 0 {
        format!("● {usage_count}")
    } else {
        String::new()
    };
    let (aci_color, _) =
        crate::ui::properties::acad_color_display(document::types::Color::Index(aci));
    let has_override = table
        .and_then(|t| t.aci_entries.get(aci as usize))
        .map(|e| e.color.is_some() || !matches!(e.lineweight, 0 | 255) || e.screening != 100)
        .unwrap_or(false);
    let lw_str = table
        .and_then(|t| t.aci_entries.get(aci as usize))
        .and_then(|e| {
            if !matches!(e.lineweight, 0 | 255) {
                crate::io::plot_style::LW_TABLE
                    .get(e.lineweight as usize - 1)
                    .map(|lw| format!("{lw:.2}mm"))
            } else {
                None
            }
        })
        .unwrap_or_default();
    let color_str = table
        .and_then(|t| t.aci_entries.get(aci as usize))
        .and_then(|e| e.color.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")))
        .unwrap_or_default();
    let label = if has_override {
        format!("{aci:>3}  {color_str:<9} {lw_str}")
    } else {
        format!("{aci:>3}  {}", t!("(default)"))
    };
    button(
        row![
            crate::ui::color_select::swatch(aci_color),
            text(label)
                .size(10)
                .font(iced::Font::MONOSPACE)
                .width(iced::Length::Fill),
            text(usage_label)
                .size(10)
                .font(iced::Font::MONOSPACE)
                .width(42),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Plot(PlotMsg::StylePanelSelectAci(aci)))
    // 255 rows, and after a click Up and Down walk them: Tab passes
    // over them to the fields.
    .focusable(false)
    .style(move |theme: &Theme, st| {
        let palette = theme.palette();
        let pair = match (is_sel, st) {
            (true, _) => Some(palette.primary.strong),
            (false, button::Status::Hovered | button::Status::Pressed) => {
                Some(palette.background.strong)
            }
            _ => None,
        };
        button::Style {
            background: pair.map(|p| Background::Color(p.color)),
            text_color: pair.map(|p| p.text).unwrap_or(palette.background.base.text),
            ..Default::default()
        }
    })
    .padding([2, 8])
    .width(sizing.width)
    .into()
}

/// The colour, lineweight and screening of `entry` as text.
fn current_values(
    entry: Option<&crate::io::plot_style::PlotStyleEntry>,
) -> (String, String, String) {
    let cur_color = entry
        .and_then(|e| e.color.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")))
        .unwrap_or_else(|| t!("(none)").into());
    let cur_lw = entry
        .map(|e| {
            if matches!(e.lineweight, 0 | 255) {
                t!("object").into()
            } else {
                crate::io::plot_style::LW_TABLE
                    .get(e.lineweight as usize - 1)
                    .map(|lw| crate::tf!("{lw:.2}mm (idx {})", e.lineweight).into_owned())
                    .unwrap_or_else(|| crate::tf!("idx {}", e.lineweight).into_owned())
            }
        })
        .unwrap_or_else(|| "—".into());
    let cur_scr = entry
        .map(|e| format!("{}%", e.screening))
        .unwrap_or_else(|| "—".into());
    (cur_color, cur_lw, cur_scr)
}

/// The plot colour, with the buttons that choose and reset it. `unset_aci`
/// is the colour shown while `color_buf` names none.
fn plot_color_row<'a>(color_buf: &str, unset_aci: u8) -> iced::widget::Row<'a, Message> {
    let selected_color = color_buf
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6)
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map(|rgb| document::types::Color::Rgb {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
        });

    let display_color = selected_color.unwrap_or(document::types::Color::Index(unset_aci));

    let (swatch_color, _) = crate::ui::properties::acad_color_display(display_color);

    let display_text = if color_buf.is_empty() {
        t!("Use object color").into_owned()
    } else {
        crate::ui::color_select::color_display_name(display_color)
    };

    row![
        container(
            row![
                crate::ui::color_select::swatch(swatch_color),
                text(display_text).size(11),
            ]
            .spacing(6)
            .align_y(iced::Center)
        )
        .padding([4, 8])
        .width(iced::Length::Fill),
        button(text(t!("Choose color…")).size(11))
            .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                crate::ui::messages::ColorPickTarget::PlotStyle,
                display_color,
            )))
            .style(btn_s(false))
            .padding([4, 10]),
        button(text(t!("Reset")).size(11))
            .on_press(Message::Plot(PlotMsg::StylePanelColorBuf(String::new())))
            .style(btn_s(false))
            .padding([4, 10]),
    ]
    .spacing(6)
    .align_y(iced::Center)
}

/// The names of the layers with the selected colour.
fn layers_using<'a>(
    selected_aci: u8,
    selected_layers: &[String],
) -> iced::widget::Container<'a, Message> {
    container(
        column![
            row![
                text(crate::tf!("Layers using ACI {selected_aci}")).size(11),
                Space::new().width(iced::Length::Fill),
                text(format!(
                    "{} {}",
                    selected_layers.len(),
                    if selected_layers.len() == 1 {
                        t!("layer")
                    } else {
                        t!("layers")
                    }
                ))
                .size(10)
                .style(muted_style),
            ]
            .align_y(iced::Center),
            if selected_layers.is_empty() {
                column![text(t!("No layers use this ACI in the current drawing."))
                    .size(10)
                    .style(muted_style)]
            } else {
                column(
                    selected_layers
                        .iter()
                        .map(|name| text(format!("• {name}")).size(10).into())
                        .collect::<Vec<Element<'_, Message>>>(),
                )
                .spacing(4)
            },
        ]
        .spacing(7),
    )
    .padding([8, 4])
    .width(iced::Length::Fill)
}

/// The styles of a named table, with the field and buttons that add and
/// delete one. Normal is always there and cannot be deleted.
fn named_list<'a>(
    table: Option<&'a crate::io::plot_style::PlotStyleTable>,
    selected: Option<&'a str>,
    new_name_buf: &'a str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let names = table.map(named_style_order).unwrap_or_default();
    let rows: Vec<Element<'a, Message>> = names
        .into_iter()
        .map(|name| {
            let is_sel = selected == Some(name.as_str());
            button(text(name.clone()).size(11))
                .on_press(Message::Plot(PlotMsg::StylePanelSelectNamed(name)))
                .style(move |theme: &Theme, st| {
                    let palette = theme.palette();
                    let pair = match (is_sel, st) {
                        (true, _) => Some(palette.primary.strong),
                        (false, button::Status::Hovered | button::Status::Pressed) => {
                            Some(palette.background.strong)
                        }
                        _ => None,
                    };
                    button::Style {
                        background: pair.map(|p| Background::Color(p.color)),
                        text_color: pair.map(|p| p.text).unwrap_or(palette.background.base.text),
                        ..Default::default()
                    }
                })
                .padding([3, 8])
                .width(iced::Length::Fill)
                .into()
        })
        .collect();
    let can_delete = selected.is_some_and(|name| name != "Normal");
    let add_name = new_name_buf.trim();
    let can_add = !add_name.is_empty()
        && table.is_some_and(|t| {
            !t.named_entries.keys().any(|name| name.eq_ignore_ascii_case(add_name))
        });
    container(
        column![
            text(t!("Plot Styles")).size(10).style(muted_style),
            container(scrollable(column(rows).spacing(1)).height(iced::Length::Fill))
                .style(|theme: &Theme| {
                    let palette = theme.palette();
                    container::Style {
                        background: Some(Background::Color(palette.background.weak.color)),
                        border: Border {
                            color: palette.background.neutral.color,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .width(iced::Length::Fill)
                .height(iced::Length::Fill)
                .padding(2),
            text_input(t!("New style name").as_ref(), new_name_buf)
                .on_input(|v| Message::Plot(PlotMsg::StylePanelNewNameBuf(v)))
                .on_submit_maybe(can_add.then_some(Message::Plot(PlotMsg::StylePanelAddNamed)))
                .size(11)
                .padding([4, 8])
                .style(field_style),
            row![
                button(text(t!("Add Style")).size(11))
                    .on_press_maybe(can_add.then_some(Message::Plot(PlotMsg::StylePanelAddNamed)))
                    .style(btn_s(false))
                    .padding([4, 10]),
                button(text(t!("Delete Style")).size(11))
                    .on_press_maybe(
                        can_delete.then_some(Message::Plot(PlotMsg::StylePanelDeleteNamed))
                    )
                    .style(btn_s(false))
                    .padding([4, 10]),
            ]
            .spacing(6),
        ]
        .spacing(6)
        .height(sizing.height),
    )
    .width(280)
    .height(sizing.height)
    .padding(iced::Padding {
        top: 12.0,
        right: 8.0,
        bottom: 12.0,
        left: 12.0,
    })
    .into()
}

/// The style's other properties: description, colour handling, pens,
/// linetype and the line end, join and fill styles.
fn entry_properties<'a>(
    entry: Option<&'a crate::io::plot_style::PlotStyleEntry>,
) -> Element<'a, Message> {
    let Some(entry) = entry else {
        return Space::new().height(0).into();
    };
    let edit = |e: PlotStyleEdit| Message::Plot(PlotMsg::StylePanelEntryEdit(e));
    let lbl = |s: Cow<'static, str>| text(s).size(11).style(muted_style).width(120);
    let pen = |n: u16| if n == 0 { String::new() } else { n.to_string() };
    let auto = t!("Automatic").into_owned();
    column![
        row![
            lbl(t!("Description:")),
            text_input("", &entry.description)
                .on_input(move |v| edit(PlotStyleEdit::Description(v)))
                .size(11)
                .padding([4, 8])
                .style(field_style),
        ]
        .align_y(iced::Center),
        row![
            Space::new().width(120),
            checkbox(entry.color_policy & 1 != 0)
                .label(t!("Dither"))
                .text_size(11)
                .on_toggle(move |on| edit(PlotStyleEdit::Dither(on))),
            checkbox(entry.color_policy & 2 != 0)
                .label(t!("Grayscale"))
                .text_size(11)
                .on_toggle(move |on| edit(PlotStyleEdit::Grayscale(on))),
        ]
        .spacing(16)
        .align_y(iced::Center),
        row![
            lbl(t!("Pen #:")),
            text_input(&auto, &pen(entry.physical_pen_number))
                .on_input(move |v| edit(PlotStyleEdit::Pen(v)))
                .size(11)
                .padding([4, 8])
                .style(field_style),
        ]
        .align_y(iced::Center),
        row![
            lbl(t!("Virtual pen #:")),
            text_input(&auto, &pen(entry.virtual_pen_number))
                .on_input(move |v| edit(PlotStyleEdit::VirtualPen(v)))
                .size(11)
                .padding([4, 8])
                .style(field_style),
        ]
        .align_y(iced::Center),
        row![
            lbl(t!("Linetype:")),
            choice_list(PLOT_LINETYPES, entry.linetype, PlotStyleEdit::Linetype),
        ]
        .align_y(iced::Center),
        row![
            Space::new().width(120),
            checkbox(entry.adaptive_linetype)
                .label(t!("Adaptive"))
                .text_size(11)
                .on_toggle(move |on| edit(PlotStyleEdit::Adaptive(on))),
        ]
        .align_y(iced::Center),
        row![
            lbl(t!("Line end style:")),
            choice_list(END_STYLES, entry.end_style, PlotStyleEdit::EndStyle),
        ]
        .align_y(iced::Center),
        row![
            lbl(t!("Line join style:")),
            choice_list(JOIN_STYLES, entry.join_style, PlotStyleEdit::JoinStyle),
        ]
        .align_y(iced::Center),
        row![
            lbl(t!("Fill style:")),
            choice_list(FILL_STYLES, entry.fill_style, PlotStyleEdit::FillStyle),
        ]
        .align_y(iced::Center),
    ]
    .spacing(8)
    .into()
}

#[cfg(test)]
mod layer_usage_tests {
    use super::*;

    fn indexed_layer(doc: &mut document::Document, name: &str, aci: u8) -> document::tables::Layer {
        let mut layer = document::tables::Layer::new(name);
        layer.handle = doc.allocate_handle();
        layer.color = document::types::Color::Index(aci);
        layer
    }

    #[test]
    fn build_layer_usage_buckets_index_colors() {
        let mut doc = document::Document::new();
        let a = indexed_layer(&mut doc, "WALLS", 1);
        let b = indexed_layer(&mut doc, "doors", 1);
        let c = indexed_layer(&mut doc, "ROOF", 3);
        let _ = doc.layers.add(a);
        let _ = doc.layers.add(b);
        let _ = doc.layers.add(c);

        let usage = build_layer_usage(&doc);

        assert_eq!(usage.len(), 256);
        assert_eq!(usage[1], vec!["doors".to_string(), "WALLS".to_string()]);
        assert_eq!(usage[3], vec!["ROOF".to_string()]);
        assert!(usage[2].is_empty());
    }

    #[test]
    fn build_layer_usage_ignores_non_index_colors() {
        let mut doc = document::Document::new();
        let mut truecolor = document::tables::Layer::new("TRUECOLOR");
        truecolor.handle = doc.allocate_handle();
        truecolor.color = document::types::Color::Rgb {
            r: 10,
            g: 20,
            b: 30,
        };
        let _ = doc.layers.add(truecolor);

        let usage = build_layer_usage(&doc);

        assert!(
            usage
                .iter()
                .all(|bucket| !bucket.iter().any(|n| n == "TRUECOLOR")),
            "truecolor layer must not appear in any ACI bucket"
        );
    }
}
