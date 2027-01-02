//! What the window's lists to pick from hold (panels, tabs, menus,
//! toolbars, palettes, controls): the right column in place of the Command
//! List where a row takes one of these, and the small window the Add rows
//! open.

use std::cell::RefCell;
use std::rc::Rc;

use iced::widget::{column, container, Space};
use iced::{Element, Length};

use super::workspaces::{all_tabs_of, plain};
use super::{look, msg, tools, tree, Ctx, KeyList, Msg, Node, State, TreeTarget};
use crate::ui::cui::edit_workspace::{panels_of, ref_ids, PaletteSide, WsList};
use crate::ui::cui::merge::{without_group, Cui, Revision};
use crate::ui::cui::ribbon::ContextRule;
use crate::ui::cui::CuiFile;
use crate::ui::message::Message;
use crate::ui::ribbon::Ribbon;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;

/// What a list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// Ribbon panels.
    Panels,
    /// Ribbon tabs, for a contextual tab state.
    StateTabs,
    /// Ribbon tabs, for a workspace: not those a state shows by itself.
    Tabs,
    Menus,
    Toolbars,
    Palettes,
    /// The controls the page's items can be.
    Controls,
}

/// Where what is picked in the small window goes.
#[derive(Clone, Debug, PartialEq)]
pub enum PickInto {
    /// A panel, onto ribbon tab `.0` at `.1` (the end when `None`).
    Tab(String, Option<usize>),
    /// A ribbon tab, to those shown for a state, by its rule's key.
    State(String),
    /// A menu, toolbar or ribbon tab, into that list of workspace `.0`,
    /// at `.2` (the end when `None`).
    Workspace(String, WsList, Option<usize>),
    /// A palette, to that side in workspace `.0`.
    Side(String, PaletteSide),
    /// A flyout that opens the picked toolbar, after the picked row.
    Flyout,
    /// A control, after the picked row.
    Control,
    /// One of its kind, in the place of what row `.0` refers to.
    Replace(Box<TreeTarget>),
}

/// The list that what row `target` refers to is replaced from.
pub(super) fn replaced_from(target: &TreeTarget) -> Option<Of> {
    match target {
        TreeTarget::RibbonTabPanel(..) => Some(Of::Panels),
        TreeTarget::TabRuleTab(..) => Some(Of::StateTabs),
        TreeTarget::WsItem(_, WsList::Panels, _) => None,
        TreeTarget::WsItem(_, which, _) => of_ws(*which),
        // A row that is a control (see `tree_menu::replace_control`).
        TreeTarget::ToolbarItem(..)
        | TreeTarget::QatItem(_)
        | TreeTarget::PanelPart(_, crate::ui::cui::ribbon::Part::Item(..)) => Some(Of::Controls),
        _ => None,
    }
}

/// What the right column shows for the row picked in the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Commands,
    Items(Of),
    /// Nothing the picked row could take.
    Hint,
    /// No column: the page's rows take nothing from a list.
    None,
}

/// The list of what goes into list `which` of a workspace.
fn of_ws(which: WsList) -> Option<Of> {
    match which {
        WsList::Menus => Some(Of::Menus),
        WsList::Toolbars => Some(Of::Toolbars),
        WsList::Panels => Some(Of::Palettes),
        WsList::Ribbon => Some(Of::Tabs),
        WsList::OnSwitch => None,
    }
}

pub fn column_of(state: &State) -> Column {
    use TreeTarget as T;
    match state.node {
        Node::RibbonTabs | Node::RibbonPanels => match &state.ribbon_pick {
            Some(T::RibbonTab(_) | T::RibbonTabPanel(..)) => Column::Items(Of::Panels),
            Some(T::TabRule(_) | T::TabRuleTab(..)) => Column::Items(Of::StateTabs),
            _ => Column::Commands,
        },
        Node::Workspaces => match &state.ws_pick {
            Some(T::WsNode(_, which) | T::WsItem(_, which, _)) => {
                of_ws(*which).map_or(Column::Commands, Column::Items)
            }
            Some(T::WsSide(..)) => Column::Items(Of::Palettes),
            _ => Column::Hint,
        },
        // A key gets its command from "New shortcut…".
        Node::Lisp | Node::Keyboard => Column::None,
        _ => Column::Commands,
    }
}

impl Of {
    fn heading(self) -> String {
        match self {
            Of::Panels => crate::tr!("cui", "node-ribbon-panels"),
            Of::StateTabs | Of::Tabs => crate::tr!("cui", "node-ribbon-tabs"),
            Of::Menus => crate::tr!("cui", "node-menus"),
            Of::Toolbars => crate::tr!("cui", "node-toolbars"),
            Of::Palettes => crate::tr!("cui", "ws-panels"),
            Of::Controls => crate::tr!("cui", "controls"),
        }
    }

    /// The picture of the one with `id`, where they have one.
    fn picture<'a>(self, id: &str) -> Option<Element<'a, Message>> {
        match self {
            Of::Panels => Some(tree::panel_icon()),
            Of::Controls => Some(tree::control_icon()),
            Of::Palettes => Some(super::workspaces::palette_icon(id, true)),
            _ => None,
        }
    }

    /// Whether they come from a customization file: those show under it.
    /// The palettes and controls are OCS's own.
    fn are_from_files(self) -> bool {
        !matches!(self, Of::Palettes | Of::Controls)
    }
}

/// What the lists are worked out from.
pub struct Source<'a> {
    pub cui: &'a Cui,
    pub ribbon: Option<&'a Ribbon>,
    pub node: Node,
}

impl<'a> Source<'a> {
    fn of(ctx: &Ctx<'a>) -> Source<'a> {
        Source {
            cui: ctx.loaded,
            ribbon: ctx.ribbon,
            node: ctx.state.node,
        }
    }
}

/// One to pick.
#[derive(Debug)]
struct Item {
    id: String,
    title: String,
    /// The title as searched and sorted.
    low: String,
    /// The partial file it comes from, by its place; `None`: the main file
    /// or the user's.
    file: Option<usize>,
}

/// The lists kept: worked out once per change to the customization, the
/// language or the ribbon's tabs, not each time the window is drawn.
#[derive(Debug, Default)]
pub struct Lists {
    of: (Revision, u64, usize),
    lists: Vec<(Of, Node, Rc<[Item]>)>,
}

impl Clone for Lists {
    /// The copy works out its own.
    fn clone(&self) -> Self {
        Lists::default()
    }
}

/// Every one there is, by file and then A to Z.
fn kept(lists: &RefCell<Lists>, source: &Source<'_>, of: Of) -> Rc<[Item]> {
    let mut lists = lists.borrow_mut();
    let tabs = source.ribbon.map_or(0, |r| r.shipped_tabs().len());
    let language = crate::i18n::language_generation();
    let now = (source.cui.revision(), language, tabs);
    if lists.of != now {
        *lists = Lists {
            of: now,
            lists: Vec::new(),
        };
    }
    // The controls differ by page.
    let kept = lists
        .lists
        .iter()
        .find(|(what, node, _)| *what == of && (of != Of::Controls || *node == source.node));
    if let Some((.., list)) = kept {
        return list.clone();
    }
    let partials = source.cui.partials();
    let mut items: Vec<Item> = all(source, of)
        .into_iter()
        .map(|(id, title)| Item {
            low: title.to_lowercase(),
            file: partials
                .iter()
                .rposition(|p| of.are_from_files() && without_group(&p.group, &id).is_some()),
            id,
            title,
        })
        .collect();
    items.sort_by(|a, b| (a.file, &a.low).cmp(&(b.file, &b.low)));
    let list: Rc<[Item]> = items.into();
    lists.lists.push((of, source.node, list.clone()));
    list
}

/// Whether tab `alias` shows only while a state holds.
fn on_a_state(cui: &CuiFile, alias: &str) -> bool {
    ContextRule::KNOWN.iter().any(|rule| {
        cui.tab_rule(rule)
            .is_some_and(|r| r.tabs.iter().any(|t| t.eq_ignore_ascii_case(alias)))
    })
}

/// Every one there is, by its id and its title.
fn all(source: &Source<'_>, of: Of) -> Vec<(String, String)> {
    let cui = source.cui.resolved();
    let named = crate::ui::toolbars::button::title;
    match of {
        Of::Panels => cui
            .ribbon_panels
            .iter()
            .map(|p| (p.alias.clone(), named(p.tree_title())))
            .collect(),
        Of::StateTabs => cui
            .ribbon_tabs
            .iter()
            .map(|t| (t.alias.clone(), named(t.tree_title())))
            .collect(),
        Of::Tabs => all_tabs_of(cui, source.ribbon)
            .into_iter()
            .filter(|(id, _)| !on_a_state(cui, id))
            .collect(),
        Of::Menus => cui
            .menus
            .iter()
            .map(|m| (m.alias.clone(), plain(&m.title)))
            .collect(),
        Of::Toolbars => cui
            .toolbars
            .iter()
            .map(|t| (t.alias.clone(), plain(&t.title)))
            .collect(),
        Of::Palettes => crate::ui::cui::edit_workspace::known_panels()
            .into_iter()
            .map(|p| (p.id, p.title))
            .collect(),
        Of::Controls => tools::controls(source.node)
            .into_iter()
            .map(|kind| (kind.key().to_string(), tree::control_name(kind)))
            .collect(),
    }
}

/// The picture and title of a dragged one.
pub(super) fn dragged<'a>(
    ctx: &Ctx<'_>,
    of: Of,
    id: &str,
) -> Option<(Option<Element<'a, Message>>, String)> {
    let list = kept(&ctx.state.item_lists, &Source::of(ctx), of);
    let item = list.iter().find(|item| item.id.eq_ignore_ascii_case(id))?;
    Some((of.picture(&item.id), item.title.clone()))
}

/// Whether one of `of` can be let go on row `target`.
pub(super) fn takes(of: Of, target: &TreeTarget) -> bool {
    use TreeTarget as T;
    match target {
        T::RibbonTab(_) | T::RibbonTabPanel(..) => of == Of::Panels,
        T::TabRule(_) | T::TabRuleTab(..) => of == Of::StateTabs,
        T::WsNode(_, which) | T::WsItem(_, which, _) => of_ws(*which) == Some(of),
        T::WsSide(..) => of == Of::Palettes,
        _ => false,
    }
}

/// Whether the workspace of the tree's picked row has `id` of `of` already.
pub(super) fn is_placed(ctx: &Ctx<'_>, of: Of, id: &str) -> bool {
    let (TreeTarget::WsNode(name, which) | TreeTarget::WsItem(name, which, _)) =
        (match &ctx.state.ws_pick {
            Some(picked) if ctx.state.node == Node::Workspaces => picked,
            _ => return false,
        })
    else {
        return false;
    };
    // A palette only goes to another side.
    of != Of::Palettes
        && ctx.cui.workspace(name).is_some_and(|w| {
            let there = ref_ids(ctx.cui, w, *which);
            there.iter().any(|have| have.eq_ignore_ascii_case(id))
        })
}

/// The id of what the tree's picked row stands for.
fn shown_id(state: &State, cui: &CuiFile) -> Option<String> {
    use TreeTarget as T;
    if state.node == Node::Workspaces {
        let Some(T::WsItem(name, which, index)) = &state.ws_pick else {
            return None;
        };
        let workspace = cui.workspace(name)?;
        return ref_ids(cui, workspace, *which).into_iter().nth(*index);
    }
    match state.ribbon_pick.as_ref()? {
        T::RibbonTabPanel(tab, index) => cui.ribbon_tab(tab)?.panels.get(*index).cloned(),
        T::TabRuleTab(key, index) => {
            let rule = cui.tab_rule(&ContextRule::from_key(key))?;
            rule.tabs.get(*index).cloned()
        }
        _ => None,
    }
}

/// The one lit in the right column: the one picked there, else the one the
/// tree's row stands for.
fn lit_id(state: &State, cui: &CuiFile) -> Option<String> {
    state.item_pick.clone().or_else(|| shown_id(state, cui))
}

/// A row of a list.
enum Row<'l> {
    /// A file, unfolded or not.
    File(Option<usize>, bool),
    Item(&'l Item),
}

/// Which of the two lists: each keeps its own files folded.
#[derive(Clone, Copy)]
enum Place {
    Column,
    Dialog,
}

impl Place {
    /// The key a file's fold is kept under in `State::folded`.
    fn fold(self, group: Option<&str>) -> String {
        let place = match self {
            Place::Column => "column",
            Place::Dialog => "dialog",
        };
        let group = group.unwrap_or_default().to_lowercase();
        format!("pick:{place}:{group}")
    }
}

/// The rows of `list` from the top: those `needle` finds, under their file.
/// While searching, every file with one is unfolded.
fn rows_of<'l>(
    list: &'l [Item],
    cui: &Cui,
    state: &State,
    of: Of,
    place: Place,
    needle: &str,
    left_out: &[String],
) -> Vec<Row<'l>> {
    let mut rows = Vec::with_capacity(list.len() + 1);
    let mut file = None;
    let mut open = true;
    for item in list {
        if !(needle.is_empty() || item.low.contains(needle))
            || left_out.iter().any(|id| id.eq_ignore_ascii_case(&item.id))
        {
            continue;
        }
        if of.are_from_files() && file != Some(item.file) {
            file = Some(item.file);
            let key = place.fold(group_at(cui, item.file));
            open = !needle.is_empty() || !state.folded.contains(&key);
            rows.push(Row::File(item.file, open));
        }
        if open {
            rows.push(Row::Item(item));
        }
    }
    rows
}

/// The group of the partial file at `file`.
fn group_at(cui: &Cui, file: Option<usize>) -> Option<&str> {
    Some(cui.partials().get(file?)?.group.as_str())
}

/// The rows above and under those in view that are built too.
const OVERSCAN: usize = 4;

/// The rows drawn: only those in `view` (how far it is scrolled, and its
/// height) are built, the others leave their room. A press picks one, a
/// double-click takes it.
fn drawn<'a>(
    ctx: &Ctx<'a>,
    of: Of,
    place: Place,
    rows: &[Row<'_>],
    lit: Option<&str>,
    view: (f32, f32),
) -> Element<'a, Message> {
    let press = |item: &Item| {
        msg(match place {
            Place::Column => Msg::PickItem(of, item.id.clone()),
            Place::Dialog => Msg::DialogPicked(item.id.clone()),
        })
    };
    let open = |item: &Item| {
        msg(match place {
            Place::Column => Msg::AddItem(of, item.id.clone()),
            Place::Dialog => Msg::DialogOk,
        })
    };
    let (offset, height) = view;
    // A list that got shorter shows its end.
    let end = (rows.len() as f32 * km::TREE_ROW_H - height).max(0.0);
    let top = (offset.clamp(0.0, end) / km::TREE_ROW_H) as usize;
    let first = top.saturating_sub(OVERSCAN).min(rows.len());
    let shown = (height / km::TREE_ROW_H).ceil() as usize + 2 * OVERSCAN;
    let last = (first + shown).min(rows.len());
    let depth = |row: &Row| u16::from(of.are_from_files() && matches!(row, Row::Item(_)));
    let on = |row: &Row| matches!(row, Row::Item(item) if lit.is_some_and(|l| l.eq_ignore_ascii_case(&item.id)));
    // The rows off screen count for the lines of those on it, and for Up
    // and Down while the column has the arrow keys.
    let keyed = matches!(place, Place::Column) && ctx.state.list_keys == Some(KeyList::Commands);
    let skip = |row: &Row| {
        let press = || match row {
            Row::Item(item) if keyed => Some(press(item)),
            _ => None,
        };
        ctx.guides.borrow().skip(depth(row), on(row), press)
    };
    let room = |count: usize| Space::new().height(count as f32 * km::TREE_ROW_H);
    let mut out: Vec<Element<'a, Message>> = Vec::with_capacity(last - first + 2);
    out.push(room(first).into());
    rows[..first].iter().for_each(skip);
    for row in &rows[first..last] {
        out.push(match row {
            Row::File(file, unfolded) => {
                let group = group_at(ctx.loaded, *file);
                let name = match group {
                    Some(group) => ctx.partial_name(group),
                    None => tree::group_name(ctx.main),
                };
                ctx.row(name)
                    .fold(*unfolded, msg(Msg::FoldTree(place.fold(group))))
                    .view()
            }
            Row::Item(item) => {
                let mut drawn = ctx.row(item.title.clone()).depth(depth(row));
                if of.are_from_files() {
                    drawn = drawn.caret_room();
                }
                // A dot where there is no picture, as in the tree.
                drawn = match of.picture(&item.id) {
                    Some(picture) => drawn.icon(picture),
                    None => drawn.shown(true),
                };
                if matches!(place, Place::Column) {
                    let target = TreeTarget::Listed(of, item.id.clone());
                    drawn = drawn.menu(ctx.row_menu(target));
                }
                drawn
                    .selected(on(row))
                    .active(matches!(place, Place::Dialog) || ctx.active)
                    .on_press(press(item))
                    .on_double_click(open(item))
                    .view()
            }
        });
    }
    rows[last..].iter().for_each(skip);
    out.push(room(rows.len() - last).into());
    column(out).into()
}

/// What a list without rows says.
fn none_found<'a>(rows: &[Row<'_>]) -> Option<Element<'a, Message>> {
    rows.is_empty().then(|| {
        container(look::note(crate::tr!("cui", "nothing-found"), false))
            .padding(8)
            .into()
    })
}

/// Shows the lit one of the right column's list: its file unfolded, and a
/// search that hides it cleared. Gives the offset to scroll the list to
/// when its row is out of view.
pub fn reveal(state: &mut State, source: &Source<'_>) -> Option<f32> {
    let Column::Items(of) = column_of(state) else {
        return None;
    };
    let id = lit_id(state, source.cui.resolved())?;
    let list = kept(&state.item_lists, source, of);
    let item = list.iter().find(|item| item.id.eq_ignore_ascii_case(&id))?;
    if !item.low.contains(&needle_of(&state.item_search)) {
        state.item_search.clear();
    }
    let key = Place::Column.fold(group_at(source.cui, item.file));
    state.folded.remove(&key);
    let needle = needle_of(&state.item_search);
    let rows = rows_of(&list, source.cui, state, of, Place::Column, &needle, &[]);
    let row = rows
        .iter()
        .position(|row| matches!(row, Row::Item(i) if std::ptr::eq(*i, item)))?;
    tools::offset_for(state, row)
}

fn needle_of(search: &str) -> String {
    search.trim().to_lowercase()
}

// ── The right column ─────────────────────────────────────────────────────

/// The heading and search of the right column, and its rows.
pub(super) fn column_parts<'a>(
    ctx: &Ctx<'a>,
    of: Of,
) -> (
    Element<'a, Message>,
    Element<'a, Message>,
    Element<'a, Message>,
) {
    let mut buttons = Vec::new();
    // + makes a new one, on its own page.
    let new = if of == Of::Panels {
        let new = msg(Msg::Ribbon(super::ribbon::RibbonEdit::NewPanel));
        Some((crate::tr!("cui", "new-panel"), new))
    } else {
        match &ctx.state.ws_pick {
            Some(TreeTarget::WsNode(name, which)) => super::workspaces::new_in(name, *which, None),
            Some(TreeTarget::WsItem(name, which, index)) => {
                super::workspaces::new_in(name, *which, Some(index + 1))
            }
            _ => None,
        }
        .filter(|_| ctx.state.node == Node::Workspaces)
    };
    if let Some((label, new)) = new {
        buttons.push(pl::icon_button(pl::art::PLUS, label, Some(new)));
    }
    let head = super::layout::column_head(of.heading(), buttons);
    let search = pl::search_submit(
        &crate::tr!("cui", "search-list"),
        &ctx.state.item_search,
        |s| msg(Msg::ItemSearch(s)),
        Message::Noop,
    );
    (head, search, list(ctx, of))
}

fn list<'a>(ctx: &Ctx<'a>, of: Of) -> Element<'a, Message> {
    ctx.new_keyed_tree(KeyList::Commands);
    let state = ctx.state;
    let list = kept(&state.item_lists, &Source::of(ctx), of);
    let needle = needle_of(&state.item_search);
    let rows = rows_of(&list, ctx.loaded, state, of, Place::Column, &needle, &[]);
    let (offset, height) = state.list_view;
    let height = if height > 0.0 {
        height
    } else {
        km::LIST_FIRST_VIEW_H
    };
    if let Some(none) = none_found(&rows) {
        return none;
    }
    drawn(
        ctx,
        of,
        Place::Column,
        &rows,
        lit_id(state, ctx.cui).as_deref(),
        (offset, height),
    )
}

/// The right column with nothing to take from.
pub(super) fn hint<'a>() -> Element<'a, Message> {
    container(look::note(crate::tr!("cui", "ws-pick-list"), false))
        .padding(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

// ── The small window ─────────────────────────────────────────────────────

/// The list `into` picks from, and the ids left out: those already there.
fn offered(ctx: &Ctx<'_>, into: &PickInto) -> (Of, Vec<String>) {
    match into {
        PickInto::Tab(..) => (Of::Panels, Vec::new()),
        PickInto::State(key) => {
            let rule = crate::ui::cui::ribbon::ContextRule::from_key(key);
            let there = ctx.cui.tab_rule(&rule).map(|r| r.tabs.clone());
            (Of::StateTabs, there.unwrap_or_default())
        }
        PickInto::Workspace(name, which, _) => {
            let there = ctx
                .cui
                .workspace(name)
                .map(|w| ref_ids(ctx.cui, w, *which))
                .unwrap_or_default();
            (of_ws(*which).unwrap_or(Of::Menus), there)
        }
        PickInto::Side(name, side) => {
            let there = ctx.cui.workspace(name).map(panels_of).unwrap_or_default();
            let there = there.into_iter().filter(|p| PaletteSide::of(p) == *side);
            (Of::Palettes, there.map(|p| p.id).collect())
        }
        PickInto::Flyout => (Of::Toolbars, Vec::new()),
        PickInto::Control => (Of::Controls, Vec::new()),
        PickInto::Replace(target) => {
            let there = match target.as_ref() {
                TreeTarget::RibbonTabPanel(tab, _) => {
                    ctx.cui.ribbon_tab(tab).map(|t| t.panels.clone())
                }
                TreeTarget::TabRuleTab(key, _) => ctx
                    .cui
                    .tab_rule(&ContextRule::from_key(key))
                    .map(|r| r.tabs.clone()),
                TreeTarget::WsItem(name, which, _) => {
                    let workspace = ctx.cui.workspace(name);
                    workspace.map(|w| ref_ids(ctx.cui, w, *which))
                }
                _ => None,
            };
            let of = replaced_from(target).unwrap_or(Of::Panels);
            (of, there.unwrap_or_default())
        }
    }
}

/// The window an Add row opens: all there are, with a search; OK or a
/// double-click takes the picked one.
pub(super) fn dialog<'a>(
    ctx: &Ctx<'a>,
    into: &PickInto,
    picked: Option<&str>,
    height: f32,
    footer: Element<'a, Message>,
) -> Element<'a, Message> {
    let (of, there) = offered(ctx, into);
    let heading = match of {
        _ if matches!(into, PickInto::Replace(_)) => super::tree_menu::replace_label(of),
        Of::Panels => crate::tr!("cui", "pick-panel"),
        Of::StateTabs | Of::Tabs => crate::tr!("cui", "ws-select-tab"),
        Of::Menus => crate::tr!("cui", "select-menu"),
        Of::Toolbars => crate::tr!("cui", "select-toolbar"),
        Of::Palettes => crate::tr!("cui", "select-palette"),
        Of::Controls => crate::tr!("cui", "select-control"),
    };
    ctx.new_tree();
    let state = ctx.state;
    let close = || msg(Msg::Dialog(None));
    let items = kept(&state.item_lists, &Source::of(ctx), of);
    let left = |item: &Item| !there.iter().any(|id| id.eq_ignore_ascii_case(&item.id));
    if !items.iter().any(left) {
        let words = match of {
            Of::Menus => crate::tr!("cui", "all-menus-placed"),
            Of::Toolbars => crate::tr!("cui", "all-toolbars-placed"),
            Of::Palettes => crate::tr!("cui", "all-palettes-placed"),
            Of::StateTabs | Of::Tabs => crate::tr!("cui", "all-tabs-placed"),
            Of::Panels | Of::Controls => crate::tr!("cui", "nothing-found"),
        };
        let button = look::btn(crate::tr!("cui", "close"), close());
        return look::popover(
            heading,
            close(),
            look::note(words, false),
            Some(look::footer(vec![button])),
            km::FORM_W,
        );
    }
    let needle = needle_of(&state.dialog_search);
    let rows = rows_of(
        &items,
        ctx.loaded,
        state,
        of,
        Place::Dialog,
        &needle,
        &there,
    );
    let rows = none_found(&rows).unwrap_or_else(|| {
        drawn(
            ctx,
            of,
            Place::Dialog,
            &rows,
            picked,
            (state.dialog_scroll, height),
        )
    });
    let list = look::search_list(
        crate::tr!("cui", "search-list"),
        &state.dialog_search,
        |s| msg(Msg::DialogSearch(s)),
        iced::widget::scrollable(rows)
            .on_scroll(|view| msg(Msg::DialogScroll(view.absolute_offset().y))),
    )
    .height(Length::Fixed(height));
    look::popover(heading, close(), list, Some(footer), km::FORM_W)
}
