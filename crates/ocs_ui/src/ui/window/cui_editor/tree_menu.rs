//! The tree's right-click menus: on the group, load or
//! start a partial file and add a toolbar or menu; on a toolbar or a menu,
//! add what goes in it; on an item, add after it, move it, delete it.

use super::pick::PickInto;
use super::{msg, Ctx, Dialog, Msg, Node, TitleFor, TreeTarget};
use crate::ui::cui::partial_move::What;
use crate::ui::kit::menu::Item;
use crate::ui::message::Message;

fn add_tool() -> Msg {
    Msg::Dialog(Some(super::workspaces::tool_dialog()))
}

/// "New shortcut menu…" into the user's file or partial file `file`.
fn append_context_menu(file: Option<String>) -> Msg {
    Msg::Dialog(Some(Dialog::ContextMenu(Box::new(
        super::context_menu::CtxDraft::new(file),
    ))))
}

/// The window with a list to pick from.
fn pick(into: PickInto) -> Msg {
    Msg::Dialog(Some(Dialog::Pick(into, None)))
}

fn title_dialog(kind: TitleFor) -> Msg {
    Msg::Dialog(Some(Dialog::Title(kind, String::new())))
}

/// A row labelled by a `cui` key; `dialog` adds the "…" of a row that
/// opens a dialog.
macro_rules! item {
    ($key:literal, $m:expr) => {
        Item::new(crate::tr!("cui", $key), msg($m))
    };
    (dialog $key:literal, $m:expr) => {
        Item::new(format!("{}…", crate::tr!("cui", $key)), msg($m))
    };
}

/// The rows that replace (where it can be), move and delete an item.
fn edits(out: &mut Vec<Item>, replace: Option<Item>) {
    out.push(Item::Separator);
    out.extend(replace);
    out.push(item!("move-up", Msg::Move(true)));
    out.push(item!("move-down", Msg::Move(false)));
    out.push(item!("delete", Msg::Delete));
}

/// Load partial… and New partial…, the main-file row's first items.
fn partial_items() -> Vec<Item> {
    vec![
        item!("load-partial", Msg::LoadPartial),
        item!("new-partial", Msg::NewPartial),
    ]
}

/// What the row of a loaded partial file does with that file: save it, put
/// it back as it was saved, or unload it.
fn loaded_items(ctx: &Ctx<'_>, group: &str) -> Vec<Item> {
    use crate::ui::style::panel_look::art;
    let origin = ctx.loaded.origins().get(&group.to_ascii_lowercase());
    let on_disk = origin.is_some_and(|origin| origin.path.is_some());
    vec![
        item!("save-partial", Msg::SavePartial(group.to_string())),
        item!("save-partial-as", Msg::SavePartialAs(group.to_string())),
        item!("revert-partial", Msg::RevertPartial(group.to_string()))
            .enabled(on_disk && ctx.loaded.unsaved(group)),
        Item::new(
            crate::tr!("cui", "unload-group", group = group.to_string()),
            msg(Msg::UnloadPartial(group.to_string())),
        )
        .icon(art::FOLDER_MINUS),
        Item::Separator,
    ]
}

/// Move to partial file ▸ or, for what is not the user's `own`, Copy to
/// partial file ▸: the loaded files but the one `alias` is in, and a new
/// one.
pub(super) fn to_partial(ctx: &Ctx<'_>, what: What, alias: &str, own: bool) -> Item {
    let label = if own {
        crate::tr!("cui", "move-to-partial")
    } else {
        crate::tr!("cui", "copy-to-partial")
    };
    let mut files: Vec<Item> = ctx
        .partials
        .iter()
        .filter(|group| crate::ui::cui::merge::without_group(group, alias).is_none())
        .map(|group| {
            Item::new(
                group.clone(),
                msg(Msg::ToPartial(what.clone(), group.clone())),
            )
        })
        .collect();
    // The browser has no place to make a file in.
    if cfg!(not(target_arch = "wasm32")) {
        if !files.is_empty() {
            files.push(Item::Separator);
        }
        let new = item!("to-new-partial", Msg::ToNewPartial(what));
        files.push(new.icon(crate::ui::style::panel_look::art::FILE));
    }
    Item::submenu(label, msg(Msg::PartialMenu), files).open(ctx.state.partial_menu)
}

/// "Replace panel" and its like, for a list of `of`.
pub(super) fn replace_label(of: super::pick::Of) -> String {
    use super::pick::Of;
    match of {
        Of::StateTabs | Of::Tabs => crate::tr!("cui", "replace-tab"),
        Of::Menus => crate::tr!("cui", "replace-menu"),
        Of::Toolbars => crate::tr!("cui", "replace-toolbar"),
        Of::Controls => crate::tr!("cui", "replace-control"),
        _ => crate::tr!("cui", "replace-panel"),
    }
}

/// The row that puts another in the place of what `target` refers to: from a
/// list, or for an On Switch command from the commands.
pub(super) fn replace_item(target: &TreeTarget) -> Option<Item> {
    use crate::ui::cui::edit_workspace::WsList;
    if matches!(target, TreeTarget::WsItem(_, WsList::OnSwitch, _)) {
        return replace_command(true);
    }
    let of = super::pick::replaced_from(target)?;
    let into = PickInto::Replace(Box::new(target.clone()));
    Some(Item::new(
        format!("{}…", replace_label(of)),
        msg(pick(into)),
    ))
}

/// "Replace control…", for a row that is one.
pub(super) fn replace_control(target: &TreeTarget, is_one: bool) -> Option<Item> {
    replace_item(target).filter(|_| is_one)
}

/// "Replace command…", for a row that runs one.
pub(super) fn replace_command(runs_one: bool) -> Option<Item> {
    let ask = Dialog::Tool {
        create: false,
        picked: None,
        toolbox: String::new(),
        draft: super::ToolDraft::default(),
        replace: true,
    };
    runs_one.then(|| item!(dialog "replace-command", Msg::Dialog(Some(ask))))
}

/// Duplicate and Move or Copy to partial file for a row of the right column's
/// list; none for what comes from no customization file.
fn listed_items(ctx: &Ctx<'_>, of: super::pick::Of, id: &str) -> Vec<Item> {
    use super::pick::Of;
    let (cui, below) = (ctx.cui, ctx.below_user);
    let (what, there, shipped) = match of {
        Of::Panels => (
            What::Panel(id.to_string()),
            cui.ribbon_panel(id).is_some(),
            below.ribbon_panel(id).is_some(),
        ),
        Of::StateTabs | Of::Tabs => (
            What::Tab(id.to_string()),
            cui.ribbon_tab(id).is_some(),
            below.ribbon_tab(id).is_some(),
        ),
        Of::Menus => (
            What::Menu(id.to_string()),
            cui.menu(id).is_some(),
            below.menu(id).is_some(),
        ),
        Of::Toolbars => (
            What::Toolbar(id.to_string()),
            cui.toolbar(id).is_some(),
            below.toolbar(id).is_some(),
        ),
        Of::Palettes | Of::Controls => return Vec::new(),
    };
    if !there {
        return Vec::new();
    }
    let copy = Msg::DuplicateListed(of, id.to_string());
    let mut out = vec![Item::Separator, item!("duplicate", copy)];
    if !id.eq_ignore_ascii_case(crate::ui::cui::ribbon::MY_TOOLS) {
        out.push(to_partial(ctx, what, id, !shipped));
    }
    out
}

/// Move or Copy to partial file for a command or toolbox of the Command
/// List.
fn tools_to_partial(ctx: &Ctx<'_>, what: What, name: &str) -> Item {
    let moves = crate::ui::cui::partial_tools::moves(
        ctx.user,
        ctx.main,
        ctx.loaded.partials(),
        ctx.cui,
        &what,
    );
    to_partial(ctx, what, name, moves)
}

/// The page's row that adds one of the right column's: the `cui` key of
/// where it goes, and whether the row picked in the tree takes it; `None`
/// on a page that takes none.
fn add_to(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<(&'static str, bool)> {
    use TreeTarget as T;
    let state = ctx.state;
    Some(match state.node {
        Node::Toolbars => ("add-to-toolbar", state.toolbar.is_some()),
        Node::Qat => ("add-to-qat", true),
        Node::Menus => ("add-to-menu", state.menu.is_some()),
        Node::ShortcutMenus => ("add-to-shortcut-menu", state.menu.is_some()),
        Node::RibbonTabs | Node::RibbonPanels => match &state.ribbon_pick {
            Some(T::RibbonTab(_) | T::RibbonTabPanel(..)) => ("add-to-tab", true),
            Some(T::TabRule(_) | T::TabRuleTab(..)) => ("add-to-state", true),
            picked => (
                "add-to-panel",
                matches!(picked, Some(T::RibbonPanel(_) | T::PanelPart(..))),
            ),
        },
        Node::Workspaces => match target {
            T::Listed(of, id) => ("add-to-workspace", !super::pick::is_placed(ctx, *of, id)),
            _ => ("add-to-on-switch", true),
        },
        Node::MouseButtons | Node::DoubleClick => match &state.mouse_pick {
            Some(T::MouseButton(..)) => ("use-for-button", true),
            picked => (
                "use-for-double-click",
                matches!(picked, Some(T::DoubleClick(_))),
            ),
        },
        Node::Keyboard | Node::ObjectProps | Node::Aliases | Node::Lisp => return None,
    })
}

/// The row that puts `target` of the right column where the tree's pick is,
/// as a double-click on it does: it says where that is.
fn add_to_item(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Item> {
    let (key, on) = add_to(ctx, target)?;
    let add = match target {
        TreeTarget::Tool(id) => Msg::AddTool(super::tools::command_draft(ctx.cui.command(id)?)),
        TreeTarget::PluginTool(draft) => Msg::AddTool((**draft).clone()),
        TreeTarget::Listed(of, id) => Msg::AddItem(*of, id.clone()),
        _ => return None,
    };
    let label = crate::i18n::loader().get_attr("cui", key);
    Some(Item::new(label, msg(add)).enabled(on))
}

/// The right-click menu of a row of the Command List: a file, a toolbox
/// or a tool.
fn tools_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Vec<Item> {
    match target {
        TreeTarget::FileGroup(group) => {
            let mut out = group
                .as_deref()
                .map(|group| loaded_items(ctx, group))
                .unwrap_or_default();
            out.extend(partial_items());
            out.push(Item::Separator);
            out.push(item!(dialog "new-toolbox", Msg::AppendToolbox(group.clone())));
            out
        }
        TreeTarget::Toolbox(name) => vec![
            item!(dialog "add-tool", Msg::NewToolIn(name.clone(), None)),
            tools_to_partial(ctx, What::Toolbox(name.clone()), name),
            Item::Separator,
            item!("delete", Msg::DeleteToolbox(name.clone())),
        ],
        TreeTarget::Tool(id) => {
            let mut out: Vec<Item> = add_to_item(ctx, target).into_iter().collect();
            if !out.is_empty() {
                out.push(Item::Separator);
            }
            if let Some(command) = ctx.cui.command(id) {
                let after = ctx
                    .cui
                    .toolbox_tools(&command.group)
                    .iter()
                    .position(|c| c.id.eq_ignore_ascii_case(id))
                    .map(|at| at + 1);
                out.push(item!(dialog "add-tool", Msg::NewToolIn(command.group.clone(), after)));
                out.push(item!("duplicate", Msg::DuplicateTool(id.clone())));
                out.push(tools_to_partial(ctx, What::Command(id.clone()), id));
                out.push(Item::Separator);
            }
            out.push(item!("delete", Msg::DeleteTool(id.clone())));
            out
        }
        _ => Vec::new(),
    }
}

/// What a file's row makes or adds on the page shown: a toolbar, a menu, a
/// right-click menu, or (the main file's) a Quick Access Toolbar entry;
/// `into` names a partial file.
fn append_items(ctx: &Ctx<'_>, into: Option<String>, out: &mut Vec<Item>) {
    match ctx.state.node {
        Node::Toolbars => {
            out.push(Item::Separator);
            out.push(item!(dialog "new-toolbar", title_dialog(TitleFor::Toolbar(into))));
        }
        Node::Menus => {
            out.push(Item::Separator);
            out.push(item!(dialog "new-menu", title_dialog(TitleFor::Menu(into))));
        }
        Node::Qat if into.is_none() => {
            out.push(Item::Separator);
            out.push(item!(dialog "add-tool", add_tool()));
            out.push(item!(dialog "add-control", pick(PickInto::Control)));
            out.push(item!("add-separator", Msg::AppendSeparator));
        }
        Node::ShortcutMenus => {
            out.push(Item::Separator);
            out.push(item!(dialog "new-context-menu", append_context_menu(into)));
        }
        Node::MouseButtons | Node::DoubleClick => {
            out.push(Item::Separator);
            out.push(super::mouse::add_item(into));
        }
        // A key is the user's, whatever file its command is in.
        Node::Keyboard => {
            out.push(Item::Separator);
            out.push(super::keys::add_item());
            out.push(super::keys::reset_item());
        }
        Node::Lisp => {
            out.push(Item::Separator);
            out.push(super::lisp::add_item(into));
        }
        _ => {}
    }
}

/// Whether row `target` has a right-click menu. Asked for every row, so
/// the menu itself is made only where it can be empty.
pub fn has_items(ctx: &Ctx<'_>, target: &TreeTarget) -> bool {
    match target {
        TreeTarget::WsSide(..)
        | TreeTarget::WsNode(..)
        | TreeTarget::WsItem(..)
        | TreeTarget::PluginTool(_)
        | TreeTarget::LispFile(_)
        | TreeTarget::Listed(..) => !items(ctx, target).is_empty(),
        // The mouse buttons are what they are.
        TreeTarget::RibbonNode(node, _) => *node != Node::MouseButtons,
        _ => true,
    }
}

pub fn items(ctx: &Ctx<'_>, target: &TreeTarget) -> Vec<Item> {
    let page = super::ribbon::menu_items(ctx, target)
        .or_else(|| super::workspaces::menu_items(ctx, target))
        .or_else(|| super::mouse::menu_items(ctx, target))
        .or_else(|| super::keys::menu_items(ctx, target))
        .or_else(|| super::object_props::menu_items(ctx, target))
        .or_else(|| super::lisp::menu_items(ctx, target));
    if let Some(items) = page {
        // Every page's main-file row loads or starts a partial file first.
        if !matches!(target, TreeTarget::Group | TreeTarget::WsRoot) {
            return items;
        }
        let mut out = partial_items();
        if !items.is_empty() {
            out.push(Item::Separator);
            out.extend(items);
        }
        return out;
    }
    match target {
        // The Command List's rows (see `tools`).
        TreeTarget::FileGroup(_) | TreeTarget::Toolbox(_) | TreeTarget::Tool(_) => {
            tools_items(ctx, target)
        }
        TreeTarget::PluginTool(_) | TreeTarget::Listed(..) => {
            let shown = match target {
                TreeTarget::Listed(super::pick::Of::Palettes, id) => {
                    super::workspaces::listed_show_palette(ctx, id)
                }
                _ => None,
            };
            let mut out: Vec<Item> = add_to_item(ctx, target).into_iter().chain(shown).collect();
            if let TreeTarget::Listed(of, id) = target {
                out.extend(listed_items(ctx, *of, id));
            }
            if matches!(out.first(), Some(Item::Separator)) {
                out.remove(0);
            }
            out
        }
        TreeTarget::Group => {
            let mut out = partial_items();
            append_items(ctx, None, &mut out);
            out
        }
        // A partial file: save or unload it, or load or start another.
        TreeTarget::Partial(group) => {
            let mut out = loaded_items(ctx, group);
            out.extend(partial_items());
            append_items(ctx, Some(group.clone()), &mut out);
            out
        }
        // Only what the page makes; its file's row has the rest.
        TreeTarget::ShortcutKind(..) | TreeTarget::RibbonNode(Node::DoubleClick, _) => {
            page_items(ctx, target)
        }
        TreeTarget::Toolbar(alias) => {
            let shipped = ctx.below_user.toolbar(alias).is_some();
            let edited = ctx.user.toolbar(alias).is_some();
            let mut out = vec![
                item!(dialog "add-tool", add_tool()),
                item!(dialog "add-flyout", pick(PickInto::Flyout)),
                item!(dialog "add-control", pick(PickInto::Control)),
                item!("add-separator", Msg::AppendSeparator),
                Item::Separator,
                item!("duplicate", Msg::Duplicate),
            ];
            if shipped {
                out.push(item!("revert", Msg::Revert).enabled(edited));
            }
            let what = What::Toolbar(alias.clone());
            out.push(to_partial(ctx, what, alias, !shipped));
            // A partial file's goes from that file.
            out.push(item!("delete", Msg::Delete));
            out
        }
        TreeTarget::ToolbarItem(..) | TreeTarget::QatItem(_) => {
            let mut out = vec![
                item!(dialog "add-tool", add_tool()),
                item!(dialog "add-control", pick(PickInto::Control)),
                item!("add-separator", Msg::AppendSeparator),
            ];
            if matches!(target, TreeTarget::ToolbarItem(..)) {
                out.insert(1, item!(dialog "add-flyout", pick(PickInto::Flyout)));
            }
            use crate::ui::cui::ToolbarItem;
            let item = match target {
                TreeTarget::ToolbarItem(alias, index) => {
                    ctx.cui.toolbar(alias).and_then(|t| t.items.get(*index))
                }
                TreeTarget::QatItem(index) => {
                    ctx.cui.qat.as_ref().and_then(|q| q.items.get(*index))
                }
                _ => None,
            };
            let replace = match item {
                Some(ToolbarItem::Control(..)) => replace_control(target, true),
                item => replace_command(matches!(item, Some(ToolbarItem::Tool(_)))),
            };
            edits(&mut out, replace);
            out
        }
        TreeTarget::Menu((top, path)) => {
            // A right-click menu draws one level of submenus.
            let shortcut = ctx.cui.menu(top).is_none() && ctx.cui.shortcut_menu(top).is_some();
            let mut out = vec![item!(dialog "add-tool", add_tool())];
            if !shortcut || path.is_empty() {
                out.push(item!(dialog "add-submenu", title_dialog(TitleFor::Submenu)));
            }
            out.push(item!("add-separator", Msg::AppendMenuSeparator));
            if path.is_empty() {
                let shipped = ctx.main.menu(top).is_some() || ctx.main.shortcut_menu(top).is_some();
                let edited = (ctx.user.menu(top).is_some()
                    || ctx.user.shortcut_menu(top).is_some())
                    && shipped;
                out.push(Item::Separator);
                out.push(item!("duplicate", Msg::Duplicate));
                out.push(item!("revert", Msg::Revert).enabled(edited));
                let (what, below) = if shortcut {
                    let below = ctx.below_user.shortcut_menu(top).is_some();
                    (What::ShortcutMenu(top.clone()), below)
                } else {
                    let below = ctx.below_user.menu(top).is_some();
                    (What::Menu(top.clone()), below)
                };
                out.push(to_partial(ctx, what, top, !below));
                out.push(item!("delete", Msg::Delete));
            } else {
                let entry = crate::ui::cui::edit::menu_entry(ctx.cui, &(top.clone(), path.clone()));
                let runs = matches!(entry, Some(crate::ui::cui::MenuItem::Item(_)));
                edits(&mut out, replace_command(runs));
            }
            out
        }
        TreeTarget::RibbonTab(_)
        | TreeTarget::RibbonTabPanel(..)
        | TreeTarget::RibbonPanel(_)
        | TreeTarget::TabRule(_)
        | TreeTarget::TabRuleTab(..)
        | TreeTarget::PanelPart(..)
        | TreeTarget::WsRoot
        | TreeTarget::RibbonNode(..)
        | TreeTarget::ObjectKind(_)
        | TreeTarget::WsEntry(_)
        | TreeTarget::WsNode(..)
        | TreeTarget::WsSide(..)
        | TreeTarget::WsItem(..)
        | TreeTarget::DoubleClick(_)
        | TreeTarget::MouseButton(..)
        | TreeTarget::Key(_)
        | TreeTarget::KeyNamed(_)
        | TreeTarget::BuiltInKeys
        | TreeTarget::LispFile(_)
        | TreeTarget::LispCommand(..) => Vec::new(),
    }
}

/// What the buttons above the tree do for the picked row: up, down and
/// delete, the right-click menu's own rows for that row, enabled as there,
/// so the bar and the menu always agree.
pub struct Actions {
    pub up: Option<Message>,
    pub down: Option<Message>,
    pub delete: Option<Message>,
}

/// The row picked in the page's tree, as its right-click menu knows it;
/// the main file's row while nothing is picked.
pub fn picked(ctx: &Ctx<'_>) -> TreeTarget {
    let state = ctx.state;
    let picked = match state.node {
        Node::Toolbars => match (&state.toolbar, state.item) {
            (Some(alias), Some(index)) => Some(TreeTarget::ToolbarItem(alias.clone(), index)),
            (Some(alias), None) => Some(TreeTarget::Toolbar(alias.clone())),
            _ => None,
        },
        Node::Menus | Node::ShortcutMenus => state.menu.clone().map(TreeTarget::Menu),
        Node::Qat => state.qat_item.map(TreeTarget::QatItem),
        Node::RibbonTabs | Node::RibbonPanels => state.ribbon_pick.clone(),
        Node::Workspaces => return state.ws_pick.clone().unwrap_or(TreeTarget::WsRoot),
        Node::MouseButtons | Node::DoubleClick => state.mouse_pick.clone(),
        Node::Lisp => state.lisp_pick.clone(),
        Node::Keyboard => {
            let editor = ctx.keys.as_ref().map(|view| view.editor);
            editor
                .and_then(|editor| editor.shortcut_selected)
                .map(TreeTarget::Key)
        }
        Node::ObjectProps | Node::Aliases => None,
    };
    picked.unwrap_or_else(|| match &state.tools_pick {
        Some(file @ TreeTarget::Partial(_)) => file.clone(),
        // A file's Tabs or Panels; on the Mouse page its rows are the file's.
        Some(own @ TreeTarget::RibbonNode(node, Some(group))) => match node {
            Node::RibbonTabs | Node::RibbonPanels => own.clone(),
            _ => TreeTarget::Partial(group.clone()),
        },
        _ => TreeTarget::Group,
    })
}

/// The tree bar's actions for the picked row (see [`Actions`]).
pub fn actions(ctx: &Ctx<'_>) -> Actions {
    let target = picked(ctx);
    let menu = items(ctx, &target);
    // The menu row labelled by one of `keys`: its message, none when it is
    // greyed or missing.
    let find = |labels: Vec<String>| -> Option<Message> {
        menu.iter().find_map(|item| match item {
            Item::Action {
                label, on_press, ..
            } if labels.contains(label) => Some(on_press.as_deref().cloned()),
            _ => None,
        })?
    };
    Actions {
        up: find(vec![crate::tr!("cui", "move-up")]),
        down: find(vec![crate::tr!("cui", "move-down")]),
        delete: find(vec![
            crate::tr!("cui", "delete"),
            crate::tr!("cui", "do-nothing"),
            crate::tr!("cui", "mouse-clear"),
            crate::tr!("cui", "remove"),
            crate::tr!("cui", "ws-delete"),
            crate::tr!("cui", "ws-remove"),
            crate::tr!("cui", "ws-delete-tool"),
            crate::tr!("cui", "remove-from-state"),
        ]),
    }
}

/// The menu + opens: what the picked row's right-click menu makes and adds
/// (its New and Add rows, a separator among them), and always what the
/// page makes.
pub fn add_items(ctx: &Ctx<'_>) -> Vec<Item> {
    // `new-partial` makes a file, not a part of one.
    let is_add = |key: &&&str| {
        let key = key.strip_prefix("ws-").unwrap_or(key);
        key != "new-partial" && ["add-", "new-"].iter().any(|start| key.starts_with(start))
    };
    let adds: Vec<String> = ROW_KEYS
        .iter()
        .filter(is_add)
        .map(|key| row_text(key))
        .collect();
    let target = picked(ctx);
    let mut out: Vec<Item> = items(ctx, &target)
        .into_iter()
        .filter(|item| match item {
            Item::Action { label, .. } => adds.iter().any(|add| add == bare(label)),
            _ => false,
        })
        .collect();
    // What the page makes comes last, once.
    let made: Vec<Item> = page_items(ctx, &target)
        .into_iter()
        .filter(|new| !out.iter().any(|item| same_label(item, new)))
        .collect();
    if !out.is_empty() && !made.is_empty() {
        out.push(Item::Separator);
    }
    out.extend(made);
    out
}

/// Whether two rows say the same, the "…" of a dialog aside.
fn same_label(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::Action { label: a, .. }, Item::Action { label: b, .. }) => bare(a) == bare(b),
        _ => false,
    }
}

/// What the page shown makes, whatever row is picked: a workspace, a ribbon
/// tab and panel, a toolbar, a Quick Access Toolbar tool, a menu or a
/// right-click menu; in partial file's row `target`, into that file.
fn page_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Vec<Item> {
    use super::ribbon::RibbonEdit;
    let into = match target {
        TreeTarget::Partial(group)
        | TreeTarget::RibbonNode(_, Some(group))
        | TreeTarget::ShortcutKind(Some(group), _) => Some(group.clone()),
        TreeTarget::LispFile(source) | TreeTarget::LispCommand(source, _) => source.group.clone(),
        _ => None,
    };
    match ctx.state.node {
        Node::Workspaces => {
            vec![item!(dialog "new-workspace", title_dialog(TitleFor::Workspace(None)))]
        }
        Node::RibbonTabs | Node::RibbonPanels => {
            let (tab, panel) = match into {
                Some(group) => (
                    RibbonEdit::NewIn(group.clone(), true),
                    RibbonEdit::NewIn(group, false),
                ),
                None => (RibbonEdit::NewTab, RibbonEdit::NewPanel),
            };
            vec![
                item!("new-tab", Msg::Ribbon(tab)),
                item!("new-panel", Msg::Ribbon(panel)),
            ]
        }
        Node::Toolbars => {
            vec![item!(dialog "new-toolbar", title_dialog(TitleFor::Toolbar(into)))]
        }
        Node::Qat => vec![item!(dialog "add-tool", add_tool())],
        Node::Menus => vec![item!(dialog "new-menu", title_dialog(TitleFor::Menu(into)))],
        Node::ShortcutMenus => {
            vec![item!(dialog "new-context-menu", append_context_menu(into))]
        }
        Node::MouseButtons | Node::DoubleClick => vec![super::mouse::add_item(into)],
        Node::Lisp => vec![super::lisp::add_item(into)],
        Node::Keyboard => vec![super::keys::add_item()],
        Node::ObjectProps | Node::Aliases => Vec::new(),
    }
}

/// The icon of a menu row labelled by `cui` key `key`: a plus on what adds,
/// arrows on the moves, a bin or a minus on what deletes or removes; none
/// where no icon says it plainly.
pub(super) fn icon_of(key: &str) -> Option<&'static [u8]> {
    use crate::ui::style::panel_look::art;
    Some(match key {
        "move-up" => art::UP,
        "move-down" => art::DOWN,
        "copy" | "duplicate" => art::COPY,
        "paste" => art::PASTE,
        "revert" | "revert-partial" | "keys-reset" => art::ROTATE,
        "change-key" => art::KEYBOARD,
        "load-partial" => art::FOLDER,
        "new-partial" => art::FILE,
        "save-partial" | "save-partial-as" => art::SAVE,
        "export" => art::UPLOAD,
        "import" => art::DOWNLOAD,
        "show-file" | "copy-to-partial" | "move-to-partial" => art::EXTERNAL,
        "edit-panel" | "change-command" | "pick-launcher" => art::EDIT,
        _ if key.starts_with("replace-") => art::REPLACE,
        "add-panel" => art::PANELS,
        "use-for-button" | "use-for-double-click" => art::MOUSE,
        "delete" | "do-nothing" | "mouse-clear" | "ws-delete" | "ws-delete-tool" => art::TRASH,
        "remove" | "ws-remove" | "remove-from-state" => art::MINUS,
        _ if ["new-", "add-", "ws-add-"]
            .iter()
            .any(|head| key.starts_with(head)) =>
        {
            art::PLUS
        }
        _ => return None,
    })
}

/// Whether the row of `cui` key `key` destroys something.
fn is_danger(key: &str) -> bool {
    matches!(
        key,
        "delete"
            | "do-nothing"
            | "mouse-clear"
            | "ws-delete"
            | "ws-delete-tool"
            | "remove"
            | "ws-remove"
            | "remove-from-state"
    )
}

/// Every `cui` key a tree menu row is labelled by, for [`decorate`].
const ROW_KEYS: &[&str] = &[
    "add-command",
    "add-control",
    "add-double-click",
    "add-entry",
    "add-flyout",
    "add-lisp",
    "add-panel",
    "add-row",
    "add-separator",
    "add-split",
    "add-sub-panel",
    "add-submenu",
    "add-toggle",
    "add-to-menu",
    "add-to-on-switch",
    "add-to-panel",
    "add-to-qat",
    "add-to-shortcut-menu",
    "add-to-state",
    "add-to-tab",
    "add-to-toolbar",
    "add-to-workspace",
    "add-tool",
    "change-command",
    "change-key",
    "copy",
    "copy-to-partial",
    "delete",
    "do-nothing",
    "duplicate",
    "edit-panel",
    "keys-reset",
    "load-partial",
    "mouse-clear",
    "move-down",
    "move-to-partial",
    "move-up",
    "new-context-menu",
    "new-menu",
    "new-panel",
    "new-partial",
    "new-shortcut",
    "new-tab",
    "new-toolbar",
    "new-toolbox",
    "new-workspace",
    "paste",
    "pick-launcher",
    "remove",
    "remove-from-state",
    "replace-command",
    "replace-control",
    "replace-menu",
    "replace-panel",
    "replace-tab",
    "replace-toolbar",
    "revert",
    "revert-partial",
    "save-partial",
    "save-partial-as",
    "show-file",
    "use-for-button",
    "use-for-double-click",
    "ws-add-menu",
    "ws-add-palette",
    "ws-add-tab",
    "ws-add-toolbar",
    "ws-delete",
    "ws-delete-tool",
    "ws-remove",
];

/// A row's label without the "…" of one that opens a dialog.
fn bare(label: &str) -> &str {
    label.trim_end_matches('…')
}

/// The bare label of the row of `cui` key `key`.
fn row_text(key: &str) -> String {
    bare(&crate::i18n::loader().get_attr("cui", key)).to_string()
}

/// A tree menu as it opens: each row with its icon, and the rows that
/// destroy something red and last, after a separator. Made only for the
/// open menu (it looks every label up).
pub fn decorate(items: Vec<Item>) -> Vec<Item> {
    let keys: Vec<(&str, String)> = ROW_KEYS.iter().map(|key| (*key, row_text(key))).collect();
    let key_of = |item: &Item| match item {
        Item::Action { label, .. } | Item::Submenu { label, .. } => keys
            .iter()
            .find(|(_, text)| text == bare(label))
            .map(|(key, _)| *key),
        _ => None,
    };
    let (mut out, mut last) = (Vec::new(), Vec::new());
    for item in items {
        let Some(key) = key_of(&item) else {
            out.push(item);
            continue;
        };
        let item = match icon_of(key) {
            Some(art) => item.icon(art),
            None => item,
        };
        if is_danger(key) {
            last.push(item.danger(true));
        } else {
            out.push(item);
        }
    }
    // No separator left at the end, or two in a row, by the move.
    out.dedup_by(|b, a| matches!((a, b), (Item::Separator, Item::Separator)));
    while matches!(out.last(), Some(Item::Separator)) {
        out.pop();
    }
    if !out.is_empty() && !last.is_empty() {
        out.push(Item::Separator);
    }
    out.extend(last);
    out
}
