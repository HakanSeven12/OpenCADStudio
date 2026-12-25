//! Enhanced attribute editor — edit the attributes of one block reference
//! (INSERT). Opened by EATTEDIT, by double-clicking a block that carries
//! attributes, or from the Properties palette.
//!
//! The window is one session: every change shows in the drawing at once,
//! Apply keeps what is there, Cancel takes back what was not applied, and
//! the whole session is one undo step. Constant attributes are not listed.
//!
//! Three tabs:
//! * **Attribute**    — the tag / prompt / value list; the selected row's
//!                      value is edited below it (multi-line values in the
//!                      text editor, fields from the Field dialog).
//! * **Text Options** — the selected attribute's text formatting.
//! * **Properties**   — the selected attribute's layer, linetype, colour,
//!                      lineweight (plot style shown, not editable).
//!
//! This module is layout over a working copy ([`AttrRow`]); the session lives
//! in `app::attr_editor`.

use crate::ui::message::Message;
use crate::t;
use document::entities::{HorizontalAlignment, VerticalAlignment};
use document::types::{Color as AcadColor, LineWeight};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Background, Border, Element, Fill, Length, Theme};
use std::borrow::Cow;
use std::fmt;

use crate::ui::properties::{LwItem, lw_options};
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt, field_style};
use crate::ui::window::pdf_dialogs::{accent_text, card, card_style, chip, well_style};

const LABEL_W: f32 = 104.0;

/// Which tab of the editor is showing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrTab {
    Attribute,
    TextOptions,
    Properties,
}

/// Editable working copy of one attribute. Numeric fields are kept as strings
/// so the user can type freely; they are parsed when Apply is pressed. Angles
/// are shown and entered in degrees.
#[derive(Clone)]
pub struct AttrRow {
    pub tag: String,
    pub prompt: String,
    pub value: String,
    // Text options
    pub text_style: String,
    pub height: String,
    pub rotation: String,
    pub width_factor: String,
    pub oblique: String,
    pub h_align: HorizontalAlignment,
    pub v_align: VerticalAlignment,
    pub backwards: bool,
    pub upside_down: bool,
    // Properties (common entity)
    pub layer: String,
    pub color: AcadColor,
    pub linetype: String,
    pub line_weight: LineWeight,
    /// Constant attributes cannot be edited.
    pub is_constant: bool,
    /// Position of this attribute in the block reference's attribute list.
    pub index: usize,
    /// A multi-line attribute: its value is edited in the text editor and
    /// its text options are those of multi-line text.
    pub multiline: bool,
    /// Boundary width of a multi-line attribute (0 = no wrapping).
    pub boundary_width: String,
    /// Annotative attribute (shown; the block decides).
    pub annotative: bool,
    /// The fields the value is made of, with the text around them.
    pub field: Option<AttrFields>,
    /// The value was retyped or a field inserted: the stored field is
    /// replaced when the row is written.
    pub field_changed: bool,
}

impl PartialEq for AttrRow {
    /// Rows compare by what the user can change, so a pending edit is one
    /// that differs from what was last written.
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
            && self.text_style == other.text_style
            && self.height == other.height
            && self.rotation == other.rotation
            && self.width_factor == other.width_factor
            && self.oblique == other.oblique
            && self.h_align == other.h_align
            && self.v_align == other.v_align
            && self.backwards == other.backwards
            && self.upside_down == other.upside_down
            && self.layer == other.layer
            && self.color == other.color
            && self.linetype == other.linetype
            && self.line_weight == other.line_weight
            && self.boundary_width == other.boundary_width
            && self.field_changed == other.field_changed
            && self.annotative == other.annotative
    }
}

/// One field of an attribute value.
#[derive(Debug, Clone, PartialEq)]
pub struct AttrValueField {
    pub code: String,
    pub objects: Vec<document::Handle>,
    /// What it shows; `####` while it cannot be evaluated.
    pub value: String,
    /// Its name, shown beside `####` (#5025).
    pub name: String,
}

impl AttrValueField {
    /// What the editor shows for it: its value, or `#### (Name)` while it
    /// cannot be evaluated, so fields can be told apart.
    pub fn label(&self) -> String {
        if (self.value.is_empty() || self.value == "####") && !self.name.is_empty() {
            format!("#### ({})", self.name)
        } else {
            self.value.clone()
        }
    }
}

/// An attribute value of text and fields (#5024): `template` holds
/// `%<\_FldIdx n>%` where field `n` goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AttrFields {
    pub template: String,
    pub fields: Vec<AttrValueField>,
}

impl AttrFields {
    fn field_at(&self, operand: &str) -> Option<&AttrValueField> {
        let n = operand
            .strip_prefix("%<\\_FldIdx ")?
            .strip_suffix(">%")?
            .trim()
            .parse::<usize>()
            .ok()?;
        self.fields.get(n)
    }

    /// The fields in the order the value shows them; text that only looks
    /// like a placeholder stays text.
    fn placed(&self) -> Vec<(std::ops::Range<usize>, &AttrValueField)> {
        crate::ui::formula_input::operand_spans(&self.template)
            .into_iter()
            .filter_map(|span| Some((span.clone(), self.field_at(&self.template[span])?)))
            .collect()
    }

    /// The value with each field as `show` gives it.
    pub fn render(&self, show: impl Fn(&AttrValueField) -> String) -> String {
        let (mut out, mut at) = (String::new(), 0);
        for (span, field) in self.placed() {
            out.push_str(&self.template[at..span.start]);
            out.push_str(&show(field));
            at = span.end;
        }
        out.push_str(&self.template[at..]);
        out
    }

    /// The chip labels of the value box, one per `%<…>%` of the template.
    pub fn labels(&self) -> Vec<String> {
        crate::ui::formula_input::operand_spans(&self.template)
            .into_iter()
            .map(|span| {
                self.field_at(&self.template[span.clone()])
                    .map_or_else(|| self.template[span].to_string(), AttrValueField::label)
            })
            .collect()
    }

    /// Whether any field is left in the value.
    pub fn is_empty(&self) -> bool {
        self.placed().is_empty()
    }

    /// Put `field` in at byte `at` of the template (moved off a field and
    /// onto a character boundary); returns the byte after it.
    pub fn insert(&mut self, at: usize, field: AttrValueField) -> usize {
        let mut at = at.min(self.template.len());
        if let Some((span, _)) = self.placed().into_iter().find(|(span, _)| span.start < at && at < span.end) {
            at = span.end;
        }
        while !self.template.is_char_boundary(at) {
            at += 1;
        }
        let operand = format!("%<\\_FldIdx {}>%", self.fields.len());
        self.fields.push(field);
        self.template.insert_str(at, &operand);
        at + operand.len()
    }

    /// The template and fields to write, numbered in the order they show;
    /// a field taken out of the value is dropped.
    pub fn parts(&self) -> (String, Vec<&AttrValueField>) {
        let (mut template, mut at, mut fields) = (String::new(), 0, Vec::new());
        for (span, field) in self.placed() {
            template.push_str(&self.template[at..span.start]);
            template.push_str(&format!("%<\\_FldIdx {}>%", fields.len()));
            fields.push(field);
            at = span.end;
        }
        template.push_str(&self.template[at..]);
        (template, fields)
    }
}

/// The value as one line: the list and a multi-line row's value box show the
/// paragraph breaks as spaces.
pub fn one_line(value: &str) -> String {
    value.replace("\\P", " ").replace('\n', " ")
}

/// Combined justification options (horizontal × vertical), matching the
/// standard text-justification list. The stored labels are the English source
/// texts; `justify_label` / `justify_from_label` translate both directions.
pub const JUSTIFY: &[(&str, HorizontalAlignment, VerticalAlignment)] = &[
    (
        "Left",
        HorizontalAlignment::Left,
        VerticalAlignment::Baseline,
    ),
    (
        "Aligned",
        HorizontalAlignment::Aligned,
        VerticalAlignment::Baseline,
    ),
    ("Fit", HorizontalAlignment::Fit, VerticalAlignment::Baseline),
    (
        "Center",
        HorizontalAlignment::Center,
        VerticalAlignment::Baseline,
    ),
    (
        "Middle",
        HorizontalAlignment::Middle,
        VerticalAlignment::Baseline,
    ),
    (
        "Right",
        HorizontalAlignment::Right,
        VerticalAlignment::Baseline,
    ),
    (
        "Top Left",
        HorizontalAlignment::Left,
        VerticalAlignment::Top,
    ),
    (
        "Top Center",
        HorizontalAlignment::Center,
        VerticalAlignment::Top,
    ),
    (
        "Top Right",
        HorizontalAlignment::Right,
        VerticalAlignment::Top,
    ),
    (
        "Middle Left",
        HorizontalAlignment::Left,
        VerticalAlignment::Middle,
    ),
    (
        "Middle Center",
        HorizontalAlignment::Center,
        VerticalAlignment::Middle,
    ),
    (
        "Middle Right",
        HorizontalAlignment::Right,
        VerticalAlignment::Middle,
    ),
    (
        "Bottom Left",
        HorizontalAlignment::Left,
        VerticalAlignment::Bottom,
    ),
    (
        "Bottom Center",
        HorizontalAlignment::Center,
        VerticalAlignment::Bottom,
    ),
    (
        "Bottom Right",
        HorizontalAlignment::Right,
        VerticalAlignment::Bottom,
    ),
];

/// A multi-line attribute is placed by one of the nine corners and sides of
/// its text box: the last nine entries of [`JUSTIFY`].
pub fn justify_options(
    multiline: bool,
) -> &'static [(&'static str, HorizontalAlignment, VerticalAlignment)] {
    if multiline { &JUSTIFY[6..] } else { JUSTIFY }
}

/// The justification label for an (h, v) pair (defaults to "Left"). Kept in
/// English (like the colour names) — the labels are standard CAD terms and
/// their keys would collide with ribbon tool labels such as "Right".
pub fn justify_label(h: HorizontalAlignment, v: VerticalAlignment) -> Cow<'static, str> {
    JUSTIFY
        .iter()
        .find(|(_, jh, jv)| *jh == h && *jv == v)
        .map(|(l, _, _)| Cow::Borrowed(*l))
        .unwrap_or(Cow::Borrowed("Left"))
}

/// Resolve a justification label back to its (h, v) pair.
pub fn justify_from_label(label: &str) -> Option<(HorizontalAlignment, VerticalAlignment)> {
    JUSTIFY
        .iter()
        .find(|(l, _, _)| *l == label)
        .map(|(_, h, v)| (*h, *v))
}

const COLOR_OPTIONS: &[&str] = &[
    "ByLayer", "ByBlock", "Red", "Yellow", "Green", "Cyan", "Blue", "Magenta", "White",
];

/// Display label for a colour (falls back to `Color <n>` for non-standard ACI).
pub fn color_label(c: AcadColor) -> String {
    match c {
        AcadColor::ByLayer => "ByLayer".into(),
        AcadColor::None => "None".into(),
        AcadColor::ByBlock => "ByBlock".into(),
        AcadColor::Index(1) => "Red".into(),
        AcadColor::Index(2) => "Yellow".into(),
        AcadColor::Index(3) => "Green".into(),
        AcadColor::Index(4) => "Cyan".into(),
        AcadColor::Index(5) => "Blue".into(),
        AcadColor::Index(6) => "Magenta".into(),
        AcadColor::Index(7) => "White".into(),
        AcadColor::Index(n) => crate::tf!("Color {n}").into_owned(),
        AcadColor::Rgb { r, g, b } => format!("{r},{g},{b}"),
    }
}

/// Resolve a colour label back to an `AcadColor` (None if unknown).
pub fn color_from_label(label: &str) -> Option<AcadColor> {
    Some(match label {
        "ByLayer" => AcadColor::ByLayer,
        "ByBlock" => AcadColor::ByBlock,
        "Red" => AcadColor::Index(1),
        "Yellow" => AcadColor::Index(2),
        "Green" => AcadColor::Index(3),
        "Cyan" => AcadColor::Index(4),
        "Blue" => AcadColor::Index(5),
        "Magenta" => AcadColor::Index(6),
        "White" => AcadColor::Index(7),
        _ => return None,
    })
}

/// A Text Options field that is checked as the cursor leaves it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrField {
    Height,
    Rotation,
    Width,
    Oblique,
    Boundary,
}

/// The widget id of a field, so a refused value takes the cursor back.
pub fn field_id(field: AttrField) -> &'static str {
    match field {
        AttrField::Height => "attr-editor-height",
        AttrField::Rotation => "attr-editor-rotation",
        AttrField::Width => "attr-editor-width",
        AttrField::Oblique => "attr-editor-oblique",
        AttrField::Boundary => "attr-editor-boundary",
    }
}

/// The last entry of the colour list: the colour window.
pub const SELECT_COLOR: &str = "Select Color...";

/// The answer to "the attributes have been changed" before another block is
/// picked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttrAnswer {
    /// Write the changes, then pick.
    Save,
    /// Take the changes back, then pick.
    Discard,
    /// Stay on this block.
    Stay,
}

/// What the window shows.
pub struct AttrEditorView<'a> {
    pub block: &'a str,
    pub rows: &'a [AttrRow],
    pub selected: usize,
    pub tab: AttrTab,
    pub layers: Vec<String>,
    pub linetypes: Vec<String>,
    pub styles: Vec<String>,
    pub plot_style: String,
    /// There are changes Apply would write.
    pub pending: bool,
    pub error: Option<&'a str>,
    /// The "keep these changes?" question before Select block.
    pub asking: bool,
}

static PICK_BLOCK: &[u8] = include_bytes!("../../../../../assets/icons/ui/pick_point.svg");
static ICON_WARN: &[u8] = include_bytes!("../../../../../assets/icons/ui/warning_triangle.svg");
static ICON_ANNOTATIVE: &[u8] = include_bytes!("../../../../../assets/icons/ui/annotative.svg");

fn label<'a>(value: Cow<'static, str>, enabled: bool) -> Element<'a, Message> {
    let t = text(value).size(11).width(Length::Fixed(LABEL_W));
    if enabled {
        t.into()
    } else {
        t.style(muted_style).into()
    }
}

/// `label  field` on one row; a disabled field keeps its place but takes no
/// input and shows nothing, as for a multi-line attribute's width factor.
fn edit_field<'a>(
    name: Cow<'static, str>,
    field: AttrField,
    value: &'a str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let shown = if enabled { value } else { "" };
    let mut input = text_input("", shown)
        .id(iced::widget::Id::new(field_id(field)))
        .size(12)
        .padding([4, 8])
        .width(Fill)
        .style(field_style);
    if enabled {
        input = input.on_input(on_input).on_submit(Message::Attr(AttrMsg::EditorApply));
    }
    row![label(name, enabled), input]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

fn pick_field<'a>(
    name: Cow<'static, str>,
    options: Vec<String>,
    selected: Option<String>,
    enabled: bool,
    on_select: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let options = options
        .into_iter()
        .map(LocalizedChoice::new)
        .collect::<Vec<_>>();
    let selected = selected.map(LocalizedChoice::new);
    let mut pl = crate::ui::dropdown_list::pick_list(selected, options, |value| value.to_string())
        .text_size(12)
        .padding([4, 8])
        .width(Fill);
    if enabled {
        pl = pl.on_select(move |choice: LocalizedChoice| on_select(choice.raw));
    }
    row![label(name, enabled), pl]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LocalizedChoice {
    raw: String,
    label: String,
}

impl LocalizedChoice {
    fn new(raw: String) -> Self {
        let label = raw
            .strip_prefix("Color ")
            .map(|number| crate::tf!("Color {}", number).into_owned())
            .unwrap_or_else(|| crate::i18n::translate(&raw).into_owned());
        Self { raw, label }
    }
}

impl fmt::Display for LocalizedChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// The three tabs as one segmented control.
fn tabs<'a>(active: AttrTab) -> Element<'a, Message> {
    let tab = |name: Cow<'static, str>, this: AttrTab| -> Element<'a, Message> {
        button(text(name).size(11).width(Fill).align_x(iced::Center))
            .on_press(Message::Attr(AttrMsg::EditorTab(this)))
            .style(button_style(this == active))
            .padding([5, 6])
            .width(Fill)
            .into()
    };
    container(
        row![
            tab(t!("Attribute"), AttrTab::Attribute),
            tab(t!("Text Options"), AttrTab::TextOptions),
            tab(t!("Properties"), AttrTab::Properties),
        ]
        .spacing(2),
    )
    .padding(2)
    .width(Fill)
    .style(well_style)
    .into()
}

/// The block and the selected tag, with Select block on the right.
fn header<'a>(view: &AttrEditorView<'a>) -> Element<'a, Message> {
    let tag = view
        .rows
        .get(view.selected)
        .map(|r| r.tag.clone())
        .unwrap_or_default();
    let item = |name: Cow<'static, str>, value: String| {
        column![
            text(name.to_uppercase()).size(10).style(accent_text),
            text(value).size(13),
        ]
        .spacing(2)
    };
    let select = button(
        row![
            crate::ui::icons::themed_success(PICK_BLOCK, 14.0),
            text(t!("Select block")).size(11),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Attr(AttrMsg::EditorSelectBlock))
    .style(button_style(false))
    .padding([5, 10]);
    container(
        row![
            item(t!("Block"), view.block.to_string()).width(Fill),
            item(t!("Tag"), tag).width(Fill),
            select,
        ]
        .spacing(12)
        .align_y(iced::Center),
    )
    .padding([10, 12])
    .width(Fill)
    .style(card_style)
    .into()
}

/// The id of the attribute list, to scroll it to the row an arrow key
/// reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("attribute-editor-list")
}

/// Attribute tab: the list and the selected row's value. `list_height` is
/// Fill once the window has its frame, so the list follows a resize (#4518).
fn attribute_tab<'a>(view: &AttrEditorView<'a>, list_height: Length) -> Element<'a, Message> {
    let cell = |s: String, w: Length, muted: bool| {
        let t = text(s)
            .size(12)
            .wrapping(iced::advanced::text::Wrapping::None);
        container(if muted { t.style(muted_style) } else { t })
            .width(w)
            .clip(true)
    };
    let head = row![
        cell(t!("Tag").into_owned(), Length::FillPortion(3), true),
        cell(t!("Prompt").into_owned(), Length::FillPortion(4), true),
        cell(t!("Value").into_owned(), Length::FillPortion(5), true),
    ]
    .spacing(6)
    .padding([0, 6]);
    let mut list = column![].spacing(1);
    for (idx, r) in view.rows.iter().enumerate() {
        let is_sel = idx == view.selected;
        let line = row![
            cell(r.tag.clone(), Length::FillPortion(3), false),
            cell(r.prompt.clone(), Length::FillPortion(4), false),
            cell(
                one_line(&r.field.as_ref().map_or_else(
                    || r.value.clone(),
                    |fields| fields.render(AttrValueField::label),
                )),
                Length::FillPortion(5),
                false,
            ),
        ]
        .spacing(6);
        list = list.push(
            button(line)
                .on_press(Message::Attr(AttrMsg::EditorSelect(idx)))
                .padding([4, 6])
                .width(Fill)
                .style(move |theme: &Theme, status| {
                    let palette = theme.palette();
                    let pair = if is_sel {
                        palette.primary.strong
                    } else if matches!(status, button::Status::Hovered) {
                        palette.background.strong
                    } else {
                        palette.background.base
                    };
                    button::Style {
                        background: Some(Background::Color(pair.color)),
                        text_color: pair.text,
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
        );
    }
    let list = scrollable(list)
        .id(list_id())
        .on_scroll(|viewport| {
            Message::Attr(AttrMsg::EditorListScrolled(
                crate::ui::list_keys::ListView::from_viewport(viewport),
            ))
        })
        .height(list_height);
    let list = container(list)
        .padding(4)
        .width(Fill)
        .height(list_height)
        .style(well_style);

    let row = &view.rows[view.selected.min(view.rows.len() - 1)];
    let shown = if row.multiline {
        one_line(&row.value)
    } else {
        row.value.clone()
    };
    let sel = view.selected;
    // A value with fields edits as text and field chips; the caret says
    // where the next field goes (#5024).
    let value: Element<'a, Message> = match (&row.field, row.multiline) {
        (Some(fields), false) => crate::ui::formula_input::formula_input(
            &fields.template,
            fields.labels(),
            "",
            move |template| Message::Attr(AttrMsg::EditorTemplate { idx: sel, template }),
        )
        .on_caret(|at| Message::Attr(AttrMsg::EditorCaret(at)))
        .on_insert_field(|| Message::Attr(AttrMsg::EditorInsertField))
        .into(),
        _ => {
            let mut value = text_input("", &shown)
                .size(12)
                .padding([4, 8])
                .width(Fill)
                .style(field_style);
            if !row.multiline {
                value = value
                    .on_input(move |v| Message::Attr(AttrMsg::EditorInput { idx: sel, value: v }))
                    .on_submit(Message::Attr(AttrMsg::EditorApply));
            }
            value.into()
        }
    };
    let side = |face: Element<'a, Message>, tip: Cow<'static, str>, m: Option<Message>| {
        let b = button(container(face).center_x(Fill))
            .style(button_style(false))
            .padding([4, 0])
            .width(Length::Fixed(30.0))
            .on_press_maybe(m);
        iced::widget::tooltip(
            b,
            text(tip).size(11),
            iced::widget::tooltip::Position::Bottom,
        )
    };
    let value_row = row![
        label(t!("Value"), true),
        value,
        side(
            text("…").size(12).into(),
            t!("Edit the multi-line value"),
            row.multiline.then_some(Message::Attr(AttrMsg::EditorEditValue)),
        ),
        side(
            text("fx").size(12).into(),
            t!("Insert field"),
            Some(Message::Attr(AttrMsg::EditorInsertField)),
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![head, list, value_row]
        .spacing(8)
        .height(if list_height == Fill { Fill } else { Length::Shrink })
        .into()
}

fn chip_maybe<'a>(name: String, on: bool, enabled: bool, m: Message) -> Element<'a, Message> {
    if enabled {
        chip(name, on, m)
    } else {
        button(text(name).size(11).style(muted_style))
            .style(button_style(false))
            .padding([4, 10])
            .into()
    }
}

/// Text Options tab: the selected attribute's text formatting. A
/// multi-line attribute has the nine box justifications and a boundary
/// width instead of the single-line flags.
fn text_options_tab<'a>(view: &AttrEditorView<'a>) -> Element<'a, Message> {
    let r = &view.rows[view.selected.min(view.rows.len() - 1)];
    let single = !r.multiline;
    let style_sel = (!r.text_style.is_empty()).then(|| r.text_style.clone());
    let justify: Vec<String> = justify_options(r.multiline)
        .iter()
        .map(|(l, _, _)| (*l).to_string())
        .collect();
    let justify_sel = Some(justify_label(r.h_align, r.v_align).to_string());
    let annotative = row![
        label(Cow::Borrowed(""), true),
        chip(
            t!("Annotative").into_owned(),
            r.annotative,
            Message::Attr(AttrMsg::EditorAnnotative(!r.annotative)),
        ),
        crate::ui::icons::themed(ICON_ANNOTATIVE, 14.0),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let flags = row![
        label(Cow::Borrowed(""), single),
        chip_maybe(
            t!("Backwards").into_owned(),
            single && r.backwards,
            single,
            Message::Attr(AttrMsg::EditorBackwards(!r.backwards)),
        ),
        chip_maybe(
            t!("Upside down").into_owned(),
            single && r.upside_down,
            single,
            Message::Attr(AttrMsg::EditorUpsideDown(!r.upside_down)),
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let left = column![
        pick_field(
            t!("Justification"),
            justify,
            justify_sel,
            true,
            |v0| Message::Attr(AttrMsg::EditorJustify(v0))
        ),
        edit_field(
            t!("Height"),
            AttrField::Height,
            &r.height,
            true,
            |v0| Message::Attr(AttrMsg::EditorHeight(v0))
        ),
        edit_field(
            t!("Rotation"),
            AttrField::Rotation,
            &r.rotation,
            true,
            |v0| Message::Attr(AttrMsg::EditorRotation(v0))
        ),
        annotative,
    ]
    .spacing(8)
    .width(Fill);
    let right = column![
        flags,
        edit_field(
            t!("Width Factor"),
            AttrField::Width,
            &r.width_factor,
            single,
            |v0| Message::Attr(AttrMsg::EditorWidth(v0))
        ),
        edit_field(
            t!("Oblique Angle"),
            AttrField::Oblique,
            &r.oblique,
            single,
            |v0| Message::Attr(AttrMsg::EditorOblique(v0))
        ),
        edit_field(
            t!("Boundary width"),
            AttrField::Boundary,
            &r.boundary_width,
            r.multiline,
            |v0| Message::Attr(AttrMsg::EditorBoundary(v0))
        ),
    ]
    .spacing(8)
    .width(Fill);
    column![
        pick_field(
            t!("Text Style"),
            view.styles.clone(),
            style_sel,
            true,
            |v0| Message::Attr(AttrMsg::EditorTextStyle(v0))
        ),
        row![left, right].spacing(14),
    ]
    .spacing(8)
    .into()
}

/// Properties tab: layer, linetype, colour, lineweight and the plot style.
fn properties_tab<'a>(view: &AttrEditorView<'a>) -> Element<'a, Message> {
    let r = &view.rows[view.selected.min(view.rows.len() - 1)];
    let lt_sel = Some(if r.linetype.is_empty() {
        "ByLayer".to_string()
    } else {
        r.linetype.clone()
    });
    let mut colors: Vec<String> = COLOR_OPTIONS.iter().map(|s| s.to_string()).collect();
    let current = color_label(r.color);
    if !colors.iter().any(|o| o == &current) {
        colors.insert(0, current.clone());
    }
    colors.push(SELECT_COLOR.to_string());
    let lw = crate::ui::dropdown_list::pick_list(
        Some(LwItem(r.line_weight)),
        lw_options()
            .into_iter()
            .filter(|it| it.0 != LineWeight::Default)
            .collect::<Vec<_>>(),
        |value| value.to_string(),
    )
    .on_select(|it: LwItem| Message::Attr(AttrMsg::EditorLineweight(it.0)))
    .text_size(12)
    .padding([4, 8])
    .width(Fill);
    column![
        pick_field(
            t!("Layer"),
            view.layers.clone(),
            Some(r.layer.clone()),
            true,
            |v0| Message::Attr(AttrMsg::EditorLayer(v0))
        ),
        pick_field(
            t!("Linetype"),
            view.linetypes.clone(),
            lt_sel,
            true,
            |v0| Message::Attr(AttrMsg::EditorLinetype(v0))
        ),
        row![
            pick_field(
                t!("Color"),
                colors,
                Some(current),
                true,
                |v0| Message::Attr(AttrMsg::EditorColor(v0))
            ),
            row![label(t!("Lineweight"), true), lw]
                .spacing(6)
                .align_y(iced::Center),
        ]
        .spacing(14),
        pick_field(
            t!("Plot style"),
            vec![view.plot_style.clone()],
            Some(view.plot_style.clone()),
            false,
            |_| Message::Attr(AttrMsg::EditorApply),
        ),
    ]
    .spacing(8)
    .into()
}

/// The validation message band, as in the attribute definition dialog.
fn error_band<'a>(error: &str) -> Element<'a, Message> {
    container(
        row![
            crate::ui::icons::semantic(ICON_WARN, 14.0),
            text(error.to_string()).size(11),
            Space::new().width(Fill),
            button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0))
                .on_press(Message::Attr(AttrMsg::EditorDismissError))
                .style(button_style(false))
                .padding([1, 6]),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding([6, 10])
    .width(Fill)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(
            theme.palette().danger.base.color.scale_alpha(0.18),
        )),
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// The question before another block is picked while changes are pending.
fn question_card<'a>() -> Element<'a, Message> {
    let answer = |name: Cow<'static, str>, a: AttrAnswer, primary: bool| {
        let answer = Message::Attr(AttrMsg::EditorAnswer(a));
        // The dialog's own OK stays below the question.
        let answer = if primary {
            crate::ui::style::form::on_enter_first(answer)
        } else if matches!(a, AttrAnswer::Stay) {
            // Escape stays on this block: the question closes, the dialog stays.
            crate::ui::style::form::on_escape_first(answer)
        } else {
            answer
        };
        dialog_button(name, answer, primary)
    };
    container(
        column![
            row![
                crate::ui::icons::semantic(ICON_WARN, 14.0),
                text(t!(
                    "The attributes of this block have changed. Keep the changes before picking another block?"
                ))
                .size(11),
            ]
            .spacing(8)
            .align_y(iced::Center),
            row![
                Space::new().width(Fill),
                answer(t!("Keep changes"), AttrAnswer::Save, true),
                answer(t!("Discard changes"), AttrAnswer::Discard, false),
                answer(t!("Stay"), AttrAnswer::Stay, false),
            ]
            .spacing(6),
        ]
        .spacing(8),
    )
    .padding([8, 10])
    .width(Fill)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(
            theme.palette().primary.base.color.scale_alpha(0.14),
        )),
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

/// Build the window.
pub fn view_window<'a>(
    view: AttrEditorView<'a>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if view.rows.is_empty() {
        text(t!("This block has no attributes."))
            .size(12)
            .style(muted_style)
            .into()
    } else {
        match view.tab {
            AttrTab::Attribute => attribute_tab(
                &view,
                if sizing.height == Fill { Fill } else { Length::Fixed(132.0) },
            ),
            AttrTab::TextOptions => text_options_tab(&view),
            AttrTab::Properties => properties_tab(&view),
        }
    };
    let section = match view.tab {
        AttrTab::Attribute => t!("Attribute"),
        AttrTab::TextOptions => t!("Text Options"),
        AttrTab::Properties => t!("Properties"),
    };
    // While the question is open it takes the tab's place, so the window
    // keeps its size.
    let main: Element<'a, Message> = if view.asking {
        question_card()
    } else {
        container(card(section.into_owned(), body))
            .height(sizing.height)
            .into()
    };
    let mut content = column![header(&view), tabs(view.tab), main].spacing(10);
    if let Some(error) = view.error {
        content = content.push(error_band(error));
    }
    let footer = row![
        button(text("?").size(12))
            .on_press(Message::Attr(AttrMsg::EditorHelp))
            .style(button_style(false))
            .padding([5, 11]),
        Space::new().width(Fill),
        dialog_button_styled_opt(
            t!("Apply"),
            view.pending.then_some(Message::Attr(AttrMsg::EditorApply)),
            iced::widget::button::secondary,
        ),
        dialog_button(t!("Cancel"), Message::Attr(AttrMsg::EditorCancel), false),
        dialog_button(t!("OK"), Message::Attr(AttrMsg::EditorOk), true),
    ]
    .spacing(6)
    .align_y(iced::Center);
    content
        .push(footer)
        .padding([10, 12])
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

/// The enhanced attribute editor: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AttrMsg {
    // ── Attribute editor dialog ───────────────────────────────────────────
    /// Open the attribute editor for an INSERT (double-click / ATTEDIT).
    EditorOpen(document::Handle),
    /// Switch the editor's active tab.
    EditorTab(AttrTab),
    /// Select the row the Text Options / Properties tabs act on.
    EditorSelect(usize),
    EditorListScrolled(crate::ui::list_keys::ListView),
    /// Live edit of the attribute value at row `idx` (Attribute tab).
    EditorInput {
        idx: usize,
        value: String,
    },
    /// Live edit of a value with fields: its template.
    EditorTemplate {
        idx: usize,
        template: String,
    },
    /// Where the caret is in the selected value's template.
    EditorCaret(usize),
    // Text Options — all act on the selected row:
    EditorTextStyle(String),
    EditorJustify(String),
    EditorHeight(String),
    EditorRotation(String),
    EditorWidth(String),
    EditorOblique(String),
    EditorBackwards(bool),
    EditorUpsideDown(bool),
    // Properties — all act on the selected row:
    EditorLayer(String),
    EditorLinetype(String),
    EditorColor(String),
    EditorLineweight(document::types::LineWeight),
    /// Keep every attribute edit (Apply); the window stays open.
    EditorApply,
    /// Apply and close.
    EditorOk,
    /// Take back what was not applied and close.
    EditorCancel,
    EditorHelp,
    /// Pick another block (asks first when there are changes).
    EditorSelectBlock,
    EditorAnswer(AttrAnswer),
    EditorDismissError,
    /// Edit a multi-line value in the text editor.
    EditorEditValue,
    /// Set the value from the Field dialog.
    EditorInsertField,
    EditorBoundary(String),
    EditorAnnotative(bool),
    /// A colour chosen in the colour window.
    EditorColorValue(document::types::Color),
}

impl AttrMsg {
    /// Typing in one of the window's text fields. A caret move is not
    /// typing: the value field also reports one when another row shows in it.
    pub fn is_typing(&self) -> bool {
        matches!(
            self,
            AttrMsg::EditorInput { .. }
                | AttrMsg::EditorTemplate { .. }
                | AttrMsg::EditorHeight(_)
                | AttrMsg::EditorRotation(_)
                | AttrMsg::EditorWidth(_)
                | AttrMsg::EditorOblique(_)
                | AttrMsg::EditorBoundary(_)
        )
    }
}
