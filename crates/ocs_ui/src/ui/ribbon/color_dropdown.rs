//! Object Color Dropdown panel.
//!
//! Provides a 5-section flyout ribbon color control:
//! 1. ByLayer and ByBlock logical color entries
//! 2. 45-swatch Quick Pick Grid (5 rows × 9 columns)
//! 3. Standard Index Colors (ACI 1–9)
//! 4. Recent Colors row (up to 9 swatches)
//! 5. "Select Color..." action to open the full Select Color dialog

use super::widgets::muted_text_style;
use crate::ui::message::Message;
use crate::t;
use crate::ui::properties::acad_color_display;
use crate::ui::style::{chrome, text as ui_text};
use document::types::Color as AcadColor;
use iced::widget::{button, column, container, row, text, Space};
use iced::{Background, Border, Element, Length, Padding, Theme};
use crate::ui::ribbon::RibbonMsg;
use crate::ui::messages::ColorWindowMsg;

pub const PANEL_W: f32 = 202.0;
const SWATCH_SIZE: f32 = 18.0;
const SWATCH_GAP: f32 = 2.0;

/// Curated 45-swatch quick pick grid measured from the AutoCAD ribbon control.
pub const QUICK_PICK_GRID: [[(u8, u8, u8); 9]; 5] = [
    [
        (0x00, 0x00, 0x00),
        (0xF8, 0xD7, 0x31),
        (0xCD, 0x69, 0x28),
        (0x99, 0x1B, 0x1E),
        (0x64, 0x21, 0x65),
        (0x29, 0x31, 0x89),
        (0x22, 0x34, 0x6E),
        (0x13, 0x67, 0x34),
        (0x72, 0x74, 0x30),
    ],
    [
        (0x63, 0x64, 0x66),
        (0xF1, 0xEB, 0x1F),
        (0xF2, 0x67, 0x22),
        (0xCD, 0x20, 0x27),
        (0x93, 0x27, 0x8F),
        (0x45, 0x54, 0xA5),
        (0x10, 0x56, 0x89),
        (0x13, 0x9B, 0x48),
        (0x99, 0x9B, 0x37),
    ],
    [
        (0x93, 0x95, 0x98),
        (0xF4, 0xEE, 0x51),
        (0xF8, 0x99, 0x1E),
        (0xED, 0x1F, 0x24),
        (0xA9, 0x53, 0xA0),
        (0x5E, 0x67, 0xAF),
        (0x27, 0x76, 0xBB),
        (0x58, 0xBA, 0x48),
        (0xC8, 0xC9, 0x2D),
    ],
    [
        (0xC7, 0xC8, 0xCA),
        (0xF7, 0xF2, 0x81),
        (0xFE, 0xCC, 0x66),
        (0xF2, 0x71, 0x72),
        (0xD1, 0x9C, 0xC7),
        (0x98, 0x98, 0xCC),
        (0x7A, 0xAF, 0xDF),
        (0xAF, 0xD9, 0xAA),
        (0xE5, 0xE8, 0x78),
    ],
    [
        (0xFF, 0xFF, 0xFF),
        (0xF8, 0xF6, 0xB0),
        (0xFE, 0xEA, 0xB9),
        (0xF7, 0xAB, 0xAE),
        (0xDD, 0xB3, 0xD4),
        (0xCE, 0xCC, 0xE6),
        (0xAD, 0xDD, 0xF7),
        (0xD7, 0xEB, 0xD2),
        (0xED, 0xEE, 0x99),
    ],
];

/// The standard ACI 1..=9 index colors pulled directly from the ACI color table.
#[allow(dead_code)]
pub fn aci_1_9() -> [(u8, u8, u8); 9] {
    std::array::from_fn(|i| {
        document::types::aci_table::aci_to_rgb((i + 1) as u8).unwrap_or((128, 128, 128))
    })
}

fn swatch_btn<'a>(color: AcadColor, cur_color: AcadColor) -> Element<'a, Message> {
    let (bg, _) = acad_color_display(color);
    let selected = color == cur_color;

    button(
        Space::new()
            .width(Length::Fixed(SWATCH_SIZE))
            .height(Length::Fixed(SWATCH_SIZE)),
    )
    .on_press(Message::Ribbon(RibbonMsg::ColorChanged(color)))
    .style(move |theme: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(bg)),
            border: Border {
                color: if selected {
                    chrome::accent(theme)
                } else if hovered {
                    chrome::strong(theme)
                } else {
                    chrome::border(theme)
                },
                width: if selected {
                    2.0
                } else if hovered {
                    1.5
                } else {
                    1.0
                },
                radius: 1.0.into(),
            },
            ..Default::default()
        }
    })
    .padding(0)
    .into()
}

fn placeholder_swatch<'a>() -> Element<'a, Message> {
    container(
        Space::new()
            .width(Length::Fixed(SWATCH_SIZE))
            .height(Length::Fixed(SWATCH_SIZE)),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(chrome::hover(theme).scale_alpha(0.5))),
        border: Border {
            color: chrome::border(theme).scale_alpha(0.5),
            width: 1.0,
            radius: 1.0.into(),
        },
        ..Default::default()
    })
    .into()
}

fn divider<'a>() -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        })
        .into()
}

/// `shown` overrides the swatch, so ByLayer can show the layer's colour.
fn logical_row<'a>(
    color: AcadColor,
    cur_color: AcadColor,
    label: &'static str,
    shown: Option<iced::Color>,
) -> Element<'a, Message> {
    let bg = shown.unwrap_or_else(|| acad_color_display(color).0);
    let selected = color == cur_color;

    let swatch = container(
        Space::new()
            .width(Length::Fixed(SWATCH_SIZE))
            .height(Length::Fixed(SWATCH_SIZE)),
    )
    .style(move |theme: &Theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: if selected {
                chrome::accent(theme)
            } else {
                chrome::border(theme)
            },
            width: if selected { 2.0 } else { 1.0 },
            radius: 1.0.into(),
        },
        ..Default::default()
    });

    button(
        row![swatch, text(t!(label)).size(ui_text::UI),]
            .spacing(8)
            .align_y(iced::Center),
    )
    .on_press(Message::Ribbon(RibbonMsg::ColorChanged(color)))
    .style(crate::ui::kit::dropdown_row_style)
    .padding([3, 4])
    .width(Length::Fill)
    .into()
}

fn more_colors_row<'a>(active_color: AcadColor) -> Element<'a, Message> {
    button(row![text(t!("Select Color...")).size(ui_text::UI)].align_y(iced::Center))
        .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::Ribbon,
            active_color,
        )))
        .style(crate::ui::kit::dropdown_row_style)
        .padding([4, 4])
        .width(Length::Fill)
        .into()
}

/// Builds the complete 5-section color dropdown panel element.
/// `layer_color` is the current layer's colour, shown on the ByLayer row.
pub fn color_dropdown_panel<'a>(
    active_color: AcadColor,
    recent_colors: &[AcadColor],
    layer_color: Option<iced::Color>,
) -> Element<'a, Message> {
    color_panel(active_color, recent_colors, layer_color, true)
}

pub fn layer_color_dropdown_panel<'a>(
    active_color: AcadColor,
    recent_colors: &[AcadColor],
    layer: String,
) -> Element<'a, Message> {
    color_panel(active_color, recent_colors, None, false).map(move |message| match message {
        Message::Ribbon(RibbonMsg::ColorChanged(color)) => Message::Ribbon(RibbonMsg::LayerColorChanged {
            layer: layer.clone(),
            color,
        }),
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(_, color)) => Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::RibbonLayer(layer.clone()),
            color,
        )),
        message => message,
    })
}

fn color_panel<'a>(
    active_color: AcadColor,
    recent_colors: &[AcadColor],
    layer_color: Option<iced::Color>,
    logical_colors: bool,
) -> Element<'a, Message> {
    // 1. ByLayer and ByBlock
    let by_layer = logical_row(AcadColor::ByLayer, active_color, "ByLayer", layer_color);
    let by_block = logical_row(AcadColor::ByBlock, active_color, "ByBlock", None);
    let section1 = column![by_layer, by_block].spacing(2);

    // 2. 45-swatch Quick Pick Grid (5 rows × 9 columns)
    let mut grid_rows = column![].spacing(SWATCH_GAP);
    for row_colors in QUICK_PICK_GRID {
        let mut r = row![].spacing(SWATCH_GAP);
        for (red, green, blue) in row_colors {
            let color = AcadColor::Rgb {
                r: red,
                g: green,
                b: blue,
            };
            r = r.push(swatch_btn(color, active_color));
        }
        grid_rows = grid_rows.push(r);
    }

    // 3. Standard Index Colors (ACI 1..=9)
    let index_header = text(t!("Index Color"))
        .size(ui_text::UI_SMALL)
        .style(muted_text_style);
    let mut standard_row = row![].spacing(SWATCH_GAP);
    for idx in 1u8..=9 {
        let color = AcadColor::Index(idx);
        standard_row = standard_row.push(swatch_btn(color, active_color));
    }
    let section3 = column![index_header, standard_row].spacing(4);

    // 4. Recent Colors row (up to 9 swatches; pad with placeholders if fewer)
    let recent_header = text(t!("Recent Colors"))
        .size(ui_text::UI_SMALL)
        .style(muted_text_style);
    let mut recent_row = row![].spacing(SWATCH_GAP);
    let mut count = 0;
    for &color in recent_colors.iter().take(9) {
        recent_row = recent_row.push(swatch_btn(color, active_color));
        count += 1;
    }
    while count < 9 {
        recent_row = recent_row.push(placeholder_swatch());
        count += 1;
    }
    let section4 = column![recent_header, recent_row].spacing(4);

    // 5. Select Color...
    let section5 = more_colors_row(active_color);

    let mut content = column![].spacing(6);
    if logical_colors {
        content = content.push(section1).push(divider());
    }
    let content = content.push(
        column![
            grid_rows,
            divider(),
            section3,
            divider(),
            section4,
            divider(),
            section5,
        ]
        .spacing(6),
    );

    container(content)
        .padding(Padding {
            top: 6.0,
            bottom: 6.0,
            left: 12.0,
            right: 12.0,
        })
        .width(Length::Fixed(PANEL_W))
        .style(crate::ui::kit::menu::frame_style)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ribbon_layer_color_palette_routes_to_layer_and_hides_logical_colors() {
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (220., 420.),
            layer_color_dropdown_panel(AcadColor::Index(7), &[], "Walls".into()),
        );
        assert!(ui.find("ByLayer").is_err());
        assert!(ui.find("ByBlock").is_err());
        ui.click(t!("Select Color...").as_ref()).unwrap();
        assert!(ui.into_messages().any(|m| matches!(
            m,
            Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::ui::messages::ColorPickTarget::RibbonLayer(layer), _))
                if layer == "Walls"
        )));
    }

    #[test]
    fn quick_pick_grid_dimensions() {
        assert_eq!(QUICK_PICK_GRID.len(), 5);
        for row in &QUICK_PICK_GRID {
            assert_eq!(row.len(), 9);
        }
    }

    #[test]
    fn test_aci_1_9() {
        let colors = aci_1_9();
        assert_eq!(colors.len(), 9);
        assert_eq!(colors[0], (255, 0, 0)); // Red
        assert_eq!(colors[1], (255, 255, 0)); // Yellow
        assert_eq!(colors[2], (0, 255, 0)); // Green
        assert_eq!(colors[3], (0, 255, 255)); // Cyan
        assert_eq!(colors[4], (0, 0, 255)); // Blue
        assert_eq!(colors[5], (255, 0, 255)); // Magenta
        assert_eq!(colors[6], (255, 255, 255)); // White
        assert_eq!(colors[7], (128, 128, 128)); // Dark Gray
        assert_eq!(colors[8], (192, 192, 192)); // Light Gray
    }

    #[test]
    fn panel_geometry() {
        assert_eq!(PANEL_W, 202.0);
        let grid_width = 9.0 * SWATCH_SIZE + 8.0 * SWATCH_GAP;
        assert_eq!(grid_width, 178.0);
        let padding_h = (PANEL_W - grid_width) / 2.0;
        assert_eq!(padding_h, 12.0);
    }
}
