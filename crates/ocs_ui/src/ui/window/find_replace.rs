//! Find and Replace — searches the drawing's texts (FIND and the ribbon's
//! Find text box). Laid out like Options and Customize: where to look and the
//! options in the column on the left, the texts and the results beside it,
//! each always in its place. The end of a search, and the questions a
//! replacement asks about locked layers, blocks and external references, show
//! as a card above the footer, in room the results give up, and hold the other
//! buttons until they are answered.

use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use crate::ui::style::form::{on_enter, on_enter_maybe};
use crate::ui::style::panel_look as t;
use crate::ui::virtual_rows::visible_range;
use iced::widget::{
    Space, button, checkbox, column, container, keyed_column, radio, responsive, row, scrollable, text,
};
use iced::{Color, Element, Fill, Length, Padding, Theme};

/// The window as it opens.
const WINDOW: iced::Size = iced::Size::new(840.0, 620.0);
/// The column on the left: where to look and the options.
const SIDE: f32 = 252.0;
/// How the columns of the results share its width.
const LOCATION: u16 = 2;
const KIND: u16 = 3;
const FOUND: u16 = 6;
/// Room for the arrow of the history inside a text field.
const ARROW: f32 = 32.0;
/// The height of a line of the results, with the gap under it.
const ROW: f32 = 28.0;

pub const FIND_INPUT_ID: &str = "find-replace-search";

/// The id of the result list, to scroll it to the row an arrow key reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("find-replace-results")
}

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FindScope {
    #[default]
    Drawing,
    Space,
    Selection,
}

/// What a search compares and which texts it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_words: bool,
    pub wildcards: bool,
    pub xrefs: bool,
    pub blocks: bool,
    pub ignore_hidden: bool,
    pub diacritics: bool,
    pub half_full: bool,
    pub attributes: bool,
    pub dimensions: bool,
    pub texts: bool,
    pub tables: bool,
    pub link_texts: bool,
    pub links: bool,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self {
            match_case: false,
            whole_words: false,
            wildcards: true,
            xrefs: true,
            blocks: true,
            ignore_hidden: true,
            diacritics: true,
            half_full: false,
            attributes: true,
            dimensions: true,
            texts: true,
            tables: true,
            link_texts: true,
            links: true,
        }
    }
}

impl FindOptions {
    pub fn matching(&self) -> crate::text_match::MatchOptions {
        crate::text_match::MatchOptions {
            match_case: self.match_case,
            // Whole words cannot be combined with wildcards.
            whole_words: self.whole_words && !self.wildcards,
            wildcards: self.wildcards,
            diacritics: self.diacritics,
            half_full: self.half_full,
        }
    }
}

/// One switch of the options cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindOpt {
    MatchCase,
    WholeWords,
    Wildcards,
    Xrefs,
    Blocks,
    IgnoreHidden,
    Diacritics,
    HalfFull,
    Attributes,
    Dimensions,
    Texts,
    Tables,
    LinkTexts,
    Links,
}

impl FindOpt {
    pub const ALL: [FindOpt; 14] = [
        FindOpt::MatchCase,
        FindOpt::WholeWords,
        FindOpt::Wildcards,
        FindOpt::Xrefs,
        FindOpt::Blocks,
        FindOpt::IgnoreHidden,
        FindOpt::Diacritics,
        FindOpt::HalfFull,
        FindOpt::Attributes,
        FindOpt::Dimensions,
        FindOpt::Texts,
        FindOpt::Tables,
        FindOpt::LinkTexts,
        FindOpt::Links,
    ];

    pub fn slot(self, o: &mut FindOptions) -> &mut bool {
        match self {
            FindOpt::MatchCase => &mut o.match_case,
            FindOpt::WholeWords => &mut o.whole_words,
            FindOpt::Wildcards => &mut o.wildcards,
            FindOpt::Xrefs => &mut o.xrefs,
            FindOpt::Blocks => &mut o.blocks,
            FindOpt::IgnoreHidden => &mut o.ignore_hidden,
            FindOpt::Diacritics => &mut o.diacritics,
            FindOpt::HalfFull => &mut o.half_full,
            FindOpt::Attributes => &mut o.attributes,
            FindOpt::Dimensions => &mut o.dimensions,
            FindOpt::Texts => &mut o.texts,
            FindOpt::Tables => &mut o.tables,
            FindOpt::LinkTexts => &mut o.link_texts,
            FindOpt::Links => &mut o.links,
        }
    }

    /// The automation name.
    pub fn key(self) -> &'static str {
        match self {
            FindOpt::MatchCase => "match_case",
            FindOpt::WholeWords => "whole_words",
            FindOpt::Wildcards => "wildcards",
            FindOpt::Xrefs => "xrefs",
            FindOpt::Blocks => "blocks",
            FindOpt::IgnoreHidden => "ignore_hidden",
            FindOpt::Diacritics => "diacritics",
            FindOpt::HalfFull => "half_full",
            FindOpt::Attributes => "attributes",
            FindOpt::Dimensions => "dimensions",
            FindOpt::Texts => "texts",
            FindOpt::Tables => "tables",
            FindOpt::LinkTexts => "link_texts",
            FindOpt::Links => "links",
        }
    }

    fn label(self) -> String {
        match self {
            FindOpt::MatchCase => crate::tr!("find", "match-case"),
            FindOpt::WholeWords => crate::tr!("find", "whole-words"),
            FindOpt::Wildcards => crate::tr!("find", "wildcards"),
            FindOpt::Xrefs => crate::tr!("find", "xrefs"),
            FindOpt::Blocks => crate::tr!("find", "blocks"),
            FindOpt::IgnoreHidden => crate::tr!("find", "ignore-hidden"),
            FindOpt::Diacritics => crate::tr!("find", "diacritics"),
            FindOpt::HalfFull => crate::tr!("find", "half-full"),
            FindOpt::Attributes => crate::tr!("find", "attributes"),
            FindOpt::Dimensions => crate::tr!("find", "dimensions"),
            FindOpt::Texts => crate::tr!("find", "texts-type"),
            FindOpt::Tables => crate::tr!("find", "tables"),
            FindOpt::LinkTexts => crate::tr!("find", "link-texts"),
            FindOpt::Links => crate::tr!("find", "links"),
        }
    }
}

/// The kind of text a match is, as the result list names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindKind {
    Text,
    MText,
    Dimension,
    MLeader,
    Table,
    Attribute,
    Block,
    Xref,
    LinkText,
    Link,
}

impl FindKind {
    pub fn label(self) -> String {
        match self {
            FindKind::Text => crate::tr!("find", "kind-text"),
            FindKind::MText => crate::tr!("find", "kind-mtext"),
            FindKind::Dimension => crate::tr!("find", "kind-dimension"),
            FindKind::MLeader => crate::tr!("find", "kind-mleader"),
            FindKind::Table => crate::tr!("find", "kind-table"),
            FindKind::Attribute => crate::tr!("find", "kind-attribute"),
            FindKind::Block => crate::tr!("find", "kind-block"),
            FindKind::Xref => crate::tr!("find", "kind-xref"),
            FindKind::LinkText => crate::tr!("find", "kind-link-text"),
            FindKind::Link => crate::tr!("find", "kind-link"),
        }
    }
}

/// The card shown at the end of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindNotice {
    Finished {
        found: usize,
        changed: usize,
    },
    /// The listed objects are in more than one space.
    CannotSelect,
}

/// What a replacement asks before it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindPrompt {
    Locked,
    Block(String),
    Xref(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockChoice {
    Keep,
    Unlock,
    Skip,
}

/// A replacement in progress: the matches still to go, and the answers
/// given so far.
#[derive(Debug, Clone)]
pub struct ReplaceRun {
    pub matches: Vec<FindResult>,
    pub next: usize,
    /// Replace one match (then show the next) rather than all.
    pub single: bool,
    pub prompt: Option<FindPrompt>,
    pub locked: Option<LockChoice>,
    pub all_blocks: bool,
    pub blocks: Vec<(String, bool)>,
    pub all_xrefs: bool,
    pub xrefs: Vec<(String, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindAnswer {
    KeepLocked,
    Unlock,
    SkipLocked,
    AllBlocks,
    ThisBlock,
    SkipBlock,
    ThisXref,
    AllXrefs,
    SkipXref,
    Cancel,
}

#[derive(Debug, Clone)]
pub enum FindMsg {
    Search(String),
    Replacement(String),
    Scope(FindScope),
    SelectObjects,
    /// Find lists the matches and reports at once instead of stepping from one
    /// to the next (automation).
    ListResults(bool),
    Option(FindOpt, bool),
    Find,
    Replace,
    ReplaceAll,
    Done,
    Help,
    /// A click on a list row; `Some((ctrl, shift))` stands for held keys
    /// (automation), `None` reads the keyboard.
    Row(usize, Option<(bool, bool)>),
    /// The result list scrolled.
    ListScrolled(ListView),
    ZoomToResult,
    SelectHighlighted,
    SelectAll,
    Dismiss,
    Answer(FindAnswer),
    /// Open the shared Find and Replace dialog (Ctrl/Cmd+F).
    Open,
}

fn msg(m: FindMsg) -> Message {
    Message::Find(m)
}

/// Where to look. Selected objects asks for them in the drawing when there are
/// none yet, or when it is on already, and shows how many there are.
fn scope_choice<'a>(state: &FindReplaceState, scope: FindScope) -> Element<'a, Message> {
    let label = match scope {
        FindScope::Drawing => crate::tr!("find", "scope-drawing"),
        FindScope::Space => crate::tr!("find", "scope-space"),
        FindScope::Selection if !state.selection.is_empty() => format!(
            "{} ({})",
            crate::tr!("find", "scope-selection"),
            state.selection.len()
        ),
        FindScope::Selection => crate::tr!("find", "scope-selection"),
    };
    let pick = state.scope == FindScope::Selection || state.selection.is_empty();
    radio(label, scope, Some(state.scope), move |scope| {
        msg(match scope {
            FindScope::Selection if pick => FindMsg::SelectObjects,
            _ => FindMsg::Scope(scope),
        })
    })
    .size(15)
    .spacing(8)
    .text_size(13)
    .width(Fill)
    .style(t::radio_style)
    .into()
}

/// One option as a check box. Whole words is off while wildcards are on.
fn option_check<'a>(state: &FindReplaceState, opt: FindOpt) -> Element<'a, Message> {
    let mut options = state.options;
    let on = *opt.slot(&mut options);
    let enabled = !(opt == FindOpt::WholeWords && state.options.wildcards);
    checkbox(on && enabled)
        .label(opt.label())
        .on_toggle_maybe(enabled.then_some(move |on| msg(FindMsg::Option(opt, on))))
        .size(15)
        .spacing(8)
        .text_size(13)
        .width(Fill)
        .style(t::checkbox_style)
        .into()
}

/// The column on the left.
fn side_column<'a>(state: &FindReplaceState) -> Element<'a, Message> {
    let section = |name: String, rows: Vec<Element<'a, Message>>| {
        column![
            text(name.to_uppercase()).size(11).color(t::FAINT()),
            iced::widget::Column::with_children(rows).spacing(8),
        ]
        .spacing(10)
    };
    let checks = |opts: &[FindOpt]| opts.iter().map(|opt| option_check(state, *opt)).collect();
    let sections = column![
        section(
            crate::tr!("find", "where"),
            [FindScope::Drawing, FindScope::Space, FindScope::Selection]
                .map(|scope| scope_choice(state, scope))
                .into(),
        ),
        section(crate::tr!("find", "search-options"), checks(&FindOpt::ALL[..8])),
        section(crate::tr!("find", "text-types"), checks(&FindOpt::ALL[8..])),
    ]
    .spacing(20)
    .padding(Padding {
        right: 12.0,
        ..Default::default()
    });
    container(
        scrollable(sections)
            .direction(scrollable::Direction::Vertical(t::thin_bar()))
            .style(t::scroll_style)
            .width(Fill)
            .height(Fill),
    )
    .width(Length::Fixed(SIDE))
    .height(Fill)
    .padding(Padding {
        top: 22.0,
        right: 6.0,
        bottom: 12.0,
        left: 20.0,
    })
    .style(t::sidebar)
    .into()
}

/// A named text field; once it has a history, an arrow at its right end opens
/// it, as wide as the field.
fn history_input<'a>(
    name: String,
    value: &'a str,
    history: &'a [String],
    on: fn(String) -> FindMsg,
    id: Option<&'static str>,
    submit: Option<FindMsg>,
) -> Element<'a, Message> {
    let mut input = t::input("", value, move |v| msg(on(v)))
        .padding(Padding {
            right: if history.is_empty() { 10.0 } else { ARROW },
            ..Padding::from([7, 10])
        })
        .width(Fill);
    if let Some(id) = id {
        input = input.id(iced::widget::Id::new(id));
    }
    if let Some(submit) = submit {
        input = input.on_submit(msg(submit));
    }
    if history.is_empty() {
        return t::field(name, None, input);
    }
    let picker =
        crate::ui::dropdown_list::pick_list(None::<String>, history.to_vec(), |s: &String| {
            s.clone()
        })
        .on_select(move |v| msg(on(v)))
        .text_size(13)
        .padding([7, 10])
        .width(Fill)
        .arrow_only(ARROW)
        .style(|theme, status| iced::widget::pick_list::Style {
            background: Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            ..t::choice_style(theme, status)
        })
        .menu_style(t::choice_menu);
    t::field(name, None, iced::widget::stack![input, picker])
}

/// A result's text with every match shaded.
fn marked_text<'a>(value: &str, state: &FindReplaceState) -> Element<'a, Message> {
    let ranges =
        crate::text_match::str_ranges(value, &state.search, &state.options.matching());
    let mut spans: Vec<iced::widget::text::Span<'a, Message>> = Vec::new();
    let mut at = 0;
    for (start, end) in ranges {
        if start > at {
            spans.push(iced::widget::span(value[at..start].to_string()));
        }
        let span = iced::widget::span(value[start..end].to_string());
        spans.push(span.background(Color {
            a: 0.35,
            ..t::ACCENT()
        }));
        at = end;
    }
    if at < value.len() {
        spans.push(iced::widget::span(value[at..].to_string()));
    }
    iced::widget::rich_text(spans)
        .size(13)
        .wrapping(text::Wrapping::None)
        .into()
}

/// The padding of a line of the results: the line runs the whole width of the
/// table, its text stops before the scroll bar.
fn beside_bar(vertical: f32) -> Padding {
    Padding {
        top: vertical,
        right: 22.0,
        bottom: vertical,
        left: 10.0,
    }
}

/// A line of the results, or their header.
fn line<'a>(
    location: Element<'a, Message>,
    kind: Element<'a, Message>,
    found: Element<'a, Message>,
) -> iced::widget::Row<'a, Message> {
    row![
        container(location).width(Length::FillPortion(LOCATION)).clip(true),
        container(kind).width(Length::FillPortion(KIND)).clip(true),
        container(found).width(Length::FillPortion(FOUND)).clip(true),
    ]
    .spacing(10)
}

/// The list of the results. A search can find tens of thousands of texts, so
/// only the lines in view are built.
fn list<'a>(state: &'a FindReplaceState, busy: bool, height: f32) -> Element<'a, Message> {
    let one_line = |s: String| text(s).size(13).wrapping(text::Wrapping::None);
    let count = state.results.len();
    let offset = state.list_keys.view.map_or(0.0, |view| view.offset);
    let shown = visible_range(count, offset, height, ROW);
    let lines = keyed_column(shown.clone().map(|index| {
        let result = &state.results[index];
        let selected = state.highlighted.contains(&result.key);
        let b = button(
            line(
                one_line(result.location.clone()).into(),
                one_line(result.kind.label()).into(),
                marked_text(&result.text, state),
            )
            .align_y(iced::Center)
            .height(Fill),
        )
        .style(move |_, status| t::row_style(selected, status))
        .padding(beside_bar(0.0))
        .width(Fill)
        .height(ROW - 1.0)
        .on_press_maybe((!busy).then(|| msg(FindMsg::Row(index, None))));
        (index, container(b).height(ROW).into())
    }));
    // The spacers keep the scroll bar in proportion to the whole list.
    scrollable(
        column![
            Space::new().height(shown.start as f32 * ROW),
            lines,
            Space::new().height((count - shown.end) as f32 * ROW),
        ]
        .width(Fill),
    )
    .id(list_id())
    .on_scroll(|viewport| msg(FindMsg::ListScrolled(ListView::from_viewport(viewport))))
    .direction(scrollable::Direction::Vertical(t::thin_bar()))
    .style(t::scroll_style)
    .width(Fill)
    .height(Fill)
    .into()
}

fn results<'a>(state: &'a FindReplaceState, busy: bool) -> Element<'a, Message> {
    let header = line(
        t::label(crate::tr!("find", "col-location")),
        t::label(crate::tr!("find", "col-type")),
        t::label(crate::tr!("find", "col-text")),
    );
    let has_row = !state.highlighted.is_empty() && !busy;
    let has_any = !state.results.is_empty() && !busy;
    let tool = |icon: &'static [u8], label: String, on: bool, m: FindMsg| {
        t::icon_button(icon, label, on.then(|| msg(m)))
    };
    let title = row![
        t::label(crate::tr!("find", "results")),
        t::pill(state.results.len().to_string(), t::MUTED()),
        Space::new().width(Fill),
        tool(
            ICON_ZOOM,
            crate::tr!("find", "zoom-result"),
            has_row && state.highlighted.len() == 1,
            FindMsg::ZoomToResult,
        ),
        tool(
            ICON_SELECT,
            crate::tr!("find", "select-highlighted"),
            has_row,
            FindMsg::SelectHighlighted,
        ),
        tool(
            ICON_SELECT_ALL,
            crate::tr!("find", "select-all"),
            has_any,
            FindMsg::SelectAll
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![
        title,
        t::well(
            column![
                container(header).padding(beside_bar(4.0)),
                container(Space::new().height(1))
                    .width(Fill)
                    .style(|_: &Theme| t::fill(t::DIVIDER())),
                responsive(move |size| list(state, busy, size.height)),
            ]
            .spacing(3),
        ),
    ]
    .spacing(6)
    .height(Fill)
    .into()
}

static ICON_ZOOM: &[u8] = include_bytes!("../../../../../assets/icons/zoom_window.svg");
static ICON_SELECT: &[u8] = include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static ICON_SELECT_ALL: &[u8] = include_bytes!("../../../../../assets/icons/blocks/quick_select.svg");

/// The card over the footer, edged in `color`.
fn band<'a>(content: impl Into<Element<'a, Message>>, color: Color) -> Element<'a, Message> {
    container(content)
        .padding([12, 14])
        .width(Fill)
        .style(move |_: &Theme| container::Style {
            border: t::border(Color { a: 0.5, ..color }, 8.0),
            ..t::fill(Color { a: 0.1, ..color })
        })
        .into()
}

static ICON_WARN: &[u8] = include_bytes!("../../../../../assets/icons/ui/warning_triangle.svg");

/// The end of a search, or a question a replacement asks.
fn message_card<'a>(state: &'a FindReplaceState) -> Option<Element<'a, Message>> {
    let answer = |label: String, a: FindAnswer, primary: bool| -> Element<'a, Message> {
        let answer = msg(FindMsg::Answer(a));
        if primary {
            t::primary_button(label, Some(on_enter(answer)))
        } else {
            t::secondary_button(label, Some(answer))
        }
    };
    if let Some(prompt) = state.run.as_ref().and_then(|run| run.prompt.clone()) {
        let (lines, buttons): (Vec<String>, Vec<Element<'a, Message>>) = match prompt {
            FindPrompt::Locked => (
                vec![
                    crate::tr!("find", "locked-found"),
                    crate::tr!("find", "locked-question"),
                ],
                vec![
                    answer(
                        crate::tr!("find", "locked-keep"),
                        FindAnswer::KeepLocked,
                        true,
                    ),
                    answer(
                        crate::tr!("find", "locked-unlock"),
                        FindAnswer::Unlock,
                        false,
                    ),
                    answer(
                        crate::tr!("find", "locked-skip"),
                        FindAnswer::SkipLocked,
                        false,
                    ),
                ],
            ),
            FindPrompt::Block(name) => (
                vec![
                    crate::i18n::plain(crate::tr!("find", "block-found", name = name)),
                    crate::tr!("find", "block-question"),
                ],
                vec![
                    answer(crate::tr!("find", "block-all"), FindAnswer::AllBlocks, true),
                    answer(
                        crate::tr!("find", "block-this"),
                        FindAnswer::ThisBlock,
                        false,
                    ),
                    answer(
                        crate::tr!("find", "block-skip"),
                        FindAnswer::SkipBlock,
                        false,
                    ),
                ],
            ),
            FindPrompt::Xref(path) => (
                vec![
                    crate::i18n::plain(crate::tr!("find", "xref-found", path = path)),
                    crate::tr!("find", "xref-question"),
                ],
                vec![
                    answer(crate::tr!("find", "xref-this"), FindAnswer::ThisXref, true),
                    answer(crate::tr!("find", "xref-all"), FindAnswer::AllXrefs, false),
                    answer(crate::tr!("find", "xref-skip"), FindAnswer::SkipXref, false),
                ],
            ),
        };
        let mut texts = column![].spacing(4);
        for line in lines {
            texts = texts.push(text(line).size(13));
        }
        let mut choices = row![].spacing(8);
        for b in buttons {
            choices = choices.push(b);
        }
        choices = choices.push(t::secondary_button(
            crate::t!("Cancel"),
            Some(msg(FindMsg::Answer(FindAnswer::Cancel))),
        ));
        return Some(band(
            column![
                row![t::ui_icon(ICON_WARN, 18.0, t::WARN()), texts]
                    .spacing(12)
                    .align_y(iced::Center),
                choices.wrap(),
            ]
            .spacing(12),
            t::WARN(),
        ));
    }
    let notice = state.notice?;
    let (icon, color, lines): (&'static [u8], Color, Vec<String>) = match notice {
        FindNotice::Finished { found, changed } => (
            t::art::CHECK,
            t::ACCENT(),
            vec![
                crate::tr!("find", "finished"),
                if found == 0 {
                    crate::tr!("find", "found-none")
                } else if found == 1 {
                    crate::tr!("find", "found-one")
                } else {
                    crate::i18n::plain(crate::tr!("find", "found-many", count = found.to_string()))
                },
                if found == 0 {
                    String::new()
                } else if changed == 1 {
                    crate::tr!("find", "changed-one")
                } else {
                    crate::i18n::plain(crate::tr!(
                        "find",
                        "changed-many",
                        count = changed.to_string()
                    ))
                },
            ],
        ),
        FindNotice::CannotSelect => (
            ICON_WARN,
            t::WARN(),
            vec![
                crate::tr!("find", "cannot-select"),
                crate::tr!("find", "cannot-select-why"),
            ],
        ),
    };
    let mut texts = column![].spacing(4);
    for (n, line) in lines.into_iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        texts = texts.push(if n == 0 {
            text(line).size(13)
        } else {
            text(line).size(12).color(t::MUTED())
        });
    }
    Some(band(
        row![
            t::ui_icon(icon, 18.0, color),
            texts.width(Fill),
            t::primary_button(crate::t!("OK"), Some(on_enter(msg(FindMsg::Dismiss)))),
        ]
        .spacing(12)
        .align_y(iced::Center),
        color,
    ))
}

/// Build the window. Nothing in it moves when an option is pressed; the
/// results take the room that is left.
pub fn view_window<'a>(
    state: &'a FindReplaceState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let busy = state.busy();
    let has_search = !state.search.trim().is_empty() && !busy;
    let find_label = if state.current_match.is_some() && !state.list_results {
        crate::tr!("find", "find-next")
    } else {
        crate::tr!("find", "find")
    };
    // Built before the card, whose own button takes Enter over.
    let footer = row![
        // What it searches and the wildcards, on hover.
        t::icon_button(
            t::art::HELP,
            crate::tr!("find", "help"),
            Some(msg(FindMsg::Help)),
        ),
        Space::new().width(Fill),
        t::secondary_button(
            crate::tr!("find", "replace"),
            (has_search && state.current_match.is_some()).then(|| msg(FindMsg::Replace)),
        ),
        t::secondary_button(
            crate::tr!("find", "replace-all"),
            has_search.then(|| msg(FindMsg::ReplaceAll)),
        ),
        t::primary_button(
            find_label,
            on_enter_maybe(has_search.then(|| msg(FindMsg::Find))),
        ),
        t::secondary_button(
            crate::tr!("find", "done"),
            (!busy).then(|| msg(FindMsg::Done)),
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let mut page = column![
        history_input(
            crate::tr!("find", "find-what"),
            &state.search,
            &state.search_history,
            FindMsg::Search,
            Some(FIND_INPUT_ID),
            (!busy).then_some(FindMsg::Find),
        ),
        history_input(
            crate::tr!("find", "replace-with"),
            &state.replacement,
            &state.replace_history,
            FindMsg::Replacement,
            None,
            None,
        ),
        results(state, busy),
    ]
    .spacing(14)
    .padding([20, 24])
    .width(Fill)
    .height(Fill);
    if let Some(message) = message_card(state) {
        page = page.push(message);
    }
    // The size it opens with, then the one it is dragged to.
    let (width, height) = if matches!(sizing.height, Length::Fill) {
        (sizing.width, sizing.height)
    } else {
        (Length::Fixed(WINDOW.width), Length::Fixed(WINDOW.height))
    };
    container(row![side_column(state), page.push(footer)])
        .width(width)
        .height(height)
        .style(t::window)
        .into()
}

/// The Find and Replace window. Its texts, history and options outlive the
/// window; the search position and the result list belong to one opening.
#[derive(Clone, Debug, Default)]
pub struct FindReplaceState {
    pub search: String,
    pub replacement: String,
    /// Earlier searches and replacements, the newest first.
    pub search_history: Vec<String>,
    pub replace_history: Vec<String>,
    pub scope: crate::ui::window::find_replace::FindScope,
    /// The objects picked for "Selected objects", in the order picked.
    pub selection: Vec<document::Handle>,
    pub options: crate::ui::window::find_replace::FindOptions,
    pub list_results: bool,
    /// The match on show: Replace works on it and Find goes on after it.
    pub current_match: Option<FindMatchKey>,
    /// The matches of the running search, in search order.
    pub matches: Vec<FindResult>,
    /// The listed matches.
    pub results: Vec<FindResult>,
    /// The highlighted rows of the list: a click picks one, Ctrl+click adds
    /// or removes one, Shift+click a run from `anchor`.
    pub highlighted: Vec<FindMatchKey>,
    pub anchor: Option<usize>,
    /// Up and Down in the result list.
    pub list_keys: ListKeys,
    /// Objects changed since the search started, counted once each.
    pub changed: Vec<(document::Handle, Option<usize>)>,
    /// The drawing, and its edit revision after the window's last replacement.
    /// With nothing done in between the next one joins it: the window is one
    /// undo step.
    pub last_step: Option<(u64, u64)>,
    pub notice: Option<crate::ui::window::find_replace::FindNotice>,
    /// A replacement waiting for an answer about locked layers, a block or an
    /// external reference.
    pub run: Option<crate::ui::window::find_replace::ReplaceRun>,
    /// Handles changed since the last `after_find_changes` sync.
    pub pending_entities: Vec<document::Handle>,
    /// Non-xref block definitions whose members changed since last sync.
    pub pending_blocks: Vec<String>,
    /// Layers unlocked during replacement whose entities need appearance refresh.
    pub pending_unlocked_layers: Vec<String>,
    /// True if any external reference file was rewritten and reloaded.
    pub pending_xref_reload: bool,
}

impl FindReplaceState {
    /// A card above the footer waits for an answer: the results take no
    /// click.
    pub fn busy(&self) -> bool {
        self.notice.is_some() || self.run.as_ref().is_some_and(|r| r.prompt.is_some())
    }
}

/// One match: where it shows, what kind of text it is and the text.
#[derive(Clone, Debug)]
pub struct FindResult {
    pub key: FindMatchKey,
    /// "Model" or the layout's name.
    pub location: String,
    pub kind: crate::ui::window::find_replace::FindKind,
    pub text: String,
    /// The text's height, for zooming to it (0 for a hyperlink).
    pub height: f64,
}

/// Where a match sits: `owner` is the object in its space (the insert for a
/// text in a block or an external reference), `target` the object holding the
/// text and `part` which of its texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindMatchKey {
    pub owner: document::Handle,
    pub target: document::Handle,
    pub part: FindPart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindPart {
    Text,
    Attribute(usize),
    LinkText,
    LinkUrl,
    Cell(usize, usize),
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use iced::advanced::{Layout, layout::Limits, renderer::Headless, widget};
    use iced::{Rectangle, Size};

    /// The bounds of the text fields and of every text, from the top down.
    #[derive(Default)]
    struct Places {
        fields: Vec<Rectangle>,
        texts: Vec<(String, Rectangle)>,
    }

    impl widget::Operation for Places {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }
        fn text_input(
            &mut self,
            _id: Option<&widget::Id>,
            bounds: Rectangle,
            _state: &mut dyn widget::operation::TextInput,
        ) {
            self.fields.push(bounds);
        }
        fn text(&mut self, _id: Option<&widget::Id>, bounds: Rectangle, text: &str) {
            self.texts.push((text.to_string(), bounds));
        }
    }

    impl Places {
        fn of(&self, label: &str) -> Rectangle {
            let found = self.texts.iter().find(|(text, _)| text == label);
            found.unwrap_or_else(|| panic!("no {label}")).1
        }
    }

    fn lay_out(state: &FindReplaceState, name: &str) -> (Size, Places) {
        lay_out_in(state, name, None)
    }

    /// The window as it opens, or dragged to a size.
    fn lay_out_in(state: &FindReplaceState, name: &str, dragged: Option<Size>) -> (Size, Places) {
        use crate::ui::modal::{ModalSizing, intrinsic};
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            Some("tiny-skia"),
        ))
        .expect("software renderer");
        let mut window = match dragged {
            Some(_) => view_window(state, ModalSizing::FILL),
            None => intrinsic(
                view_window(state, ModalSizing::INTRINSIC),
                view_window(state, ModalSizing::FILL),
                Size::INFINITE,
                iced::Vector::ZERO,
            ),
        };
        let mut tree = widget::Tree::new(window.as_widget());
        window.as_widget_mut().diff(&mut tree);
        let node = window.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, dragged.unwrap_or(Size::new(1200.0, 1000.0))),
        );
        let mut places = Places::default();
        window
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut places);
        assert!(!places.texts.is_empty(), "{name}");
        (node.size(), places)
    }

    #[test]
    fn the_window_lines_up_and_stays_put_when_its_switches_are_pressed() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = FindReplaceState {
            search: "door".into(),
            ..Default::default()
        };
        let (size, before) = lay_out(&state, "opened");
        let [find, replace] = before.fields[..] else {
            panic!("two text fields, not {}", before.fields.len());
        };
        assert_eq!((find.x, find.width), (replace.x, replace.width));
        // The options line up in one column, a line each, beside the texts.
        let first = before.of(&FindOpt::MatchCase.label());
        for opt in FindOpt::ALL {
            let place = before.of(&opt.label());
            assert_eq!((place.x, place.height), (first.x, first.height), "{opt:?}");
            assert!(place.x + place.width < find.x, "{opt:?}");
        }

        for opt in FindOpt::ALL {
            let slot = opt.slot(&mut state.options);
            *slot = !*slot;
        }
        state.scope = FindScope::Space;
        state.list_results = true;
        state.results = (0..40u64)
            .map(|n| FindResult {
                key: FindMatchKey {
                    owner: document::Handle::new(n + 1),
                    target: document::Handle::new(n + 1),
                    part: FindPart::Text,
                },
                location: "Model".into(),
                kind: FindKind::Text,
                text: format!("door {n}"),
                height: 2.5,
            })
            .collect();
        state.highlighted = vec![state.results[0].key];
        let (listed, after) = lay_out(&state, "listed");
        // A wider window spreads the columns of the results.
        let (_, wide) = lay_out_in(&state, "wide", Some(Size::new(1600.0, 900.0)));
        let columns = |places: &Places| {
            [
                crate::tr!("find", "col-location"),
                crate::tr!("find", "col-type"),
                crate::tr!("find", "col-text"),
            ]
            .map(|label| places.of(&label).x)
        };
        let ([a, b, c], [wide_a, wide_b, wide_c]) = (columns(&after), columns(&wide));
        assert!(wide_b - wide_a > 2.0 * (b - a), "{wide_a} {wide_b}");
        assert!(wide_c - wide_b > 2.0 * (c - b), "{wide_b} {wide_c}");
        state.notice = Some(FindNotice::Finished {
            found: 40,
            changed: 0,
        });
        let (noticed, asked) = lay_out(&state, "finished");
        assert_eq!((size, size), (listed, noticed));
        for places in [&after, &asked] {
            assert_eq!(before.fields, places.fields);
            for opt in FindOpt::ALL {
                let label = opt.label();
                assert_eq!(before.of(&label), places.of(&label), "{label}");
            }
            let done = crate::tr!("find", "done");
            assert_eq!(before.of(&done), places.of(&done));
        }
        state.notice = None;
        state.scope = FindScope::Selection;
        lay_out(&state, "selection");
    }
}
