//! Rows of a tree or a plain list: indent, fold caret, icon, label, note
//! and a trailing control (a switch, a count), 18 px high like the grid's
//! rows, and higher only for a second line, a button or a line height of its
//! own.

use crate::ui::message::Message;
use crate::ui::style::{chrome, kit_metrics as km, text};
use iced::widget::{button, column, container, mouse_area, row, text as label, Space};
use iced::{Background, Element, Length, Padding, Theme};

/// One row of a tree (or, at depth 0 without a caret, of a plain list).
/// Built with its setters, drawn with [`TreeRow::view`].
pub struct TreeRow<'a> {
    label: String,
    depth: u16,
    fold: Option<(bool, Message)>,
    caret_room: bool,
    icon: Option<Element<'a, Message>>,
    note: Option<String>,
    tip_when_cut: bool,
    detail: Option<Element<'a, Message>>,
    trailing: Option<Element<'a, Message>>,
    action: Option<Element<'a, Message>>,
    line_h: f32,
    air: f32,
    wraps: bool,
    heads_group: bool,
    selected: bool,
    muted: bool,
    on_press: Option<Message>,
    on_double_click: Option<Message>,
    on_right_press: Option<Message>,
}

/// A row named `label`.
pub fn tree_row<'a>(label: impl Into<String>) -> TreeRow<'a> {
    TreeRow {
        label: label.into(),
        depth: 0,
        fold: None,
        caret_room: false,
        icon: None,
        note: None,
        tip_when_cut: false,
        detail: None,
        trailing: None,
        action: None,
        line_h: km::ROW_H,
        air: 0.0,
        wraps: false,
        heads_group: false,
        selected: false,
        muted: false,
        on_press: None,
        on_double_click: None,
        on_right_press: None,
    }
}

impl<'a> TreeRow<'a> {
    /// Indent the row `depth` levels (14 px each).
    pub fn depth(mut self, depth: u16) -> Self {
        self.depth = depth;
        self
    }

    /// A fold caret, `open` or closed, sending `toggle` when pressed.
    pub fn fold(mut self, open: bool, toggle: Message) -> Self {
        self.fold = Some((open, toggle));
        self
    }

    /// Keep the caret's room without a caret, so leaves line up with their
    /// foldable siblings.
    pub fn caret_room(mut self) -> Self {
        self.caret_room = true;
        self
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: impl Into<Element<'a, Message>>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Muted text at the row's end, before its trailing control.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Show the label and the note whole in a tooltip where the row has to
    /// cut them.
    pub fn tip_when_cut(mut self, tip: bool) -> Self {
        self.tip_when_cut = tip;
        self
    }

    /// A second line that starts under the label and may wrap.
    pub fn detail(mut self, detail: impl Into<Element<'a, Message>>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A [`super::row_button`] at the row's end; the first line is then as
    /// high as a toolbar's.
    pub fn button(self, button: iced::widget::Button<'a, Message>) -> Self {
        self.line_h(km::TOOL_H).trailing(button)
    }

    /// The height of the row's first line.
    pub fn line_h(mut self, height: f32) -> Self {
        self.line_h = height;
        self
    }

    /// A control at the row's end (a switch, a count).
    pub fn trailing(mut self, control: impl Into<Element<'a, Message>>) -> Self {
        self.trailing = Some(control.into());
        self
    }

    /// A [`super::row_action`] at the row's end, beside all its lines.
    pub fn action(mut self, action: impl Into<Element<'a, Message>>) -> Self {
        self.action = Some(action.into());
        self
    }

    /// Room above and under the row's text.
    pub fn air(mut self, air: f32) -> Self {
        self.air = air;
        self
    }

    /// Wrap a label that has no note beside it, instead of cutting it.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// The row heads a group of rows: a larger, bold label on a higher line.
    pub fn heads_group(mut self) -> Self {
        self.heads_group = true;
        self.line_h(km::GROUP_ROW_H)
    }

    /// Paint the row as the selected one.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Show the label muted (a row that states rather than does).
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Send `message` when the row is pressed.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// Send `message` on a double-click.
    pub fn on_double_click(mut self, message: Message) -> Self {
        self.on_double_click = Some(message);
        self
    }

    /// Send `message` on a right-click.
    pub fn on_right_press(mut self, message: Message) -> Self {
        self.on_right_press = Some(message);
        self
    }

    /// The row.
    pub fn view(self) -> Element<'a, Message> {
        let line_h = Length::Fixed(self.line_h);
        let mut lead = row![Space::new().width(f32::from(self.depth) * km::INDENT)]
            .align_y(iced::Center)
            .height(line_h);
        if let Some((open, toggle)) = self.fold {
            let caret = if open {
                crate::ui::icons::themed_arrow_down(km::CARET)
            } else {
                crate::ui::icons::themed_arrow_right(km::CARET)
            };
            lead = lead.push(
                button(container(caret).center(Length::Fill))
                    .on_press(toggle)
                    // Tab passes over the parts of a row.
                    .focusable(false)
                    .width(Length::Fixed(km::INDENT))
                    .height(Length::Fixed(km::ROW_H))
                    .padding(0)
                    .style(|_: &Theme, _| button::Style::default()),
            );
        } else if self.caret_room {
            lead = lead.push(Space::new().width(km::INDENT));
        }
        if let Some(icon) = self.icon {
            lead = lead.push(container(icon).padding(Padding::ZERO.right(km::TOOL_GAP)));
        }
        let face = Face { muted: self.muted, heads_group: self.heads_group };
        let wraps = self.wraps && self.note.is_none();
        let texts = if wraps {
            let room = ((self.line_h - face.line()) / 2.0).max(0.0).floor();
            container(face.text(self.label).wrapping(label::Wrapping::WordOrGlyph).width(Length::Fill))
                .padding(Padding::ZERO.top(room).bottom(room))
                .into()
        } else {
            texts(self.label, self.note, face, self.tip_when_cut)
        };
        let mut line = row![texts]
            .spacing(if self.line_h > km::ROW_H { km::TOOL_GAP } else { 0.0 })
            .align_y(iced::Center);
        if !wraps {
            line = line.height(line_h);
        }
        if let Some(trailing) = self.trailing {
            line = line.push(trailing);
        }
        let mut lines = column![line].width(Length::Fill);
        if let Some(detail) = self.detail {
            lines = lines.push(container(detail).padding(Padding::ZERO.bottom(km::TOOL_GAP)));
        }
        let texts = container(row![lead, lines]).padding(Padding::ZERO.top(self.air).bottom(self.air));
        let content = container(row![texts].extend(self.action).align_y(iced::Center))
            .width(Length::Fill)
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X));
        let selected = self.selected;
        let interactive = self.on_press.is_some();
        let lit = |hovered: bool| {
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(row_style(selected, hovered && interactive))
        };
        // Hover lights the whole row: the same row drawn lit under the
        // pointer would need the cells twice, so the hover is a layer of
        // its own under the content, which sets the height.
        let stacked = iced::widget::Stack::with_children([content.into()])
            .push_under(iced::widget::hover(lit(false), lit(true)));
        let mut area = mouse_area(stacked);
        if let Some(m) = self.on_press {
            area = area
                .on_press(m)
                .interaction(iced::mouse::Interaction::Pointer);
        }
        if let Some(m) = self.on_double_click {
            area = area.on_double_click(m);
        }
        if let Some(m) = self.on_right_press {
            area = area.on_right_press(m);
        }
        area.into()
    }
}

/// How a text of a row looks.
#[derive(Clone, Copy)]
struct Face {
    muted: bool,
    heads_group: bool,
}

impl Face {
    const NOTE: Self = Self { muted: true, heads_group: false };

    fn size(self) -> f32 {
        if self.heads_group { text::UI_TITLE } else { text::UI }
    }

    fn line(self) -> f32 {
        if self.heads_group { text::UI_LARGE_LINE } else { text::UI_LINE }
    }

    fn text<'a>(self, value: String) -> iced::widget::Text<'a> {
        let shown = label(value)
            .size(self.size())
            .line_height(label::LineHeight::Absolute(self.line().into()))
            .style(move |theme: &Theme| label::Style {
                color: Some(if self.muted {
                    chrome::muted(theme)
                } else {
                    chrome::text(theme)
                }),
            });
        if self.heads_group {
            shown.font(iced::Font::DEFAULT.weight(iced::font::Weight::Bold))
        } else {
            shown
        }
    }

    /// The width `value` takes on one line of a row.
    fn width(self, value: &str) -> f32 {
        crate::ui::style::text_metrics::width(value, self.size(), self.heads_group)
    }
}

/// The label over the width the row has left and the note at its end. When
/// both do not fit, the note gives way first, down to a third of the width.
fn texts<'a>(
    name: String,
    note: Option<String>,
    face: Face,
    tip_when_cut: bool,
) -> Element<'a, Message> {
    if note.is_none() && !tip_when_cut {
        return super::one_line(face.text(name)).width(Length::Fill).into();
    }
    let part = move |value: &str, face: Face, room: f32| -> Element<'a, Message> {
        let shown = super::one_line(face.text(value.to_owned())).width(Length::Fixed(room));
        if tip_when_cut && face.width(value) > room {
            super::tooltip(shown, value, super::TipPosition::Bottom)
        } else {
            shown.into()
        }
    };
    iced::widget::responsive(move |size| {
        let Some(note) = &note else {
            return part(&name, face, size.width);
        };
        let room = (size.width - 2.0 * km::CELL_PAD_X).max(0.0);
        let note_w = Face::NOTE.width(note).min((room - face.width(&name)).max((room / 3.0).floor()));
        row![part(&name, face, room - note_w), part(note, Face::NOTE, note_w)]
            .spacing(2.0 * km::CELL_PAD_X)
            .align_y(iced::Center)
            .into()
    })
    .height(Length::Fixed(face.line()))
    .into()
}

/// The background of a list or tree row: `row_selected` when selected,
/// `hover` while hovered, nothing otherwise.
pub(super) fn row_style(selected: bool, hovered: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| container::Style {
        background: if selected {
            Some(Background::Color(chrome::row_selected(theme)))
        } else if hovered {
            Some(Background::Color(chrome::hover(theme)))
        } else {
            None
        },
        ..Default::default()
    }
}
