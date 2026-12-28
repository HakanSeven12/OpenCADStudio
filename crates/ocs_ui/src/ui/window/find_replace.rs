//! Find and Replace — searches the drawing's texts (FIND and the ribbon's
//! Find text box). A form with the texts and where to look, the options and
//! the listed results below it; the end of a search, and the questions a replacement asks
//! about locked layers, blocks and external references, show as a card
//! above the footer and hold the other buttons until they are answered.

use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt, field_style};
use crate::ui::window::pdf_dialogs::well_style;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Background, Border, Element, Fill, Length, Theme};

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

impl FindScope {
    fn label(self) -> String {
        match self {
            FindScope::Drawing => crate::tr!("find", "scope-drawing"),
            FindScope::Space => crate::tr!("find", "scope-space"),
            FindScope::Selection => crate::tr!("find", "scope-selection"),
        }
    }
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
    ListResults(bool),
    MoreOptions(bool),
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

/// The width of the captions before the fields.
const CAPTION: f32 = 100.0;

/// A caption and its field on one line.
fn form_line<'a>(caption: String, field: Element<'a, Message>) -> Element<'a, Message> {
    row![
        text(caption).size(12).width(Length::Fixed(CAPTION)),
        field
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

/// Where to look: the list, the button that picks the objects and how many
/// are picked.
fn scope_line<'a>(state: &'a FindReplaceState) -> Element<'a, Message> {
    let list = crate::ui::dropdown_list::pick_list(
        Some(state.scope),
        [FindScope::Drawing, FindScope::Space, FindScope::Selection],
        |scope: &FindScope| scope.label(),
    )
    .on_select(|scope| msg(FindMsg::Scope(scope)))
    .text_size(12)
    .padding([7, 8])
    .width(Length::Fixed(220.0));
    let pick = button(
        text(crate::tr!("find", "select-objects"))
            .size(12)
            .wrapping(iced::advanced::text::Wrapping::None),
    )
    .on_press(msg(FindMsg::SelectObjects))
    .style(button_style(false))
    .padding([7, 12]);
    let mut line = row![list, pick].spacing(8).align_y(iced::Center);
    if state.scope == FindScope::Selection {
        line = line.push(
            text(crate::i18n::plain(crate::tr!(
                "find",
                "selected-count",
                count = state.selection.len().to_string()
            )))
            .size(12)
            .style(muted_style),
        );
    }
    line.into()
}

/// One option as a check box. Whole words is off while wildcards are on.
fn option_check<'a>(state: &'a FindReplaceState, opt: FindOpt) -> Element<'a, Message> {
    let mut options = state.options;
    let on = *opt.slot(&mut options);
    let enabled = !(opt == FindOpt::WholeWords && state.options.wildcards);
    checkbox(on && enabled)
        .label(opt.label())
        .size(15)
        .text_size(12)
        .spacing(8)
        .on_toggle_maybe(enabled.then_some(move |v| msg(FindMsg::Option(opt, v))))
        .into()
}

/// A titled column of options.
fn option_column<'a>(
    state: &'a FindReplaceState,
    title: String,
    opts: &[FindOpt],
) -> Element<'a, Message> {
    let mut list = column![text(title).size(12).style(muted_style)]
        .spacing(9)
        .width(Fill);
    for opt in opts {
        list = list.push(option_check(state, *opt));
    }
    list.into()
}

/// `content` with `label` shown under it on hover.
fn tip<'a>(content: impl Into<Element<'a, Message>>, label: String) -> Element<'a, Message> {
    iced::widget::tooltip(
        content,
        container(text(label).size(11))
            .padding([4, 8])
            .style(container::rounded_box),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// A text field, with its history behind a drop-down once there is one.
fn history_input<'a>(
    placeholder: String,
    value: &'a str,
    history: &'a [String],
    on: fn(String) -> FindMsg,
    id: Option<&'static str>,
    submit: Option<FindMsg>,
) -> Element<'a, Message> {
    let mut input = text_input(&placeholder, value)
        .size(12)
        .padding([7, 8])
        .width(Fill)
        .style(field_style)
        .on_input(move |v| msg(on(v)));
    if let Some(id) = id {
        input = input.id(iced::widget::Id::new(id));
    }
    if let Some(submit) = submit {
        input = input.on_submit(msg(submit));
    }
    if history.is_empty() {
        return input.into();
    }
    let picker =
        crate::ui::dropdown_list::pick_list(None::<String>, history.to_vec(), |s: &String| {
            s.clone()
        })
        .on_select(move |v| msg(on(v)))
        .text_size(12)
        // The arrow alone, in the middle of the button.
        .padding(iced::Padding { top: 7.0, right: 10.5, bottom: 7.0, left: 0.0 })
        .width(Length::Fixed(30.0));
    row![input, picker].spacing(4).align_y(iced::Center).into()
}

/// A result's text with every match shaded.
fn marked_text<'a>(value: &str, state: &FindReplaceState, selected: bool) -> Element<'a, Message> {
    let ranges =
        crate::text_match::str_ranges(value, &state.search, &state.options.matching());
    let mut spans: Vec<iced::widget::text::Span<'a, Message>> = Vec::new();
    let mut at = 0;
    for (start, end) in ranges {
        if start > at {
            spans.push(iced::widget::span(value[at..start].to_string()));
        }
        let span = iced::widget::span(value[start..end].to_string());
        spans.push(if selected {
            span.underline(true)
        } else {
            span.background(iced::Color::from_rgba8(0x00, 0xB4, 0xFF, 0.28))
        });
        at = end;
    }
    if at < value.len() {
        spans.push(iced::widget::span(value[at..].to_string()));
    }
    iced::widget::rich_text(spans)
        .size(11)
        .wrapping(iced::advanced::text::Wrapping::None)
        .into()
}

fn results_card<'a>(
    state: &'a FindReplaceState,
    busy: bool,
    height: Length,
) -> Element<'a, Message> {
    let header = row![
        text(crate::tr!("find", "col-location"))
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(90.0)),
        text(crate::tr!("find", "col-type"))
            .size(11)
            .style(muted_style)
            .width(Length::Fixed(150.0)),
        text(crate::tr!("find", "col-text"))
            .size(11)
            .style(muted_style),
    ]
    .spacing(8);
    let mut rows = column![].spacing(1);
    for (index, result) in state.results.iter().enumerate() {
        let selected = state.highlighted.contains(&result.key);
        let line = row![
            text(result.location.clone())
                .size(11)
                .width(Length::Fixed(90.0)),
            text(result.kind.label())
                .size(11)
                .width(Length::Fixed(150.0)),
            marked_text(&result.text, state, selected),
        ]
        .spacing(8);
        let b = button(line)
            .style(if selected {
                button::primary
            } else {
                button::text
            })
            .padding([3, 6])
            .width(Fill);
        rows = rows.push(if busy {
            b
        } else {
            b.on_press(msg(FindMsg::Row(index, None)))
        });
    }
    let has_row = !state.highlighted.is_empty() && !busy;
    let has_any = !state.results.is_empty() && !busy;
    let tool = |icon: &'static [u8], label: String, on: bool, m: FindMsg| {
        let b = button(crate::ui::icons::themed(icon, 16.0))
            .style(button_style(false))
            .padding([4, 6]);
        tip(if on { b.on_press(msg(m)) } else { b }, label)
    };
    let title = row![
        text(crate::tr!("find", "results").to_uppercase())
            .size(10)
            .style(crate::ui::window::pdf_dialogs::accent_text),
        container(text(state.results.len().to_string()).size(10))
            .padding([1, 7])
            .style(well_style),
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
    container(
        column![
            title,
            container(
                column![
                    container(header).padding([0, 6]),
                    scrollable(rows)
                        .id(list_id())
                        .on_scroll(|viewport| {
                            msg(FindMsg::ListScrolled(ListView::from_viewport(viewport)))
                        })
                        .height(height),
                ]
                .spacing(4),
            )
            .padding(4)
            .width(Fill)
            .style(well_style),
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Fill)
    .style(crate::ui::window::pdf_dialogs::card_style)
    .into()
}

static ICON_ZOOM: &[u8] = include_bytes!("../../../../../assets/icons/zoom_window.svg");
static ICON_SELECT: &[u8] = include_bytes!("../../../../../assets/icons/blocks/select_objects.svg");
static ICON_SELECT_ALL: &[u8] = include_bytes!("../../../../../assets/icons/blocks/quick_select.svg");

fn band_style(warning: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| container::Style {
        background: Some(Background::Color(if warning {
            theme.palette().warning.base.color.scale_alpha(0.18)
        } else {
            theme.palette().primary.base.color.scale_alpha(0.14)
        })),
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

static ICON_WARN: &[u8] = include_bytes!("../../../../../assets/icons/ui/warning_triangle.svg");

/// The end of a search, or a question a replacement asks.
fn message_card<'a>(state: &'a FindReplaceState) -> Option<Element<'a, Message>> {
    let answer = |label: String, a: FindAnswer, primary: bool| -> Element<'a, Message> {
        dialog_button(label, msg(FindMsg::Answer(a)), primary).into()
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
            texts = texts.push(text(line).size(11));
        }
        let mut choices = row![Space::new().width(Fill)].spacing(6);
        for b in buttons {
            choices = choices.push(b);
        }
        choices = choices.push(dialog_button_styled_opt(
            crate::t!("Cancel"),
            Some(msg(FindMsg::Answer(FindAnswer::Cancel))),
            button::secondary,
        ));
        return Some(
            container(
                column![
                    row![crate::ui::icons::semantic(ICON_WARN, 16.0), texts]
                        .spacing(10)
                        .align_y(iced::Center),
                    choices.wrap(),
                ]
                .spacing(8),
            )
            .padding([8, 10])
            .width(Fill)
            .style(band_style(true))
            .into(),
        );
    }
    let notice = state.notice?;
    let (icon, lines): (&'static [u8], Vec<String>) = match notice {
        FindNotice::Finished { found, changed } => (
            crate::ui::icons::INFO,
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
            text(line).size(12)
        } else {
            text(line).size(11).style(muted_style)
        });
    }
    Some(
        container(
            row![
                crate::ui::icons::semantic(icon, 16.0),
                texts,
                Space::new().width(Fill),
                dialog_button(crate::t!("OK"), msg(FindMsg::Dismiss), true),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .padding([8, 10])
        .width(Fill)
        .style(band_style(notice == FindNotice::CannotSelect))
        .into(),
    )
}

/// Build the window: the two texts and where to look, the options when
/// open, the results when listed, and every action in the footer. It is as
/// tall as what it shows; dragged larger, the result list takes the room.
pub fn view_window<'a>(
    state: &'a FindReplaceState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let measuring = !matches!(sizing.height, Length::Fill);
    let busy = state.busy();
    let has_search = !state.search.trim().is_empty() && !busy;
    let find_what = crate::tr!("find", "find-what");
    let replace_with = crate::tr!("find", "replace-with");
    let form = column![
        form_line(
            find_what,
            history_input(
                String::new(),
                &state.search,
                &state.search_history,
                FindMsg::Search,
                Some(FIND_INPUT_ID),
                (!busy).then_some(FindMsg::Find),
            ),
        ),
        form_line(
            replace_with,
            history_input(
                String::new(),
                &state.replacement,
                &state.replace_history,
                FindMsg::Replacement,
                None,
                None,
            ),
        ),
        form_line(crate::tr!("find", "where"), scope_line(state)),
    ]
    .spacing(8);

    let switches = row![
        checkbox(state.list_results)
            .label(crate::tr!("find", "list-results"))
            .size(15)
            .text_size(12)
            .spacing(8)
            .on_toggle(|v| msg(FindMsg::ListResults(v))),
        checkbox(state.more_options)
            .label(crate::tr!("find", "more-options"))
            .size(15)
            .text_size(12)
            .spacing(8)
            .on_toggle(|v| msg(FindMsg::MoreOptions(v))),
    ]
    .spacing(24);
    let mut window = column![
        form,
        row![Space::new().width(Length::Fixed(CAPTION)), switches].spacing(10),
    ]
    .spacing(12);
    if state.more_options {
        window = window
            .push(crate::ui::style::form::hdivider(Fill))
            .push(
                row![
                    option_column(
                        state,
                        crate::tr!("find", "search-options"),
                        &FindOpt::ALL[..8],
                    ),
                    option_column(state, crate::tr!("find", "text-types"), &FindOpt::ALL[8..]),
                ]
                .spacing(20),
            );
    }
    if state.list_results {
        let height = if measuring {
            Length::Fixed(220.0)
        } else {
            Fill
        };
        window = window.push(results_card(state, busy, height));
    }
    if let Some(message) = message_card(state) {
        window = window.push(message);
    }
    let find_label = if state.current_match.is_some() && !state.list_results {
        crate::tr!("find", "find-next")
    } else {
        crate::tr!("find", "find")
    };
    let footer = row![
        button(text("?").size(12))
            .on_press(msg(FindMsg::Help))
            .style(button_style(false))
            .padding([6, 11]),
        Space::new().width(Fill),
        dialog_button_styled_opt(
            crate::tr!("find", "replace"),
            (has_search && state.current_match.is_some()).then_some(msg(FindMsg::Replace)),
            button::secondary,
        ),
        dialog_button_styled_opt(
            crate::tr!("find", "replace-all"),
            has_search.then_some(msg(FindMsg::ReplaceAll)),
            button::secondary,
        ),
        dialog_button_styled_opt(
            find_label,
            crate::ui::style::form::on_enter_maybe(has_search.then_some(msg(FindMsg::Find))),
            button::primary,
        ),
        dialog_button_styled_opt(
            crate::tr!("find", "done"),
            (!busy).then_some(msg(FindMsg::Done)),
            button::secondary,
        ),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let (width, height) = if measuring {
        (Length::Fixed(620.0), Length::Shrink)
    } else {
        (sizing.width, sizing.height)
    };
    // In a taller window the results take the extra height, or the buttons
    // move down with its bottom edge.
    let footer = container(footer).height(if measuring || state.list_results {
        Length::Shrink
    } else {
        Fill
    });
    window
        .push(footer.align_y(iced::Bottom))
        .padding([12, 14])
        .width(width)
        .height(height)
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
    pub more_options: bool,
    /// The match on show: Replace works on it and Find goes on after it.
    pub current_match: Option<FindMatchKey>,
    /// The matches of the running search, in search order.
    pub matches: Vec<FindResult>,
    /// The listed matches (List results).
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

    /// The bounds of the text fields, from the top down, and of the last
    /// text: the label of the last button.
    #[derive(Default)]
    struct Fields(Vec<Rectangle>, Rectangle);

    impl widget::Operation for Fields {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn widget::Operation)) {
            operate(self);
        }

        fn text_input(
            &mut self,
            _id: Option<&widget::Id>,
            bounds: Rectangle,
            _state: &mut dyn widget::operation::TextInput,
        ) {
            self.0.push(bounds);
        }

        fn text(&mut self, _id: Option<&widget::Id>, bounds: Rectangle, _text: &str) {
            self.1 = bounds;
        }
    }

    /// The window's size as it opens, and its text fields.
    fn lay_out(state: &FindReplaceState, name: &str) -> (Size, Vec<Rectangle>) {
        use crate::ui::modal::{ModalSizing, intrinsic};
        let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
            Default::default(),
            Some("tiny-skia"),
        ))
        .expect("software renderer");
        let mut window = intrinsic(
            view_window(state, ModalSizing::INTRINSIC),
            view_window(state, ModalSizing::FILL),
            Size::INFINITE,
            iced::Vector::ZERO,
        );
        let mut tree = widget::Tree::new(window.as_widget());
        window.as_widget_mut().diff(&mut tree);
        let node = window.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1200.0, 1000.0)),
        );
        let mut fields = Fields::default();
        window
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut fields);
        let label = fields.1.height;
        assert!(label > 12.0, "{name}: the buttons are cut to {label}");
        (node.size(), fields.0)
    }

    #[test]
    fn both_fields_line_up_and_the_window_is_as_tall_as_what_it_shows() {
        let _guard = crate::ui::headless_ui_lock();
        let mut state = FindReplaceState {
            search_history: vec!["door".into()],
            replace_history: vec!["window".into()],
            ..Default::default()
        };
        let (closed, fields) = lay_out(&state, "closed");
        let [find, replace] = fields[..] else {
            panic!("two text fields, not {}", fields.len());
        };
        assert_eq!((find.x, find.width), (replace.x, replace.width));
        assert_eq!(find.height, replace.height);

        state.more_options = true;
        state.search = "door".into();
        let (options, _) = lay_out(&state, "options");
        state.scope = FindScope::Selection;
        state.list_results = true;
        let (all, _) = lay_out(&state, "all");
        assert!(closed.height < 260.0, "{closed:?}");
        assert!(closed.height < options.height && options.height < all.height);
        assert_eq!((closed.width, options.width), (all.width, all.width));
    }
}
