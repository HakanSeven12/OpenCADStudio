//! "New shortcut menu…" and "Edit menu aliases": what a right-click menu
//! shows for, in one window. A menu for objects shows for the ticked kinds
//! of object, one or several selected; a general one on the fixed places
//! (nothing selected, a selection, a running command, a picked grip, Object
//! Snap). A name typed as well is kept for other programs.

use iced::widget::{column, container, mouse_area, row, text};
use iced::{Element, Length};

use super::{look, msg, Msg};
use crate::ui::cui::shortcut::{self, kind_name, object_alias, object_kind, OBJECT_KINDS};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::text as ui_text;

/// The window's width, as "Add tool" has.
const WIDTH: f32 = 560.0;
/// The height of the list with the other name under it, the same for both
/// kinds of menu; less, down to the lowest, in a low CUI window.
const LIST_H: f32 = 356.0;
const LIST_MIN_H: f32 = 200.0;
/// What the window needs above and below that.
const ROUND_LIST_H: f32 = 290.0;
/// The room between the window's parts.
const GAP: f32 = 12.0;
/// The room right of the ticks, for the scroll bar.
const BAR_ROOM: f32 = 12.0;
/// The summary names this many kinds, then how many more.
const NAMED: usize = 4;

/// The window's working copy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtxDraft {
    /// The menu whose aliases change (its key); `None`: a new menu.
    pub editing: Option<String>,
    /// The partial file a new menu goes into (its group); `None`: the
    /// user's file.
    pub file: Option<String>,
    /// For the fixed places, not for objects.
    pub general: bool,
    /// The aliases ticked: of kinds of object, and the fixed ones.
    pub aliases: Vec<String>,
    /// The other names typed, with commas between them.
    pub other: String,
    /// A new menu's title.
    pub title: String,
    /// The search in the list of objects.
    pub search: String,
}

/// An edit of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum CtxEdit {
    Title(String),
    General(bool),
    Search(String),
    /// Tick an alias, or untick it.
    Tick(String, bool),
    Other(String),
    /// The window's OK.
    Ok,
}

impl CtxDraft {
    /// A new menu, in the user's file or partial file `file`.
    pub fn new(file: Option<String>) -> CtxDraft {
        CtxDraft {
            file,
            ..CtxDraft::default()
        }
    }

    /// The aliases of menu `key` (shown for `aliases`, titled `title`).
    pub fn editing(key: &str, title: &str, aliases: Vec<String>) -> CtxDraft {
        let (aliases, other): (Vec<String>, Vec<String>) =
            aliases.into_iter().partition(|a| is_listed(a));
        CtxDraft {
            editing: Some(key.to_string()),
            general: other.is_empty() && !aliases.is_empty() && aliases.iter().all(|a| is_fixed(a)),
            aliases,
            other: other.join(", "),
            title: title.to_string(),
            ..CtxDraft::default()
        }
    }

    /// The aliases the chosen kind of menu has: the fixed ones for a
    /// general menu, the others for one on objects. OK keeps these alone.
    pub fn shown(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .aliases
            .iter()
            .filter(|a| is_fixed(a) == self.general)
            .cloned()
            .collect();
        if !self.general {
            let typed = self.other.split(',').map(str::trim);
            for name in typed.filter(|name| !name.is_empty()) {
                if !out.iter().any(|a| a.eq_ignore_ascii_case(name)) {
                    out.push(name.to_string());
                }
            }
        }
        out
    }

    /// Whether OK can go ahead: an alias, and a new menu's title.
    pub fn ready(&self) -> bool {
        (self.editing.is_some() || !self.title.trim().is_empty()) && self.missing().is_none()
    }

    /// What is still to tick before OK. A missing title shows in its field.
    fn missing(&self) -> Option<String> {
        if !self.shown().is_empty() {
            return None;
        }
        Some(if self.general {
            crate::tr!("cui", "ctx-need-place")
        } else {
            crate::tr!("cui", "ctx-need-object")
        })
    }

    fn has(&self, alias: &str) -> bool {
        self.aliases.iter().any(|a| a.eq_ignore_ascii_case(alias))
    }

    /// Apply every edit but the window's OK (the caller's to carry out).
    pub fn apply(&mut self, edit: CtxEdit) {
        match edit {
            CtxEdit::Title(text) => self.title = text,
            CtxEdit::General(on) => self.general = on,
            CtxEdit::Search(text) => self.search = text,
            CtxEdit::Tick(alias, on) => {
                self.aliases.retain(|a| !a.eq_ignore_ascii_case(&alias));
                if on {
                    self.aliases.push(alias);
                }
            }
            CtxEdit::Other(text) => self.other = text,
            CtxEdit::Ok => {}
        }
    }

    /// What it shows for, in words: "Shows for: Line, Circle (several)".
    fn summary(&self) -> String {
        let mut names: Vec<String> = self.shown().iter().map(|a| alias_name(a)).collect();
        let more = names.len().saturating_sub(NAMED);
        names.truncate(NAMED);
        let mut list = names.join(", ");
        if more > 0 {
            list = format!("{list} +{more}");
        }
        crate::tr!("cui", "ctx-shows", list = list)
    }
}

fn is_fixed(alias: &str) -> bool {
    shortcut::FIXED
        .iter()
        .any(|f| f.eq_ignore_ascii_case(alias))
}

/// Whether the window has a tick for `alias`.
fn is_listed(alias: &str) -> bool {
    let known = |key: &str| {
        OBJECT_KINDS
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case(key))
    };
    is_fixed(alias) || object_kind(alias).is_some_and(|(key, _)| known(key))
}

/// What `alias` stands for, in words.
fn alias_name(alias: &str) -> String {
    match object_kind(alias).filter(|_| is_listed(alias)) {
        Some((key, several)) => {
            let name = crate::t!(kind_name(key)).into_owned();
            if several {
                crate::tr!("cui", "ctx-several-of", kind = name)
            } else {
                name
            }
        }
        None if is_fixed(alias) => fixed_name(alias),
        None => alias.to_string(),
    }
}

/// The name of the fixed menu `alias`.
fn fixed_name(alias: &str) -> String {
    super::tree::shortcut_title(&crate::ui::cui::Menu {
        alias: alias.to_string(),
        ..Default::default()
    })
}

/// When the fixed menu `alias` opens.
fn fixed_when(alias: &str) -> String {
    match alias {
        shortcut::DEFAULT => crate::tr!("cui", "ctx-when-default"),
        shortcut::EDIT => crate::tr!("cui", "ctx-when-edit"),
        shortcut::COMMAND => crate::tr!("cui", "ctx-when-command"),
        shortcut::GRIPS => crate::tr!("cui", "ctx-when-grips"),
        _ => crate::tr!("cui", "ctx-when-snap"),
    }
}

fn edit(e: CtxEdit) -> Message {
    msg(Msg::Ctx(e))
}

/// A tick in its column; its alias shows on hover.
fn tick<'a>(draft: &CtxDraft, alias: String) -> Element<'a, Message> {
    let on = draft.has(&alias);
    let mark = if on { pl::Mark::On } else { pl::Mark::Off };
    let check = pl::check(mark, Some(edit(CtxEdit::Tick(alias.clone(), !on))));
    let check = kit::tooltip(check, alias, kit::TipPosition::Top);
    container(check)
        .center_x(Length::Fixed(km::PROPS_TICK_W))
        .into()
}

/// A line of the list: `name`, then `ticks`.
fn line<'a>(name: Element<'a, Message>, ticks: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    row![container(name).width(Length::Fill)]
        .extend(ticks)
        .align_y(iced::Center)
        .height(Length::Fixed(km::TREE_ROW_H))
        .into()
}

/// The room round the list's lines.
fn pad<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    let pad = iced::Padding::ZERO.left(8).right(BAR_ROOM);
    container(content).padding(pad).into()
}

/// The kinds of object, each with a tick for one and one for several.
fn objects<'a>(draft: &CtxDraft) -> Element<'a, Message> {
    let needle = draft.search.trim().to_lowercase();
    let mut kinds: Vec<(&str, String)> = OBJECT_KINDS
        .iter()
        .map(|(key, name)| (*key, crate::t!(*name).into_owned()))
        .filter(|(_, name)| needle.is_empty() || name.to_lowercase().contains(&needle))
        .collect();
    kinds.sort_by_cached_key(|(_, name)| name.to_lowercase());
    let rows = kinds.into_iter().map(|(key, name)| {
        let ticks = [false, true].map(|several| tick(draft, object_alias(key, several)));
        line(text(name).size(ui_text::UI).into(), ticks.into())
    });
    let caption = |words: String| text(words).size(ui_text::UI_SMALL).color(pl::MUTED());
    let over = |words: String| container(caption(words)).center_x(Length::Fixed(km::PROPS_TICK_W));
    let head = row![
        container(caption(crate::tr!("cui", "ctx-object"))).width(Length::Fill),
        over(crate::tr!("cui", "ctx-one")),
        over(crate::tr!("cui", "ctx-many")),
    ]
    .padding([4, 0]);
    boxed(
        column![
            pl::search_row(
                &crate::tr!("cui", "search-list"),
                &draft.search,
                |s| edit(CtxEdit::Search(s)),
                None,
            ),
            pad(head.into()),
            look::scroll(pad(column(rows).into()), pl::thin_bar()).height(Length::Fill),
        ]
        .into(),
    )
}

/// The fixed places a right-click menu opens on, each with one tick; a
/// press on the words ticks it too.
fn places<'a>(draft: &CtxDraft) -> Element<'a, Message> {
    let rows = shortcut::FIXED.into_iter().map(|alias| {
        let words = row![
            text(fixed_name(alias)).size(ui_text::UI),
            text(fixed_when(alias)).size(ui_text::UI).color(pl::MUTED()),
        ]
        .spacing(8);
        let press = edit(CtxEdit::Tick(alias.to_string(), !draft.has(alias)));
        let words = mouse_area(container(words).width(Length::Fill)).on_press(press);
        line(words.into(), vec![tick(draft, alias.to_string())])
    });
    boxed(pad(column(rows).into()))
}

fn boxed<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(4)
        .style(pl::well_style)
        .into()
}

/// The window: the title, what the menu shows for, and what is missing.
/// `area` is the size of the CUI window it opens over.
pub fn view<'a>(draft: &CtxDraft, area: iced::Size) -> Element<'a, Message> {
    let mut top: Vec<(String, Element<'a, Message>)> = Vec::new();
    if draft.editing.is_none() {
        let title = look::input(&crate::tr!("cui", "ctx-need-title"), &draft.title)
            .on_input(|t| edit(CtxEdit::Title(t)))
            .on_submit(edit(CtxEdit::Ok));
        top.push((crate::tr!("cui", "ctx-title"), title.into()));
    }
    top.push((
        crate::tr!("cui", "ctx-for"),
        pl::segmented(
            vec![
                (
                    crate::tr!("cui", "ctx-objects"),
                    edit(CtxEdit::General(false)),
                ),
                (
                    crate::tr!("cui", "ctx-general"),
                    edit(CtxEdit::General(true)),
                ),
            ],
            usize::from(draft.general),
        ),
    ));
    let list: Element<'a, Message> = if draft.general {
        places(draft)
    } else {
        let hint = crate::tr!("cui", "ctx-other-hint");
        let other = look::input(&hint, &draft.other)
            .on_input(|t| edit(CtxEdit::Other(t)))
            .on_submit(edit(CtxEdit::Ok));
        let other = look::form_surface(vec![(crate::tr!("cui", "ctx-other"), other.into())]);
        column![objects(draft), other].spacing(GAP).into()
    };
    // Not measured yet: its full height.
    let list_h = if area.height > 0.0 {
        (area.height - ROUND_LIST_H).clamp(LIST_MIN_H, LIST_H)
    } else {
        LIST_H
    };
    let body = column![
        look::form_surface(top),
        container(list).height(Length::Fixed(list_h)),
        look::note(draft.missing().unwrap_or_else(|| draft.summary()), false),
    ]
    .spacing(GAP);
    let heading = if draft.editing.is_some() {
        crate::tr!("cui", "ctx-edit-aliases")
    } else {
        crate::tr!("cui", "new-context-menu")
    };
    look::popover_help(
        heading,
        msg(Msg::Dialog(None)),
        body,
        Some(look::footer(vec![
            look::btn_if(crate::tr!("cui", "ok"), edit(CtxEdit::Ok), draft.ready()),
            look::btn(crate::tr!("cui", "cancel"), msg(Msg::Dialog(None))),
        ])),
        WIDTH,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tick counts once, a typed name joins the ticked ones, and a new
    /// menu needs a title too.
    #[test]
    fn ticks_and_typed_names_make_the_aliases() {
        let mut draft = CtxDraft::new(None);
        for alias in ["OBJECT_LINE", "OBJECTS_LINE", "OBJECT_LINE"] {
            draft.apply(CtxEdit::Tick(alias.into(), true));
        }
        draft.apply(CtxEdit::Other(" mine, object_line ".into()));
        assert_eq!(draft.shown(), ["OBJECTS_LINE", "OBJECT_LINE", "mine"]);
        assert!(!draft.ready(), "a new menu needs a title");
        draft.apply(CtxEdit::Title("Lines".into()));
        assert!(draft.ready());
        draft.apply(CtxEdit::Tick("OBJECT_LINE".into(), false));
        draft.apply(CtxEdit::Other(String::new()));
        assert_eq!(draft.shown(), ["OBJECTS_LINE"]);
    }

    /// A general menu keeps only the fixed aliases, one on objects only
    /// the others; a name the window has no tick for stays, as typed.
    #[test]
    fn each_kind_keeps_its_own_aliases() {
        let aliases = ["OBJECT_ATTDEF", "CMDEFAULT", "OBJECT_WALL"];
        let mut draft = CtxDraft::editing("cmMine", "Mine", aliases.map(String::from).to_vec());
        assert_eq!(draft.shown(), ["OBJECT_ATTDEF", "OBJECT_WALL"]);
        draft.apply(CtxEdit::General(true));
        assert_eq!(draft.shown(), ["CMDEFAULT"]);
        draft.apply(CtxEdit::Tick("CMDEFAULT".into(), false));
        assert!(!draft.ready());
    }
}
