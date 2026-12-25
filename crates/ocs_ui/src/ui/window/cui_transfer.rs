//! Export and import of the whole customization through one chooser: the
//! ribbon panels, the user's own commands, the keys the user changed and the
//! user's own aliases, each with a check mark. A ticked panel takes the
//! commands it uses along. For an import every item says what it does to
//! what the user has: it is new, it changes one of the user's, or the user
//! has it already.

use std::collections::BTreeMap;

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Color, Element, Length};

use crate::ui::message::Message;
use crate::ui::ribbon::CustomPanel;
use crate::ui::user_commands::{sequence_rows, UserCommand};

use super::cui_look::{self as t, check, pill, Mark};
use super::ribbon_customize::{Msg as WindowMsg, PanelsFile};
use super::user_command_import::copied;

/// The kinds of things a file carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Panels,
    Commands,
    Shortcuts,
    Aliases,
}

impl Group {
    pub const ALL: [Group; 4] = [
        Group::Panels,
        Group::Commands,
        Group::Shortcuts,
        Group::Aliases,
    ];

    fn title(self) -> String {
        match self {
            Group::Panels => crate::tr!("cui-transfer", "panels"),
            Group::Commands => crate::tr!("cui-transfer", "commands"),
            Group::Shortcuts => crate::tr!("cui-transfer", "shortcuts"),
            Group::Aliases => crate::tr!("cui-transfer", "aliases"),
        }
    }

    fn count(self, count: usize) -> String {
        crate::i18n::plain(match self {
            Group::Panels => crate::tr!("cui-transfer", "count-panels", count = count),
            Group::Commands => crate::tr!("cui-transfer", "count-commands", count = count),
            Group::Shortcuts => crate::tr!("cui-transfer", "count-shortcuts", count = count),
            Group::Aliases => crate::tr!("cui-transfer", "count-aliases", count = count),
        })
    }

    fn icon(self) -> &'static [u8] {
        match self {
            Group::Panels => t::art::PANELS,
            Group::Commands => t::art::TERMINAL,
            Group::Shortcuts => t::art::KEYBOARD,
            Group::Aliases => t::art::LINK,
        }
    }
}

/// Panels, commands, keys and aliases: what the user has, or what a file
/// holds. Keys and aliases are uppercase, keys in their normal form.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Custom {
    pub panels: Vec<CustomPanel>,
    pub commands: Vec<UserCommand>,
    pub shortcuts: BTreeMap<String, String>,
    pub aliases: BTreeMap<String, String>,
}

/// The keys of `bindings` the user added or changed: bound otherwise than in
/// `defaults`.
pub fn own_entries(
    have: impl IntoIterator<Item = (String, String)>,
    defaults: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    have.into_iter()
        .filter(|(key, command)| {
            defaults
                .get(key)
                .is_none_or(|shipped| !shipped.eq_ignore_ascii_case(command))
        })
        .collect()
}

/// What an item does to what the user has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Exported: the user's own.
    Yours,
    New,
    /// The user has one by that name, not the same.
    Changed,
    /// The user has the very same.
    Same,
}

/// What an import does with a name the user has already.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Conflict {
    #[default]
    Replace,
    KeepMine,
    /// The file's panel or command is added under another name. Keys and
    /// aliases cannot be had twice: the user's stay.
    KeepBoth,
}

#[derive(Clone, Debug)]
struct Item {
    group: Group,
    /// Its place in the source's list or map.
    at: usize,
    name: String,
    sub: String,
    status: Status,
    on: bool,
    /// A panel's commands that go along with it, by name.
    uses: Vec<String>,
}

/// The chooser, for an export or for a read file.
#[derive(Clone, Debug)]
pub struct Transfer {
    import: bool,
    /// Export: what the user has; import: what the file holds.
    source: Custom,
    /// The file's pictures, by name (import).
    icons: BTreeMap<String, String>,
    file_name: String,
    items: Vec<Item>,
    open: [bool; 4],
    conflict: Conflict,
    pictures: bool,
}

#[derive(Clone, Debug)]
pub enum Msg {
    Item(usize),
    Group(Group),
    Expand(Group),
    Conflict(Conflict),
    Pictures(bool),
    /// Pick another file to import.
    OtherFile,
    /// The picker finished: the file's name and text, or why it could not
    /// be read. `None` when it was dismissed.
    Picked(Option<Result<(String, String), String>>),
    /// Export… or Import.
    Done,
    Cancel,
}

/// What a command types, on one line; Enter is ↵.
fn typed(command: &UserCommand) -> String {
    let line = sequence_rows(&command.sequence)
        .into_iter()
        .map(|entry| {
            if entry.is_empty() {
                "↵".to_string()
            } else {
                entry
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    shortened(line)
}

fn shortened(line: String) -> String {
    const MOST: usize = 60;
    if line.chars().count() > MOST {
        line.chars().take(MOST - 1).chain(['…']).collect()
    } else {
        line
    }
}

fn command_sub(command: &UserCommand) -> String {
    if command.title() == command.name {
        typed(command)
    } else {
        command.title().to_string()
    }
}

fn panel_sub(panel: &CustomPanel) -> String {
    Group::Commands.count(panel.commands.len())
}

fn same_commands(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// Whether `file` has a picture for `command`.
fn has_picture(icons: &BTreeMap<String, String>, command: &UserCommand) -> bool {
    command
        .icon
        .as_ref()
        .is_some_and(|file| icons.contains_key(file))
}

fn find_index(commands: &[UserCommand], name: &str) -> Option<usize> {
    commands
        .iter()
        .position(|command| command.name.eq_ignore_ascii_case(name))
}

/// How a panel of a file compares with the user's of that title.
fn compare_panel(panel: &CustomPanel, have: &[CustomPanel]) -> (Status, String) {
    match have.iter().find(|mine| mine.title == panel.title) {
        None => (Status::New, panel_sub(panel)),
        Some(mine) if same_commands(&mine.commands, &panel.commands) => {
            (Status::Same, panel_sub(panel))
        }
        Some(mine) if mine.commands.len() == panel.commands.len() => (
            Status::Changed,
            crate::tr!("cui-transfer", "panel-reordered"),
        ),
        Some(mine) => (
            Status::Changed,
            crate::i18n::plain(crate::tr!(
                "cui-transfer",
                "panel-changed",
                count = panel.commands.len(),
                mine = mine.commands.len()
            )),
        ),
    }
}

/// How a command of a file compares with the user's of that name. Without
/// its picture in the file the picture does not count.
fn compare_command(
    command: &UserCommand,
    icons: &BTreeMap<String, String>,
    have: &[UserCommand],
) -> (Status, String) {
    let Some(mine) = have
        .iter()
        .find(|mine| mine.name.eq_ignore_ascii_case(&command.name))
    else {
        return (Status::New, command_sub(command));
    };
    let pictures_differ = has_picture(icons, command) && command.icon != mine.icon;
    if mine.sequence != command.sequence {
        // The names tell two commands apart better than what they type.
        let sub = if command.title() != mine.title() {
            yours_is(command.title().to_string(), mine.title().to_string())
        } else {
            yours_is(typed(command), typed(mine))
        };
        (Status::Changed, sub)
    } else if mine.label != command.label || mine.tooltip != command.tooltip || pictures_differ {
        (Status::Changed, crate::tr!("cui-transfer", "command-other"))
    } else {
        (Status::Same, command_sub(command))
    }
}

fn yours_is(theirs: String, mine: String) -> String {
    crate::i18n::plain(crate::tr!(
        "cui-transfer",
        "yours-is",
        theirs = theirs,
        mine = mine
    ))
}

/// How a key or an alias of a file compares with the user's.
fn compare_entry(name: &str, command: &str, have: &BTreeMap<String, String>) -> (Status, String) {
    match have.get(name) {
        None => (Status::New, command.to_string()),
        Some(mine) if mine.eq_ignore_ascii_case(command) => (Status::Same, command.to_string()),
        Some(mine) => (Status::Changed, yours_is(command.to_string(), mine.clone())),
    }
}

impl Transfer {
    /// The chooser for an export of `mine`; every item is ticked. `mine`'s
    /// keys and aliases are only the user's own (see [`own_entries`]).
    pub fn export(mine: Custom) -> Self {
        let mut items = Vec::new();
        for (at, panel) in mine.panels.iter().enumerate() {
            let mut uses: Vec<String> = Vec::new();
            for name in &panel.commands {
                if let Some(index) = find_index(&mine.commands, name) {
                    let name = &mine.commands[index].name;
                    if !uses.contains(name) {
                        uses.push(name.clone());
                    }
                }
            }
            items.push(Item {
                group: Group::Panels,
                at,
                name: panel.title.clone(),
                sub: panel_sub(panel),
                status: Status::Yours,
                on: true,
                uses,
            });
        }
        for (at, command) in mine.commands.iter().enumerate() {
            items.push(Item {
                group: Group::Commands,
                at,
                name: command.name.clone(),
                sub: command_sub(command),
                status: Status::Yours,
                on: true,
                uses: Vec::new(),
            });
        }
        for (group, entries) in [
            (Group::Shortcuts, &mine.shortcuts),
            (Group::Aliases, &mine.aliases),
        ] {
            for (at, (name, command)) in entries.iter().enumerate() {
                items.push(Item {
                    group,
                    at,
                    name: name.clone(),
                    sub: command.clone(),
                    status: Status::Yours,
                    on: true,
                    uses: Vec::new(),
                });
            }
        }
        Transfer {
            import: false,
            source: mine,
            icons: BTreeMap::new(),
            file_name: String::new(),
            items,
            open: [true, false, false, false],
            conflict: Conflict::Replace,
            pictures: true,
        }
    }

    /// The chooser for a read file, each item compared with what the user
    /// has. New and changed items are ticked, those the user has are not.
    pub fn import(file: PanelsFile, file_name: String, have: &Custom) -> Self {
        let PanelsFile {
            panels,
            commands,
            icons,
            shortcuts,
            aliases,
            ..
        } = file;
        let source = Custom {
            panels,
            commands,
            shortcuts,
            aliases,
        };
        let mut items = Vec::new();
        let mut item = |group, at, name: &str, (status, sub): (Status, String), uses| {
            items.push(Item {
                group,
                at,
                name: name.to_string(),
                sub,
                status,
                on: status != Status::Same,
                uses,
            });
        };
        for (at, panel) in source.panels.iter().enumerate() {
            let mut uses: Vec<String> = Vec::new();
            for name in &panel.commands {
                if let Some(index) = find_index(&source.commands, name) {
                    let name = &source.commands[index].name;
                    if !uses.contains(name) {
                        uses.push(name.clone());
                    }
                }
            }
            item(
                Group::Panels,
                at,
                &panel.title,
                compare_panel(panel, &have.panels),
                uses,
            );
        }
        for (at, command) in source.commands.iter().enumerate() {
            item(
                Group::Commands,
                at,
                &command.name,
                compare_command(command, &icons, &have.commands),
                Vec::new(),
            );
        }
        for (at, (key, command)) in source.shortcuts.iter().enumerate() {
            item(
                Group::Shortcuts,
                at,
                key,
                compare_entry(key, command, &have.shortcuts),
                Vec::new(),
            );
        }
        for (at, (alias, command)) in source.aliases.iter().enumerate() {
            item(
                Group::Aliases,
                at,
                alias,
                compare_entry(alias, command, &have.aliases),
                Vec::new(),
            );
        }
        // As in the prototype: panels and commands open, keys and aliases
        // folded under their count.
        let open = [true, true, false, false];
        Transfer {
            import: true,
            source,
            icons,
            file_name,
            items,
            open,
            conflict: Conflict::Replace,
            pictures: true,
        }
    }

    pub fn is_import(&self) -> bool {
        self.import
    }

    pub fn pictures(&self) -> bool {
        self.pictures
    }

    /// The commands ticked panels take along, each with the first such
    /// panel's title.
    fn needed(&self) -> Vec<(&str, &str)> {
        let mut out: Vec<(&str, &str)> = Vec::new();
        for panel in self
            .items
            .iter()
            .filter(|item| item.group == Group::Panels && item.on)
        {
            for name in &panel.uses {
                if !out.iter().any(|(have, _)| have == name) {
                    out.push((name, &panel.name));
                }
            }
        }
        out
    }

    /// The panel that holds item `index` ticked although it is not: a
    /// command a ticked panel uses.
    fn held_by(&self, index: usize) -> Option<String> {
        let item = &self.items[index];
        if item.on || item.group != Group::Commands {
            return None;
        }
        self.needed()
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&item.name))
            .map(|(_, panel)| panel.to_string())
    }

    /// Whether item `index` goes: ticked, or taken along by a panel.
    fn taken(&self, index: usize) -> bool {
        self.items[index].on || self.held_by(index).is_some()
    }

    fn in_group(&self, group: Group) -> impl Iterator<Item = usize> + '_ {
        (0..self.items.len()).filter(move |index| self.items[*index].group == group)
    }

    /// `Some(true)` when all of `group` goes, `Some(false)` when none of it,
    /// `None` when some.
    fn group_mark(&self, group: Group) -> Option<bool> {
        let all = self.in_group(group).count();
        let on = self
            .in_group(group)
            .filter(|index| self.taken(*index))
            .count();
        match on {
            0 => Some(false),
            on if on == all => Some(true),
            _ => None,
        }
    }

    /// Changes the chooser; returns false for the messages it leaves to its
    /// caller (`OtherFile`, `Picked`, `Done`, `Cancel`).
    pub fn update(&mut self, msg: &Msg) -> bool {
        match *msg {
            Msg::Item(index) => {
                if index < self.items.len() && self.held_by(index).is_none() {
                    self.items[index].on = !self.items[index].on;
                }
            }
            Msg::Group(group) => {
                let on = self.group_mark(group) != Some(true);
                let all: Vec<usize> = self.in_group(group).collect();
                for index in all {
                    self.items[index].on = on;
                }
            }
            Msg::Expand(group) => self.open[group as usize] = !self.open[group as usize],
            Msg::Conflict(conflict) => self.conflict = conflict,
            Msg::Pictures(on) => self.pictures = on,
            Msg::OtherFile | Msg::Picked(_) | Msg::Done | Msg::Cancel => return false,
        }
        true
    }

    /// What `conflict` does to a changed item of `group`.
    fn outcome(&self, group: Group) -> Conflict {
        match (self.conflict, group) {
            (Conflict::KeepBoth, Group::Shortcuts | Group::Aliases) => Conflict::KeepMine,
            (conflict, _) => conflict,
        }
    }

    fn badge(&self, item: &Item) -> Option<(String, Color)> {
        match item.status {
            Status::Yours => None,
            Status::New => Some((crate::tr!("cui-transfer", "new"), t::OK())),
            Status::Same => Some((crate::tr!("cui-transfer", "same"), t::FAINT())),
            Status::Changed => Some(match self.outcome(item.group) {
                Conflict::Replace => (crate::tr!("cui-transfer", "replaces"), t::WARN()),
                Conflict::KeepMine => (crate::tr!("cui-transfer", "keeps"), t::FAINT()),
                Conflict::KeepBoth => (crate::tr!("cui-transfer", "copy"), t::OK()),
            }),
        }
    }

    /// The line next to the buttons: what goes into the file, or what the
    /// import does.
    pub fn summary(&self) -> String {
        let taken = |keep: &dyn Fn(&Item) -> bool| {
            (0..self.items.len())
                .filter(|index| self.taken(*index) && keep(&self.items[*index]))
                .count()
        };
        if !self.import {
            let parts: Vec<String> = Group::ALL
                .into_iter()
                .map(|group| (group, taken(&|item| item.group == group)))
                .filter(|(_, count)| *count > 0)
                .map(|(group, count)| group.count(count))
                .collect();
            return if parts.is_empty() {
                crate::tr!("cui-transfer", "nothing")
            } else {
                parts.join(" · ")
            };
        }
        let adds = taken(&|item| item.status == Status::New);
        let changed = |conflict| {
            taken(&|item| item.status == Status::Changed && self.outcome(item.group) == conflict)
        };
        let (replaces, copies, keeps) = (
            changed(Conflict::Replace),
            changed(Conflict::KeepBoth),
            changed(Conflict::KeepMine),
        );
        if adds + replaces + copies == 0 {
            return crate::tr!("cui-transfer", "nothing-to-import");
        }
        let mut parts = vec![crate::tr!("cui-transfer", "adds", count = adds)];
        if replaces > 0 {
            parts.push(crate::tr!(
                "cui-transfer",
                "replaces-count",
                count = replaces
            ));
        }
        if copies > 0 {
            parts.push(crate::tr!("cui-transfer", "copies-count", count = copies));
        }
        if keeps > 0 {
            parts.push(crate::tr!("cui-transfer", "keeps-count", count = keeps));
        }
        crate::i18n::plain(parts.join(" · "))
    }

    /// What the file holds, in one line.
    fn contents(&self) -> String {
        let source = &self.source;
        let mut parts: Vec<String> = [
            (Group::Panels, source.panels.len()),
            (Group::Commands, source.commands.len()),
            (Group::Shortcuts, source.shortcuts.len()),
            (Group::Aliases, source.aliases.len()),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(group, count)| group.count(count))
        .collect();
        if !self.icons.is_empty() {
            parts.push(crate::i18n::plain(crate::tr!(
                "cui-transfer",
                "count-pictures",
                count = self.icons.len()
            )));
        }
        parts.join(" · ")
    }

    /// What an export writes: the ticked items, and the commands ticked
    /// panels use.
    pub fn chosen(&self) -> Custom {
        let mut out = Custom::default();
        for (index, item) in self.items.iter().enumerate() {
            if !self.taken(index) {
                continue;
            }
            let source = &self.source;
            match item.group {
                Group::Panels => out.panels.push(source.panels[item.at].clone()),
                Group::Commands => out.commands.push(source.commands[item.at].clone()),
                Group::Shortcuts => {
                    if let Some((key, command)) = source.shortcuts.iter().nth(item.at) {
                        out.shortcuts.insert(key.clone(), command.clone());
                    }
                }
                Group::Aliases => {
                    if let Some((alias, command)) = source.aliases.iter().nth(item.at) {
                        out.aliases.insert(alias.clone(), command.clone());
                    }
                }
            }
        }
        out
    }

    /// `have` with the ticked items of the file in it. A changed item is
    /// replaced, left out or (a panel, a command) added under another name,
    /// as the conflict choice says; the file's panels, keys and aliases then
    /// mean the renamed command. The pictures are copied; a command whose
    /// picture is not in the file keeps the user's. `free` says whether
    /// nothing else answers to a command name.
    pub fn apply(&self, have: &Custom, free: impl Fn(&str) -> bool) -> Custom {
        let mut out = have.clone();
        let mut renamed: Vec<(String, String)> = Vec::new();
        let wanted = |group: Group| {
            (0..self.items.len()).filter(move |index| {
                let item = &self.items[*index];
                item.group == group
                    && item.status != Status::Same
                    && self.taken(*index)
                    && !(item.status == Status::Changed
                        && self.outcome(group) == Conflict::KeepMine)
            })
        };
        for index in wanted(Group::Commands) {
            let item = &self.items[index];
            let mut command = self.source.commands[item.at].clone();
            let mine = find_index(&out.commands, &command.name);
            command.icon = match command
                .icon
                .take()
                .and_then(|file| copied(&self.icons, &file))
            {
                Some(file) => Some(file),
                None if !has_picture(&self.icons, &self.source.commands[item.at]) => {
                    mine.and_then(|at| out.commands[at].icon.clone())
                }
                None => None,
            };
            match (item.status, mine) {
                (Status::Changed, Some(at)) if self.conflict == Conflict::Replace => {
                    out.commands[at] = command;
                }
                (Status::Changed, Some(_)) => {
                    let name = (2..)
                        .map(|n| format!("{}_{n}", command.name))
                        .find(|name| find_index(&out.commands, name).is_none() && free(name))
                        .unwrap_or_default();
                    renamed.push((command.name.clone(), name.clone()));
                    command.name = name;
                    out.commands.push(command);
                }
                _ => out.commands.push(command),
            }
        }
        let follow = |command: &str| {
            renamed
                .iter()
                .find(|(from, _)| from.eq_ignore_ascii_case(command))
                .map_or_else(|| command.to_string(), |(_, to)| to.clone())
        };
        for index in wanted(Group::Panels) {
            let item = &self.items[index];
            let mut panel = self.source.panels[item.at].clone();
            for command in &mut panel.commands {
                *command = follow(command);
            }
            let mine = out.panels.iter().position(|mine| mine.title == panel.title);
            match (item.status, mine) {
                (Status::Changed, Some(at)) if self.conflict == Conflict::Replace => {
                    out.panels[at] = panel;
                }
                (Status::Changed, Some(_)) => {
                    panel.title = (2..)
                        .map(|n| format!("{} ({n})", panel.title))
                        .find(|title| !out.panels.iter().any(|mine| mine.title == *title))
                        .unwrap_or_default();
                    out.panels.push(panel);
                }
                _ => out.panels.push(panel),
            }
        }
        for index in wanted(Group::Shortcuts) {
            if let Some((key, command)) = self.source.shortcuts.iter().nth(self.items[index].at) {
                out.shortcuts.insert(key.clone(), follow(command));
            }
        }
        for index in wanted(Group::Aliases) {
            if let Some((alias, command)) = self.source.aliases.iter().nth(self.items[index].at) {
                out.aliases.insert(alias.clone(), follow(command));
            }
        }
        out
    }
}

fn msg(m: Msg) -> Message {
    Message::RibbonCustomize(WindowMsg::Transfer(m))
}

fn group_view<'a>(transfer: &'a Transfer, group: Group) -> Option<Element<'a, Message>> {
    let indices: Vec<usize> = transfer.in_group(group).collect();
    // An empty group still shows, dimmed, at "0 of 0".
    let none = indices.is_empty();
    let ink = |c: Color| if none { t::DISABLED() } else { c };
    let on = indices
        .iter()
        .filter(|index| transfer.taken(**index))
        .count();
    let mark = match transfer.group_mark(group) {
        _ if none => Mark::Off,
        Some(true) => Mark::On,
        Some(false) => Mark::Off,
        None => Mark::Some,
    };
    let open = transfer.open[group as usize];
    let hint = match (group, transfer.import) {
        (Group::Shortcuts, false) => crate::tr!("cui-transfer", "shortcuts-hint"),
        (Group::Aliases, false) => crate::tr!("cui-transfer", "aliases-hint"),
        _ => String::new(),
    };
    let header = row![
        check(mark, (!none).then(|| msg(Msg::Group(group)))),
        button(
            row![
                t::ui_icon(group.icon(), 16.0, ink(t::MUTED())),
                text(group.title()).size(14).color(ink(t::TEXT())),
                text(hint).size(12).color(ink(t::FAINT())),
                Space::new().width(Length::Fill),
                text(crate::i18n::plain(crate::tr!(
                    "cui-transfer",
                    "of",
                    on = on,
                    all = indices.len()
                )))
                .size(12)
                .color(ink(t::MUTED())),
                t::ui_icon(
                    if open && !none {
                        t::art::DOWN
                    } else {
                        t::art::CHEVRON_RIGHT
                    },
                    14.0,
                    ink(t::MUTED())
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([6, 8])
        .on_press_maybe((!none).then(|| msg(Msg::Expand(group))))
        .style(t::plain),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let mut block = column![header].spacing(0);
    if open && !none {
        for index in indices {
            let item = &transfer.items[index];
            let held = transfer.held_by(index);
            let (mark, press) = match held {
                Some(_) => (Mark::Locked, None),
                None if item.on => (Mark::On, Some(msg(Msg::Item(index)))),
                None => (Mark::Off, Some(msg(Msg::Item(index)))),
            };
            let mut line = row![
                Space::new().width(30),
                check(mark, press.clone()),
                text(item.name.clone())
                    .size(13)
                    .font(if group == Group::Panels {
                        iced::Font::DEFAULT
                    } else {
                        iced::Font::MONOSPACE
                    }),
                text(item.sub.clone())
                    .size(12)
                    .color(t::MUTED())
                    .width(Length::Fill)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .ellipsis(iced::widget::text::Ellipsis::End),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if let Some(panel) = held {
                line = line.push(
                    text(crate::i18n::plain(crate::tr!(
                        "cui-transfer",
                        "used-by",
                        panel = panel
                    )))
                    .size(12)
                    .color(t::FAINT())
                    .wrapping(iced::widget::text::Wrapping::None),
                );
            }
            if let Some((label, color)) = transfer.badge(item) {
                let dim = !transfer.taken(index);
                line = line.push(pill(label, if dim { t::FAINT() } else { color }));
            }
            block = block.push(
                button(line)
                    .width(Length::Fill)
                    .padding([5, 8])
                    .on_press_maybe(press)
                    .style(t::plain),
            );
        }
    }
    Some(block.into())
}

/// The chooser: a card over the dimmed window. `_height` is unused: the
/// card has the prototype's fixed size.
pub fn view<'a>(transfer: &'a Transfer, _height: Length) -> Element<'a, Message> {
    let exporting = !transfer.import;
    let title = if exporting {
        crate::tr!("cui-transfer", "export-title")
    } else {
        crate::tr!("cui-transfer", "import-title")
    };
    let lead: Element<'a, Message> = if exporting {
        text(crate::tr!("cui-transfer", "export-lead"))
            .size(13)
            .color(t::MUTED())
            .into()
    } else {
        let name = if transfer.file_name.is_empty() {
            crate::tr!("cui-transfer", "no-file-name")
        } else {
            transfer.file_name.clone()
        };
        container(
            row![
                t::ui_icon(t::art::FILE, 18.0, t::MUTED()),
                column![
                    text(name).size(13),
                    text(transfer.contents()).size(12).color(t::MUTED()),
                ]
                .spacing(2)
                .width(Length::Fill),
                t::secondary_button(
                    crate::tr!("cui-transfer", "other-file"),
                    Some(msg(Msg::OtherFile))
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([10, 14])
        .style(t::well_style)
        .into()
    };

    let mut tree = column![].spacing(6);
    for group in Group::ALL {
        if let Some(block) = group_view(transfer, group) {
            tree = tree.push(block);
        }
    }

    let options: Element<'a, Message> = if exporting {
        column![
            row![
                column![
                    text(crate::tr!("cui-transfer", "pictures")).size(13),
                    text(crate::tr!("cui-transfer", "pictures-hint"))
                        .size(12)
                        .color(t::MUTED()),
                ]
                .spacing(2)
                .width(Length::Fill),
                t::toggle(transfer.pictures, |on| msg(Msg::Pictures(on))),
            ]
            .align_y(Alignment::Center),
            row![
                t::ui_icon(t::art::HELP, 14.0, t::FAINT()),
                text(crate::tr!("cui-transfer", "lisp-note"))
                    .size(12)
                    .color(t::FAINT()),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .into()
    } else {
        const CHOICES: [Conflict; 3] = [Conflict::Replace, Conflict::KeepMine, Conflict::KeepBoth];
        let picked = CHOICES
            .iter()
            .position(|c| *c == transfer.conflict)
            .unwrap_or(0);
        row![
            column![
                text(crate::tr!("cui-transfer", "conflict")).size(13),
                text(crate::tr!("cui-transfer", "conflict-hint"))
                    .size(12)
                    .color(t::MUTED()),
            ]
            .spacing(2)
            .width(Length::Fill),
            t::choice(
                vec![
                    crate::tr!("cui-transfer", "replace-mine"),
                    crate::tr!("cui-transfer", "keep-mine"),
                    crate::tr!("cui-transfer", "keep-both"),
                ],
                picked,
                |i| msg(Msg::Conflict(CHOICES[i])),
            ),
        ]
        .align_y(Alignment::Center)
        .into()
    };

    let go = if exporting {
        crate::tr!("cui-transfer", "export")
    } else {
        crate::tr!("cui-transfer", "import")
    };
    let card = container(
        column![
            t::popup_title(
                if exporting {
                    t::art::UPLOAD
                } else {
                    t::art::DOWNLOAD
                },
                title,
                crate::tr!("cui-transfer", "close"),
                msg(Msg::Cancel),
            ),
            lead,
            container(
                scrollable(container(tree).padding(iced::Padding {
                    right: 12.0,
                    ..Default::default()
                }))
                .direction(iced::widget::scrollable::Direction::Vertical(t::thin_bar()))
                .style(t::scroll_style)
            )
            .padding(8)
            .height(Length::Fill)
            .style(t::well_style),
            options,
            row![
                text(transfer.summary())
                    .size(12)
                    .color(t::MUTED())
                    .width(Length::Fill),
                t::secondary_button(crate::tr!("cui-transfer", "cancel"), Some(msg(Msg::Cancel))),
                t::primary_button(go, Some(crate::ui::style::form::on_enter(msg(Msg::Done)))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
    .width(Length::Fixed(640.0))
    .height(Length::Fixed(600.0))
    .padding(22)
    .style(t::popup_style);
    t::popup(card)
}

#[cfg(test)]
mod tests {
    use super::super::ribbon_customize::{file_to_string, panels_from_str};
    use super::*;

    fn command(name: &str, sequence: &str) -> UserCommand {
        UserCommand {
            name: name.into(),
            sequence: sequence.into(),
            ..Default::default()
        }
    }

    fn panel(title: &str, commands: &[&str]) -> CustomPanel {
        CustomPanel {
            title: title.into(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn mine() -> Custom {
        Custom {
            panels: vec![
                panel("Tools", &["LINE", "MYGRID"]),
                panel("Other", &["MYRING"]),
            ],
            commands: vec![
                command("MYGRID", "ARRAY"),
                command("MYRING", "CIRCLE"),
                command("SOLO", "ERASE"),
            ],
            shortcuts: map(&[("CTRL+F9", "MYGRID")]),
            aliases: map(&[("MG", "MYGRID"), ("RR", "MYROUND")]),
        }
    }

    fn index(transfer: &Transfer, group: Group, name: &str) -> usize {
        transfer
            .items
            .iter()
            .position(|item| item.group == group && item.name == name)
            .unwrap()
    }

    fn names(commands: &[UserCommand]) -> Vec<String> {
        commands
            .iter()
            .map(|c| format!("{}={}", c.name, c.sequence))
            .collect()
    }

    #[test]
    fn own_entries_are_the_added_and_changed_ones() {
        let defaults = map(&[("F1", "HELP"), ("F2", "COMMANDHISTORY")]);
        let have = map(&[("F1", "help"), ("F2", "MYGRID"), ("CTRL+F9", "MYRING")]);
        assert_eq!(
            own_entries(have, &defaults),
            map(&[("F2", "MYGRID"), ("CTRL+F9", "MYRING")])
        );
    }

    /// A ticked panel takes its commands along: they cannot be cleared
    /// while it is ticked, and are free again once it is cleared.
    #[test]
    fn a_panel_takes_its_commands_along() {
        let mut transfer = Transfer::export(mine());
        let grid = index(&transfer, Group::Commands, "MYGRID");
        let tools = index(&transfer, Group::Panels, "Tools");
        assert_eq!(transfer.items[tools].uses, ["MYGRID"]);
        transfer.update(&Msg::Group(Group::Commands));
        assert!(transfer
            .items
            .iter()
            .all(|item| item.group != Group::Commands || !item.on));
        assert_eq!(transfer.held_by(grid).as_deref(), Some("Tools"));
        assert!(transfer.taken(grid));
        // Locked: a press does nothing.
        transfer.update(&Msg::Item(grid));
        assert!(!transfer.items[grid].on && transfer.taken(grid));
        let chosen = transfer.chosen();
        assert_eq!(names(&chosen.commands), ["MYGRID=ARRAY", "MYRING=CIRCLE"]);
        assert_eq!(transfer.group_mark(Group::Commands), None);

        transfer.update(&Msg::Item(tools));
        assert!(!transfer.taken(grid));
        assert_eq!(names(&transfer.chosen().commands), ["MYRING=CIRCLE"]);
        assert_eq!(chosen.shortcuts, mine().shortcuts);
    }

    #[test]
    fn the_export_summary_counts_what_goes() {
        let mut transfer = Transfer::export(mine());
        assert_eq!(
            transfer.summary(),
            "2 panels · 3 commands · 1 shortcut · 2 aliases"
        );
        transfer.update(&Msg::Group(Group::Aliases));
        transfer.update(&Msg::Item(index(&transfer, Group::Panels, "Other")));
        transfer.update(&Msg::Group(Group::Commands));
        assert_eq!(transfer.summary(), "1 panel · 1 command · 1 shortcut");
        transfer.update(&Msg::Item(index(&transfer, Group::Panels, "Tools")));
        transfer.update(&Msg::Group(Group::Shortcuts));
        assert_eq!(transfer.summary(), "Nothing chosen");
    }

    /// A file's item is new, changed (with what differs) or one the user
    /// has; only new and changed ones are ticked.
    fn sample() -> (Transfer, Custom) {
        let theirs = Custom {
            panels: vec![
                panel("Tools", &["LINE", "MYGRID", "MYRING"]),
                panel("Survey", &["SURVPT"]),
                panel("Other", &["MYRING"]),
            ],
            commands: vec![
                command("MYGRID", "ARRAY"),
                command("MYRING", "CIRCLE;12"),
                command("SURVPT", "POINT"),
            ],
            shortcuts: map(&[("CTRL+F9", "MYGRID"), ("CTRL+F10", "SURVPT")]),
            aliases: map(&[("RR", "ROTATE"), ("SP", "SURVPT")]),
        };
        let text = file_to_string(
            &theirs.panels,
            &theirs.commands,
            &theirs.shortcuts,
            &theirs.aliases,
            true,
        );
        let file = panels_from_str(&text).unwrap();
        (
            Transfer::import(file, "office.json".into(), &mine()),
            theirs,
        )
    }

    #[test]
    fn an_import_compares_each_item_with_the_users() {
        let (transfer, _) = sample();
        let status = |group, name| {
            let item = &transfer.items[index(&transfer, group, name)];
            (item.status, item.on, item.sub.clone())
        };
        assert_eq!(
            status(Group::Panels, "Tools"),
            (Status::Changed, true, "3 commands, yours has 2".into())
        );
        assert_eq!(status(Group::Panels, "Survey").0, Status::New);
        assert_eq!(
            status(Group::Panels, "Other"),
            (Status::Same, false, "1 command".into())
        );
        assert_eq!(status(Group::Commands, "MYGRID").0, Status::Same);
        assert_eq!(
            status(Group::Commands, "MYRING"),
            (Status::Changed, true, "CIRCLE 12, yours is CIRCLE".into())
        );
        assert_eq!(status(Group::Commands, "SURVPT").0, Status::New);
        assert_eq!(status(Group::Shortcuts, "CTRL+F9").0, Status::Same);
        assert_eq!(status(Group::Shortcuts, "CTRL+F10").0, Status::New);
        assert_eq!(
            status(Group::Aliases, "RR"),
            (Status::Changed, true, "ROTATE, yours is MYROUND".into())
        );
        assert_eq!(
            transfer.contents(),
            "3 panels · 3 commands · 2 shortcuts · 2 aliases"
        );
    }

    #[test]
    fn the_conflict_choice_decides_what_a_changed_item_does() {
        let (mut transfer, _) = sample();
        let have = mine();
        assert_eq!(transfer.summary(), "Adds 4 · replaces 3");
        let out = transfer.apply(&have, |_| true);
        assert_eq!(
            out.panels,
            [
                panel("Tools", &["LINE", "MYGRID", "MYRING"]),
                panel("Other", &["MYRING"]),
                panel("Survey", &["SURVPT"]),
            ]
        );
        assert_eq!(
            names(&out.commands),
            [
                "MYGRID=ARRAY",
                "MYRING=CIRCLE;12",
                "SOLO=ERASE",
                "SURVPT=POINT"
            ]
        );
        assert_eq!(
            out.shortcuts,
            map(&[("CTRL+F9", "MYGRID"), ("CTRL+F10", "SURVPT")])
        );
        assert_eq!(
            out.aliases,
            map(&[("MG", "MYGRID"), ("RR", "ROTATE"), ("SP", "SURVPT")])
        );

        transfer.update(&Msg::Conflict(Conflict::KeepMine));
        assert_eq!(transfer.summary(), "Adds 4 · keeps 3 of yours");
        let out = transfer.apply(&have, |_| true);
        assert_eq!(out.panels[0], have.panels[0]);
        assert_eq!(names(&out.commands)[1], "MYRING=CIRCLE");
        assert_eq!(out.aliases["RR"], "MYROUND");

        transfer.update(&Msg::Conflict(Conflict::KeepBoth));
        assert_eq!(transfer.summary(), "Adds 4 · copies 2 · keeps 1 of yours");
        let out = transfer.apply(&have, |name| name != "MYRING_2");
        assert_eq!(
            names(&out.commands),
            [
                "MYGRID=ARRAY",
                "MYRING=CIRCLE",
                "SOLO=ERASE",
                "MYRING_3=CIRCLE;12",
                "SURVPT=POINT"
            ]
        );
        assert_eq!(out.panels[0], have.panels[0]);
        // The copy of the file's panel means the copy of its command.
        assert_eq!(
            out.panels[2],
            panel("Tools (2)", &["LINE", "MYGRID", "MYRING_3"])
        );
        assert_eq!(out.aliases["RR"], "MYROUND");
    }

    /// Only ticked items are imported; a panel takes its commands along.
    #[test]
    fn an_import_takes_only_the_ticked_items() {
        let (mut transfer, _) = sample();
        let have = mine();
        for group in Group::ALL {
            transfer.update(&Msg::Group(group));
            if transfer.group_mark(group) != Some(false) {
                transfer.update(&Msg::Group(group));
            }
        }
        assert_eq!(transfer.summary(), "Nothing to import");
        assert_eq!(transfer.apply(&have, |_| true), have);
        transfer.update(&Msg::Item(index(&transfer, Group::Panels, "Survey")));
        assert_eq!(transfer.summary(), "Adds 2");
        let out = transfer.apply(&have, |_| true);
        assert_eq!(out.panels.len(), 3);
        assert_eq!(names(&out.commands).last().unwrap(), "SURVPT=POINT");
        assert_eq!(out.shortcuts, have.shortcuts);
    }

    /// A file written before keys and aliases still reads, and one with
    /// them reads back as written.
    #[test]
    fn the_file_round_trips_and_old_files_still_load() {
        let have = mine();
        let text = file_to_string(
            &have.panels,
            &have.commands,
            &have.shortcuts,
            &have.aliases,
            false,
        );
        let file = panels_from_str(&text).unwrap();
        assert!(text.contains("\"version\": 3"), "{text}");
        assert_eq!(
            (&file.panels, &file.commands, &file.shortcuts, &file.aliases),
            (&have.panels, &have.commands, &have.shortcuts, &have.aliases)
        );
        let old = r#"{"format":"opencad-ribbon-panels","version":2,
            "panels":[{"title":"A","commands":["MARK"]}],
            "commands":[{"name":"MARK","sequence":"LINE"}]}"#;
        let file = panels_from_str(old).unwrap();
        assert_eq!(file.commands, [command("MARK", "LINE")]);
        assert!(file.shortcuts.is_empty() && file.aliases.is_empty());
        let keys = r#"{"format":"opencad-ribbon-panels","version":3,"panels":[],
            "shortcuts":{"shift+ctrl+r":" myring ","":"X","F5":""},
            "aliases":{" mg ":"mygrid","A B":"LINE"}}"#;
        let file = panels_from_str(keys).unwrap();
        assert_eq!(file.shortcuts, map(&[("CTRL+SHIFT+R", "MYRING")]));
        assert_eq!(file.aliases, map(&[("MG", "MYGRID")]));
    }
}
