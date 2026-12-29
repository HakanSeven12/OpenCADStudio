//! "New shortcut menu…" and "Edit menu aliases": what a right-click menu
//! shows for. A regular one shows for the fixed aliases (nothing selected,
//! a selection, a running command, a hot grip, Object Snap); one on
//! specific entities for the kinds of object picked, one or several, and
//! for aliases typed in. The aliases are added in a step of the same
//! window: a fixed one, kinds of object, or one typed.

use std::collections::BTreeSet;

use iced::widget::{column, scrollable, text_input};
use iced::{Element, Length};

use super::look;
use super::{msg, Msg};
use crate::ui::cui::shortcut::{self, object_alias, OBJECT_KINDS};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look::input_style as field_style;
use crate::ui::style::text as ui_text;

/// The window's working copy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CtxDraft {
    /// The menu whose aliases change (its key); `None`: a new menu.
    pub editing: Option<String>,
    /// The partial file a new menu goes into (its group); `None`: the
    /// user's file.
    pub file: Option<String>,
    /// "As context menu on specific entities" (else a regular one).
    pub entities: bool,
    pub aliases: Vec<String>,
    /// The alias picked in the list (Remove takes it out).
    pub picked: Option<usize>,
    /// A new menu's title.
    pub title: String,
    /// The step that adds aliases, while it is open.
    pub add: Option<CtxAdd>,
}

/// The step that adds aliases.
#[derive(Clone, Debug, PartialEq)]
pub enum CtxAdd {
    /// A fixed alias, the one picked.
    Fixed(Option<usize>),
    /// Kinds of object, for one and or several of them.
    Entities {
        one: bool,
        many: bool,
        kinds: BTreeSet<String>,
    },
    /// An alias typed in.
    Custom(String),
}

/// An edit of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum CtxEdit {
    Entities(bool),
    Pick(usize),
    Remove,
    Title(String),
    AddFixed,
    AddEntities,
    AddCustom,
    FixedPick(usize),
    One(bool),
    Many(bool),
    Kind(String, bool),
    Custom(String),
    /// The step's OK: its aliases join the list.
    AddOk,
    /// The step's Cancel.
    AddBack,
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
        let entities = aliases.iter().any(|a| !is_fixed(a));
        CtxDraft {
            editing: Some(key.to_string()),
            entities,
            aliases,
            title: title.to_string(),
            ..CtxDraft::default()
        }
    }

    /// The aliases the chosen kind of menu allows, as listed: the fixed
    /// ones for a regular menu, the others on specific entities. OK keeps
    /// these alone.
    pub fn shown(&self) -> Vec<String> {
        self.aliases
            .iter()
            .filter(|a| is_fixed(a) != self.entities)
            .cloned()
            .collect()
    }

    /// Whether OK can go ahead: an alias, and a new menu's title.
    pub fn ready(&self) -> bool {
        !self.shown().is_empty() && (self.editing.is_some() || !self.title.trim().is_empty())
    }

    /// Apply every edit but the window's OK (the caller's to carry out).
    pub fn apply(&mut self, edit: CtxEdit) {
        match edit {
            CtxEdit::Entities(on) => {
                self.entities = on;
                self.picked = None;
            }
            CtxEdit::Pick(i) => self.picked = Some(i),
            CtxEdit::Remove => {
                if let Some(gone) = self
                    .picked
                    .take()
                    .and_then(|i| self.shown().get(i).cloned())
                {
                    self.aliases.retain(|a| *a != gone);
                }
            }
            CtxEdit::Title(text) => self.title = text,
            CtxEdit::AddFixed => self.add = Some(CtxAdd::Fixed(None)),
            CtxEdit::AddEntities => {
                self.add = Some(CtxAdd::Entities {
                    one: true,
                    many: false,
                    kinds: BTreeSet::new(),
                })
            }
            CtxEdit::AddCustom => self.add = Some(CtxAdd::Custom(String::new())),
            CtxEdit::FixedPick(i) => self.add = Some(CtxAdd::Fixed(Some(i))),
            CtxEdit::One(on) | CtxEdit::Many(on) => {
                if let Some(CtxAdd::Entities { one, many, .. }) = &mut self.add {
                    match edit {
                        CtxEdit::One(_) => *one = on,
                        _ => *many = on,
                    }
                }
            }
            CtxEdit::Kind(kind, on) => {
                if let Some(CtxAdd::Entities { kinds, .. }) = &mut self.add {
                    if on {
                        kinds.insert(kind);
                    } else {
                        kinds.remove(&kind);
                    }
                }
            }
            CtxEdit::Custom(text) => {
                if let Some(CtxAdd::Custom(typed)) = &mut self.add {
                    *typed = text;
                }
            }
            CtxEdit::AddOk => {
                for alias in self.add.take().map(|add| added(&add)).unwrap_or_default() {
                    if !self.aliases.iter().any(|a| a.eq_ignore_ascii_case(&alias)) {
                        self.aliases.push(alias);
                    }
                }
            }
            CtxEdit::AddBack => self.add = None,
            CtxEdit::Ok => {}
        }
    }
}

/// The aliases a step adds.
fn added(add: &CtxAdd) -> Vec<String> {
    match add {
        CtxAdd::Fixed(Some(i)) => fixed_sorted()
            .get(*i)
            .map(|a| vec![a.to_string()])
            .unwrap_or_default(),
        CtxAdd::Fixed(None) => Vec::new(),
        CtxAdd::Entities { one, many, kinds } => {
            let mut out = Vec::new();
            for kind in kinds {
                if *one {
                    out.push(object_alias(kind, false));
                }
                if *many {
                    out.push(object_alias(kind, true));
                }
            }
            out
        }
        CtxAdd::Custom(text) => {
            let text = text.trim();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![text.to_string()]
            }
        }
    }
}

/// The fixed aliases, in alphabetical order.
fn fixed_sorted() -> Vec<&'static str> {
    let mut out = shortcut::FIXED.to_vec();
    out.sort_unstable();
    out
}

/// A fixed alias with what it is: "POP0 (Object Snap)".
fn fixed_label(alias: &str) -> String {
    let menu = crate::ui::cui::Menu {
        alias: alias.to_string(),
        ..Default::default()
    };
    format!("{alias} ({})", super::tree::shortcut_title(&menu))
}

fn is_fixed(alias: &str) -> bool {
    shortcut::FIXED
        .iter()
        .any(|f| f.eq_ignore_ascii_case(alias))
}

fn edit(e: CtxEdit) -> Message {
    msg(Msg::Ctx(e))
}

/// The window: the list of aliases and its buttons, or the step that adds
/// some.
pub fn view<'a>(draft: &CtxDraft) -> Element<'a, Message> {
    match &draft.add {
        Some(add) => add_view(add),
        None => main_view(draft),
    }
}

/// A list of `rows` in a frame of its own, `height` high.
fn list<'a>(rows: Vec<Element<'a, Message>>, height: f32) -> Element<'a, Message> {
    iced::widget::container(
        scrollable(column(rows))
            .direction(iced::widget::scrollable::Direction::Vertical(
                crate::ui::style::panel_look::side_bar(),
            ))
            .style(crate::ui::style::panel_look::scroll_style)
            .height(Length::Fixed(height)),
    )
    .padding(km::line())
    .style(super::well_style)
    .width(Length::Fill)
    .into()
}

fn main_view<'a>(draft: &CtxDraft) -> Element<'a, Message> {
    let rows: Vec<Element<'a, Message>> = draft
        .shown()
        .into_iter()
        .enumerate()
        .map(|(i, alias)| {
            kit::tree_row(alias)
                .selected(draft.picked == Some(i))
                .active(true)
                .on_press(edit(CtxEdit::Pick(i)))
                .view()
        })
        .collect();
    let mut buttons = if draft.entities {
        vec![
            look::button(
                crate::tr!("cui", "ctx-add-entities"),
                edit(CtxEdit::AddEntities),
            ),
            look::button(
                crate::tr!("cui", "ctx-add-custom"),
                edit(CtxEdit::AddCustom),
            ),
        ]
    } else {
        vec![look::button(
            crate::tr!("cui", "ctx-add-context"),
            edit(CtxEdit::AddFixed),
        )]
    };
    buttons.push(look::button_if(
        crate::tr!("cui", "ctx-remove"),
        edit(CtxEdit::Remove),
        draft.picked.is_some(),
    ));
    let mut parts: Vec<Element<'a, Message>> = vec![
        kit::form::label_note(crate::tr!("cui", "ctx-use"), false),
        kit::form::radio(
            crate::tr!("cui", "ctx-regular"),
            !draft.entities,
            edit(CtxEdit::Entities(false)),
        ),
        kit::form::radio(
            crate::tr!("cui", "ctx-entities"),
            draft.entities,
            edit(CtxEdit::Entities(true)),
        ),
        list(rows, km::FORM_PICK_LIST_H * 0.6),
        iced::widget::Row::with_children(buttons)
            .spacing(km::FORM_ROW_GAP)
            .into(),
    ];
    if draft.editing.is_none() {
        parts.push(kit::form::row(
            crate::tr!("cui", "ctx-title"),
            text_input("", &draft.title)
                .on_input(|t| edit(CtxEdit::Title(t)))
                .size(ui_text::UI)
                .padding([5, 8])
                .style(field_style)
                .into(),
        ));
    }
    let heading = if draft.editing.is_some() {
        crate::tr!("cui", "ctx-edit-aliases")
    } else {
        crate::tr!("cui", "new-context-menu")
    };
    let ok = if draft.ready() {
        edit(CtxEdit::Ok)
    } else {
        Message::Noop
    };
    look::popover(
        heading,
        msg(Msg::Dialog(None)),
        kit::form::rows(parts),
        Some(look::footer(vec![
            look::btn_if(crate::tr!("cui", "ok"), ok, draft.ready()),
            look::btn(crate::tr!("cui", "cancel"), msg(Msg::Dialog(None))),
        ])),
        km::FORM_W,
    )
}

fn add_view<'a>(add: &CtxAdd) -> Element<'a, Message> {
    let (heading, parts): (String, Vec<Element<'a, Message>>) = match add {
        CtxAdd::Fixed(picked) => {
            let rows = fixed_sorted()
                .into_iter()
                .enumerate()
                .map(|(i, alias)| {
                    kit::tree_row(fixed_label(alias))
                        .selected(*picked == Some(i))
                        .active(true)
                        .on_press(edit(CtxEdit::FixedPick(i)))
                        .on_double_click(edit(CtxEdit::AddOk))
                        .view()
                })
                .collect();
            (
                crate::tr!("cui", "ctx-add-context-title"),
                vec![
                    kit::form::note(crate::tr!("cui", "ctx-alias"), false),
                    list(rows, km::FORM_PICK_LIST_H * 0.6),
                ],
            )
        }
        CtxAdd::Entities { one, many, kinds } => {
            let mut keys: Vec<&str> = OBJECT_KINDS.iter().map(|(key, _)| *key).collect();
            keys.sort_unstable();
            let rows = keys
                .into_iter()
                .map(|key| {
                    let on = kinds.contains(key);
                    kit::form::check(key, on, Some(edit(CtxEdit::Kind(key.to_string(), !on))))
                })
                .collect();
            (
                crate::tr!("cui", "ctx-add-entities-title"),
                vec![
                    kit::form::label_note(crate::tr!("cui", "ctx-add-for"), false),
                    kit::form::check(
                        crate::tr!("cui", "ctx-one"),
                        *one,
                        Some(edit(CtxEdit::One(!one))),
                    ),
                    kit::form::check(
                        crate::tr!("cui", "ctx-many"),
                        *many,
                        Some(edit(CtxEdit::Many(!many))),
                    ),
                    list(rows, km::FORM_PICK_LIST_H),
                ],
            )
        }
        CtxAdd::Custom(typed) => (
            crate::tr!("cui", "ctx-add-custom-title"),
            vec![
                kit::form::row(
                    crate::tr!("cui", "ctx-alias"),
                    text_input("", typed)
                        .on_input(|t| edit(CtxEdit::Custom(t)))
                        .on_submit(edit(CtxEdit::AddOk))
                        .size(ui_text::UI)
                        .padding([5, 8])
                        .style(field_style)
                        .into(),
                ),
                kit::form::label_note(crate::tr!("cui", "ctx-custom-hint"), false),
            ],
        ),
    };
    let ready = !added(add).is_empty();
    look::popover(
        heading,
        edit(CtxEdit::AddBack),
        kit::form::rows(parts),
        Some(look::footer(vec![
            look::btn_if(crate::tr!("cui", "ok"), edit(CtxEdit::AddOk), ready),
            look::btn(crate::tr!("cui", "cancel"), edit(CtxEdit::AddBack)),
        ])),
        km::FORM_W,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kinds of object for one and several each add both aliases, once;
    /// Remove takes the picked one out.
    #[test]
    fn the_steps_add_their_aliases_once() {
        let mut draft = CtxDraft::new(None);
        draft.apply(CtxEdit::Entities(true));
        draft.apply(CtxEdit::AddEntities);
        draft.apply(CtxEdit::Many(true));
        draft.apply(CtxEdit::Kind("LINE".into(), true));
        draft.apply(CtxEdit::AddOk);
        assert_eq!(draft.aliases, ["OBJECT_LINE", "OBJECTS_LINE"]);
        draft.apply(CtxEdit::AddCustom);
        draft.apply(CtxEdit::Custom(" mine ".into()));
        draft.apply(CtxEdit::AddOk);
        draft.apply(CtxEdit::AddCustom);
        draft.apply(CtxEdit::Custom("MINE".into()));
        draft.apply(CtxEdit::AddOk);
        assert_eq!(draft.aliases, ["OBJECT_LINE", "OBJECTS_LINE", "mine"]);
        assert!(!draft.ready(), "a new menu needs a title");
        draft.apply(CtxEdit::Title("Lines".into()));
        assert!(draft.ready());
        draft.apply(CtxEdit::Pick(0));
        draft.apply(CtxEdit::Remove);
        assert_eq!(draft.aliases, ["OBJECTS_LINE", "mine"]);
    }

    /// A regular menu lists and keeps only the fixed aliases, one on
    /// entities only the others; the fixed ones are listed A to Z.
    #[test]
    fn each_kind_lists_its_own_aliases() {
        let mut draft = CtxDraft::editing(
            "cmMine",
            "Mine",
            vec!["OBJECT_ATTDEF".into(), "CMDEFAULT".into()],
        );
        assert_eq!(draft.shown(), ["OBJECT_ATTDEF"]);
        draft.apply(CtxEdit::Entities(false));
        assert_eq!(draft.shown(), ["CMDEFAULT"]);
        draft.apply(CtxEdit::AddFixed);
        draft.apply(CtxEdit::FixedPick(0));
        draft.apply(CtxEdit::AddOk);
        assert_eq!(draft.shown(), ["CMDEFAULT", "CMCOMMAND"]);
        draft.apply(CtxEdit::Pick(1));
        draft.apply(CtxEdit::Remove);
        assert_eq!(draft.shown(), ["CMDEFAULT"]);
        assert_eq!(
            fixed_sorted(),
            ["CMCOMMAND", "CMDEFAULT", "CMEDIT", "GRIPS", "POP0"]
        );
    }
}
