//! Point Style (DDPTYPE) dialog — pick a PDMODE glyph from a grid and set the
//! point size (PDSIZE), relative to the screen or in absolute units.
//!
//! Changes apply live to the active document header; the renderer rebuilds the
//! point glyphs (see `entities::point`). Command entry (`PDMODE` / `PDSIZE`)
//! does the same without the dialog.

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, field_style_with_radius, form_radio};
use iced::widget::{button, canvas, column, container, row, text, text_input, Space};
use iced::{mouse, Background, Border, Element, Length, Point, Rectangle, Size, Theme};
use std::borrow::Cow;
use crate::ui::messages::PointStyleMsg;

const CELL_PX: f32 = 44.0;

/// Glyph-grid columns (low-nibble shape) × rows (enclosure bits):
///   shapes:     0=dot, 1=none, 2='+', 3='×', 4='|'
///   enclosures: 0=none, 32=circle, 64=square, 96=both
const ENCLOSURES: [i16; 4] = [0, 32, 64, 96];
const SHAPES: [i16; 5] = [0, 1, 2, 3, 4];

/// The glyph grid for the arrow keys: its cells in reading order, a row for
/// each enclosure and a column for each shape.
pub const GRID_COLUMNS: usize = SHAPES.len();
pub const GRID_CELLS: usize = ENCLOSURES.len() * SHAPES.len();

/// How the point size reads: a percent of the screen height (a factor)
/// when relative, else a length in the drawing's unit.
pub fn size_kind(relative: bool) -> crate::entities::entry::EntryKind {
    if relative {
        crate::entities::entry::EntryKind::Scalar
    } else {
        crate::entities::entry::LENGTH
    }
}

/// The typed point size, read as [`size_kind`] says.
pub fn read_size(text: &str, relative: bool) -> Option<f64> {
    crate::entities::entry::parse_entry(text, size_kind(relative))
        .ok()
        .filter(|value| value.is_finite())
}

fn size_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    field_style_with_radius(theme, status, 4.0)
}

/// The grid cell of `pdmode`; `None` for a value the grid does not show.
pub fn grid_index(pdmode: i16) -> Option<usize> {
    let row = ENCLOSURES
        .iter()
        .position(|&enclosure| enclosure == pdmode & 96)?;
    let column = SHAPES.iter().position(|&shape| shape == pdmode & !96)?;
    Some(row * GRID_COLUMNS + column)
}

/// The PDMODE of grid cell `index`.
pub fn grid_mode(index: usize) -> Option<i16> {
    Some(ENCLOSURES.get(index / GRID_COLUMNS)? + SHAPES.get(index % GRID_COLUMNS)?)
}

/// Canvas that renders a single PDMODE glyph inside a grid cell.
struct GlyphCanvas {
    mode: i16,
}

impl canvas::Program<Message> for GlyphCanvas {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let glyph = theme.palette().background.base.text;
        let (cx, cy) = (bounds.width * 0.5, bounds.height * 0.5);
        let r = bounds.width.min(bounds.height) * 0.30;
        let stroke = canvas::Stroke {
            width: 1.4,
            style: canvas::Style::Solid(glyph),
            ..Default::default()
        };
        let line = |a: Point, b: Point| canvas::Path::line(a, b);

        match self.mode & 0x0F {
            0 => frame.fill(&canvas::Path::circle(Point::new(cx, cy), 2.4), glyph),
            1 => {}
            2 => {
                frame.stroke(
                    &line(Point::new(cx - r, cy), Point::new(cx + r, cy)),
                    stroke,
                );
                frame.stroke(
                    &line(Point::new(cx, cy - r), Point::new(cx, cy + r)),
                    stroke,
                );
            }
            3 => {
                frame.stroke(
                    &line(Point::new(cx - r, cy - r), Point::new(cx + r, cy + r)),
                    stroke,
                );
                frame.stroke(
                    &line(Point::new(cx - r, cy + r), Point::new(cx + r, cy - r)),
                    stroke,
                );
            }
            4 => frame.stroke(&line(Point::new(cx, cy), Point::new(cx, cy - r)), stroke),
            _ => {}
        }
        if self.mode & 32 != 0 {
            frame.stroke(&canvas::Path::circle(Point::new(cx, cy), r), stroke);
        }
        if self.mode & 64 != 0 {
            let sq =
                canvas::Path::rectangle(Point::new(cx - r, cy - r), Size::new(2.0 * r, 2.0 * r));
            frame.stroke(&sq, stroke);
        }
        vec![frame.into_geometry()]
    }
}

fn cell<'a>(value: i16, selected: bool) -> Element<'a, Message> {
    let glyph = canvas(GlyphCanvas { mode: value })
        .width(Length::Fixed(CELL_PX))
        .height(Length::Fixed(CELL_PX));
    button(glyph)
        .padding(0)
        .on_press(Message::PointStyle(PointStyleMsg::SetMode(value)))
        .style(move |theme: &Theme, status| {
            let palette = theme.palette();
            let pair = if selected {
                palette.primary.strong
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                palette.background.strong
            } else {
                palette.background.weak
            };
            button::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                text_color: pair.text,
                ..Default::default()
            }
        })
        .into()
}

pub fn view_window<'a>(
    pdmode: i16,
    relative: bool,
    size_buf: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let width = sizing.width;
    let height = sizing.height;
    // Glyph grid: a row per enclosure, a cell per shape.
    let mut grid = column![].spacing(6);
    for enc in ENCLOSURES {
        let mut r = row![].spacing(6);
        for sh in SHAPES {
            let value = enc + sh;
            r = r.push(cell(value, value == pdmode));
        }
        grid = grid.push(r);
    }

    let size_row = row![
        text(t!("Point Size:")).size(13),
        Space::new().width(10),
        crate::ui::style::panel_look::number_checked(
            text_input("0", size_buf)
                .on_input(|v0| Message::PointStyle(PointStyleMsg::SizeInput(v0)))
                .on_submit(Message::PointStyle(PointStyleMsg::ApplySize))
                .size(13)
                .width(110),
            size_buf,
            size_kind(relative),
            size_field_style,
        ),
        Space::new().width(6),
        text(if relative {
            Cow::Borrowed("%")
        } else {
            t!("units")
        })
        .size(12)
        .style(muted_style),
    ]
    .align_y(iced::Center);

    let radios = column![
        form_radio(
            t!("Set Size Relative to Screen"),
            true,
            Some(relative),
            |v0| Message::PointStyle(PointStyleMsg::SizeRelative(v0)),
        ),
        form_radio(
            t!("Set Size in Absolute Units"),
            false,
            Some(relative),
            |v0| Message::PointStyle(PointStyleMsg::SizeRelative(v0)),
        ),
    ]
    .spacing(6);

    let actions = row![
        Space::new().width(width),
        dialog_button(t!("OK"), Message::PointStyle(PointStyleMsg::Ok), true),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
    ]
    .spacing(8)
    .align_y(iced::Center);

    container(
        column![
            text(t!("Point Style")).size(18),
            Space::new().height(6),
            grid,
            Space::new().height(12),
            size_row,
            Space::new().height(8),
            radios,
            Space::new().height(12),
            actions.width(width),
        ]
        .spacing(4)
        .padding(20)
        .width(width)
        .height(height),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        ..Default::default()
    })
    .width(width)
    .height(height)
    .into()
}
