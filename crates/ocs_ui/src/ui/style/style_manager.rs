//! Shared scaffold for every style-manager window.
//!
//! All five managers (text / dimension / table / multileader / multiline)
//! share the same frame: a top toolbar (New / Copy / Delete on the left,
//! manager-specific actions such as Set Current / Apply on the right), a style
//! list on the left, and a property editor on the right. Only the editor
//! differs, so each manager builds just that and hands it to [`view`]; the
//! toolbar, list, inline-rename wiring and chrome live here once.

use crate::ui::message::Message;

use crate::ui::list_keys::ListView;
use crate::ui::messages::{ModalKind, StyleKind};
use document::Document;
use std::collections::VecDeque;
use crate::t;
use iced::widget::button::{Status, Style};
use iced::widget::{button, checkbox, column, container, row, scrollable, text, Space};
use iced::{Background, Border, Element, Length, Theme};
use std::borrow::Cow;

/// The "Styles in use" filter: whether it is on and the message that sets it.
pub type InUseFilter = (bool, fn(bool) -> Message);

/// An action's name and its message; `None` leaves it off.
pub type StyleAction = (Cow<'static, str>, Option<Message>);

/// Everything the shared frame needs. The per-manager `editor` element is the
/// only bespoke part.
///
/// The toolbar is uniform across every manager: New / Copy / Delete on the
/// left, then **Set Current** and **Apply** on the right. Each manager just
/// supplies the two messages, so the right side can never drift or go missing.
///
/// Two lifetimes: `'a` is what the returned element keeps alive (the editor and
/// the rename buffer the inline `text_input` borrows); `'b` is the transient
/// list data (`styles`, `selected`, …) that the frame only reads while building
/// rows, so callers may pass a locally-built `Vec`.
pub struct Scaffold<'a, 'b> {
    pub sizing: crate::ui::modal::ModalSizing,
    pub kind: StyleKind,
    pub styles: &'b [String],
    pub selected: &'b str,
    /// Current style for this manager, marked with a ◀ in the list. `None`
    /// when the manager has no "current" concept.
    pub current: Option<&'b str>,
    pub rename_active: Option<&'b str>,
    pub rename_buf: &'a str,
    pub on_new: Message,
    pub on_copy: Message,
    pub on_delete: Message,
    /// Present only for styles that can be imported from another drawing.
    pub on_import: Option<Message>,
    /// Tuple-variant constructor for the per-row select message
    /// (e.g. `|v0| Message::TextStyle(TextStyleMsg::DialogSelect(v0))`).
    pub on_select: fn(String) -> Message,
    /// "Set Current" action (right side). Every manager has one.
    pub on_set_current: Message,
    /// "Apply" action (right side, primary). Every manager has one.
    pub on_apply: Message,
    /// Referenced styles may be copied but not changed, renamed, deleted, or
    /// made current.
    pub read_only: bool,
    /// A locked entry can still be made current and Apply stays on: ByLayer
    /// and the like are read only but are ordinary choices of current.
    pub locked_keeps_actions: bool,
    /// Told where the list has scrolled, for a manager that keeps that
    /// itself (the Linetype Manager). `None` reports `StyleListScrolled`.
    pub on_list_scroll: Option<fn(iced::widget::scrollable::Viewport) -> Message>,
    /// "Styles in use" list filter: whether it is on and the message that
    /// sets it. `None` for managers without one.
    pub in_use_filter: Option<InUseFilter>,
    /// Why Apply is off while the editor holds values it cannot apply, shown
    /// beside the button; New, Copy, Delete and Import are off with it.
    /// `None` keeps them on.
    pub apply_blocked: Option<Cow<'static, str>>,
    /// What each list row shows beside the name, in `styles` order. `None`
    /// for managers that do not count their users.
    pub rows: Option<&'b [StyleRow]>,
    /// A narrow window: the toolbar shows its icons only, each name as a
    /// hint.
    pub compact: bool,
    /// Apply has something to write; off, the button waits for a change.
    pub apply_pending: bool,
    /// Delete stays on for a style objects use; the manager answers why it
    /// stays instead.
    pub delete_in_use: bool,
    /// A right click on a style (the text style list's actions).
    pub on_context: Option<fn(String) -> Message>,
    /// The style whose actions show under it, and those actions.
    pub context_menu: Option<(&'b str, Vec<StyleAction>)>,
    /// A manager whose list nests entries (family members, overrides)
    /// draws its own; it replaces the plain rows and the in-use filter.
    pub list: Option<Element<'a, Message>>,
    /// Manager-specific actions after New / Copy / Delete (Override…,
    /// Compare…); `None` leaves one off.
    pub extra_actions: Vec<StyleAction>,
    /// Card layout: the list as a titled card with its count beside the
    /// editor's own cards, the toolbar on a raised strip. `None` keeps the
    /// plain frame.
    pub list_title: Option<Cow<'static, str>>,
    /// In the card layout, how a row's count reads ("3 tables"); the
    /// current style reads "current" instead.
    pub count_label: Option<fn(usize) -> String>,
    pub editor: Element<'a, Message>,
}

/// A list row's extras: how many objects use the style, and whether it is a
/// referenced (read-only) style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StyleRow {
    pub count: usize,
    pub locked: bool,
    /// An annotative style, marked in the list.
    pub annotative: bool,
}

const NEW: &[u8] = include_bytes!("../../../../../assets/icons/ui/doc_new.svg");
const COPY: &[u8] = include_bytes!("../../../../../assets/icons/ui/clipboard_copy.svg");
const DELETE: &[u8] = include_bytes!("../../../../../assets/icons/ui/trash.svg");
const IMPORT: &[u8] = include_bytes!("../../../../../assets/icons/ui/import.svg");
const SET_CURRENT: &[u8] = include_bytes!("../../../../../assets/icons/ui/set_current.svg");
const APPLY: &[u8] = include_bytes!("../../../../../assets/icons/ui/check.svg");

/// The Linetype Manager's list, scrolled to follow its arrow keys.
pub fn linetype_list_id() -> iced::widget::Id {
    iced::widget::Id::new("linetype-manager-list")
}

/// The list of the manager `window`, scrolled to follow its arrow keys.
pub fn list_id(window: ModalKind) -> iced::widget::Id {
    iced::widget::Id::from(format!("style-list-{window:?}"))
}

/// `list` with the id that the arrow keys scroll it by, telling where it is
/// scrolled.
pub fn keyed_list<'a>(
    list: scrollable::Scrollable<'a, Message>,
    window: ModalKind,
) -> scrollable::Scrollable<'a, Message> {
    list.id(list_id(window)).on_scroll(move |viewport| {
        Message::StyleListScrolled(window, ListView::from_viewport(viewport))
    })
}

/// The window of a kind's manager.
pub fn window_of(kind: StyleKind) -> ModalKind {
    match kind {
        StyleKind::Text => ModalKind::TextStyle,
        StyleKind::Dim => ModalKind::DimStyle,
        StyleKind::Table => ModalKind::TableStyle,
        StyleKind::MLeader => ModalKind::MLeaderStyle,
        StyleKind::MLine => ModalKind::MlStyle,
        StyleKind::Linetype => ModalKind::LinetypeManager,
    }
}

pub fn view<'a, 'b>(s: Scaffold<'a, 'b>) -> Element<'a, Message> {
    let width = s.sizing.width;
    let height = s.sizing.height;
    let compact = s.compact;
    // A value the editor cannot apply would be lost by leaving the style, so
    // the list operations wait with Apply.
    let editable = s.apply_blocked.is_none();
    let can_delete = editable && can_delete(&s);
    let card_mode = s.list_title.is_some();
    let rows = list_rows(&s, card_mode);
    // ── Toolbar: New / Copy / Delete | … | Set Current / Apply ────────────
    let mut bar = row![
        tool_button(NEW, t!("New"), editable.then_some(s.on_new), false, compact),
        tool_button(
            COPY,
            t!("Copy"),
            editable.then_some(s.on_copy),
            false,
            compact
        ),
        tool_button(
            DELETE,
            t!("Delete"),
            can_delete.then_some(s.on_delete),
            false,
            compact
        ),
    ];
    if let Some(message) = s.on_import {
        bar = bar.push(tool_button(
            IMPORT,
            t!("Import"),
            editable.then_some(message),
            false,
            compact,
        ));
    }
    for (caption, message) in s.extra_actions {
        bar = bar.push(tb_button_maybe(caption, message.filter(|_| editable), false));
    }
    let mut bar = bar.push(Space::new().width(width));
    if let Some(reason) = s.apply_blocked {
        bar = bar.push(
            text(reason)
                .size(11)
                .style(crate::ui::style::editor_table::danger_text_style),
        );
    }
    let bar = bar
        .push(tool_button(
            SET_CURRENT,
            t!("Set Current"),
            (!s.read_only || s.locked_keeps_actions).then_some(s.on_set_current),
            false,
            compact,
        ))
        .push(tool_button(
            APPLY,
            t!("Apply"),
            ((!s.read_only || s.locked_keeps_actions) && editable && s.apply_pending)
                .then_some(s.on_apply),
            true,
            compact,
        ))
        .spacing(4)
        .align_y(iced::Center);
    let toolbar = container(bar)
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            border: Border {
                radius: if card_mode { 6.0 } else { 0.0 }.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .width(width)
        .padding(if card_mode { [7, 8] } else { [5, 8] });

    let filter = in_use_checkbox(s.in_use_filter);
    if let Some(title) = s.list_title {
        return card_frame(
            s.sizing,
            title,
            rows,
            window_of(s.kind),
            s.in_use_filter,
            toolbar.into(),
            s.editor,
        );
    }
    let custom_list = s.list.is_some();
    let list_panel = if let Some(list) = s.list {
        container(
            column![text(t!("Styles")).size(10).style(muted_text_style), list]
                .spacing(4)
                .height(height),
        )
    } else {
        container(
            column![
                text(t!("Styles")).size(10).style(muted_text_style),
                filter,
                // The scrollbar gets its own gutter instead of covering the counts.
                container({
                    let list = scrollable(column(rows).spacing(1))
                        .spacing(2)
                        .height(height);
                    match s.on_list_scroll {
                        Some(on_scroll) => list.id(linetype_list_id()).on_scroll(on_scroll),
                        None => keyed_list(list, window_of(s.kind)),
                    }
                })
                .style(list_style)
                .width(width)
                .height(height)
                .padding(2),
                text(t!("Double-click a name to rename it."))
                    .size(10)
                    .style(muted_text_style),
            ]
            .spacing(4)
            .height(height),
        )
    }
    // A list with counts, or a manager's own list, needs room for a name and
    // what it shows beside it.
    .width(if s.rows.is_some() || custom_list { 240 } else { 170 })
    .height(height)
    .padding(iced::Padding {
        top: 12.0,
        right: 8.0,
        bottom: 12.0,
        left: 12.0,
    });

    let body = row![list_panel, vsep(height), s.editor].height(height);

    container(column![toolbar, hdivider(width), body])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            ..Default::default()
        })
        .width(width)
        .height(height)
        .into()
}

/// Whether the selected style is one that Delete may take.
fn can_delete(s: &Scaffold<'_, '_>) -> bool {
    // Standard, the current style and a style texts use cannot be deleted.
    let in_use = s
        .styles
        .iter()
        .position(|name| name == s.selected)
        .and_then(|index| s.rows?.get(index))
        .is_some_and(|row| row.count > 0);
    !s.read_only
        && (s.delete_in_use || !in_use)
        && !s.selected.eq_ignore_ascii_case("Standard")
        && s.current != Some(s.selected)
}

/// The rows of the style list: a click selects, a double click renames.
fn list_rows<'a>(s: &Scaffold<'a, '_>, card_mode: bool) -> Vec<Element<'a, Message>> {
    s.styles
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let is_sel = name.as_str() == s.selected;
            let is_current = s.current == Some(name.as_str());
            let entry = crate::ui::style::style_list::item(
                name,
                is_current,
                is_sel,
                s.kind,
                (s.on_select)(name.clone()),
                s.rename_active,
                s.rename_buf,
                !(s.read_only && is_sel),
                s.rows.and_then(|rows| rows.get(index).copied()),
                s.on_context.map(|on_context| on_context(name.clone())),
                s.count_label.filter(|_| card_mode).and_then(|count_label| {
                    if is_current {
                        Some(crate::tr!("style-manager", "current-badge"))
                    } else {
                        let count = s.rows?.get(index)?.count;
                        Some(count_label(count))
                    }
                }),
            );
            match &s.context_menu {
                Some((target, actions)) if *target == name.as_str() => {
                    let buttons: Vec<Element<'_, Message>> = actions
                        .iter()
                        .map(|(caption, message)| {
                            crate::ui::style::form::dialog_button_styled_opt(
                                caption.to_string(),
                                message.clone(),
                                iced::widget::button::secondary,
                            )
                            .into()
                        })
                        .collect();
                    iced::widget::column![
                        entry,
                        container(iced::widget::row(buttons).spacing(4).wrap())
                            .padding([4, 20])
                    ]
                    .into()
                }
                _ => entry,
            }
        })
        .collect()
}

/// The "Styles in use" filter, for a manager that has one.
fn in_use_checkbox<'a>(filter: Option<InUseFilter>) -> Element<'a, Message> {
    match filter {
        Some((on, message)) => checkbox(on)
            .label(t!("Styles in use"))
            .on_toggle(message)
            .size(12)
            .text_size(11)
            .into(),
        None => Space::new().height(0).into(),
    }
}

/// The frame of the style list.
fn list_style(theme: &Theme) -> container::Style {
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
}

/// The card layout: the toolbar on a raised strip, the list as a titled
/// card with its count, the editor's cards beside it.
fn card_frame<'a>(
    sizing: crate::ui::modal::ModalSizing,
    title: Cow<'static, str>,
    rows: Vec<Element<'a, Message>>,
    window: ModalKind,
    in_use_filter: Option<InUseFilter>,
    toolbar: Element<'a, Message>,
    editor: Element<'a, Message>,
) -> Element<'a, Message> {
    use crate::ui::window::pdf_dialogs::{accent_text, card_style, well_style};
    let crate::ui::modal::ModalSizing { width, height } = sizing;
    let count = rows.len();
    let mut list = column![row![
        text(title.to_uppercase()).size(10).style(accent_text),
        Space::new().width(Length::Fill),
        container(text(count.to_string()).size(10).style(accent_text))
            .padding([0, 7])
            .style(well_style),
    ]
    .align_y(iced::Center)]
    .spacing(8);
    if let Some((on, message)) = in_use_filter {
        list = list.push(
            checkbox(on)
                .label(crate::tr!("style-manager", "only-used"))
                .on_toggle(message)
                .size(13)
                .text_size(11),
        );
    }
    let list = list.push(
        container(keyed_list(
            scrollable(column(rows).spacing(2))
                .spacing(2)
                .height(height),
            window,
        ))
            .padding(4)
            .width(Length::Fill)
            .height(height)
            .style(well_style),
    );
    let list = container(list)
        .padding(10)
        .width(Length::Fixed(200.0))
        .height(height)
        .style(card_style);
    container(
        column![
            container(toolbar).padding(iced::Padding {
                top: 12.0,
                right: 16.0,
                bottom: 0.0,
                left: 16.0,
            }),
            row![list, editor]
                .spacing(14)
                .height(height)
                .padding(iced::Padding {
                    top: 14.0,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                }),
        ]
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

/// Choose source styles, then confirm each name collision individually.
pub fn import_view<'a>(
    draft: &'a StyleImportDraft,
    target: &document::Document,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let mut content = column![
        text(draft.file.clone()).size(12),
        text(t!("Select the styles to import")).size(11),
    ]
    .spacing(8);
    if let Some(name) = &draft.conflict {
        content = content
            .push(text(name.clone()).size(14))
            .push(text(t!(
                "A style with this name already exists. Overwrite it?"
            )))
            .push(
                row![
                    button(text(t!("Overwrite"))).on_press(Message::StyleImport(StyleImportMsg::Confirm(true))),
                    button(text(t!("Skip"))).on_press(Message::StyleImport(StyleImportMsg::Confirm(false))),
                    button(text(t!("Cancel"))).on_press(Message::StyleImport(StyleImportMsg::Cancel)),
                ]
                .spacing(8),
            );
    } else {
        let mut rows = column![].spacing(4);
        for (name, on) in &draft.selected {
            let label = if style_exists(target, draft.kind, name) {
                format!("{} ({})", name, t!("Existing"))
            } else {
                name.clone()
            };
            let key = name.clone();
            rows = rows.push(
                checkbox(*on)
                    .label(label)
                    .on_toggle(move |_| Message::StyleImport(StyleImportMsg::Toggle(key.clone()))),
            );
        }
        if draft.selected.is_empty() {
            rows = rows.push(text(t!("No styles found in this drawing.")));
        }
        content = content.push(scrollable(rows).height(sizing.height)).push(
            row![
                button(text(t!("Import"))).on_press_maybe(crate::ui::style::form::on_enter_maybe(
                    draft
                        .selected
                        .iter()
                        .any(|(_, on)| *on)
                        .then_some(Message::StyleImport(StyleImportMsg::Apply))
                )),
                button(text(t!("Cancel"))).on_press(Message::StyleImport(StyleImportMsg::Cancel)),
            ]
            .spacing(8),
        );
    }
    container(content)
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

pub struct EditorTab {
    pub label: Cow<'static, str>,
    pub active: bool,
    pub on_press: Message,
}

pub struct EditorComparison {
    pub selected: String,
    pub options: Vec<String>,
    pub summary: String,
    pub on_select: fn(String) -> Message,
}

/// Shared right-hand editor composition used by every named style manager.
/// The preview stays visible while the active property page scrolls.
pub struct EditorShell<'a> {
    pub sizing: crate::ui::modal::ModalSizing,
    pub selected: String,
    pub status: Cow<'static, str>,
    pub preview: Element<'a, Message>,
    pub comparison: Option<EditorComparison>,
    pub tabs: Vec<EditorTab>,
    pub content: Element<'a, Message>,
}

/// "Compare with <style>" and what differs; nothing without another style.
pub fn comparison_row<'a>(comparison: Option<EditorComparison>) -> Element<'a, Message> {
    match comparison {
        Some(comparison) if !comparison.options.is_empty() => row![
            text(t!("Compare with")).size(10).style(muted_text_style),
            crate::ui::dropdown_list::pick_list(
                Some(comparison.selected),
                comparison.options,
                |value| value.to_string(),
            )
            .on_select(comparison.on_select)
            .text_size(11)
            .width(150),
            text(comparison.summary).size(10).style(muted_text_style),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into(),
        _ => Space::new().height(0).into(),
    }
}

pub fn editor_shell<'a>(shell: EditorShell<'a>) -> Element<'a, Message> {
    let tabs: Vec<Element<'a, Message>> = shell
        .tabs
        .into_iter()
        .map(|tab| {
            button(text(tab.label).size(11))
                .on_press(tab.on_press)
                .style(tab_button_style(tab.active))
                .padding([4, 10])
                .into()
        })
        .collect();
    let comparison = comparison_row(shell.comparison);
    let preview = container(shell.preview)
        .width(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            border: Border {
                color: theme.palette().background.neutral.color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });
    container(
        column![
            row![
                text(shell.selected).size(13).style(primary_text_style),
                Space::new().width(Length::Fill),
                text(shell.status).size(10).style(muted_text_style),
            ]
            .align_y(iced::Center),
            preview,
            comparison,
            row(tabs).spacing(2),
            hdivider(Length::Fill),
            scrollable(
                container(shell.content)
                    .padding([12, 12])
                    .width(Length::Fill)
            )
            .width(Length::Fill)
            .height(Length::Fill),
        ]
        .spacing(6)
        .height(shell.sizing.height),
    )
    .height(shell.sizing.height)
    .width(Length::Fill)
    .padding(iced::Padding {
        top: 12.0,
        right: 0.0,
        bottom: 12.0,
        left: 0.0,
    })
    .into()
}

// ── Shared chrome ──────────────────────────────────────────────────────────

pub fn tb_button(
    label: impl Into<Cow<'static, str>>,
    msg: Message,
    accent: bool,
) -> Element<'static, Message> {
    let pad = if accent { [4, 14] } else { [4, 10] };
    button(text(label.into()).size(11))
        .on_press(if accent {
            crate::ui::style::form::on_enter(msg)
        } else {
            msg
        })
        .style(btn_s(accent))
        .padding(pad)
        .into()
}

/// `tb_button` that is greyed out without a message.
pub fn tb_button_maybe(
    label: impl Into<Cow<'static, str>>,
    msg: Option<Message>,
    accent: bool,
) -> Element<'static, Message> {
    let pad = if accent { [4, 14] } else { [4, 10] };
    button(text(label.into()).size(11))
        .on_press_maybe(if accent {
            crate::ui::style::form::on_enter_maybe(msg)
        } else {
            msg
        })
        .style(btn_s(accent))
        .padding(pad)
        .into()
}

/// A toolbar button: icon and name, or (`compact`) the icon with its name as
/// a hint. `None` leaves it off.
fn tool_button(
    icon: &'static [u8],
    label: Cow<'static, str>,
    message: Option<Message>,
    accent: bool,
    compact: bool,
) -> Element<'static, Message> {
    let enabled = message.is_some();
    let glyph: Element<'static, Message> = crate::ui::icons::tinted_faded(
        icon,
        14.0,
        if enabled { 1.0 } else { 0.42 },
        move |theme: &Theme| {
            if accent && enabled {
                theme.palette().primary.base.text
            } else {
                theme.palette().background.base.text
            }
        },
    );
    let content: Element<'static, Message> = if compact {
        glyph
    } else {
        row![glyph, text(label.clone()).size(11)]
            .spacing(5)
            .align_y(iced::Center)
            .into()
    };
    let pad = match (compact, accent) {
        (true, _) => [4, 7],
        (false, true) => [4, 14],
        (false, false) => [4, 10],
    };
    let button = button(content)
        .style(btn_s(accent))
        .padding(pad)
        .on_press_maybe(message);
    if compact {
        iced::widget::tooltip(
            button,
            container(text(label).size(11))
                .padding(6)
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        )
        .into()
    } else {
        button.into()
    }
}

fn tab_button_style(active: bool) -> impl Fn(&Theme, Status) -> Style {
    move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = match (active, status) {
            (true, _) => palette.primary.strong,
            (false, Status::Hovered | Status::Pressed) => palette.background.strong,
            _ => palette.background.weak,
        };
        Style {
            background: Some(Background::Color(pair.color)),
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

fn primary_text_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(theme.palette().primary.base.color),
    }
}

fn btn_s(accent: bool) -> impl Fn(&Theme, Status) -> Style {
    move |theme: &Theme, st| {
        let palette = theme.palette();
        let pair = match (accent, st) {
            (_, Status::Disabled) => palette.background.weak,
            (true, Status::Hovered | Status::Pressed) => palette.primary.strong,
            (false, Status::Hovered | Status::Pressed) => palette.background.strong,
            (true, _) => palette.primary.base,
            _ => palette.background.weak,
        };
        Style {
            background: Some(Background::Color(pair.color)),
            text_color: if st == Status::Disabled {
                pair.text.scale_alpha(0.45)
            } else {
                pair.text
            },
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn muted_text_style(theme: &Theme) -> iced::widget::text::Style {
    crate::ui::style::common::muted_style(theme)
}

pub use crate::ui::style::form::{hdivider, vsep};

#[derive(Debug, Clone)]
pub struct StyleImportDraft {
    pub kind: StyleKind,
    pub file: String,
    pub source: Document,
    pub selected: Vec<(String, bool)>,
    pub conflict: Option<String>,
    pub remaining: VecDeque<String>,
    pub approved: Vec<(String, bool)>,
}

pub fn style_exists(doc: &Document, kind: StyleKind, name: &str) -> bool {
    match kind {
        StyleKind::Text => doc.text_styles.get(name).is_some(),
        StyleKind::Dim => doc.dim_styles.get(name).is_some(),
        _ => false,
    }
}

/// Importing styles from another drawing: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum StyleImportMsg {
    Pick(StyleKind),
    File(StyleKind, Option<std::path::PathBuf>),
    Loaded(StyleKind, Result<(String, Box<document::Document>), String>),
    Toggle(String),
    Apply,
    Confirm(bool),
    Cancel,
}

impl StyleImportDraft {
    /// Stop at the next collision, recording non-conflicting styles on the way.
    pub fn next_conflict(&mut self, target: &Document) -> bool {
        while let Some(name) = self.remaining.pop_front() {
            if style_exists(target, self.kind, &name) {
                self.conflict = Some(name);
                return true;
            }
            self.approved.push((name, false));
        }
        false
    }
}
