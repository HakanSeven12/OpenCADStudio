//! MTEXT editor menus: one popup anchored under each second-row trigger, a
//! headed panel of rows. Whether a menu is open is editor state, so typing in
//! one of its fields or a redraw never closes it. An action row closes the
//! menu and then acts; a field or a toggle leaves it open.
use super::*;
use crate::app::mtext_editor::{
    EditorMenu, FractionPart, JustifyChoice, ListKind, MTextEditorState, MTextFmt, ParaNumber,
    Script,
};
use crate::entities::entry::{EntryKind, LENGTH};
use document::entities::mtext_format::StackingType;
use iced::widget::column;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ColorWindowMsg;
pub(super) mod popup;
pub(super) mod context;

macro_rules! label {
    ($id:literal) => {
        crate::tr!("mtext-toolbar", $id)
    };
}

// The kit menu's measurements: its rows, separators and frame.
const ROW_H: f32 = km::MENU_ITEM_H;
const HEADER_H: f32 = km::MENU_ITEM_H;

/// A press outside the open popup closes it; the editor routes the rest.
fn close() -> Message {
    Message::MText(MTextMsg::Menu(None))
}

/// Readable but clearly secondary: the panel text at reduced opacity.
fn dim(theme: &Theme) -> Color {
    crate::ui::style::readable::muted_text(theme)
}

/// A row in the kit menu's colours: lit with `hover`, square.
fn item_style(theme: &Theme, status: button::Status) -> button::Style {
    let (background, text_color) = match status {
        button::Status::Hovered | button::Status::Pressed => {
            (Some(chrome::hover(theme).into()), chrome::text(theme))
        }
        button::Status::Disabled => (None, dim(theme)),
        button::Status::Active => (None, chrome::text(theme)),
    };
    button::Style {
        background,
        text_color,
        ..Default::default()
    }
}

/// What a menu row shows before its label: nothing, the check, an icon, or
/// the character the row inserts or names (`½`, `1.`, `•`).
#[derive(Clone, Copy)]
enum Mark {
    Check,
    Svg(&'static [u8]),
    Text(&'static str),
}

impl From<&'static str> for Mark {
    fn from(text: &'static str) -> Self {
        Mark::Text(text)
    }
}

/// Width of a number field in a menu row.
const MENU_FIELD_W: f32 = 64.0;

const SUPERSCRIPT: &[u8] = include_bytes!("../../../../assets/icons/mt_superscript.svg");
const SUBSCRIPT: &[u8] = include_bytes!("../../../../assets/icons/mt_subscript.svg");
const UPPERCASE: &[u8] = include_bytes!("../../../../assets/icons/mt_upper.svg");
const LOWERCASE: &[u8] = include_bytes!("../../../../assets/icons/mt_lower.svg");
const TAB: &[u8] = include_bytes!("../../../../assets/icons/ui/arrow_long_right.svg");
const DOWN: &[u8] = include_bytes!("../../../../assets/icons/ui/tri_down.svg");
const MORE: &[u8] = include_bytes!("../../../../assets/icons/ui/more.svg");
const NEW: &[u8] = include_bytes!("../../../../assets/icons/ui/doc_new.svg");
const REFRESH: &[u8] = include_bytes!("../../../../assets/icons/ui/refresh.svg");

fn mark_cell(mark: Mark) -> Element<'static, Message> {
    let cell: Element<'static, Message> = match mark {
        Mark::Check => crate::ui::icons::themed_check_cell(true),
        Mark::Svg(bytes) => crate::ui::icons::themed(bytes, km::BAR_ICON),
        Mark::Text(text_mark) => text(text_mark)
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .into(),
    };
    iced::widget::container(cell)
        .center_x(Length::Fixed(km::MENU_CHECK_W))
        .into()
}

/// A menu row: check/icon column, then the label.
fn row_button(mark: impl Into<Mark>, name: String, on_press: Message) -> Element<'static, Message> {
    button(
        row![
            mark_cell(mark.into()),
            text(name)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .width(Fill)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .align_y(iced::Alignment::Center)
        .height(Fill),
    )
    .on_press(on_press)
    .padding(iced::Padding::ZERO.right(km::MENU_PAD_X))
    .width(Fill)
    .height(ROW_H)
    .style(item_style)
    .into()
}

/// An action: the menu closes, then `message` runs.
fn item(mark: impl Into<Mark>, name: String, message: Message) -> Element<'static, Message> {
    row_button(mark, name, Message::MText(MTextMsg::MenuPick(Box::new(message))))
}

fn check(on: bool) -> Mark {
    if on {
        Mark::Check
    } else {
        Mark::Text("")
    }
}

/// A labelled number field; the menu stays open while it is typed in. Its
/// text reads as `kind`; text that does not read shows the red edge and the
/// reason.
fn field(
    name: String,
    value: &str,
    kind: EntryKind,
    on: impl Fn(String) -> Message + 'static,
) -> Element<'static, Message> {
    let input = text_input("0", value)
        .on_input(on)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .padding(crate::ui::kit::FIELD_PAD)
        .width(MENU_FIELD_W);
    row![
        text(name)
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .width(Fill),
        crate::ui::style::panel_look::number_checked(
            input,
            value,
            kind,
            crate::ui::kit::field_style,
        ),
    ]
    .spacing(km::TOOL_GAP)
    .padding(
        iced::Padding::ZERO
            .left(km::MENU_CHECK_W)
            .right(km::MENU_PAD_X),
    )
    .align_y(iced::Alignment::Center)
    .height(ROW_H)
    .into()
}

/// The rows of one panel under a header.
struct Panel {
    title: String,
    width: f32,
    rows: Vec<Element<'static, Message>>,
}

impl Panel {
    fn new(title: String, width: f32) -> Self {
        Self {
            title,
            width,
            rows: Vec::new(),
        }
    }

    fn push(mut self, row: Element<'static, Message>) -> Self {
        self.rows.push(row);
        self
    }

    fn separator(mut self) -> Self {
        self.rows.push(crate::ui::kit::menu::entry(
            crate::ui::kit::menu::Item::Separator,
        ));
        self
    }

    /// The kit menu: its frame, the title as a heading over the rows.
    fn build(self) -> Element<'static, Message> {
        let header = container(
            text(self.title)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(crate::ui::kit::SEMIBOLD),
        )
        .height(HEADER_H)
        .padding(
            iced::Padding::ZERO
                .left(km::MENU_CHECK_W)
                .right(km::MENU_PAD_X),
        )
        .center_y(HEADER_H);
        crate::ui::kit::menu::keep_pointer(
            container(column![header, column(self.rows).spacing(0).width(Fill)])
                .width(self.width)
                .padding(crate::ui::kit::menu::inset(km::MENU_PAD_Y))
                .style(crate::ui::kit::menu::frame_style),
        )
    }
}

fn trigger_style(open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let palette = theme.palette();
        let pair = if open {
            palette.primary.weak
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            palette.background.strong
        } else {
            palette.background.weak
        };
        button::Style {
            background: Some(pair.color.into()),
            text_color: pair.text,
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        }
    }
}

fn title(menu: EditorMenu) -> String {
    match menu {
        EditorMenu::More => label!("more"),
        EditorMenu::Paragraph => label!("paragraph"),
        EditorMenu::Columns => label!("columns"),
        EditorMenu::Justify => label!("justification"),
        EditorMenu::Symbols => label!("symbols"),
        EditorMenu::Find => label!("find"),
        EditorMenu::Fraction => label!("panel-fraction"),
        EditorMenu::Background => label!("background"),
        EditorMenu::Position => label!("position"),
        EditorMenu::Style => t!("Style").into_owned(),
        EditorMenu::NewStyle => t!("New text style").into_owned(),
    }
}

/// The open panel's content.
pub(super) fn panel(ed: &MTextEditorState, menu: EditorMenu) -> Element<'static, Message> {
    match menu {
        EditorMenu::Fraction => fraction_panel(ed),
        EditorMenu::More => more_panel(ed),
        EditorMenu::Background => background_panel(ed),
        EditorMenu::Position => position_panel(ed),
        EditorMenu::Paragraph => paragraph_panel(ed),
        EditorMenu::Columns => columns_panel(ed),
        EditorMenu::Justify => justify_panel(ed),
        EditorMenu::Symbols => symbols_panel(),
        EditorMenu::Find => find_panel(ed),
        EditorMenu::Style => style_panel(ed),
        EditorMenu::NewStyle => new_style_panel(ed),
    }
}

/// The style menu beside the Style list: a style from the selected
/// characters, and the Text Style Manager.
pub(super) fn style_menu(ed: &MTextEditorState) -> Element<'static, Message> {
    let open = matches!(ed.menu, Some(EditorMenu::Style | EditorMenu::NewStyle));
    let base = iced::widget::tooltip(
        button(crate::ui::icons::themed(MORE, 14.0))
            .on_press(Message::MText(MTextMsg::Menu(Some(EditorMenu::Style))))
            .padding([5, 6])
            .style(trigger_style(open)),
        container(text(t!("Style")).size(ui_text::UI))
            .padding(6)
            .style(container::rounded_box),
        iced::widget::tooltip::Position::Bottom,
    );
    let shown = open.then(|| panel(ed, ed.menu.unwrap_or(EditorMenu::Style)));
    popup::anchored(base, shown, close())
}

fn style_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let name = &ed.style;
    let update = crate::tf!("Update “{name}” from selection").into_owned();
    Panel::new(title(EditorMenu::Style), 260.0)
        .push(row_button(
            Mark::Svg(NEW),
            t!("New style from selection…").into_owned(),
            Message::MText(MTextMsg::NewStyleOpen),
        ))
        .push(if ed.object_style.read_only {
            inert(
                Mark::Svg(REFRESH),
                update,
                t!("Referenced style · Read only").into_owned(),
            )
        } else {
            item(
                Mark::Svg(REFRESH),
                update,
                Message::MText(MTextMsg::UpdateStyleFromSelection),
            )
        })
        .separator()
        .push(item(
            "",
            t!("Text Style Manager…").into_owned(),
            Message::MText(MTextMsg::StyleManager),
        ))
        .build()
}

fn new_style_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let name = row![
        text(t!("Name")).size(ui_text::UI).width(Fill),
        text_input("", &ed.new_style_name)
            .id(crate::app::mtext_editor::NEW_STYLE_NAME_ID)
            .on_input(|v0| Message::MText(MTextMsg::NewStyleName(v0)))
            .on_submit(Message::MText(MTextMsg::NewStyleCreate))
            .size(ui_text::UI)
            .padding(2)
            .width(150),
    ]
    .spacing(6)
    .padding([0, 6])
    .align_y(iced::Alignment::Center)
    .height(ROW_H);
    let named = !ed.new_style_name.trim().is_empty();
    let buttons = row![
        Space::new().width(Fill),
        button(text(label!("cancel")).size(ui_text::UI))
            .on_press(Message::MText(MTextMsg::NewStyleOpen))
            .padding([3, 10])
            .style(button::secondary),
        button(text(t!("Create")).size(ui_text::UI))
            .on_press_maybe(named.then_some(Message::MText(MTextMsg::NewStyleCreate)))
            .padding([3, 10])
            .style(button::primary),
    ]
    .spacing(6)
    .padding([0, 6])
    .align_y(iced::Alignment::Center)
    .height(ROW_H + 6.0);
    Panel::new(title(EditorMenu::NewStyle), 260.0)
        .push(name.into())
        .separator()
        .push(buttons.into())
        .build()
}

/// A second-row menu: its trigger, and its panel while it is open.
pub(super) fn toolbar_menu(ed: &MTextEditorState, menu: EditorMenu) -> Element<'static, Message> {
    // The Fraction panel opens from More formatting, under its trigger.
    let shown = ed.menu.map(|m| {
        if m == EditorMenu::Fraction {
            EditorMenu::More
        } else {
            m
        }
    });
    let open = shown == Some(menu);
    let base = button(
        row![
            text(title(menu)).size(ui_text::UI),
            crate::ui::icons::themed_arrow_down(9.0)
        ]
        .spacing(5)
        .align_y(iced::Alignment::Center),
    )
    .on_press(Message::MText(MTextMsg::Menu(Some(menu))))
    .padding([4, 8])
    .style(trigger_style(open));
    let shown = open.then(|| panel(ed, ed.menu.unwrap_or(menu)));
    popup::anchored(base, shown, close())
}

/// Character formatting the first row has no room for.
fn more_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    Panel::new(title(EditorMenu::More), 240.0)
        .push(item(
            if ed.script_active(Script::Super) {
                Mark::Check
            } else {
                Mark::Svg(SUPERSCRIPT)
            },
            label!("superscript"),
            Message::MText(MTextMsg::Script(true)),
        ))
        .push(item(
            if ed.script_active(Script::Sub) {
                Mark::Check
            } else {
                Mark::Svg(SUBSCRIPT)
            },
            label!("subscript"),
            Message::MText(MTextMsg::Script(false)),
        ))
        .push(item("½", label!("stack"), Message::MText(MTextMsg::Stack)))
        .push(row_button(
            "",
            label!("fraction"),
            Message::MText(MTextMsg::FractionOpen),
        ))
        .separator()
        .push(field(
            label!("tracking"),
            ed.span_field("tracking", &ed.char_space),
            EntryKind::Scalar,
            |v0| Message::MText(MTextMsg::CharSpace(v0)),
        ))
        .separator()
        .push(item(
            Mark::Svg(UPPERCASE),
            label!("uppercase"),
            Message::MText(MTextMsg::Fmt(MTextFmt::Uppercase)),
        ))
        .push(item(
            Mark::Svg(LOWERCASE),
            label!("lowercase"),
            Message::MText(MTextMsg::Fmt(MTextFmt::Lowercase)),
        ))
        .separator()
        .push(item("", label!("clear"), Message::MText(MTextMsg::ClearFormatting)))
        .build()
}

fn paragraph_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let list = ed.list_kind();
    let exact = ed.line_spacing_style == document::entities::LineSpacingStyle::Exactly;
    let factor = ed
        .line_spacing_draft
        .clone()
        .unwrap_or_else(|| format!("{}", ed.line_spacing));
    let mut panel = Panel::new(title(EditorMenu::Paragraph), 260.0)
        .push(item(
            if list == Some(ListKind::Bullet) {
                Mark::Check
            } else {
                Mark::Text("•")
            },
            label!("bullets"),
            Message::MText(MTextMsg::List(Some(ListKind::Bullet))),
        ))
        .push(item(
            if list == Some(ListKind::Number) {
                Mark::Check
            } else {
                Mark::Text("1.")
            },
            label!("numbering"),
            Message::MText(MTextMsg::List(Some(ListKind::Number))),
        ))
        .push(item(
            check(list.is_none()),
            label!("no-list"),
            Message::MText(MTextMsg::List(None)),
        ))
        .push(item(Mark::Svg(TAB), label!("tab"), Message::MText(MTextMsg::Tab)))
        .separator();
    for (factor, name) in [(1.0, "1"), (1.5, "1.5"), (2.0, "2")] {
        panel = panel.push(item(
            check((ed.line_spacing - factor).abs() < 1e-3),
            format!("{} {name}", label!("line-spacing")),
            Message::MText(MTextMsg::LineSpacing(factor)),
        ));
    }
    let panel = panel
        .push(field(
            label!("spacing-factor"),
            &factor,
            EntryKind::Scalar,
            |v0| Message::MText(MTextMsg::LineSpacingInput(v0)),
        ))
        .push(row_button(
            check(!exact),
            label!("at-least"),
            Message::MText(MTextMsg::LineSpacingMode(false)),
        ))
        .push(row_button(
            check(exact),
            label!("exactly"),
            Message::MText(MTextMsg::LineSpacingMode(true)),
        ));
    let number = |name: String, value: &str, kind: ParaNumber| {
        // In text heights: a factor.
        field(name, value, EntryKind::Scalar, move |v| {
            Message::MText(MTextMsg::ParagraphNumber(kind, v))
        })
    };
    panel
        .separator()
        .push(number(
            label!("first-indent"),
            &ed.paragraph_first_indent,
            ParaNumber::FirstIndent,
        ))
        .push(number(
            label!("left-indent"),
            &ed.paragraph_left_indent,
            ParaNumber::LeftIndent,
        ))
        .push(number(
            label!("right-indent"),
            &ed.paragraph_right_indent,
            ParaNumber::RightIndent,
        ))
        .push(number(
            label!("space-before"),
            &ed.paragraph_space_before,
            ParaNumber::SpaceBefore,
        ))
        .push(number(
            label!("space-after"),
            &ed.paragraph_space_after,
            ParaNumber::SpaceAfter,
        ))
        .build()
}

fn columns_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let current = match (ed.column_type, ed.column_auto_height) {
        (1, _) => "Static",
        (2, true) => "Dynamic auto",
        (2, false) => "Dynamic manual",
        _ => "No columns",
    };
    let mut panel = Panel::new(title(EditorMenu::Columns), 250.0);
    for (mode, name) in [
        ("No columns", label!("no-columns")),
        ("Static", label!("static")),
        ("Dynamic auto", label!("dynamic-auto")),
        ("Dynamic manual", label!("dynamic-manual")),
    ] {
        panel = panel.push(item(
            check(mode == current),
            name,
            Message::MText(MTextMsg::ColumnMode(mode.into())),
        ));
    }
    panel
        .separator()
        .push(field(
            label!("count"),
            &ed.column_count,
            EntryKind::Count,
            |v0| Message::MText(MTextMsg::ColumnCount(v0)),
        ))
        .push(field(label!("height"), &ed.rect_height, LENGTH, |v0| {
            Message::MText(MTextMsg::ColumnHeight(v0))
        }))
        .push(field(label!("width"), &ed.column_width, LENGTH, |v0| {
            Message::MText(MTextMsg::ColumnWidth(v0))
        }))
        .push(field(label!("gutter"), &ed.column_gutter, LENGTH, |v0| {
            Message::MText(MTextMsg::ColumnGutter(v0))
        }))
        .push(row_button(
            check(ed.column_flow_reversed),
            label!("reverse"),
            Message::MText(MTextMsg::ColumnFlowReversed(!ed.column_flow_reversed)),
        ))
        .build()
}

/// The attachment point the text is placed and grows from.
fn justify_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    JustifyChoice::ALL
        .into_iter()
        .fold(
            Panel::new(title(EditorMenu::Justify), 190.0),
            |panel, choice| {
                panel.push(item(
                    check(choice.0 == ed.attachment),
                    t!(choice.to_string()).into_owned(),
                    Message::MText(MTextMsg::Justify(choice.0)),
                ))
            },
        )
        .build()
}

pub(super) fn symbols() -> Vec<(&'static str, String)> {
    vec![
        ("°", label!("degree")),
        ("±", label!("plus-minus")),
        ("∅", label!("diameter")),
        ("≈", label!("approximately")),
        ("∠", label!("angle")),
        ("℄", label!("centerline")),
        ("Δ", label!("delta")),
        ("ɸ", label!("electrical-phase")),
        ("≡", label!("identity")),
        ("≠", label!("not-equal")),
        ("Ω", label!("ohm")),
        ("Ω", label!("omega")),
        ("⅊", label!("property-line")),
        ("₂", label!("subscript-2")),
        ("²", label!("squared")),
        ("³", label!("cubed")),
        ("×", label!("multiply")),
        ("÷", label!("divide")),
        ("≤", label!("less-equal")),
        ("≥", label!("greater-equal")),
        // Shown as a gap in the list; it keeps two words on one line.
        ("\u{a0}", label!("non-breaking-space")),
    ]
}

/// Two columns, so the whole list opens under its button.
fn symbols_panel() -> Element<'static, Message> {
    let mut cells: Vec<Element<'static, Message>> = symbols()
        .into_iter()
        .map(|(symbol, name)| item(symbol, name, Message::MText(MTextMsg::Insert(symbol.into()))))
        .collect();
    let mut panel = Panel::new(title(EditorMenu::Symbols), 440.0);
    while !cells.is_empty() {
        let left = cells.remove(0);
        let right: Element<'static, Message> = if cells.is_empty() {
            Space::new().width(Fill).into()
        } else {
            cells.remove(0)
        };
        panel = panel.push(row![container(left).width(Fill), container(right).width(Fill)].into());
    }
    panel.build()
}

fn find_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let input =
        |name: String, value: &str, on: fn(String) -> Message| -> Element<'static, Message> {
            row![
                text(name.clone()).size(ui_text::UI).width(90),
                text_input(&name, value)
                    .on_input(on)
                    .size(ui_text::UI)
                    .padding(2)
                    .width(Fill),
            ]
            .spacing(6)
            .padding([0, 6])
            .align_y(iced::Alignment::Center)
            .height(ROW_H + 4.0)
            .into()
        };
    let action = |name: String, message: Message| {
        button(text(name).size(ui_text::UI))
            .on_press(message)
            .padding([3, 8])
            .style(button::secondary)
    };
    Panel::new(title(EditorMenu::Find), 320.0)
        .push(input(
            label!("find-what"),
            &ed.find_text,
            |v0| Message::MText(MTextMsg::FindText(v0)),
        ))
        .push(input(
            label!("replace-with"),
            &ed.replace_text,
            |v0| Message::MText(MTextMsg::ReplaceText(v0)),
        ))
        .separator()
        .push(
            row![
                Space::new().width(Fill),
                action(label!("find-next"), Message::MText(MTextMsg::FindNext)),
                action(label!("replace"), Message::MText(MTextMsg::ReplaceNext)),
                action(label!("replace-all"), Message::MText(MTextMsg::ReplaceAll)),
            ]
            .spacing(6)
            .padding([0, 6])
            .align_y(iced::Alignment::Center)
            .height(ROW_H + 6.0)
            .into(),
        )
        .build()
}

/// Numerator, denominator and stacking form; Insert writes one `\S` stack
/// over the selection (or at the caret), or replaces the selected one.
fn fraction_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let draft = ed.fraction.clone().unwrap_or_else(|| ed.fraction_draft());
    let part = |name: String, part: FractionPart, value: String| -> Element<'static, Message> {
        row![
            text(name).size(ui_text::UI).width(Fill),
            text_input("", &value)
                .on_input(move |v| Message::MText(MTextMsg::FractionPart(part, v)))
                .on_submit(Message::MText(MTextMsg::FractionInsert))
                .size(ui_text::UI)
                .padding(2)
                .width(96),
        ]
        .spacing(6)
        .padding([0, 6])
        .align_y(iced::Alignment::Center)
        .height(ROW_H)
        .into()
    };
    let kind = |kind: StackingType, name: String| {
        row_button(
            check(draft.kind == kind),
            name,
            Message::MText(MTextMsg::FractionKind(kind)),
        )
    };
    let buttons = row![
        Space::new().width(Fill),
        button(text(label!("cancel")).size(ui_text::UI))
            .on_press(Message::MText(MTextMsg::FractionOpen))
            .padding([3, 10])
            .style(button::secondary),
        button(text(label!("insert")).size(ui_text::UI))
            .on_press(Message::MText(MTextMsg::FractionInsert))
            .padding([3, 10])
            .style(button::primary),
    ]
    .spacing(6)
    .padding([0, 6])
    .align_y(iced::Alignment::Center)
    .height(ROW_H + 6.0);
    Panel::new(title(EditorMenu::Fraction), 240.0)
        .push(part(
            label!("numerator"),
            FractionPart::Numerator,
            draft.numerator.clone(),
        ))
        .push(part(
            label!("denominator"),
            FractionPart::Denominator,
            draft.denominator.clone(),
        ))
        .separator()
        .push(kind(StackingType::Horizontal, label!("stack-horizontal")))
        .push(kind(StackingType::Diagonal, label!("stack-diagonal")))
        .push(kind(StackingType::Limit, label!("stack-tolerance")))
        .separator()
        .push(buttons.into())
        .build()
}

/// A row that cannot act here, with the reason as its hint.
fn inert(mark: impl Into<Mark>, name: String, reason: String) -> Element<'static, Message> {
    iced::widget::tooltip(
        button(
            row![
                mark_cell(mark.into()),
                text(name).size(ui_text::UI).width(Fill),
            ]
            .spacing(2)
            .align_y(iced::Alignment::Center)
            .height(Fill),
        )
        .padding([0, 6])
        .width(Fill)
        .height(ROW_H)
        .style(item_style),
        container(text(reason).size(ui_text::UI).width(240))
            .padding(6)
            .style(container::rounded_box),
        iced::widget::tooltip::Position::Right,
    )
    .gap(8)
    .into()
}

/// Use mask, its colour (the drawing background or its own) and the border
/// offset factor. The colour and the factor wait until the mask is on.
fn background_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    let panel = Panel::new(title(EditorMenu::Background), 240.0);
    if !ed.entity_options_supported() {
        return panel
            .push(inert("", label!("use-mask"), label!("options-unavailable")))
            .build();
    }
    let mask = ed.mask();
    let panel = panel.push(row_button(
        check(mask.on),
        label!("use-mask"),
        Message::MText(MTextMsg::MaskToggle),
    ));
    if !mask.on {
        return panel.build();
    }
    use crate::ui::color_select;
    panel
        .push(field(
            label!("border"),
            &mask.scale,
            EntryKind::Scalar,
            |v0| Message::MText(MTextMsg::MaskScale(v0)),
        ))
        .separator()
        .push(row_button(
            check(mask.window),
            label!("drawing-background"),
            Message::MText(MTextMsg::MaskColor(None)),
        ))
        .push(
            scrollable(color_select::color_list(
                color_select::ColorExtras::default(),
                |color| Message::MText(MTextMsg::MaskColor(Some(color))),
                Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::app::ColorPickTarget::MTextMask, mask.color)),
            ))
            .height(Length::Shrink.max(220.0))
            .into(),
        )
        .build()
}

/// Normal, vertical or by style set the MTEXT's own drawing direction.
fn position_panel(ed: &MTextEditorState) -> Element<'static, Message> {
    use document::entities::DrawingDirection as D;
    let panel = Panel::new(title(EditorMenu::Position), 240.0);
    let current = ed.direction_value();
    [
        (Mark::Text(""), label!("direction-style"), D::ByStyle),
        (Mark::Text("A"), label!("normal"), D::LeftToRight),
        (Mark::Svg(DOWN), label!("vertical"), D::TopToBottom),
    ]
    .into_iter()
    .fold(panel, |panel, (mark, name, value)| {
        panel.push(if ed.entity_options_supported() {
            item(
                if current == value { Mark::Check } else { mark },
                name,
                Message::MText(MTextMsg::Direction(value)),
            )
        } else {
            inert(mark, name, label!("options-unavailable"))
        })
    })
    .build()
}
