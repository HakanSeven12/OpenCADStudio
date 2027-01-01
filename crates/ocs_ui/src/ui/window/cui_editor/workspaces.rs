//! The Workspaces page of the Customize window: the switch list with its
//! separators, each workspace's Menus, Toolbars, Panels, Ribbon and On
//! Switch lists, their right-click menus and their properties.

use iced::Element;

use super::props::{prop_head, prop_marked, prop_note, prop_row, Prop, UsedAt};
use super::{look, msg, Ctx, Dialog, Msg, Node, TitleFor, ToolDraft, TreeTarget};
use crate::ui::cui::edit_workspace::{ref_shown, PaletteSide, WsList};
use crate::ui::cui::palette_layout::SideFold;
use crate::ui::cui::partial_move::What;
use crate::ui::cui::{
    ButtonSize, CuiFile, PanelState, ToolbarPos, Tristate, Workspace, WsListEntry, WsPanel, WsQat,
};
use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::kit::menu::{Item, Mark};
use crate::ui::message::Message;
use crate::ui::ribbon::Ribbon;

/// An edit on the Workspaces page.
#[derive(Clone, Debug)]
pub enum WsEdit {
    /// A row of the tree was pressed: it is picked, and may be dragged.
    Select(TreeTarget),
    /// Move up or Move down: the first row takes the second's place, as
    /// when dragged onto it.
    MoveTo(TreeTarget, TreeTarget),
    /// Fold a workspace or one of its lists open or shut.
    Fold(String),
    /// A copy of the workspace at that entry, put before it.
    AddCopy(usize),
    /// A separator at that place (the end when `None`).
    AddSeparator(Option<usize>),
    /// Ask to delete the workspace at that entry (a separator goes at
    /// once).
    Delete(usize),
    /// The answer: delete it, or not.
    DeleteAnswer(bool),
    /// Add to a list of a workspace, at that place (the end when `None`):
    /// a menu, a toolbar, a ribbon tab or a palette (picked in a list
    /// first), or an On Switch tool (from the "Add tool" dialog).
    Add(String, WsList, Option<usize>),
    /// Take an entry out of a list of a workspace; a palette is left as it
    /// is by a switch then.
    Remove(String, WsList, usize),
    /// Show or hide an entry of a list of a workspace.
    Show(String, WsList, usize, bool),
    /// Text typed into a property, waiting for Enter.
    Draft(WsField, String),
    /// Enter in a property: the draft takes effect.
    Commit,
    // A workspace's and a separator's properties.
    Display(bool),
    Default(bool),
    Menubar(Tristate),
    Ribbon(Tristate),
    Qat(WsQat),
    Size(ButtonSize),
    // An entry's.
    /// The menu, toolbar or tab the picked entry points at.
    RefId(String),
    ToolbarPos(ToolbarPos),
    PanelDisplay(Tristate),
    PanelState(Option<PanelState>),
    // A side's (the picked `WsSide`).
    /// The palette the side shows in front, by its id.
    SideFront(String),
    SideFold(SideFold),
}

/// A text property of the Workspaces page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsField {
    Name,
    Description,
    Row,
    Column,
    X,
    Y,
    Group,
    Place,
    DockWidth,
    DockHeight,
    FloatLeft,
    FloatTop,
    FloatWidth,
    FloatHeight,
}

fn edit(e: WsEdit) -> Message {
    msg(Msg::Ws(e))
}

/// The fold key of workspace `name`, or of its list `which`.
pub fn fold_key(name: &str, which: Option<WsList>) -> String {
    match which {
        None => format!("w:{}", name.to_lowercase()),
        Some(which) => format!("l:{}:{which:?}", name.to_lowercase()),
    }
}

fn list_label(which: WsList) -> String {
    match which {
        WsList::Menus => crate::tr!("cui", "ws-menus"),
        WsList::Toolbars => crate::tr!("cui", "ws-toolbars"),
        WsList::Panels => crate::tr!("cui", "ws-panels"),
        WsList::Ribbon => crate::tr!("cui", "ws-ribbon"),
        WsList::OnSwitch => crate::tr!("cui", "ws-on-switch"),
    }
}

/// A menu's or toolbar's title as the menu bar shows it: translated, and
/// without the `&` before its access key (`&File` → `File`).
pub(super) fn plain(title: &str) -> String {
    crate::ui::menu_bar::shown_title(title)
}

/// A ribbon tab's shown name, by its id: one of the user's, else one that
/// comes with OCS, else `None`.
pub fn tab_title(ctx: &Ctx<'_>, id: &str) -> Option<String> {
    tab_title_of(ctx.cui, ctx.ribbon, id)
}

fn tab_title_of(cui: &CuiFile, ribbon: Option<&Ribbon>, id: &str) -> Option<String> {
    if let Some(tab) = cui.ribbon_tab(id) {
        // The tabs of one kind, such as Home, each their own way.
        if crate::ui::ribbon::native::is_workspace_tab(&tab.alias) {
            return Some(crate::ui::toolbars::button::title(tab.tree_title()));
        }
        return Some(if tab.title.trim().is_empty() {
            tab.alias.clone()
        } else {
            plain(&tab.title)
        });
    }
    ribbon?
        .shipped_tabs()
        .into_iter()
        .find(|(module, _)| module.eq_ignore_ascii_case(id))
        .map(|(_, title)| crate::t!(title).into_owned())
}

/// Every ribbon tab a workspace can list: the user's, then those that come
/// with OCS (marked).
pub fn all_tabs_of(cui: &CuiFile, ribbon: Option<&Ribbon>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = cui
        .ribbon_tabs
        .iter()
        .map(|t| {
            (
                t.alias.clone(),
                tab_title_of(cui, ribbon, &t.alias).unwrap_or_default(),
            )
        })
        .collect();
    if let Some(ribbon) = ribbon {
        for (id, title) in ribbon.shipped_tabs() {
            // Listed above when the customization has the tab; one of OCS it
            // does not have was deleted.
            let alias = crate::ui::ribbon::native::tab_alias(id);
            let main = crate::ui::cui::main_cui();
            if cui.ribbon_tab(&alias).is_some() || main.ribbon_tab(&alias).is_some() {
                continue;
            }
            out.push((
                id.to_string(),
                format!("{} {}", crate::t!(title), crate::tr!("cui", "ws-builtin")),
            ));
        }
    }
    out
}

/// What an entry of a list of `workspace` is called, and whether OCS has
/// it.
fn entry_label(
    ctx: &Ctx<'_>,
    workspace: &Workspace,
    which: WsList,
    index: usize,
) -> (String, bool) {
    let missing = |id: &str| format!("{id} {}", crate::tr!("cui", "ws-missing"));
    match which {
        WsList::Menus => {
            let id = match &workspace.menus {
                Some(menus) => menus.get(index).map(|m| m.id.clone()),
                None => ctx.cui.menus.get(index).map(|m| m.alias.clone()),
            }
            .unwrap_or_default();
            match ctx.cui.menu(&id) {
                Some(menu) => (plain(&menu.title), true),
                None => (missing(&id), false),
            }
        }
        WsList::Toolbars => {
            let id = workspace
                .toolbars
                .get(index)
                .map(|t| t.alias.clone())
                .unwrap_or_default();
            match ctx.cui.toolbar(&id) {
                Some(toolbar) => (plain(&toolbar.title), true),
                None => (missing(&id), false),
            }
        }
        WsList::Panels => match crate::ui::cui::edit_workspace::panels_of(workspace).get(index) {
            Some(panel) => panel_label(panel),
            None => (String::new(), false),
        },
        WsList::Ribbon => {
            let id = workspace
                .ribbon_tabs
                .as_ref()
                .and_then(|t| t.get(index))
                .map(|t| t.id.clone())
                .unwrap_or_default();
            match tab_title(ctx, &id) {
                Some(title) => (title, true),
                None => (missing(&id), false),
            }
        }
        WsList::OnSwitch => {
            let id = workspace.on_switch.get(index).cloned().unwrap_or_default();
            match ctx.cui.command(&id) {
                Some(command) => (command.shown_name(), true),
                None => (missing(&id), false),
            }
        }
    }
}

/// Where entry `index` of list `which` is edited: its toolbar, menu or
/// ribbon tab on that page, when the customization has it.
fn entry_target(
    ctx: &Ctx<'_>,
    workspace: &Workspace,
    which: WsList,
    index: usize,
) -> Option<TreeTarget> {
    match which {
        WsList::Menus => {
            let id = match &workspace.menus {
                Some(menus) => menus.get(index)?.id.clone(),
                None => ctx.cui.menus.get(index)?.alias.clone(),
            };
            let menu = ctx.cui.menu(&id)?;
            Some(TreeTarget::Menu((menu.alias.clone(), Vec::new())))
        }
        WsList::Toolbars => {
            let toolbar = ctx.cui.toolbar(&workspace.toolbars.get(index)?.alias)?;
            Some(TreeTarget::Toolbar(toolbar.alias.clone()))
        }
        WsList::Ribbon => {
            let id = &workspace.ribbon_tabs.as_ref()?.get(index)?.id;
            let tab = ctx.cui.ribbon_tab(id)?;
            Some(TreeTarget::RibbonTab(tab.alias.clone()))
        }
        WsList::Panels | WsList::OnSwitch => None,
    }
}

/// The workspaces that show the menu, toolbar or ribbon tab `alias` in
/// their list `which`: its row there, or the list of a workspace that
/// shows every ribbon tab.
pub(super) fn uses_in(ctx: &Ctx<'_>, which: WsList, alias: &str) -> Vec<UsedAt> {
    let is_it = |found: TreeTarget| match found {
        TreeTarget::Menu((own, _)) | TreeTarget::Toolbar(own) | TreeTarget::RibbonTab(own) => {
            own.eq_ignore_ascii_case(alias)
        }
        _ => false,
    };
    let used = |workspace: &Workspace| {
        let name = workspace.name.clone();
        let target = if which == WsList::Ribbon && workspace.ribbon_tabs.is_none() {
            TreeTarget::WsNode(name, which)
        } else {
            let len = crate::ui::cui::edit_workspace::list_len(ctx.cui, workspace, which);
            let at = (0..len).find(|at| {
                ref_shown(ctx.cui, workspace, which, *at)
                    && entry_target(ctx, workspace, which, *at).is_some_and(is_it)
            })?;
            TreeTarget::WsItem(name, which, at)
        };
        Some((
            crate::tr!("cui", "ws-head-workspace"),
            crate::ui::cui::workspace_title(&workspace.name),
            target,
        ))
    };
    ctx.cui.workspaces.iter().filter_map(used).collect()
}

/// The picture (a palette's) and the name of row `target` of this page, for
/// its preview as it is dragged.
pub(super) fn dragged<'a>(
    ctx: &Ctx<'_>,
    target: &TreeTarget,
) -> Option<(Option<Element<'a, Message>>, String)> {
    match target {
        TreeTarget::WsEntry(index) => {
            let list = ctx.cui.switch_list();
            let entry = list.get(*index)?;
            let title = if entry.is_separator() {
                entry.name.clone()
            } else {
                crate::ui::cui::workspace_title(&entry.name)
            };
            Some((None, title))
        }
        TreeTarget::WsItem(name, which, index) => {
            let workspace = ctx.cui.workspace(name)?;
            let picture = (*which == WsList::Panels)
                .then(|| crate::ui::cui::edit_workspace::panels_of(workspace))
                .and_then(|panels| Some(palette_icon(&panels.get(*index)?.id, true)));
            Some((picture, entry_label(ctx, workspace, *which, *index).0))
        }
        _ => None,
    }
}

/// The picture of palette `id` in a row, greyed when it is not `shown`.
pub(super) fn palette_icon<'a>(id: &str, shown: bool) -> Element<'a, Message> {
    use crate::ui::style::kit_metrics as km;
    use crate::ui::style::panel_look as pl;
    match crate::ui::dock::PanelId::from_cui_id(id) {
        Some(panel) if shown => crate::ui::icons::tool(panel.icon(), km::ROW_ICON),
        Some(panel) => crate::ui::icons::tool_disabled(panel.icon(), km::ROW_ICON),
        // One of another program.
        None => pl::ui_icon(pl::art::LAYOUT, km::ROW_ICON, pl::FAINT()),
    }
}

fn panel_label(panel: &WsPanel) -> (String, bool) {
    let title = if panel.title.trim().is_empty() {
        panel.id.clone()
    } else {
        panel.title.clone()
    };
    match crate::ui::dock::PanelId::from_cui_id(&panel.id) {
        Some(id) => (crate::t!(id.title()).into_owned(), true),
        None => (
            format!("{title} {}", crate::tr!("cui", "ws-not-in-ocs")),
            false,
        ),
    }
}

fn row_line<'a>(ctx: &Ctx<'a>, label: String, depth: u16, target: TreeTarget) -> kit::TreeRow<'a> {
    ctx.row(label)
        .depth(ctx.indent(depth))
        .caret_room()
        .selected(ctx.state.ws_pick.as_ref() == Some(&target))
        .active(ctx.active)
        .on_press(edit(WsEdit::Select(target.clone())))
        .menu(ctx.row_menu(target))
}

/// The tree's rows under Workspaces.
pub fn tree_rows<'a>(ctx: &Ctx<'a>, group: Option<&str>, out: &mut Vec<Element<'a, Message>>) {
    let list = ctx.cui.switch_list();
    // Each file's workspaces under its own name; a separator shows with
    // the workspace after it.
    let owner = |name: &str| super::tree::owner(ctx, Node::Workspaces, name);
    let next_owner = |from: usize| {
        list[from..]
            .iter()
            .find(|e| !e.is_separator())
            .map(|e| owner(&e.name))
    };
    let needle = super::tree_search::needle(ctx);
    for (index, entry) in list.iter().cloned().enumerate() {
        let title = crate::ui::cui::workspace_title(&entry.name);
        if !needle.is_empty()
            && (entry.is_separator() || !super::tree_search::fits(&needle, &title))
        {
            continue;
        }
        let target = TreeTarget::WsEntry(index);
        let mine = if entry.is_separator() {
            group.is_none() && next_owner(index) == Some(None)
        } else {
            owner(&entry.name) == group
        };
        if !mine {
            continue;
        }
        if entry.is_separator() {
            out.push(super::tree::drop_target(
                ctx,
                row_line(ctx, entry.name.clone(), 2, target.clone())
                    .muted(true)
                    .view(),
                target,
            ));
            continue;
        }
        let Some(workspace) = ctx.cui.workspace(&entry.name) else {
            continue;
        };
        let mut label = crate::ui::cui::workspace_title(&workspace.name);
        if workspace.name.eq_ignore_ascii_case(&ctx.current_workspace) {
            label = format!("{label}  ({})", crate::tr!("cui", "current"));
        }
        let key = fold_key(&workspace.name, None);
        let open = ctx.state.open_ws.contains(&key);
        out.push(super::tree::drop_target(
            ctx,
            row_line(ctx, label, 2, target.clone())
                .shown(entry.display)
                .muted(!entry.display)
                .fold(open, edit(WsEdit::Fold(key)))
                .view(),
            target,
        ));
        if open {
            list_rows(ctx, workspace, out);
        }
    }
}

fn list_rows<'a>(ctx: &Ctx<'a>, workspace: &'a Workspace, out: &mut Vec<Element<'a, Message>>) {
    let name = workspace.name.clone();
    for which in WsList::ALL {
        let key = fold_key(&name, Some(which));
        let open = ctx.state.open_ws.contains(&key);
        let target = TreeTarget::WsNode(name.clone(), which);
        out.push(super::tree::drop_target(
            ctx,
            row_line(ctx, list_label(which), 3, target.clone())
                .fold(open, edit(WsEdit::Fold(key)))
                .view(),
            target,
        ));
        if !open {
            continue;
        }
        if which == WsList::Panels {
            palette_rows(ctx, workspace, out);
            continue;
        }
        let len = crate::ui::cui::edit_workspace::list_len(ctx.cui, workspace, which);
        for index in 0..len {
            let (label, known) = entry_label(ctx, workspace, which, index);
            let shown = ref_shown(ctx.cui, workspace, which, index);
            let target = TreeTarget::WsItem(name.clone(), which, index);
            let mut row = row_line(ctx, label, 4, target.clone())
                .shown(shown)
                .muted(!known || !shown);
            if let Some(found) = entry_target(ctx, workspace, which, index) {
                row = row.on_double_click(msg(Msg::Reveal(found)));
            }
            out.push(super::tree::drop_target(ctx, row.view(), target));
        }
    }
}

fn side_label(side: PaletteSide) -> String {
    match side {
        PaletteSide::Left => crate::tr!("cui", "ws-side-left"),
        PaletteSide::Right => crate::tr!("cui", "ws-side-right"),
        PaletteSide::Floating => crate::tr!("cui", "ws-side-floating"),
        PaletteSide::Unplaced => crate::tr!("cui", "ws-side-unplaced"),
    }
}

/// The fold key of side `side` of workspace `name`.
pub fn side_key(name: &str, side: PaletteSide) -> String {
    format!("{}:{side:?}", fold_key(name, Some(WsList::Panels)))
}

/// The Palettes list: a node per side, its palettes A to Z. What a switch
/// leaves as it is is not listed, but for the picked one.
fn palette_rows<'a>(ctx: &Ctx<'a>, workspace: &'a Workspace, out: &mut Vec<Element<'a, Message>>) {
    let name = workspace.name.clone();
    let panels = crate::ui::cui::edit_workspace::panels_of(workspace);
    for side in PaletteSide::ALL {
        let mut items: Vec<(usize, String, bool)> = panels
            .iter()
            .enumerate()
            .filter(|(_, p)| PaletteSide::of(p) == side)
            .filter(|(index, p)| {
                let picked = || TreeTarget::WsItem(name.clone(), WsList::Panels, *index);
                side != PaletteSide::Unplaced
                    || p.display != Tristate::Keep
                    || p.state.is_some()
                    || ctx.state.ws_pick.as_ref() == Some(&picked())
            })
            .map(|(index, p)| {
                let (label, known) = panel_label(p);
                (index, label, known)
            })
            .collect();
        if items.is_empty() && side == PaletteSide::Unplaced {
            continue;
        }
        items.sort_by_key(|(_, label, _)| label.to_lowercase());
        let key = side_key(&name, side);
        let open = ctx.state.open_ws.contains(&key);
        let target = TreeTarget::WsSide(name.clone(), side);
        let mut row = row_line(ctx, side_label(side), 4, target.clone());
        if !items.is_empty() {
            row = row.fold(open, edit(WsEdit::Fold(key)));
        }
        out.push(super::tree::drop_target(ctx, row.view(), target));
        if !open {
            continue;
        }
        for (index, label, known) in items {
            let shown = ref_shown(ctx.cui, workspace, WsList::Panels, index);
            let target = TreeTarget::WsItem(name.clone(), WsList::Panels, index);
            let row = row_line(ctx, label, 5, target.clone())
                .icon(palette_icon(&panels[index].id, shown))
                .muted(!known || !shown);
            out.push(super::tree::drop_target(ctx, row.view(), target));
        }
    }
}

macro_rules! item {
    ($key:literal, $e:expr) => {
        Item::new(crate::tr!("cui", $key), edit($e))
    };
    (dialog $key:literal, $m:expr) => {
        Item::new(format!("{}…", crate::tr!("cui", $key)), msg($m))
    };
}

fn name_dialog(at: Option<usize>) -> Msg {
    Msg::Dialog(Some(Dialog::Title(TitleFor::Workspace(at), String::new())))
}

/// "Add OnSwitch tool": the "Add tool" dialog.
pub fn tool_dialog() -> Dialog {
    Dialog::Tool {
        create: false,
        picked: None,
        toolbox: String::new(),
        draft: ToolDraft::default(),
        replace: false,
    }
}

/// "Add menu…" and its like, for list `which` of workspace `name`.
fn add_item(name: String, which: WsList, at: Option<usize>) -> Item {
    let label = match which {
        WsList::Menus => crate::tr!("cui", "ws-add-menu"),
        WsList::Toolbars => crate::tr!("cui", "ws-add-toolbar"),
        WsList::Panels => crate::tr!("cui", "ws-add-palette"),
        WsList::Ribbon => crate::tr!("cui", "ws-add-tab"),
        WsList::OnSwitch => crate::tr!("cui", "add-tool"),
    };
    Item::new(format!("{label}…"), edit(WsEdit::Add(name, which, at)))
}

/// What a new one for list `which` is called; `None` where the list takes
/// none of the file's own.
pub(super) fn new_label(which: WsList) -> Option<String> {
    match which {
        WsList::Menus => Some(crate::tr!("cui", "new-menu")),
        WsList::Toolbars => Some(crate::tr!("cui", "new-toolbar")),
        WsList::Ribbon => Some(crate::tr!("cui", "new-tab")),
        WsList::Panels | WsList::OnSwitch => None,
    }
}

/// What makes a new menu, toolbar or ribbon tab for workspace `name`, at
/// `at` in its list: its label, and the message that asks for a title.
pub(super) fn new_in(name: &str, which: WsList, at: Option<usize>) -> Option<(String, Message)> {
    let kind = TitleFor::InWorkspace {
        workspace: name.to_string(),
        which,
        at,
    };
    let ask = msg(Msg::Dialog(Some(Dialog::Title(kind, String::new()))));
    Some((new_label(which)?, ask))
}

/// [`new_in`] as a menu's row.
fn new_item(name: &str, which: WsList, at: Option<usize>) -> Option<Item> {
    let (label, ask) = new_in(name, which, at)?;
    Some(Item::new(format!("{label}…"), ask))
}

/// "Show palette", ticked when a switch to `workspace` shows palette
/// `index`; where it goes stays as it is. One the workspace leaves alone is
/// not ticked.
fn show_palette(workspace: &Workspace, index: usize) -> Item {
    let shown = crate::ui::cui::edit_workspace::panels_of(workspace)
        .get(index)
        .is_some_and(|p| p.display == Tristate::On);
    let show = WsEdit::Show(workspace.name.clone(), WsList::Panels, index, !shown);
    Item::new(crate::tr!("cui", "ws-show-palette"), edit(show)).mark(Mark::Check(shown))
}

/// [`show_palette`] for palette `id` of the right column, in the workspace
/// of the tree's picked row.
pub(super) fn listed_show_palette(ctx: &Ctx<'_>, id: &str) -> Option<Item> {
    let (TreeTarget::WsNode(name, _) | TreeTarget::WsItem(name, ..) | TreeTarget::WsSide(name, _)) =
        ctx.state.ws_pick.as_ref()?
    else {
        return None;
    };
    let workspace = ctx.cui.workspace(name)?;
    let index = crate::ui::cui::edit_workspace::panels_of(workspace)
        .iter()
        .position(|p| p.id.eq_ignore_ascii_case(id))?;
    Some(show_palette(workspace, index))
}

/// "Add palette…", to side `side`.
fn add_palette(name: String, side: PaletteSide) -> Item {
    let into = super::pick::PickInto::Side(name, side);
    Item::new(
        format!("{}…", crate::tr!("cui", "ws-add-palette")),
        msg(Msg::Dialog(Some(Dialog::Pick(into, None)))),
    )
}

/// The right-click menu of a Workspaces row; `None` when `target` is none.
pub fn menu_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Vec<Item>> {
    // Move up and Move down for a row that can be dragged within its list
    // of `len` rows: it takes the place of the one above or below.
    let moves = |index: usize, len: usize, to: &dyn Fn(usize) -> TreeTarget| {
        let step = |key: String, at: Option<usize>| match at.filter(|at| *at < len) {
            Some(at) => Item::new(key, edit(WsEdit::MoveTo(to(index), to(at)))),
            None => Item::new(key, Message::Noop).enabled(false),
        };
        [
            Item::Separator,
            step(crate::tr!("cui", "move-up"), index.checked_sub(1)),
            step(crate::tr!("cui", "move-down"), Some(index + 1)),
        ]
    };
    let mut out = match target {
        TreeTarget::WsRoot => vec![
            item!(dialog "new-workspace", name_dialog(None)),
            item!("add-separator", WsEdit::AddSeparator(None)),
        ],
        TreeTarget::WsEntry(index) => {
            let list = ctx.cui.switch_list();
            let entry = list.get(*index);
            let separator = entry.is_some_and(WsListEntry::is_separator);
            // A workspace is only copied, under a name typed after this.
            let copy = entry.filter(|_| !separator).map(|entry| {
                let what = What::Workspace {
                    name: entry.name.clone(),
                    title: String::new(),
                };
                super::tree_menu::to_partial(ctx, what, &entry.name, false)
            });
            vec![
                item!(dialog "new-workspace", name_dialog(Some(*index + 1))),
                item!("duplicate", WsEdit::AddCopy(*index)).enabled(!separator),
            ]
            .into_iter()
            .chain(copy)
            .chain([
                item!("add-separator", WsEdit::AddSeparator(Some(*index + 1))),
                item!("ws-delete", WsEdit::Delete(*index))
                    .enabled(crate::ui::cui::edit_workspace::can_remove(ctx.cui, *index)),
            ])
            .chain(moves(*index, list.len(), &TreeTarget::WsEntry))
            .collect()
        }
        TreeTarget::WsNode(name, which) => {
            let name = name.clone();
            match which {
                WsList::Panels => vec![add_palette(name, PaletteSide::Right)],
                _ => {
                    let new = new_item(&name, *which, None);
                    let add = add_item(name, *which, None);
                    std::iter::once(add).chain(new).collect()
                }
            }
        }
        // One that is on no side only shows or hides.
        TreeTarget::WsSide(_, PaletteSide::Unplaced) => Vec::new(),
        TreeTarget::WsSide(name, side) => vec![add_palette(name.clone(), *side)],
        TreeTarget::WsItem(name, which, index) => {
            let shown = ctx
                .cui
                .workspace(name)
                .is_some_and(|w| ref_shown(ctx.cui, w, *which, *index));
            let (n, w, i) = (name.clone(), *which, *index);
            let show = |key: String| {
                Item::new(key, edit(WsEdit::Show(n.clone(), w, i, !shown))).mark(Mark::Check(shown))
            };
            let remove = item!("ws-remove", WsEdit::Remove(n.clone(), w, i));
            // The row that makes a new one, after the one that adds one.
            let with_new = |mut rows: Vec<Item>| {
                rows.splice(3..3, new_item(&n, w, Some(i + 1)));
                rows
            };
            match which {
                WsList::Menus => with_new(vec![
                    show(crate::tr!("cui", "ws-show-menu")),
                    Item::Separator,
                    add_item(n.clone(), w, Some(i + 1)),
                    remove,
                ]),
                WsList::Toolbars => with_new(vec![
                    show(crate::tr!("cui", "ws-show-toolbar")),
                    Item::Separator,
                    add_item(n.clone(), w, Some(i + 1)),
                    remove,
                ]),
                WsList::Ribbon => with_new(vec![
                    show(crate::tr!("cui", "ws-show-tab")),
                    Item::Separator,
                    add_item(n.clone(), w, Some(i + 1)),
                    remove,
                ]),
                WsList::OnSwitch => vec![
                    add_item(n.clone(), w, Some(i + 1)),
                    item!("ws-delete-tool", WsEdit::Remove(n.clone(), w, i)),
                ],
                WsList::Panels => {
                    let side = ctx
                        .cui
                        .workspace(name)
                        .and_then(|w| {
                            crate::ui::cui::edit_workspace::panels_of(w)
                                .get(*index)
                                .map(PaletteSide::of)
                        })
                        .filter(|side| *side != PaletteSide::Unplaced)
                        .unwrap_or(PaletteSide::Right);
                    ctx.cui
                        .workspace(name)
                        .map(|w| show_palette(w, i))
                        .into_iter()
                        .chain([Item::Separator, add_palette(n, side), remove])
                        .collect()
                }
            }
        }
        _ => return None,
    };
    if let TreeTarget::WsItem(name, which, index) = target {
        let len = ctx.cui.workspace(name).map_or(0, |w| {
            crate::ui::cui::edit_workspace::list_len(ctx.cui, w, *which)
        });
        let at = out.len() - 1;
        out.splice(at..at, super::tree_menu::replace_item(target));
        // The palettes are listed A to Z.
        if *which != WsList::Panels {
            let (name, which) = (name.clone(), *which);
            out.extend(moves(*index, len, &|at| {
                TreeTarget::WsItem(name.clone(), which, at)
            }));
        }
    }
    Some(out)
}

// ── Properties ───────────────────────────────────────────────────────────

/// A text property. What is typed waits as a draft and takes effect on
/// Enter (or when another row is picked, or on Apply).
fn field<'a>(ctx: &Ctx<'a>, which: WsField, value: &str) -> Element<'a, Message> {
    hinted_field(ctx, which, value, "")
}

/// [`field`] showing `hint` greyed while it is empty.
fn hinted_field<'a>(
    ctx: &Ctx<'a>,
    which: WsField,
    value: &str,
    hint: &str,
) -> Element<'a, Message> {
    look::draft_input(
        &ctx.state.ws_draft,
        &which,
        value,
        hint,
        move |s| edit(WsEdit::Draft(which, s)),
        edit(WsEdit::Commit),
    )
}

/// The workspace's description in its field: as typed, else as it is.
pub fn shown_description(state: &super::State, workspace: &Workspace) -> String {
    match &state.ws_draft {
        Some((WsField::Description, text)) => text.clone(),
        _ => crate::ui::cui::workspace_description(workspace),
    }
}

/// A palette's position or size, in whole pixels.
fn num(value: Option<f32>) -> String {
    value
        .filter(|v| v.is_finite())
        .map(|v| format!("{}", v.round() as i64))
        .unwrap_or_default()
}

fn yes_no() -> Vec<(bool, String)> {
    vec![
        (true, crate::tr!("cui", "ws-yes")),
        (false, crate::tr!("cui", "ws-no")),
    ]
}

fn on_off_keep() -> Vec<(Tristate, String)> {
    vec![
        (Tristate::On, crate::tr!("cui", "ws-on")),
        (Tristate::Off, crate::tr!("cui", "ws-off")),
        (Tristate::Keep, crate::tr!("cui", "ws-keep")),
    ]
}

/// A list property; picking sends `pick(value)`.
fn select<'a, T: Copy + PartialEq + 'a>(
    current: T,
    options: Vec<(T, String)>,
    pick: impl Fn(T) -> WsEdit + 'a,
) -> Element<'a, Message> {
    super::props::select(current, options, move |v| Msg::Ws(pick(v)))
}

/// A row, marked when its value differs from what is in effect.
fn marked<'a>(name: String, control: Element<'a, Message>, changed: bool) -> Prop<'a> {
    prop_marked(name, control, changed)
}

fn grey<'a>(name: String, value: &str) -> Prop<'a> {
    super::props::read_only(name, value)
}

pub(super) fn props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    let list = ctx.cui.switch_list();
    match ctx.state.ws_pick.as_ref() {
        Some(TreeTarget::WsEntry(index)) => match list.get(*index) {
            Some(entry) if entry.is_separator() => separator_props(entry),
            Some(entry) => match ctx.cui.workspace(&entry.name) {
                Some(workspace) => workspace_props(ctx, entry, workspace),
                None => Vec::new(),
            },
            None => Vec::new(),
        },
        Some(TreeTarget::WsSide(name, side)) => match ctx.cui.workspace(name) {
            Some(workspace) => side_props(workspace, *side),
            None => Vec::new(),
        },
        Some(TreeTarget::WsNode(_, WsList::Panels)) => {
            vec![prop_note(crate::tr!("cui", "ws-panels-hint"), false)]
        }
        Some(TreeTarget::WsNode(_, WsList::OnSwitch)) => {
            vec![prop_note(crate::tr!("cui", "ws-on-switch-hint"), false)]
        }
        Some(TreeTarget::WsItem(name, which, index)) => match ctx.cui.workspace(name) {
            Some(workspace) => item_props(ctx, workspace, *which, *index),
            None => Vec::new(),
        },
        _ => vec![prop_note(crate::tr!("cui", "pick-workspace"), false)],
    }
}

fn separator_props<'a>(entry: &WsListEntry) -> Vec<Prop<'a>> {
    vec![
        prop_head(crate::tr!("cui", "ws-head-separator")),
        grey(crate::tr!("cui", "ws-prop-name"), &entry.name),
        prop_row(
            crate::tr!("cui", "ws-prop-display"),
            select(entry.display, yes_no(), WsEdit::Display),
        ),
    ]
}

fn workspace_props<'a>(
    ctx: &Ctx<'a>,
    entry: &WsListEntry,
    workspace: &'a Workspace,
) -> Vec<Prop<'a>> {
    let was = ctx.applied.workspace_by_id(workspace.uid());
    let was_entry = ctx
        .applied
        .switch_list()
        .into_iter()
        .find(|e| e.name.eq_ignore_ascii_case(&entry.name));
    let changed = |f: &dyn Fn(&Workspace) -> bool| was.is_none_or(f);
    let sizes = vec![
        (ButtonSize::Small, crate::tr!("toolbar", "size-small")),
        (ButtonSize::Large, crate::tr!("toolbar", "size-large")),
        (
            ButtonSize::ExtraLarge,
            crate::tr!("toolbar", "size-extra-large"),
        ),
    ];
    let qats = WsQat::ALL.into_iter().map(|q| (q, q.label())).collect();
    vec![
        prop_head(crate::tr!("cui", "ws-head-workspace")),
        marked(
            crate::tr!("cui", "ws-prop-name"),
            field(ctx, WsField::Name, &workspace.name),
            changed(&|w| w.name != workspace.name),
        ),
        marked(
            crate::tr!("cui", "ws-prop-display"),
            select(entry.display, yes_no(), WsEdit::Display),
            was_entry.is_none_or(|e| e.display != entry.display),
        ),
        marked(
            crate::tr!("cui", "ws-prop-description"),
            super::props::long_field(
                ctx,
                &shown_description(ctx.state, workspace),
                "",
                |text| Msg::Ws(WsEdit::Draft(WsField::Description, text)),
                Some(edit(WsEdit::Commit)),
            ),
            changed(&|w| w.description != workspace.description),
        ),
        grey(crate::tr!("cui", "ws-prop-id"), workspace.uid()),
        marked(
            crate::tr!("cui", "ws-prop-menubar"),
            select(workspace.menubar, on_off_keep(), WsEdit::Menubar),
            changed(&|w| w.menubar != workspace.menubar),
        ),
        marked(
            crate::tr!("cui", "ws-prop-ribbon"),
            select(workspace.ribbon, on_off_keep(), WsEdit::Ribbon),
            changed(&|w| w.ribbon != workspace.ribbon),
        ),
        marked(
            crate::tr!("cui", "ws-prop-default"),
            select(workspace.default, yes_no(), WsEdit::Default),
            changed(&|w| w.default != workspace.default),
        ),
        marked(
            crate::tr!("cui", "ws-prop-qat"),
            select(workspace.qat, qats, WsEdit::Qat),
            changed(&|w| w.qat != workspace.qat),
        ),
        marked(
            crate::tr!("toolbar", "menu-size"),
            select(workspace.button_size, sizes, WsEdit::Size),
            changed(&|w| w.button_size != workspace.button_size),
        ),
    ]
}

/// The list an entry is picked from: every menu, toolbar or tab by its
/// title, giving the ID it is kept by; the current one first, by its ID,
/// when the file lacks it.
fn pick_select<'a>(current: &str, mut options: Vec<(String, String)>) -> Element<'a, Message> {
    if !options
        .iter()
        .any(|(id, _)| id.eq_ignore_ascii_case(current))
    {
        options.insert(0, (current.to_string(), current.to_string()));
    }
    id_select(current, options, WsEdit::RefId)
}

/// A list of `options` (ID and label) with `current` picked, the first
/// when it is not among them; `on` takes the ID picked.
fn id_select<'a>(
    current: &str,
    options: Vec<(String, String)>,
    on: impl Fn(String) -> WsEdit + 'a,
) -> Element<'a, Message> {
    let at = options
        .iter()
        .position(|(id, _)| id.eq_ignore_ascii_case(current))
        .unwrap_or(0);
    let ids: Vec<String> = options.iter().map(|(id, _)| id.clone()).collect();
    let labeled = options
        .into_iter()
        .enumerate()
        .map(|(i, (_, label))| (i, label))
        .collect();
    select(at, labeled, move |i| {
        on(ids.get(i).cloned().unwrap_or_default())
    })
}

fn group(ctx: &Ctx<'_>) -> String {
    super::tree::group_name(ctx.cui)
}

fn item_props<'a>(
    ctx: &Ctx<'a>,
    workspace: &'a Workspace,
    which: WsList,
    index: usize,
) -> Vec<Prop<'a>> {
    let shown = ref_shown(ctx.cui, workspace, which, index);
    let display = || {
        prop_row(
            crate::tr!("cui", "ws-prop-display"),
            select(shown, yes_no(), WsEdit::Display),
        )
    };
    match which {
        WsList::Menus => {
            let id = match &workspace.menus {
                Some(menus) => menus.get(index).map(|m| m.id.clone()),
                None => ctx.cui.menus.get(index).map(|m| m.alias.clone()),
            }
            .unwrap_or_default();
            let menus = ctx
                .cui
                .menus
                .iter()
                .map(|m| (m.alias.clone(), plain(&m.title)))
                .collect();
            vec![
                prop_head(crate::tr!("cui", "ws-head-menu")),
                grey(crate::tr!("cui", "ws-prop-menu-group"), &group(ctx)),
                prop_row(crate::tr!("cui", "ws-prop-title"), pick_select(&id, menus)),
                grey(crate::tr!("cui", "ws-prop-id"), &id),
                display(),
            ]
        }
        WsList::Toolbars => {
            let Some(bar) = workspace.toolbars.get(index) else {
                return Vec::new();
            };
            let toolbars = ctx
                .cui
                .toolbars
                .iter()
                .map(|t| (t.alias.clone(), plain(&t.title)))
                .collect();
            let id = ctx
                .cui
                .toolbar(&bar.alias)
                .filter(|t| !t.uid.is_empty())
                .map_or(bar.alias.as_str(), |t| t.uid.as_str());
            let positions = ToolbarPos::ALL
                .into_iter()
                .map(|p| (p, super::props::position_name(p)))
                .collect();
            let mut out = vec![
                prop_head(crate::tr!("cui", "ws-head-toolbar")),
                grey(crate::tr!("cui", "ws-prop-menu-group"), &group(ctx)),
                prop_row(
                    crate::tr!("cui", "ws-prop-title"),
                    pick_select(&bar.alias, toolbars),
                ),
                grey(crate::tr!("cui", "ws-prop-id"), id),
                display(),
                prop_row(
                    crate::tr!("cui", "ws-prop-position"),
                    select(bar.pos, positions, WsEdit::ToolbarPos),
                ),
            ];
            if bar.pos == ToolbarPos::Floating {
                out.push(prop_row(
                    crate::tr!("cui", "ws-prop-x"),
                    field(ctx, WsField::X, &bar.x.to_string()),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "ws-prop-y"),
                    field(ctx, WsField::Y, &bar.y.to_string()),
                ));
            } else {
                out.push(prop_row(
                    crate::tr!("cui", "ws-prop-row"),
                    field(ctx, WsField::Row, &bar.row.to_string()),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "ws-prop-column"),
                    field(ctx, WsField::Column, &bar.offset.to_string()),
                ));
            }
            out
        }
        WsList::Panels => match crate::ui::cui::edit_workspace::panels_of(workspace).get(index) {
            Some(panel) => panel_props(ctx, workspace, panel),
            None => Vec::new(),
        },
        WsList::Ribbon => {
            let id = workspace
                .ribbon_tabs
                .as_ref()
                .and_then(|t| t.get(index))
                .map(|t| t.id.clone())
                .unwrap_or_default();
            let own = ctx.cui.ribbon_tab(&id);
            let title = tab_title(ctx, &id).unwrap_or_default();
            vec![
                prop_head(crate::tr!("cui", "ws-head-tab")),
                grey(crate::tr!("cui", "ws-prop-menu-group"), &group(ctx)),
                prop_row(
                    crate::tr!("cui", "ws-prop-title"),
                    pick_select(&id, all_tabs_of(ctx.cui, ctx.ribbon)),
                ),
                grey(crate::tr!("cui", "ws-prop-id"), &id),
                display(),
                grey(crate::tr!("cui", "ws-prop-label"), &title),
                grey(
                    crate::tr!("cui", "ws-prop-key-tip"),
                    own.map(|t| t.keytip.as_str()).unwrap_or_default(),
                ),
            ]
        }
        WsList::OnSwitch => {
            let id = workspace.on_switch.get(index).cloned().unwrap_or_default();
            let mut out = vec![
                prop_head(crate::tr!("cui", "ws-head-tool")),
                grey(crate::tr!("cui", "ws-prop-tool-id"), &id),
            ];
            out.extend(super::props::command_props(ctx, &id, &|w, v, h| {
                super::props::instant_field(ctx, w, v, h)
            }));
            out
        }
    }
}

/// A docked side's settings: the palette in front and how it shows.
fn side_props<'a>(workspace: &Workspace, side: PaletteSide) -> Vec<Prop<'a>> {
    let Some(stack) = side.stack() else {
        return Vec::new();
    };
    let setting = workspace
        .stacks
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(stack));
    let active = setting.map(|s| s.active.clone()).unwrap_or_default();
    let fold = setting.map_or(SideFold::Open, |s| SideFold::from_key(&s.collapse));
    let mut palettes: Vec<(String, String)> = crate::ui::cui::edit_workspace::panels_of(workspace)
        .iter()
        .filter(|p| {
            PaletteSide::of(p) == side && crate::ui::dock::PanelId::from_cui_id(&p.id).is_some()
        })
        .map(|p| (p.id.clone(), panel_label(p).0))
        .collect();
    palettes.sort_by_key(|(_, label)| label.to_lowercase());
    let folds = vec![
        (SideFold::Open, crate::tr!("cui", "ws-fold-open")),
        (SideFold::Folded, crate::tr!("cui", "ws-fold-folded")),
        (SideFold::AutoHide, crate::tr!("cui", "ws-fold-auto")),
    ];
    vec![
        prop_head(crate::tr!("cui", "ws-head-side")),
        grey(crate::tr!("cui", "ws-prop-id"), stack),
        prop_row(
            crate::tr!("cui", "ws-side-front"),
            id_select(&active, palettes, WsEdit::SideFront),
        ),
        prop_row(
            crate::tr!("cui", "ws-side-fold"),
            select(fold, folds, WsEdit::SideFold),
        ),
    ]
}

fn panel_props<'a>(ctx: &Ctx<'a>, workspace: &Workspace, panel: &WsPanel) -> Vec<Prop<'a>> {
    let (title, known) = panel_label(panel);
    // A palette OCS does not have: shown as the file has it, not edited.
    if !known {
        return vec![
            prop_head(crate::tr!("cui", "ws-head-panel")),
            grey(crate::tr!("cui", "ws-prop-id"), &panel.id),
            grey(crate::tr!("cui", "ws-prop-title"), &title),
            grey(
                crate::tr!("cui", "ws-prop-display"),
                panel.display.yes_no_key(),
            ),
            grey(crate::tr!("cui", "ws-stack-id"), &panel.stack),
        ];
    }
    let displays = vec![
        (Tristate::On, crate::tr!("cui", "ws-show")),
        (Tristate::Off, crate::tr!("cui", "ws-hide")),
        (Tristate::Keep, crate::tr!("cui", "ws-keep")),
    ];
    let mut states = vec![
        (Some(PanelState::Floating), crate::tr!("cui", "ws-floating")),
        (Some(PanelState::Left), crate::tr!("cui", "ws-dock-left")),
        (Some(PanelState::Right), crate::tr!("cui", "ws-dock-right")),
        (None, crate::tr!("cui", "ws-keep")),
    ];
    // A file from another program may dock at the top or bottom: shown,
    // not offered.
    match panel.state {
        Some(PanelState::Top) => states.push((panel.state, crate::tr!("cui", "ws-dock-top"))),
        Some(PanelState::Bottom) => states.push((panel.state, crate::tr!("cui", "ws-dock-bottom"))),
        _ => {}
    }
    let mut out = vec![
        prop_head(crate::tr!("cui", "ws-head-panel")),
        grey(crate::tr!("cui", "ws-prop-id"), &panel.id),
        grey(crate::tr!("cui", "ws-prop-title"), &title),
        prop_row(
            crate::tr!("cui", "ws-prop-display"),
            select(panel.display, displays, WsEdit::PanelDisplay),
        ),
        prop_row(
            crate::tr!("cui", "ws-state"),
            select(panel.state, states, WsEdit::PanelState),
        ),
    ];
    let row = |key: String, which: WsField, value: String| prop_row(key, field(ctx, which, &value));
    // A size or position the workspace does not give: greyed, its default.
    let sized = |key: String, which: WsField, value: Option<f32>, default: Option<f32>| {
        let hint = look::default_hint(default);
        prop_row(key, hinted_field(ctx, which, &num(value), &hint))
    };
    let (left, top) = crate::ui::dock::FLOAT_AT;
    let width = PanelId::from_cui_id(&panel.id).map(PanelId::default_width);
    match panel.state {
        Some(PanelState::Floating) => {
            out.push(sized(
                crate::tr!("cui", "ws-float-left"),
                WsField::FloatLeft,
                panel.float_x,
                Some(left),
            ));
            out.push(sized(
                crate::tr!("cui", "ws-float-top"),
                WsField::FloatTop,
                panel.float_y,
                Some(top),
            ));
            out.push(sized(
                crate::tr!("cui", "ws-float-width"),
                WsField::FloatWidth,
                panel.float_width,
                width,
            ));
            out.push(sized(
                crate::tr!("cui", "ws-float-height"),
                WsField::FloatHeight,
                panel.float_height,
                Some(crate::ui::dock::FLOAT_H),
            ));
        }
        Some(_) => {
            // Counted from 1 on the page.
            let place = crate::ui::cui::edit_workspace::palette_place(workspace, &panel.id);
            let shown = |n: Option<u32>| n.map(|n| (n + 1).to_string()).unwrap_or_default();
            out.push(row(
                crate::tr!("cui", "ws-group"),
                WsField::Group,
                shown(place.map(|(group, _)| group)),
            ));
            out.push(row(
                crate::tr!("cui", "ws-place"),
                WsField::Place,
                shown(place.map(|(_, row)| row)),
            ));
            out.push(sized(
                crate::tr!("cui", "ws-dock-width"),
                WsField::DockWidth,
                panel.dock_width,
                None,
            ));
            out.push(sized(
                crate::tr!("cui", "ws-dock-height"),
                WsField::DockHeight,
                panel.dock_height,
                None,
            ));
        }
        None => {}
    }
    out
}

/// Every panel OCS has, each left as it is: what a new workspace starts
/// with.
pub fn keep_panels() -> Vec<WsPanel> {
    crate::ui::cui::edit_workspace::known_panels()
}

/// The workspace and list a picked row of the Workspaces page belongs to.
pub fn picked_list(target: Option<&TreeTarget>) -> Option<(String, WsList, Option<usize>)> {
    match target? {
        TreeTarget::WsNode(name, which) => Some((name.clone(), *which, None)),
        TreeTarget::WsItem(name, which, index) => Some((name.clone(), *which, Some(*index))),
        _ => None,
    }
}

/// The workspace a switch-list entry names, if it is one.
pub fn entry_workspace(cui: &CuiFile, index: usize) -> Option<String> {
    cui.switch_list()
        .get(index)
        .filter(|e| !e.is_separator())
        .map(|e| e.name.clone())
}
