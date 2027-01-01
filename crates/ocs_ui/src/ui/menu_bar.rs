//! Classic pull-down menus above the ribbon (MENUBAR 1). Every entry runs a
//! command, so the menus stay a view of the command set rather than a second
//! implementation of it.

use crate::ui::cui;
use crate::ui::menu_keys::{Key, Letter};
use crate::ui::message::Message;
use crate::ui::runnable::runs;
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
use crate::ui::toolbars::{self, menu::Group};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Widget};
use iced::advanced::{mouse, overlay, renderer, Shell};
use iced::widget::{button, container, mouse_area, row, text, Space};
use iced::{
    Background, Border, Element, Event, Fill, Length, Rectangle, Renderer, Shadow, Size, Theme,
    Vector,
};
use iced_aw::menu::{DrawPath, Item, Menu, MenuBar};

/// Height of the menu row, and of a menu title in it.
const ROW_H: f32 = 25.0;
const TITLE_H: f32 = 20.0;

use crate::ui::messages::TabMsg;

/// Where the classic pull-down menus show (MENUBAR 1). Kept with the menu
/// bar, so the views that offer the choice need nothing from the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MenuBarPosition {
    /// In the app's title bar, as long as the window holds them there;
    /// otherwise in a row of their own.
    TitleBar,
    /// In a row of their own under the title bar.
    #[default]
    OwnRow,
}

/// The key that closes the active drawing, a key of the platform's rather
/// than of the customization (`PLATFORM_BINDINGS`).
pub const CLOSE_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd+W"
} else {
    "Ctrl+F4"
};

/// The menus in effect and the toolbars the generated Toolbars submenu
/// lists. The app keeps it (in the ribbon) and makes a new one when the
/// customization changes.
#[derive(Clone, Debug)]
pub struct MenuSet {
    menus: Vec<cui::Menu>,
    /// The listable toolbars, per customization group.
    toolbars: Vec<Group>,
    /// The first key of each command (by its id, lower case).
    keys: rustc_hash::FxHashMap<String, String>,
    /// The labels with DIESEL in them (see [`diesel_labels`]).
    diesel: Vec<String>,
    /// The Command List, for the command search.
    commands: Vec<ListedCommand>,
    /// Counts the changes, so cached rows are rebuilt.
    generation: u64,
}

impl Default for MenuSet {
    /// The shipped customization's menus.
    fn default() -> Self {
        Self::new(cui::main_cui(), 0)
    }
}

impl MenuSet {
    /// The menus of `file` (the customization in effect); `generation`
    /// counts the sets made, so each new one is told apart.
    pub fn new(file: &cui::CuiFile, generation: u64) -> Self {
        let mut keys = rustc_hash::FxHashMap::default();
        for accelerator in file.accelerators.iter().filter(|a| !a.key.is_empty()) {
            keys.entry(accelerator.command.to_ascii_lowercase())
                .or_insert_with(|| shown_key(&accelerator.key));
        }
        // A command of a loaded file that does what a key already runs shows
        // that key (its own Save, Ctrl+S).
        let aliases = crate::command::aliases::default_map();
        let runs = |command: &cui::command::CommandDef| {
            let macro_ = cui::xml::wrapped_macro(&command.macro_).unwrap_or(&command.macro_);
            let line = cui::xml::macro_as_line(macro_)?
                .trim_start_matches('\'')
                .to_ascii_uppercase();
            let line = aliases.get(&line).cloned().unwrap_or(line);
            (!line.is_empty()).then_some(line)
        };
        let mut by_line = rustc_hash::FxHashMap::default();
        for accelerator in file.accelerators.iter().filter(|a| !a.key.is_empty()) {
            if let Some(line) = file.command(&accelerator.command).and_then(runs) {
                by_line
                    .entry(line)
                    .or_insert_with(|| accelerator.key.clone());
            }
        }
        for command in &file.commands {
            if let Some(key) = runs(command).and_then(|line| by_line.get(&line)) {
                keys.entry(command.id.to_ascii_lowercase())
                    .or_insert_with(|| key.clone());
            }
        }
        // Close shows the platform's key unless the file gives it one.
        keys.entry("close".to_string())
            .or_insert_with(|| CLOSE_KEY.to_string());
        Self {
            diesel: diesel_labels(&file.menus),
            menus: file.menus.clone(),
            toolbars: toolbars::menu::groups(file, &[]),
            commands: listed_commands(file),
            keys,
            generation,
        }
    }

    /// The menus workspace `name` of the customization in effect shows, in
    /// its order (every menu when it lists none), replacing this set.
    pub fn next_for(&self, cui: &cui::merge::Cui, name: &str) -> Self {
        let file = cui.resolved();
        let mut set = Self::new(file, self.generation + 1);
        set.toolbars = toolbars::menu::groups(file, &cui.partial_groups());
        if let Some(ids) = file.workspace(name).and_then(cui::Workspace::shown_menus) {
            set.menus = ids
                .into_iter()
                .filter_map(|id| file.menu(id).cloned())
                .collect();
            set.diesel = diesel_labels(&set.menus);
        }
        set
    }

    /// The pull-down menus, in menu-bar order.
    pub fn menus(&self) -> &[cui::Menu] {
        &self.menus
    }

    /// The menus' labels with DIESEL in them, each once: the app evaluates
    /// them for [`MenuContext::diesel`].
    pub fn diesel(&self) -> &[String] {
        &self.diesel
    }

    /// The commands of the Command List, those OCS lacks too.
    pub fn commands(&self) -> &[ListedCommand] {
        &self.commands
    }

    /// The key a menu row of command `id` shows, if it has one.
    pub fn key_of(&self, id: &str) -> Option<&str> {
        self.keys.get(&id.to_ascii_lowercase()).map(String::as_str)
    }
}

/// A key as the menus show it, however its file writes it: `SHIFT+CTRL+A` →
/// `Ctrl+Shift+A`.
fn shown_key(key: &str) -> String {
    let order = |part: &str| {
        ["Ctrl", "Shift", "Alt"]
            .into_iter()
            .position(|name| name.eq_ignore_ascii_case(part.trim()))
    };
    let Some((held, last)) = key.rsplit_once('+').filter(|(_, last)| !last.is_empty()) else {
        return key.to_string();
    };
    let Some(mut held) = held.split('+').map(order).collect::<Option<Vec<_>>>() else {
        return key.to_string();
    };
    held.sort_unstable();
    held.into_iter()
        .map(|at| ["Ctrl+", "Shift+", "Alt+"][at])
        .chain([last.trim()])
        .collect()
}

/// A menu's or item's title as shown: a shipped one translated, without the
/// `&` that marks its mnemonic.
pub fn shown_title(title: &str) -> String {
    crate::t!(&plain_title(title)).into_owned()
}

/// `title` without its DIESEL, a key written behind it and the `&` that
/// marks its mnemonic: the
/// English text it is translated by.
pub fn plain_title(title: &str) -> String {
    cui::xml::without_key(&cui::xml::without_diesel(title))
        .replace("&&", "\u{1}")
        .replace('&', "")
        .replace('\u{1}', "&")
}

/// Where in `shown` (the title as shown, perhaps translated) the letter is
/// that the `&` in `title` marks; `None` when it has no such letter.
fn marked_at(title: &str, shown: &str) -> Option<usize> {
    let letter = access_letter(title, shown)?;
    let is_letter = |c: char| c.to_uppercase().next() == Some(letter);
    let plain = cui::xml::without_diesel(title);
    let before = plain
        .split_once('&')
        .map_or("", |(before, _)| before.trim_start_matches(['!', '.', '~']));
    // Untranslated: the very letter behind the `&`.
    shown
        .strip_prefix(before)
        .filter(|rest| rest.chars().next().is_some_and(is_letter))
        .map(|_| before.len())
        .or_else(|| {
            shown
                .char_indices()
                .find(|(_, c)| is_letter(*c))
                .map(|(i, _)| i)
        })
}

/// Where in a menu's title as shown the letters of its key tip `code` are:
/// the marked letter, then the others in turn. `None` when it lacks one.
pub fn code_marks(title: &str, shown: &str, code: &str) -> Option<Vec<usize>> {
    let mut marks: Vec<usize> = Vec::new();
    for want in code.chars() {
        let is_it = |c: char| c.to_uppercase().next() == Some(want);
        let marked = marked_at(title, shown)
            .filter(|_| marks.is_empty())
            .filter(|&at| shown[at..].chars().next().is_some_and(is_it));
        let at = marked.or_else(|| {
            shown
                .char_indices()
                .find(|(i, c)| is_it(*c) && !marks.contains(i))
                .map(|(i, _)| i)
        })?;
        marks.push(at);
    }
    Some(marks)
}

/// `label` with the letters at `marks` underlined.
fn underlined<'a>(label: String, marks: &[usize], size: f32) -> Element<'a, Message> {
    if marks.is_empty() {
        return text(label).size(size).into();
    }
    let spans: Vec<iced::widget::text::Span<'a, ()>> = label
        .char_indices()
        .map(|(i, c)| iced::widget::span(c.to_string()).underline(marks.contains(&i)))
        .collect();
    iced::widget::rich_text(spans).size(size).into()
}

/// The letter the `&` in `title` marks, upper case, when `shown` (the title
/// as shown, perhaps translated) still has it; else the menu gives the row
/// a letter of its own.
pub fn access_letter(title: &str, shown: &str) -> Option<char> {
    let plain = cui::xml::without_diesel(title).replace("&&", "");
    let letter = plain
        .split_once('&')
        .and_then(|(_, rest)| rest.chars().next())?
        .to_uppercase()
        .next()?;
    shown
        .chars()
        .any(|c| c.to_uppercase().next() == Some(letter))
        .then_some(letter)
}

/// The labels of `menus` with DIESEL in them (`$(if,$(getvar,GRIDMODE),!.)&Grid`),
/// each once.
fn diesel_labels(menus: &[cui::Menu]) -> Vec<String> {
    fn walk(items: &[cui::MenuItem], out: &mut Vec<String>) {
        for item in items {
            let title = match item {
                cui::MenuItem::Item(tool) => &tool.title,
                cui::MenuItem::Sub(sub) => {
                    walk(&sub.items, out);
                    &sub.title
                }
                _ => continue,
            };
            if title.contains("$(") && !out.contains(title) {
                out.push(title.clone());
            }
        }
    }
    let mut out = Vec::new();
    for menu in menus {
        walk(&menu.items, &mut out);
    }
    out
}

/// A label as shown and its marks: its DIESEL's value when `diesel` has
/// one (a value that could not be worked out leaves the DIESEL out), then
/// `!.` before the text ticks the item and `~` greys it out.
fn marked_title(title: &str, diesel: &[(String, String)]) -> (String, bool, bool) {
    let value = diesel
        .iter()
        .find(|(raw, _)| raw == title)
        .map(|(_, value)| value.clone());
    let (rest, ticked, greyed) = marks_of(title, value);
    (shown_title(&rest), ticked, greyed)
}

/// Label `title` without its DIESEL and the marks that made, and whether
/// they tick it and grey it out; `value` is what its DIESEL works out to.
pub fn marks_of(title: &str, value: Option<String>) -> (String, bool, bool) {
    let mut rest = match value.filter(|value| !value.contains("$?")) {
        Some(value) => value,
        None => cui::xml::without_diesel(title).into_owned(),
    };
    let (mut ticked, mut greyed) = (false, false);
    loop {
        if let Some(after) = rest.strip_prefix("!.") {
            ticked = true;
            rest = after.to_string();
        } else if let Some(after) = rest.strip_prefix('~') {
            greyed = true;
            rest = after.to_string();
        } else {
            break;
        }
    }
    (rest, ticked, greyed)
}

/// Whether the Start tab keeps menu `menu`: it has no drawing for the
/// others.
fn start_menu(menu: &cui::Menu) -> bool {
    START_MENUS.contains(&menu.alias.to_ascii_lowercase().as_str())
}

const ENTRY_H: f32 = km::MENU_ITEM_H;
const ICON: f32 = crate::ui::style::ribbon_metrics::SMALL_ICON;
/// A row's label and the shortcut and aliases at its end.
const LABEL_SIZE: f32 = ui_text::UI;
const TAIL_SIZE: f32 = ui_text::UI;
/// Gap between a row's parts, its side padding, the least gap before the
/// shortcut, and the submenu arrow.
const ROW_SPACING: f32 = 8.0;
const ROW_PAD: f32 = km::MENU_PAD_X;
const TAIL_GAP: f32 = 8.0;
/// How far a letter's underline is below the middle of its row, as a part
/// of the text size: just under the baseline.
const UNDERLINE_BELOW: f32 = 0.45;
const ARROW: f32 = km::CARET;
/// The menus the Start tab keeps: it has no drawing for the others.
const START_MENUS: [&str; 3] = ["mnfile", "mnwindow", "mnhelp"];

/// What the menus gray out and check now, by command line: the state of
/// the drawing, not of OCS's command set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MenuState {
    /// Lines that do nothing now (VPAREAS with no viewport area to show).
    pub disabled: Vec<&'static str>,
    /// Lines whose setting is on: their row shows a check.
    pub checked: Vec<&'static str>,
}

impl MenuState {
    fn disabled(&self, line: &str) -> bool {
        self.disabled.contains(&line)
    }

    fn checked(&self, line: &str) -> bool {
        self.checked.contains(&line)
    }
}

/// What the menu bar shows besides its fixed menus.
pub struct MenuContext<'a> {
    /// The open drawings the Window menu lists: tab index and name.
    pub drawings: Vec<(usize, String)>,
    /// The command aliases (alias → command), shown after the shortcuts.
    pub aliases: &'a rustc_hash::FxHashMap<String, String>,
    /// The Start tab is on show: only File, Window and Help.
    pub is_start: bool,
    /// The toolbars on show (aliases): ticked in the Toolbars submenu.
    pub shown_toolbars: Vec<String>,
    /// The menus in effect.
    pub set: &'a MenuSet,
    /// The DIESEL labels (see [`diesel_labels`]) and their values now.
    pub diesel: Vec<(String, String)>,
    /// The height the menus can hang down in: a longer list ends in More.
    pub room: f32,
    /// The menu Alt+letter or its key tip opens (index in `set`), once for
    /// each new number beside it.
    pub open: Option<(usize, u64)>,
    /// While the key tips show: the letters underlined in each menu's title
    /// (index in `set`, places in the title as shown).
    pub marks: Vec<(usize, Vec<usize>)>,
    /// The rows grayed out or checked now.
    pub state: MenuState,
}

/// The menu bar, one pull-down per menu, as a row across the window.
pub fn view<'a>(context: MenuContext<'_>) -> Element<'a, Message> {
    menus(context, Fill)
}

/// The menu bar as wide as its menus, for the app's title bar, where the
/// rest of the row moves the window.
pub fn view_inline<'a>(context: MenuContext<'_>) -> Element<'a, Message> {
    menus(context, iced::Length::Shrink)
}

fn menus<'a>(context: MenuContext<'_>, width: iced::Length) -> Element<'a, Message> {
    let set = context.set;
    let menus = menu_rows(
        set,
        context.aliases,
        &context.shown_toolbars,
        &context.diesel,
        &context.state,
    );
    // The menus on show, by their index in `set`.
    let mut shown = Vec::new();
    let (roots, keys): (Vec<_>, Vec<_>) = set
        .menus
        .iter()
        .zip(menus.iter())
        .enumerate()
        .filter(|(_, (def, _))| !context.is_start || start_menu(def))
        .map(|(index, (def, rows))| {
            shown.push(index);
            let mut extra = Vec::new();
            if def.alias.eq_ignore_ascii_case("mnWindow") && !context.drawings.is_empty() {
                extra.push(Row::Sep);
                extra.extend(context.drawings.iter().enumerate().map(|(n, (tab, name))| {
                    Row::Cmd {
                        icon: None,
                        label: format!("{} {name}", n + 1),
                        tail: String::new(),
                        on_press: Some(Box::new(Message::Tab(TabMsg::Switch(*tab)))),
                        key: None,
                    }
                }));
            }
            let rows: Vec<&Row> = rows.iter().chain(&extra).collect();
            // The menu hangs from under its title.
            let top = TITLE_H + 1.0;
            let (menu, keys) = menu(
                &rows,
                0.0,
                rows_within(context.room - top),
                top,
                context.room,
            );
            let item = Item::with_menu(
                Title::new(crate::ui::ribbon::menu_title_anchor(
                    index,
                    container(underlined(
                        shown_title(&def.title),
                        context
                            .marks
                            .iter()
                            .find(|(n, _)| *n == index)
                            .map_or(&[], |(_, marks)| marks),
                        12.0,
                    ))
                    .center_y(TITLE_H)
                    .padding([0, 9]),
                )),
                menu,
            );
            (item, keys)
        })
        .unzip();
    // A workspace whose menus are all gone shows no menus; the bar's
    // widget cannot be built without one.
    if roots.is_empty() {
        return Space::new().width(width).height(TITLE_H).into();
    }
    let bar = MenuBar::new(roots)
        .close_on_item_click_global(true)
        // The open menu's title stays lit while the pointer is in the menu.
        .draw_path(DrawPath::Backdrop)
        .style(|theme: &Theme, _| iced_aw::style::menu_bar::Style {
            bar_background: Background::Color(chrome::bar(theme)),
            bar_border: Border::default(),
            bar_shadow: Default::default(),
            menu_background: Background::Color(chrome::panel(theme)),
            menu_border: Border {
                color: chrome::border(theme),
                // One physical pixel, as the padding and the submenu
                // overlap it lines up with.
                width: crate::ui::icons::hairline(),
                radius: 0.0.into(),
            },
            menu_shadow: Default::default(),
            path: Background::Color(chrome::hover(theme)),
            path_border: Border::default(),
        });
    // The open menu takes every event, so the redraw is passed on past it:
    // the widgets under it would draw greyed out without it.
    let bar = crate::ui::redraw_through::redraw_through(bar);
    let open = context
        .open
        .and_then(|(index, seq)| Some((shown.iter().position(|&n| n == index)?, seq)));
    let bar = crate::ui::menu_keys::keyboard(bar, keys, open);
    // Where the menus are, for the keyboard menu (Alt+letter) to open under
    // its title, in the title bar or the row of its own.
    container(crate::ui::wrap_bar::PosReport::new(MENUS_ID, bar))
        .padding(iced::Padding {
            top: 1.0,
            ..iced::Padding::ZERO
        })
        .height(ROW_H)
        .width(width)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::bar(theme))),
            ..Default::default()
        })
        .into()
}

/// The menu titles' place on screen, as last drawn.
pub const MENUS_ID: &str = "menu_bar_menus";

/// The width the menu titles take side by side (as the bar draws them).
pub fn menus_width(set: &MenuSet, is_start: bool) -> f32 {
    set.menus
        .iter()
        .filter(|menu| !is_start || start_menu(menu))
        .map(|menu| title_width(&shown_title(&menu.title)))
        .sum()
}

/// One menu title's width: its text and the padding on both sides.
fn title_width(label: &str) -> f32 {
    crate::ui::style::text_metrics::width(label, 12.0, false) + 18.0
}

/// The menu whose (translated) title starts with `letter`, for Alt+letter,
/// and where its title sits along the bar.
pub fn menu_for_letter(set: &MenuSet, letter: char, is_start: bool) -> Option<(usize, f32)> {
    let letter = letter.to_uppercase().next()?;
    let mut x = 0.0;
    for (index, menu) in set.menus.iter().enumerate() {
        if is_start && !start_menu(menu) {
            continue;
        }
        let label = shown_title(&menu.title);
        // The letter after `&`, else the first.
        let marked = menu
            .title
            .split_once('&')
            .and_then(|(_, rest)| rest.chars().next())
            .filter(|c| *c != '&');
        let key = marked
            .and_then(|c| c.to_uppercase().next())
            .or_else(|| label.chars().next().and_then(|c| c.to_uppercase().next()));
        if key == Some(letter) {
            return Some((index, x));
        }
        x += title_width(&label);
    }
    None
}

/// The rows of every menu, in `MENUS` order: built again only when the
/// language, the alias → command table or the toolbars on show change,
/// since the bar is built every frame.
fn menu_rows(
    set: &MenuSet,
    aliases: &rustc_hash::FxHashMap<String, String>,
    shown_toolbars: &[String],
    diesel: &[(String, String)],
    state: &MenuState,
) -> std::rc::Rc<Vec<Vec<Row>>> {
    use std::hash::{Hash, Hasher};
    type Menus = std::rc::Rc<Vec<Vec<Row>>>;
    thread_local! {
        static CACHE: std::cell::RefCell<Option<((u64, u64), Menus)>> =
            const { std::cell::RefCell::new(None) };
    }
    // A fingerprint of the table, the same whatever order it is read in.
    let fingerprint = aliases.iter().fold(aliases.len() as u64, |acc, pair| {
        let mut hasher = rustc_hash::FxHasher::default();
        pair.hash(&mut hasher);
        acc ^ hasher.finish()
    });
    let shown_print = {
        let mut hasher = rustc_hash::FxHasher::default();
        shown_toolbars.hash(&mut hasher);
        diesel.hash(&mut hasher);
        state.hash(&mut hasher);
        hasher.finish()
    };
    let key = (
        crate::i18n::language_generation(),
        fingerprint ^ set.generation.rotate_left(32) ^ shown_print.rotate_left(16),
    );
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((seen, menus)) = cache.as_ref() {
            if *seen == key {
                return menus.clone();
            }
        }
        let by_command = group_aliases(aliases);
        let menus: Menus = std::rc::Rc::new(
            set.menus
                .iter()
                .map(|menu| {
                    rows(
                        &menu.items,
                        &set.keys,
                        &set.toolbars,
                        shown_toolbars,
                        &by_command,
                        diesel,
                        state,
                    )
                })
                .collect(),
        );
        *cache = Some((key, menus.clone()));
        menus
    })
}

/// The aliases of each command, sorted, from the alias → command table.
fn group_aliases(
    aliases: &rustc_hash::FxHashMap<String, String>,
) -> rustc_hash::FxHashMap<String, Vec<String>> {
    let mut by_command: rustc_hash::FxHashMap<String, Vec<String>> = Default::default();
    for (alias, command) in aliases {
        by_command
            .entry(command.to_uppercase())
            .or_default()
            .push(alias.to_uppercase());
    }
    for list in by_command.values_mut() {
        list.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    }
    by_command
}

/// Whether the command a line starts is one of OCS's own, or a shipped
/// alias of one (`-HATCH`).
pub fn built_in(line: &str) -> bool {
    thread_local! {
        static ALIASES: rustc_hash::FxHashMap<String, String> =
            crate::command::aliases::default_map();
    }
    let Some(verb) = cui::xml::macro_command(line) else {
        return false;
    };
    let verb = verb.trim_start_matches('\'');
    let known = cui::xml::has_command;
    // The command alone: a line under another name can bring its answers
    // (`VPORTS 3R`).
    let verb = verb.split(' ').next().unwrap_or_default();
    known(verb) || ALIASES.with(|aliases| aliases.get(verb).is_some_and(|c| known(c)))
}

/// A menu item as the command search lists it.
pub struct SearchEntry {
    pub label: String,
    /// The menu and submenus it is in, e.g. `File › Drawing Utilities`.
    pub path: String,
    /// Its command line.
    pub line: String,
    pub icon: Option<&'static [u8]>,
}

/// A command of the Command List as the command search lists it.
#[derive(Clone, Debug)]
pub struct ListedCommand {
    /// Its name, untranslated.
    pub name: String,
    /// The toolbox it is in, untranslated.
    pub group: String,
    /// The name typed to run it.
    pub command: String,
    /// The command line it stands for ([`run_key`]).
    pub key: String,
    pub macro_: String,
    pub icon: Option<&'static [u8]>,
    /// Whether it ran when the list was made. If not, it may by now: a
    /// LISP file brought it ([`ListedCommand::runs`]).
    known: bool,
}

impl ListedCommand {
    /// Whether it starts something.
    pub fn runs(&self) -> bool {
        self.known || runs(&self.macro_)
    }
}

/// The command line `line` or macro stands for, in capitals: the same for
/// two buttons that do the same.
pub fn run_key(line: &str) -> String {
    cui::xml::shown_line(line)
        .trim_start_matches('\'')
        .to_ascii_uppercase()
}

/// The commands of `file`, one for each command line.
fn listed_commands(file: &cui::CuiFile) -> Vec<ListedCommand> {
    let mut seen = rustc_hash::FxHashSet::default();
    file.commands
        .iter()
        .filter_map(|c| {
            let key = run_key(&c.macro_);
            if key.is_empty() || !seen.insert(key.clone()) {
                return None;
            }
            let verb = || key.split([' ', ';']).next().unwrap_or_default().to_string();
            Some(ListedCommand {
                name: plain_title(&c.name),
                group: c.group.clone(),
                command: c.typed_name().unwrap_or_else(verb),
                icon: c.picture(),
                macro_: c.macro_.clone(),
                known: runs(&c.macro_),
                key,
            })
        })
        .collect()
}

/// The label and icon of the first menu item that runs the command line
/// `line` (ignoring case), whether OCS has the command or not.
pub fn entry_for_line(menus: &[cui::Menu], line: &str) -> Option<(String, Option<&'static [u8]>)> {
    fn walk(items: &[cui::MenuItem], line: &str) -> Option<(String, Option<&'static [u8]>)> {
        items.iter().find_map(|item| match item {
            cui::MenuItem::Item(tool)
                if cui::xml::macro_as_line(&tool.command)
                    .is_some_and(|own| own.eq_ignore_ascii_case(line)) =>
            {
                Some((shown_title(&cui::tool_title(tool)), item_icon(tool)))
            }
            cui::MenuItem::Sub(sub) => walk(&sub.items, line),
            _ => None,
        })
    }
    menus.iter().find_map(|menu| walk(&menu.items, line.trim()))
}

/// Every menu item that runs a command, in menu order.
pub fn search_entries(menus: &[cui::Menu]) -> Vec<SearchEntry> {
    fn walk(items: &[cui::MenuItem], path: &str, out: &mut Vec<SearchEntry>) {
        for item in items {
            match item {
                // The menu greys out what has no command yet; search leaves
                // it out rather than offer it as runnable.
                cui::MenuItem::Item(tool) if runs(&tool.command) => out.push(SearchEntry {
                    label: shown_title(&cui::tool_title(tool)),
                    path: path.to_string(),
                    line: tool.command.clone(),
                    icon: item_icon(tool),
                }),
                cui::MenuItem::Item(_) | cui::MenuItem::Separator | cui::MenuItem::Kept(_) => {}
                cui::MenuItem::Sub(sub) => {
                    walk(
                        &sub.items,
                        &format!("{path} › {}", shown_title(&sub.title)),
                        out,
                    );
                }
            }
        }
    }
    let mut out = Vec::new();
    for menu in menus {
        walk(&menu.items, &shown_title(&menu.title), &mut out);
    }
    out
}

/// One row of a menu before it is drawn, so the menu can be as wide as its
/// widest row.
enum Row {
    /// A command: its icon, label, shortcut and aliases, and what a click
    /// sends (`None` while OCS does not have the command yet).
    Cmd {
        icon: Option<&'static [u8]>,
        label: String,
        tail: String,
        on_press: Option<Box<Message>>,
        /// Where the letter its `&` marks is, when the shown label has it.
        key: Option<usize>,
    },
    Sep,
    /// A submenu: its label, rows and where the letter its `&` marks is.
    Sub(String, Vec<Row>, Option<usize>),
}

impl Row {
    /// The width the row needs.
    fn width(&self) -> f32 {
        use crate::ui::style::text_metrics::width;
        let (label, end) = match self {
            Row::Cmd { label, tail, .. } if tail.is_empty() => (label, 0.0),
            Row::Cmd { label, tail, .. } => (label, TAIL_GAP + width(tail, TAIL_SIZE, false)),
            Row::Sub(label, ..) => (label, TAIL_GAP + ARROW),
            Row::Sep => return 0.0,
        };
        // Icon, label, filler and tail with a gap between each.
        ROW_PAD + ICON + 3.0 * ROW_SPACING + width(label, LABEL_SIZE, false) + end + ROW_PAD
    }
}

/// The rows a menu shows at most in `room` px of height (at least 3).
fn rows_within(room: f32) -> usize {
    ((room - 2.0) / ENTRY_H).floor().max(3.0) as usize
}

/// Where a submenu of `len` rows from the row at `y` goes in a window
/// `h` high: the most rows it shows and its top. It hangs down from the
/// row; one that does not fit is moved up to end at the row, so it takes
/// the side with more room.
fn place(y: f32, len: usize, h: f32) -> (usize, f32) {
    let (below, above) = (h - y, y + ENTRY_H);
    let tall = |n: usize| n as f32 * ENTRY_H + 2.0;
    if tall(len) <= below || below >= above {
        (rows_within(below), y)
    } else {
        let max = rows_within(above);
        (max, above - tall(len.min(max)))
    }
}

/// A menu as wide as its widest row, `offset` from its title or item: a
/// submenu overlaps its parent by their border, so the two share one line.
/// A list longer than `max` rows shows its first ones, a separator and a
/// More submenu with the rest, cut the same way; the menu's top is at `top`
/// in a window `h` high, so its submenus can be cut to fit where they open.
fn menu<'a>(
    rows: &[&Row],
    offset: f32,
    max: usize,
    top: f32,
    h: f32,
) -> (Menu<'a, Message, Theme, Renderer>, Vec<Key>) {
    let (shown, rest) = if rows.len() > max {
        rows.split_at(max - 2)
    } else {
        (rows, &[][..])
    };
    let more = crate::tr!("toolbar", "menu-more");
    let mut width = shown.iter().map(|row| row.width()).fold(0.0, f32::max);
    if !rest.is_empty() {
        width = width.max(Row::Sub(more.clone(), Vec::new(), None).width());
    }
    let width = width + 2.0;
    // Each row's top, for where its submenu opens.
    let mut y = top + 1.0;
    let mut at = |row: &Row| {
        let here = y;
        y += match row {
            Row::Sep => km::MENU_SEPARATOR_H,
            _ => ENTRY_H,
        };
        here
    };
    let (mut items, mut keys): (Vec<Item<'a, Message, Theme, Renderer>>, Vec<Key>) = shown
        .iter()
        .map(|row| (at(row), row))
        .map(|(row_y, row)| match row {
            Row::Cmd {
                icon,
                label,
                tail,
                on_press,
                key,
            } => (
                Item::new(entry(
                    *icon,
                    label.clone(),
                    tail.clone(),
                    on_press.as_deref().cloned(),
                    false,
                )),
                Key::Cmd(letter(label, *key)),
            ),
            Row::Sep => (Item::new(idle(separator())), Key::Sep),
            Row::Sub(label, rows, key) => {
                let (max, top) = place(row_y, rows.len(), h);
                let (sub, sub_keys) = menu(
                    &rows.iter().collect::<Vec<_>>(),
                    -crate::ui::icons::hairline(),
                    max,
                    top,
                    h,
                );
                (
                    Item::with_menu(entry(None, label.clone(), String::new(), None, true), sub),
                    Key::Sub(letter(label, *key), sub_keys),
                )
            }
        })
        .unzip();
    if !rest.is_empty() {
        items.push(Item::new(idle(separator())));
        keys.push(Key::Sep);
        let (max, top) = place(y + km::MENU_SEPARATOR_H, rest.len(), h);
        let (sub, sub_keys) = menu(rest, -crate::ui::icons::hairline(), max, top, h);
        keys.push(Key::Sub(letter(&more, None), sub_keys));
        items.push(Item::with_menu(
            entry(None, more, String::new(), None, true),
            sub,
        ));
    }
    // The rows sit just inside the one-pixel border, with no room above the
    // first or below the last; the menu's edge lines up with its title.
    let menu = Menu::new(items)
        .width(width)
        .padding(crate::ui::icons::hairline())
        .offset(offset);
    (menu, keys)
}

/// The letter a row goes by, and its line: the one at `marked` in its
/// label, else its first.
fn letter(label: &str, marked: Option<usize>) -> Option<Letter> {
    use crate::ui::style::text_metrics::width;
    let at = marked.or_else(|| {
        label
            .char_indices()
            .find(|(_, c)| c.is_alphanumeric())
            .map(|(i, _)| i)
    })?;
    let own = label[at..].chars().next()?;
    let end = at + own.len_utf8();
    let before = width(&label[..at], LABEL_SIZE, false);
    Some(Letter {
        key: own.to_uppercase().next()?,
        x: ROW_PAD + ICON + ROW_SPACING + before,
        width: width(&label[..end], LABEL_SIZE, false) - before,
        below: LABEL_SIZE * UNDERLINE_BELOW,
    })
}

fn rows(
    items: &[cui::MenuItem],
    keys: &rustc_hash::FxHashMap<String, String>,
    toolbars: &[Group],
    shown: &[String],
    aliases: &rustc_hash::FxHashMap<String, Vec<String>>,
    diesel: &[(String, String)],
    state: &MenuState,
) -> Vec<Row> {
    items
        .iter()
        // An item OCS does not know is left out.
        .filter(|item| !matches!(item, cui::MenuItem::Kept(_)))
        .map(|item| match item {
            cui::MenuItem::Item(tool) => {
                let command = tool.command.as_str();
                // A command's aliases follow its shortcut; not those of a
                // line that answers prompts too.
                let own = (!command.contains(' '))
                    .then(|| aliases.get(command))
                    .flatten()
                    .map(|list| list.join(", "))
                    .unwrap_or_default();
                let key = keys
                    .get(&tool.cmd.to_ascii_lowercase())
                    .map_or("", String::as_str);
                let tail = [key, own.as_str()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("   ");
                let (label, ticked, greyed) = marked_title(&cui::tool_title(tool), diesel);
                let line = cui::xml::plain_line(command);
                let (ticked, greyed) = (
                    ticked || state.checked(line),
                    greyed || state.disabled(line),
                );
                Row::Cmd {
                    icon: if ticked {
                        Some(crate::icon_assets::CHECK)
                    } else {
                        item_icon(tool)
                    },
                    key: marked_at(&tool.title, &label),
                    label,
                    tail,
                    on_press: (runs(command) && !greyed)
                        .then(|| Box::new(Message::MenuCommand(command.to_string()))),
                }
            }
            cui::MenuItem::Separator | cui::MenuItem::Kept(_) => Row::Sep,
            // The toolbar list, as in the toolbars' right-click menu: a
            // submenu per customization group, A to Z, those that start
            // with the same word bundled. A tick at each toolbar on show;
            // an entry shows or hides its toolbar.
            cui::MenuItem::Sub(sub) if sub.generated == "toolbars" => Row::Sub(
                shown_title(&sub.title),
                toolbars
                    .iter()
                    .map(|(group, list)| {
                        Row::Sub(group.clone(), toolbar_rows(list.clone(), shown), None)
                    })
                    .collect(),
                marked_at(&sub.title, &shown_title(&sub.title)),
            ),
            cui::MenuItem::Sub(sub) => {
                let label = marked_title(&sub.title, diesel).0;
                let key = marked_at(&sub.title, &label);
                Row::Sub(
                    label,
                    rows(&sub.items, keys, toolbars, shown, aliases, diesel, state),
                    key,
                )
            }
        })
        .collect()
}

/// The rows of a group's toolbars. A toolbar's name has no mnemonic: its
/// `&` stays.
fn toolbar_rows(list: Vec<(String, String)>, shown: &[String]) -> Vec<Row> {
    toolbars::menu::bundle(
        list,
        &|alias, title| Row::Cmd {
            icon: shown
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&alias))
                .then_some(crate::icon_assets::CHECK),
            label: title,
            tail: String::new(),
            on_press: Some(Box::new(Message::Toolbars(toolbars::Msg::ToggleShown(
                alias,
            )))),
            key: None,
        },
        &|label, rows| Row::Sub(label, rows, None),
    )
}

/// A menu item's picture: its own, else its command's ribbon icon.
fn item_icon(tool: &cui::Tool) -> Option<&'static [u8]> {
    cui::tool_icon(tool)
}

/// The ribbon icon of the command a menu line starts.
fn command_icon(line: &str) -> Option<&'static [u8]> {
    cui::command_icon(line)
}

/// The name of the built-in icon a menu row shows for command line `line`
/// when its command has no picture of its own.
pub fn command_icon_name(line: &str) -> Option<&'static str> {
    command_icon(line).and_then(crate::ui::icons::builtin_icon_name)
}

/// `content` with the plain pointer: a row that takes no click would let the
/// drawing's crosshair cursor show through the menu.
fn idle<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    mouse_area(content)
        .interaction(mouse::Interaction::Idle)
        .into()
}

/// A 22 px menu row: a 16 px icon column, the label, and the shortcut and
/// aliases right-aligned in muted text; a `submenu`'s row has an arrow
/// instead. Without `on_press` a command row is greyed out: OCS does not
/// have that command yet, or it has nothing to do now.
fn entry<'a>(
    icon: Option<&'static [u8]>,
    label: String,
    tail: String,
    on_press: Option<Message>,
    submenu: bool,
) -> Element<'a, Message> {
    let enabled = on_press.is_some() || submenu;
    let icon: Element<'a, Message> = match icon {
        Some(bytes) if enabled => crate::ui::icons::tool(bytes, ICON),
        Some(bytes) => crate::ui::icons::tool_disabled(bytes, ICON),
        None => Space::new().width(ICON).height(ICON).into(),
    };
    let tail: Element<'a, Message> = if submenu {
        crate::ui::icons::themed_arrow_right(ARROW)
    } else {
        text(tail)
            .size(TAIL_SIZE)
            .style(|theme: &Theme| text::Style {
                color: Some(chrome::muted(theme)),
            })
            .into()
    };
    let row = button(
        row![
            icon,
            text(label).size(LABEL_SIZE),
            Space::new().width(Fill),
            tail
        ]
        .spacing(ROW_SPACING)
        .align_y(iced::Center),
    )
    .style(move |theme: &Theme, status| entry_style(theme, status, submenu))
    .width(Fill)
    .height(ENTRY_H)
    .padding([0.0, ROW_PAD]);
    match on_press {
        Some(message) => row.on_press(message).into(),
        None => idle(row.into()),
    }
}

/// Rows light under the pointer; a submenu's row, which has no press of its
/// own, draws like an enabled one (the open submenu's row is lit by the bar's
/// path fill).
fn entry_style(theme: &Theme, status: button::Status, submenu: bool) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hovered.then(|| Background::Color(chrome::hover(theme))),
        text_color: if hovered {
            chrome::strong(theme)
        } else if submenu || status != button::Status::Disabled {
            chrome::text(theme)
        } else {
            chrome::muted(theme)
        },
        ..Default::default()
    }
}

/// The kit menu's separator line.
fn separator<'a>() -> Element<'a, Message> {
    crate::ui::kit::menu::entry(crate::ui::kit::menu::Item::Separator)
}

/// A menu title on the bar: `tab_text`, and `strong` on a `hover` fill
/// under the pointer.
struct Title<'a> {
    content: Element<'a, Message>,
}

impl<'a> Title<'a> {
    fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

impl<'a> Widget<Message, Theme, Renderer> for Title<'a> {
    /// Whether the pointer is on the title.
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<bool>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(false)
    }

    fn diff(&mut self, tree: &mut widget::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Mouse(mouse::Event::CursorMoved { .. }) = event {
            // The fill follows the pointer onto and off the title.
            let hovered = cursor.is_over(layout.bounds());
            let state = tree.state.downcast_mut::<bool>();
            if *state != hovered {
                *state = hovered;
                shell.request_redraw();
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let hovered = cursor.is_over(layout.bounds());
        if hovered {
            renderer::Renderer::fill_quad(
                renderer,
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                Background::Color(chrome::hover(theme)),
            );
        }
        let style = renderer::Style {
            text_color: if hovered {
                chrome::strong(theme)
            } else {
                chrome::tab_text(theme)
            },
        };
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            &style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a> From<Title<'a>> for Element<'a, Message> {
    fn from(title: Title<'a>) -> Self {
        Element::new(title)
    }
}

#[cfg(test)]
mod tests {
    /// Alt+letter goes by the letter each title's `&` marks, and in the
    /// open menu each row by its own marked letter, not its first.
    #[test]
    fn the_menus_open_and_pick_by_their_marked_letters() {
        let set = super::MenuSet::new(crate::ui::cui::main_cui(), 0);
        let title = |index: usize| super::shown_title(&set.menus[index].title);
        let (dimension, _) = super::menu_for_letter(&set, 'n', false).expect("Alt+N");
        assert_eq!(title(dimension), "Dimension");
        let (file, _) = super::menu_for_letter(&set, 'f', false).expect("Alt+F");
        let aliases = rustc_hash::FxHashMap::default();
        let menus = super::menu_rows(&set, &aliases, &[], &[], &Default::default());
        let rows: Vec<&super::Row> = menus[file].iter().collect();
        let (_, keys) = super::menu(&rows, 0.0, 100, 0.0, 4000.0);
        // Matched by label: the test has no command table to run lines.
        let letter = |label: &str| {
            let label = super::shown_title(label);
            rows.iter()
                .zip(&keys)
                .find_map(|(row, key)| match (row, key) {
                    (super::Row::Cmd { label: shown, .. }, super::Key::Cmd(letter))
                        if *shown == label =>
                    {
                        letter.map(|l| l.key)
                    }
                    _ => None,
                })
        };
        assert_eq!(letter("Open..."), Some('O'));
        assert_eq!(letter("Plot Style Manager..."), Some('Y'));
        // The marked letter itself is underlined, not the first like it.
        assert_eq!(super::marked_at("Save &As...", "Save As..."), Some(5));
        assert_eq!(super::marked_at("Save &As...", "Opslaan als"), Some(4));
        // A key tip's letters in a title: the marked one, then the next.
        let marks = |code| super::code_marks("&Help", "Help", code);
        assert_eq!(marks("H"), Some(vec![0]));
        assert_eq!(marks("HE"), Some(vec![0, 1]));
        assert_eq!(marks("HX"), None);
    }

    #[test]
    fn the_title_bar_menus_leave_the_rest_of_the_row_free() {
        use iced::Length;
        let aliases = rustc_hash::FxHashMap::default();
        let set = super::MenuSet::default();
        let context = || super::MenuContext {
            drawings: Vec::new(),
            aliases: &aliases,
            is_start: false,
            shown_toolbars: Vec::new(),
            set: &set,
            diesel: Vec::new(),
            room: 600.0,
            open: None,
            marks: Vec::new(),
            state: super::MenuState::default(),
        };
        // In the title bar the menus take their own width, so the rest of
        // the row still moves the window; the row of its own spans it.
        assert_eq!(
            super::view_inline(context()).as_widget().size().width,
            Length::Shrink
        );
        assert_eq!(
            super::view(context()).as_widget().size().width,
            Length::Fill
        );
    }

    /// A key written behind a label is left out, and a loaded command that
    /// does what one of OCS's does shows the key that runs it.
    #[test]
    fn a_label_leaves_out_the_key_written_behind_it() {
        assert_eq!(super::shown_title("&Save\tCtrl+S"), "Save");
        assert_eq!(super::shown_title("Help\\tF1"), "Help");
        let mut file = crate::ui::cui::main_cui().clone();
        file.commands.push(crate::ui::cui::command::CommandDef {
            id: "ACME:save".into(),
            macro_: "^C^C_qsave".into(),
            ..Default::default()
        });
        let set = super::MenuSet::new(&file, 0);
        assert_eq!(set.key_of("ACME:save"), Some("Ctrl+S"));
        assert_eq!(super::shown_key("SHIFT+CTRL+A"), "Ctrl+Shift+A");
        assert_eq!(super::shown_key("Ctrl++"), "Ctrl++");
    }

    /// A DIESEL label shows its value: `!.` ticks it, `~` greys it out; a
    /// value that could not be worked out leaves the DIESEL out.
    #[test]
    fn a_diesel_label_shows_its_value_and_marks() {
        let raw = "$(if,$(getvar,GRIDMODE),!.)&Grid";
        let value = |v: &str| vec![(raw.to_string(), v.to_string())];
        assert_eq!(
            super::marked_title(raw, &value("!.&Grid")),
            ("Grid".to_string(), true, false)
        );
        assert_eq!(
            super::marked_title(raw, &value("&Grid")),
            ("Grid".to_string(), false, false)
        );
        assert_eq!(
            super::marked_title(raw, &value("~!.&Grid")),
            ("Grid".to_string(), true, true)
        );
        assert_eq!(
            super::marked_title(raw, &value("$?")),
            ("Grid".to_string(), false, false)
        );
        let menus = vec![crate::ui::cui::Menu {
            items: vec![crate::ui::cui::MenuItem::Item(crate::ui::cui::Tool {
                title: raw.to_string(),
                ..Default::default()
            })],
            ..Default::default()
        }];
        assert_eq!(super::diesel_labels(&menus), vec![raw.to_string()]);
    }

    /// A command that has nothing to do now is grayed out, and one whose
    /// setting is on shows a check.
    #[test]
    fn a_row_is_grayed_out_or_checked_by_the_menu_state() {
        use super::{MenuState, Row};
        let item = |command: &str| {
            crate::ui::cui::MenuItem::Item(crate::ui::cui::Tool {
                title: command.to_string(),
                command: format!("^C^C_{command}"),
                ..Default::default()
            })
        };
        let items = [item("LINE"), item("CIRCLE")];
        // Whether each row runs, and whether it shows the check.
        let look = |state: &MenuState| -> Vec<(bool, bool)> {
            let none = Default::default();
            super::rows(&items, &none, &[], &[], &Default::default(), &[], state)
                .iter()
                .map(|row| match row {
                    Row::Cmd { on_press, icon, .. } => {
                        (on_press.is_some(), *icon == Some(crate::icon_assets::CHECK))
                    }
                    _ => unreachable!("two commands"),
                })
                .collect()
        };
        let disabled = MenuState {
            disabled: vec!["LINE"],
            checked: Vec::new(),
        };
        assert_eq!(look(&disabled), [(false, false), (true, false)]);
        let checked = MenuState {
            disabled: Vec::new(),
            checked: vec!["LINE"],
        };
        assert_eq!(look(&checked), [(true, true), (true, false)]);
    }
}
