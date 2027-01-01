//! The window's tree: the customization group, the page's nodes under it,
//! then each loaded partial file's group with what it adds,
//! and under Toolbars every toolbar with its items, under Menus every menu.
//! A right-click on a row picks it and opens what can be done there.

use iced::widget::column;
use iced::Element;

use super::tree_search::{finds, fits, menu_fits, needle};
use super::{msg, Ctx, Drag, Msg, Node, TreeTarget};
use crate::ui::cui::{ControlKind, CuiFile, Toolbar, ToolbarItem};
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;

/// An item's line in the tree.
pub fn item_label(cui: &CuiFile, item: &ToolbarItem) -> String {
    match item {
        ToolbarItem::Tool(tool) => {
            crate::ui::toolbars::button::title(&crate::ui::cui::tool_title(tool))
        }
        ToolbarItem::Flyout(flyout) => {
            let target = cui.toolbar(&flyout.target).map_or_else(
                || flyout.target.clone(),
                |t| crate::t!(&t.title).into_owned(),
            );
            crate::tr!("cui", "item-flyout", target = target)
        }
        ToolbarItem::Separator => "———".to_string(),
        ToolbarItem::Control(kind, _) => {
            crate::tr!("cui", "item-control", kind = control_name(*kind))
        }
        ToolbarItem::Kept(text) => kept_label(text),
    }
}

/// How the tree shows an element of the file OCS does not know: its name.
pub fn kept_label(text: &str) -> String {
    let name: String = text
        .trim_start()
        .trim_start_matches('<')
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    format!("‹{name}›")
}

/// A control's name.
pub fn control_name(kind: ControlKind) -> String {
    let key = match kind {
        ControlKind::Layer => "Layer",
        ControlKind::Color => "Color",
        ControlKind::Linetype => "Linetype",
        ControlKind::Lineweight => "Lineweight",
        ControlKind::PlotStyle => return crate::tr!("toolbar", "control-plot-style"),
        ControlKind::TextStyle => "Text Style",
        ControlKind::DimStyle => "Dimension Style",
        ControlKind::TableStyle => "Table Style",
        ControlKind::MleaderStyle => "Multileader Style",
        ControlKind::VisualStyle => return crate::tr!("toolbar", "control-visual-style"),
        ControlKind::NamedView => return crate::tr!("toolbar", "control-named-view"),
        ControlKind::Ucs => return crate::tr!("toolbar", "control-ucs"),
        ControlKind::Workspace => return crate::tr!("toolbar", "control-workspace"),
        ControlKind::ViewportScale => return crate::tr!("toolbar", "control-viewport-scale"),
        ControlKind::UndoList => "Undo",
        ControlKind::RedoList => "Redo",
        ControlKind::SwitchWindows => return crate::tr!("ribbon-menu", "switch-windows"),
        ControlKind::UserInterface => return crate::tr!("ribbon-menu", "user-interface"),
        ControlKind::DimLayer => "Dimension Layer",
        ControlKind::MleaderLayer => "Multileader Layer",
        ControlKind::CenterLayer => return crate::tr!("ribbon-menu", "center-layer"),
        ControlKind::VisibilityState => return crate::tr!("cui", "control-visibility-state"),
        ControlKind::TextStyleGallery => return crate::tr!("cui", "control-text-style-gallery"),
        ControlKind::TextFormatLists => return crate::tr!("cui", "control-text-format-lists"),
        ControlKind::TextFormat => return crate::tr!("cui", "control-text-format"),
        ControlKind::XrefFade => return crate::tr!("cui", "control-xref-fade"),
        ControlKind::TextLayer => return crate::tr!("cui", "control-text-layer"),
        ControlKind::TextFind => "Find text",
        ControlKind::TextHeight => "Text height",
        ControlKind::Transparency => "Transparency",
    };
    crate::t!(key).into_owned()
}

fn toolbar_rows<'a>(ctx: &Ctx<'a>, toolbar: &'a Toolbar, out: &mut Vec<Element<'a, Message>>) {
    let state = ctx.state;
    let alias = toolbar.alias.clone();
    let open = state.open.contains(&alias);
    let picked = state.toolbar.as_deref() == Some(alias.as_str());
    let edited = ctx
        .user
        .toolbar(&alias)
        .is_some()
        .then(|| crate::tr!("cui", "edited"));
    let mut title = crate::ui::toolbars::button::title(&toolbar.title);
    if let Some(edited) = edited {
        title = format!("{title}  ({edited})");
    }
    out.push(drop_target(
        ctx,
        ctx.row(title)
            .depth(ctx.indent(2))
            .fold(open, msg(Msg::Fold(alias.clone())))
            .selected(picked && state.item.is_none())
            .active(ctx.active)
            .on_press(msg(Msg::SelectToolbar(alias.clone())))
            .menu(ctx.row_menu(TreeTarget::Toolbar(alias.clone())))
            .view(),
        TreeTarget::Toolbar(alias.clone()),
    ));
    if !open {
        return;
    }
    for (index, item) in toolbar.items.iter().enumerate() {
        // A flyout opens on its target toolbar's items: they are that
        // toolbar's own, so an edit there is an edit of the target (and of
        // every flyout that opens it).
        let target = match item {
            ToolbarItem::Flyout(flyout) => ctx.cui.toolbar(&flyout.target),
            _ => None,
        };
        let fold_key = flyout_fold_key(&alias, index);
        let row = ctx.row(item_label(ctx.cui, item)).depth(ctx.indent(3));
        let row = match target {
            Some(_) => row.fold(
                state.open.contains(&fold_key),
                msg(Msg::Fold(fold_key.clone())),
            ),
            None => row.caret_room(),
        };
        out.push(drop_target(
            ctx,
            row.icon(item_icon(ctx.cui, item))
                .selected(picked && state.item == Some(index))
                .active(ctx.active)
                .on_press(msg(Msg::SelectItem(alias.clone(), index)))
                .menu(ctx.row_menu(TreeTarget::ToolbarItem(alias.clone(), index)))
                .view(),
            TreeTarget::ToolbarItem(alias.clone(), index),
        ));
        if let Some(target) = target.filter(|_| state.open.contains(&fold_key)) {
            flyout_rows(ctx, target, out);
        }
    }
}

/// The key a flyout's fold is kept under in `State::open`, beside the
/// toolbars' aliases.
pub fn flyout_fold_key(alias: &str, index: usize) -> String {
    format!("{alias}\u{1f}{index}")
}

/// The items of `target`, a flyout's toolbar, one level deeper under the
/// flyout. A flyout among them shows as a row of its own (not opened
/// again, so a flyout that points back cannot nest without end).
fn flyout_rows<'a>(ctx: &Ctx<'a>, target: &'a Toolbar, out: &mut Vec<Element<'a, Message>>) {
    let state = ctx.state;
    let alias = &target.alias;
    let picked = state.toolbar.as_deref() == Some(alias.as_str());
    for (index, item) in target.items.iter().enumerate() {
        out.push(drop_target(
            ctx,
            ctx.row(item_label(ctx.cui, item))
                .depth(ctx.indent(4))
                .caret_room()
                .icon(item_icon(ctx.cui, item))
                .selected(picked && state.item == Some(index))
                .active(ctx.active)
                .on_press(msg(Msg::SelectItem(alias.clone(), index)))
                .menu(ctx.row_menu(TreeTarget::ToolbarItem(alias.clone(), index)))
                .view(),
            TreeTarget::ToolbarItem(alias.clone(), index),
        ));
    }
}

/// While a tool or a row is dragged, a row takes it when it is let go
/// there.
pub(super) fn drop_target<'a>(
    ctx: &Ctx<'a>,
    row: Element<'a, Message>,
    target: TreeTarget,
) -> Element<'a, Message> {
    // Always the same shape, so the row keeps its state as a drag starts.
    let mut area = iced::widget::mouse_area(row);
    let drag = ctx.state.drag.as_ref().filter(|_| ctx.state.dragging());
    let look = drag_look(drag, &target).map(|on| {
        if on {
            iced::mouse::Interaction::Grabbing
        } else {
            iced::mouse::Interaction::NotAllowed
        }
    });
    if look.is_some() {
        area = area.on_release(msg(Msg::DropOn(target)));
    }
    crate::ui::kit::pointer_look(area, look)
}

/// How the pointer looks over row `target` while `drag` is on: `true`
/// (the grabbing hand) where it can be let go, and over the row it came
/// from; `false` where it can't; `None` with no drag.
pub(super) fn drag_look(drag: Option<&Drag>, target: &TreeTarget) -> Option<bool> {
    use crate::ui::cui::ribbon::Part;
    use TreeTarget as T;
    let drag = drag?;
    if let Drag::Control(_) = drag {
        // A control goes onto a toolbar, the Quick Access Toolbar or a
        // ribbon panel, not into a split button's list.
        return Some(
            matches!(
                target,
                T::Toolbar(_) | T::ToolbarItem(..) | T::QatItem(_) | T::RibbonPanel(_)
            ) || matches!(target, T::PanelPart(_, part) if !matches!(part, Part::Entry(..))),
        );
    }
    if let Drag::Item(of, _) = drag {
        return Some(super::pick::takes(*of, target));
    }
    let Drag::Row(from) = drag else {
        // A tool goes into any page's list, not onto the file's own rows.
        // Of a workspace's lists it goes into On Switch.
        return Some(match target {
            T::WsNode(_, which) | T::WsItem(_, which, _) => {
                *which == crate::ui::cui::edit_workspace::WsList::OnSwitch
            }
            _ => !matches!(
                target,
                T::Group
                    | T::Partial(_)
                    | T::FileGroup(_)
                    | T::WsRoot
                    | T::WsEntry(_)
                    | T::WsSide(..)
            ),
        });
    };
    if from == target {
        return Some(true);
    }
    Some(match (from, target) {
        (T::ToolbarItem(..), T::ToolbarItem(..) | T::Toolbar(_)) => true,
        (T::Menu(_), T::Menu(_)) => true,
        (T::QatItem(_), T::QatItem(_)) => true,
        (T::WsEntry(_), T::WsEntry(_)) => true,
        (T::WsItem(name, which, _), T::WsItem(to, to_which, _)) => {
            name.eq_ignore_ascii_case(to) && which == to_which
        }
        (T::RibbonTab(_), T::TabRule(_) | T::TabRuleTab(..)) => true,
        (T::RibbonPanel(_), T::RibbonTab(_) | T::RibbonTabPanel(..)) => true,
        (T::RibbonTabPanel(..), T::RibbonTabPanel(..)) => true,
        (
            T::PanelPart(alias, Part::Entry(path, index, _)),
            T::PanelPart(to, Part::Entry(to_path, to_index, _)),
        ) => alias == to && path == to_path && index == to_index,
        (T::PanelPart(_, Part::Entry(..)), _) => false,
        (T::PanelPart(..), T::PanelPart(..) | T::RibbonPanel(_)) => true,
        _ => false,
    })
}

/// A control's picture in the trees and the Command List.
pub(super) fn control_icon<'a>() -> Element<'a, Message> {
    crate::ui::icons::tool(
        include_bytes!("../../../../../../assets/icons/ui/cui_control.svg"),
        crate::ui::style::kit_metrics::ROW_ICON,
    )
}

/// A ribbon panel's picture in the trees.
pub(super) fn panel_icon<'a>() -> Element<'a, Message> {
    crate::ui::icons::tool(
        include_bytes!("../../../../../../assets/icons/ui/cui_panel.svg"),
        crate::ui::style::kit_metrics::ROW_ICON,
    )
}

/// An item's picture in the tree: a tool's icon, a flyout's face (its own
/// picture, else its toolbar's first tool), a control's, else a blank.
fn item_icon<'a>(cui: &CuiFile, item: &ToolbarItem) -> Element<'a, Message> {
    item_picture(cui, item).unwrap_or_else(|| {
        iced::widget::Space::new()
            .width(km::ROW_ICON)
            .height(km::ROW_ICON)
            .into()
    })
}

/// [`item_icon`], `None` for an item without a picture.
fn item_picture<'a>(cui: &CuiFile, item: &ToolbarItem) -> Option<Element<'a, Message>> {
    use crate::ui::toolbars::button::{flyout_face, tool_picture};
    let picture = match item {
        ToolbarItem::Tool(tool) => Some(tool_picture(tool, None)),
        ToolbarItem::Flyout(flyout) => flyout_face(cui, flyout, &Default::default())
            .map(|tool| tool_picture(tool, flyout.own_icon.as_ref())),
        ToolbarItem::Control(..) => return Some(control_icon()),
        _ => None,
    };
    picture.map(|bytes| crate::ui::icons::tool(bytes, km::ROW_ICON))
}

/// The picture (if it has one) and the title of the tree's row `target`,
/// for its preview as it is dragged.
pub(super) fn dragged<'a>(
    ctx: &Ctx<'_>,
    target: &TreeTarget,
) -> Option<(Option<Element<'a, Message>>, String)> {
    let item = match target {
        TreeTarget::ToolbarItem(alias, index) => ctx.cui.toolbar(alias)?.items.get(*index)?,
        TreeTarget::QatItem(index) => ctx.cui.qat.as_ref()?.items.get(*index)?,
        TreeTarget::Menu((top, path)) => return dragged_menu_entry(ctx.cui, top, path),
        TreeTarget::WsEntry(_) | TreeTarget::WsItem(..) => {
            return super::workspaces::dragged(ctx, target);
        }
        _ => return super::ribbon::dragged(ctx, target),
    };
    Some((item_picture(ctx.cui, item), item_label(ctx.cui, item)))
}

/// [`dragged`] for the entry at `path` of menu `top`.
fn dragged_menu_entry<'a>(
    cui: &CuiFile,
    top: &str,
    path: &[usize],
) -> Option<(Option<Element<'a, Message>>, String)> {
    use crate::ui::cui::MenuItem;
    use crate::ui::menu_bar::shown_title;
    let (last, parents) = path.split_last()?;
    let mut menu = cui.menu(top).or_else(|| cui.shortcut_menu(top))?;
    for index in parents {
        menu = match menu.items.get(*index)? {
            MenuItem::Sub(sub) => sub,
            _ => return None,
        };
    }
    Some(match menu.items.get(*last)? {
        MenuItem::Item(tool) => (
            crate::ui::cui::tool_icon(tool)
                .map(|bytes| crate::ui::icons::tool(bytes, km::ROW_ICON)),
            shown_title(&crate::ui::cui::tool_title(tool)),
        ),
        MenuItem::Sub(sub) => (None, shown_title(&sub.title)),
        MenuItem::Kept(text) => (None, kept_label(text)),
        MenuItem::Separator => (None, "———".to_string()),
    })
}

/// A menu item's row with its tool's icon; one without an icon (Enter,
/// Cancel) shows its name where the icon would be, as a menu does.
fn menu_item_icon<'a>(
    row: crate::ui::kit::TreeRow<'a>,
    tool: &crate::ui::cui::Tool,
) -> crate::ui::kit::TreeRow<'a> {
    match crate::ui::cui::tool_icon(tool) {
        Some(bytes) => row.icon(crate::ui::icons::tool(
            bytes,
            crate::ui::style::kit_metrics::ROW_ICON,
        )),
        None => row,
    }
}

/// The group at the tree's root: the main file's group name.
pub fn group_name(cui: &CuiFile) -> String {
    if cui.group.trim().is_empty() {
        "OCS".to_string()
    } else {
        cui.group.clone()
    }
}

/// The loaded partial files, in load order.
fn partial_files<'a, 'c>(ctx: &'c Ctx<'a>) -> impl DoubleEndedIterator<Item = &'a CuiFile> + 'c {
    // `toolboxes` is the main file, then the partial files.
    ctx.toolboxes.iter().skip(1).copied()
}

/// The partial file an element of `node` (in effect, by its alias or its
/// name) comes from; `None` for the main file and the user's own.
pub(super) fn owner<'a>(ctx: &Ctx<'a>, node: Node, key: &str) -> Option<&'a str> {
    file_among(ctx.cui, partial_files(ctx), node, key)
}

/// [`owner`] among the loaded partial files of `cui`.
pub fn file_of<'p>(cui: &'p crate::ui::cui::merge::Cui, node: Node, key: &str) -> Option<&'p str> {
    file_among(cui.resolved(), cui.partials().iter(), node, key)
}

fn file_among<'p>(
    resolved: &CuiFile,
    partials: impl DoubleEndedIterator<Item = &'p CuiFile>,
    node: Node,
    key: &str,
) -> Option<&'p str> {
    partials
        .rev()
        .find(|partial| match node {
            Node::Toolbars
            | Node::Menus
            | Node::ShortcutMenus
            | Node::RibbonTabs
            | Node::RibbonPanels
            | Node::MouseButtons
            | Node::DoubleClick => {
                crate::ui::cui::merge::without_group(&partial.group, key).is_some()
            }
            // One with a name in use shows under another: by its ID.
            Node::Workspaces => resolved
                .workspace(key)
                .is_some_and(|w| partial.workspace_by_id(w.uid()).is_some()),
            _ => false,
        })
        .map(|partial| partial.group.as_str())
}

/// The widget id of the tree's scrollable.
pub const TREE_ID: &str = "cui-tree";

/// The tree: the main file's group with the page's nodes under it, then
/// each loaded partial file that adds something to the page, with what it
/// adds under the same nodes. Only the rows in view are built, the others
/// are blank.
pub fn view<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    let (offset, height) = ctx.state.tree_view;
    if height <= 0.0 {
        return column(rows(ctx, None)).into();
    }
    let in_view = |offset: f32| {
        let first = ((offset.max(0.0) / km::TREE_ROW_H) as usize).saturating_sub(OVERSCAN);
        let shown = (height / km::TREE_ROW_H).ceil() as usize + 2 * OVERSCAN;
        Some(first..first + shown)
    };
    let out = rows(ctx, in_view(offset));
    // A tree that got shorter (another page, a fold) shows its end, and
    // does not tell when all of it fits.
    let end = (out.len() as f32 * km::TREE_ROW_H - height).max(0.0);
    if offset > end {
        return column(rows(ctx, in_view(end))).into();
    }
    column(out).into()
}

/// The rows built above and under those in view.
const OVERSCAN: usize = 4;

/// The tree's rows from the top; of `shown`, only those are built.
fn rows<'a>(ctx: &Ctx<'a>, shown: Option<std::ops::Range<usize>>) -> Vec<Element<'a, Message>> {
    ctx.new_keyed_tree(super::KeyList::Tree);
    if let Some(shown) = shown {
        ctx.guides.borrow().show_only(shown);
    }
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    group_rows(ctx, None, &mut rows);
    for partial in partial_files(ctx) {
        group_rows(ctx, Some(partial.group.as_str()), &mut rows);
    }
    rows
}

/// The key a group's or node's fold is kept under in `State::folded`.
pub fn fold_key(what: &str) -> String {
    format!("tree:{what}")
}

/// [`fold_key`] of a file's group (empty: the main file).
pub fn group_fold(group: &str) -> String {
    fold_key(&format!("group:{group}"))
}

/// [`fold_key`] of page `node` in a file's group.
pub fn node_fold(group: &str, node: Node) -> String {
    fold_key(&format!("node:{group}:{}", node.key()))
}

/// [`fold_key`] of the general right-click menus, or those for objects, in
/// a file's group.
pub fn shortcut_fold(group: &str, general: bool) -> String {
    fold_key(&format!("shortcut:{group}:{general}"))
}

/// Whether right-click menu `menu` opens in one of the fixed places, and
/// not only on objects.
pub fn is_general(menu: &crate::ui::cui::Menu) -> bool {
    use crate::ui::cui::shortcut::FIXED;
    FIXED.iter().any(|alias| menu.answers_to(alias))
}

/// Whether page `node` is on show with nothing of it picked.
fn nothing_picked(ctx: &Ctx<'_>, node: Node) -> bool {
    ctx.state.node == node
        && ctx.state.toolbar.is_none()
        && ctx.state.menu.is_none()
        && ctx.state.ribbon_pick.is_none()
        && ctx.state.ws_pick.is_none()
        && ctx.state.mouse_pick.is_none()
        && ctx.state.tools_pick.is_none()
}

/// One group's rows: its name, then the page's nodes with the elements in
/// effect that come from it. A partial file's group shows on the pages of
/// what a file holds.
fn group_rows<'a>(ctx: &Ctx<'a>, group: Option<&'a str>, rows: &mut Vec<Element<'a, Message>>) {
    let mine = |node: Node, key: &str| owner(ctx, node, key) == group;
    let nodes = ctx.state.node.tab().nodes();
    if group.is_some() {
        // A file holds toolbars, menus and right-click menus: on their
        // pages it shows, also while still empty, as a file just made is.
        let holds = nodes.iter().any(|n| {
            matches!(
                n,
                Node::Toolbars
                    | Node::Menus
                    | Node::ShortcutMenus
                    | Node::RibbonTabs
                    | Node::RibbonPanels
                    | Node::Workspaces
                    | Node::MouseButtons
                    | Node::DoubleClick
                    | Node::Keyboard
                    | Node::Lisp
            )
        });
        if !holds {
            return;
        }
    }
    let (name, target) = match group {
        None => (group_name(ctx.main), TreeTarget::Group),
        Some(group) => (
            ctx.partial_name(group),
            TreeTarget::Partial(group.to_string()),
        ),
    };
    // A page of one kind of element shows no row for it: the group's row
    // stands in for it (its menu, and picking nothing).
    let single = nodes.len() == 1;
    let group_key = group_fold(group.unwrap_or_default());
    // A search shows what it finds, also in a file folded shut.
    let needle = needle(ctx);
    let searching = match ctx.state.node {
        Node::Keyboard => ctx.keys.as_ref().is_some_and(|keys| keys.searching()),
        _ => !needle.is_empty(),
    };
    if searching && !nodes.iter().any(|node| finds(ctx, *node, group)) {
        return;
    }
    let group_open = searching || !ctx.state.folded.contains(&group_key);
    let menu_target = match nodes {
        [Node::Workspaces] if group.is_none() => TreeTarget::WsRoot,
        _ => target.clone(),
    };
    // Picked, the file shows its name and where it is kept.
    let head = ctx
        .row(name)
        .fold(group_open, msg(Msg::FoldTree(group_key)))
        .selected(ctx.state.tools_pick.as_ref() == Some(&target))
        .active(ctx.active)
        .on_press(msg(Msg::PickTools(target.clone())))
        .menu(ctx.row_menu(menu_target));
    rows.push(head.view());
    if !group_open {
        return;
    }
    for &node in nodes {
        if searching && !finds(ctx, node, group) {
            continue;
        }
        // The Ribbon's Tabs and Panels fold shut each.
        let node_key = node_fold(group.unwrap_or_default(), node);
        let node_open = searching || !ctx.state.folded.contains(&node_key);
        if !single {
            // A file's own node: the main file's is not the one picked. Its
            // menu makes new ones of its kind, in its file.
            let own = TreeTarget::RibbonNode(node, group.map(str::to_string));
            let picked = match group {
                None => nothing_picked(ctx, node),
                Some(_) => ctx.state.tools_pick.as_ref() == Some(&own),
            };
            let menu = match node {
                Node::Workspaces => TreeTarget::WsRoot,
                _ => own.clone(),
            };
            let press = match group {
                None => Msg::Node(node),
                Some(_) => Msg::PickTools(own),
            };
            let row = ctx
                .row(node.label())
                .depth(1)
                .fold(node_open, msg(Msg::FoldTree(node_key)))
                .selected(picked)
                .active(ctx.active)
                .on_press(msg(press))
                .menu(ctx.row_menu(menu));
            rows.push(row.view());
            if !node_open {
                // The states come after Panels, also while it is folded.
                if node == Node::RibbonPanels && group.is_none() {
                    super::ribbon::state_rows(ctx, rows);
                }
                continue;
            }
        }
        // A page of two nodes shows both at once: a panel is dragged onto a
        // tab.
        match node {
            // Pages of rows of their own, without a tree.
            Node::ObjectProps | Node::Aliases => {}
            Node::Keyboard => super::keys::tree_rows(ctx, group, rows),
            Node::Toolbars => {
                // By their shown title: their order does nothing.
                let mut toolbars: Vec<&Toolbar> = ctx
                    .cui
                    .toolbars
                    .iter()
                    .filter(|t| fits(&needle, &crate::ui::toolbars::button::title(&t.title)))
                    .filter(|t| mine(node, &t.alias))
                    .collect();
                toolbars.sort_by_cached_key(|t| {
                    crate::ui::toolbars::button::title(&t.title).to_lowercase()
                });
                for toolbar in toolbars {
                    toolbar_rows(ctx, toolbar, rows);
                }
            }
            Node::Menus => {
                let menus = ctx.cui.menus.iter();
                for menu in menus.filter(|m| menu_fits(&needle, m) && mine(node, &m.alias)) {
                    menu_rows(ctx, &menu.alias, menu, Vec::new(), 2, rows);
                }
            }
            // The Quick Access Toolbar and the ribbon: the main group's.
            Node::Qat if group.is_none() => {
                let items = ctx
                    .cui
                    .qat
                    .as_ref()
                    .map(|q| q.items.as_slice())
                    .unwrap_or_default();
                for (index, item) in items.iter().enumerate() {
                    let label = item_label(ctx.cui, item);
                    if !fits(&needle, &label) {
                        continue;
                    }
                    rows.push(drop_target(
                        ctx,
                        ctx.row(label)
                            .depth(ctx.indent(2))
                            .caret_room()
                            .icon(item_icon(ctx.cui, item))
                            .selected(ctx.state.qat_item == Some(index))
                            .active(ctx.active)
                            .on_press(msg(Msg::SelectQat(index)))
                            .menu(ctx.row_menu(TreeTarget::QatItem(index)))
                            .view(),
                        TreeTarget::QatItem(index),
                    ));
                }
            }
            Node::Workspaces => super::workspaces::tree_rows(ctx, group, rows),
            Node::ShortcutMenus => shortcut_rows(ctx, group, rows),
            Node::RibbonTabs | Node::RibbonPanels => {
                super::ribbon::tree_rows(ctx, node, group, rows);
            }
            Node::Lisp => super::lisp::tree_rows(ctx, group, rows),
            Node::MouseButtons | Node::DoubleClick => {
                super::mouse::tree_rows(ctx, node, group, rows);
            }
            Node::Qat => {}
        }
    }
}

/// The right-click menus of the main file (`None`) or partial file `group`,
/// in their two groups.
fn shortcut_rows<'a>(ctx: &Ctx<'a>, group: Option<&str>, rows: &mut Vec<Element<'a, Message>>) {
    let needle = needle(ctx);
    let (general, objects): (Vec<_>, Vec<_>) = shortcut_menus(ctx.cui)
        .into_iter()
        .filter(|m| fits(&needle, &shortcut_title(m)))
        .filter(|m| owner(ctx, Node::ShortcutMenus, &m.alias) == group)
        .partition(|m| is_general(m));
    for (is_general, menus) in [(true, general), (false, objects)] {
        if menus.is_empty() {
            continue;
        }
        let label = if is_general {
            crate::tr!("cui", "ctx-general")
        } else {
            crate::tr!("cui", "ctx-objects")
        };
        let key = shortcut_fold(group.unwrap_or_default(), is_general);
        let own = TreeTarget::ShortcutKind(group.map(str::to_string), is_general);
        let open = !needle.is_empty() || !ctx.state.folded.contains(&key);
        let row = ctx
            .row(label)
            .depth(ctx.indent(2))
            .fold(open, msg(Msg::FoldTree(key.clone())))
            .on_press(msg(Msg::FoldTree(key)))
            .no_step()
            .menu(ctx.row_menu(own));
        rows.push(row.view());
        if open {
            for menu in menus {
                menu_rows(ctx, &menu.alias, menu, Vec::new(), 3, rows);
            }
        }
    }
}

/// The right-click menus in the order the tree lists them: those for the
/// fixed aliases (OCS's own first), then the object menus by their shown
/// title.
pub fn shortcut_menus(cui: &CuiFile) -> Vec<&crate::ui::cui::Menu> {
    use crate::ui::cui::shortcut::FIXED;
    let mut out: Vec<&crate::ui::cui::Menu> = cui.shortcut_menus.iter().collect();
    out.sort_by_cached_key(|m| {
        let fixed = FIXED.iter().position(|alias| m.answers_to(alias));
        let named = FIXED
            .iter()
            .any(|alias| m.alias.eq_ignore_ascii_case(alias));
        (
            fixed.unwrap_or(FIXED.len()),
            !named,
            shortcut_title(m).to_lowercase(),
        )
    });
    out
}

/// A right-click menu's shown name.
pub fn shortcut_title(menu: &crate::ui::cui::Menu) -> String {
    use crate::ui::cui::shortcut::{self, kind_name, object_kind};
    match menu.alias.to_ascii_uppercase().as_str() {
        shortcut::DEFAULT => crate::tr!("cui", "shortcut-default"),
        shortcut::EDIT => crate::tr!("cui", "shortcut-edit"),
        shortcut::COMMAND => crate::tr!("cui", "shortcut-command"),
        shortcut::GRIPS => crate::tr!("cui", "shortcut-grips"),
        shortcut::SNAP => crate::tr!("cui", "shortcut-snap"),
        _ => match object_kind(&menu.alias) {
            Some((kind, false)) => crate::tr!(
                "cui",
                "object-menu",
                kind = crate::t!(kind_name(kind)).into_owned()
            ),
            Some((kind, true)) => crate::tr!(
                "cui",
                "objects-menu",
                kind = crate::t!(kind_name(kind)).into_owned()
            ),
            None => crate::ui::menu_bar::shown_title(&menu.title),
        },
    }
}

/// The key the fold of the menu, or submenu, at `path` of `top` is kept
/// under in `State::open_menus`.
pub fn menu_key(top: &str, path: &[usize]) -> String {
    let rows: Vec<String> = path.iter().map(usize::to_string).collect();
    format!("{top}/{}", rows.join("/"))
}

/// A menu's (or submenu's) row and, folded open, its entries.
fn menu_rows<'a>(
    ctx: &Ctx<'a>,
    top: &str,
    menu: &'a crate::ui::cui::Menu,
    path: Vec<usize>,
    depth: u16,
    out: &mut Vec<Element<'a, Message>>,
) {
    use crate::ui::cui::MenuItem;
    let key = menu_key(top, &path);
    let open = ctx.state.open_menus.contains(&key);
    let picked = ctx
        .state
        .menu
        .as_ref()
        .is_some_and(|(t, p)| t == top && *p == path);
    let shortcut = path.is_empty() && ctx.cui.menu(top).is_none();
    let mut title = if shortcut {
        shortcut_title(menu)
    } else {
        crate::ui::menu_bar::shown_title(&menu.title)
    };
    let edited = ctx.user.menu(top).is_some()
        || (ctx.user.shortcut_menu(top).is_some() && ctx.main.shortcut_menu(top).is_some());
    if path.is_empty() && edited {
        title = format!("{title}  ({})", crate::tr!("cui", "edited"));
    }
    out.push(drop_target(
        ctx,
        ctx.row(title)
            .depth(ctx.indent(depth))
            .fold(open, msg(Msg::FoldMenu(key)))
            .muted(!menu.generated.is_empty())
            .selected(picked)
            .active(ctx.active)
            .on_press(msg(Msg::SelectMenu((top.to_string(), path.clone()))))
            .menu(ctx.row_menu(TreeTarget::Menu((top.to_string(), path.clone()))))
            .view(),
        TreeTarget::Menu((top.to_string(), path.clone())),
    ));
    if !open {
        // Shut, it still shows the submenus the search finds.
        let needle = needle(ctx);
        if needle.is_empty() || ctx.state.node != Node::Menus {
            return;
        }
        for (index, entry) in menu.items.iter().enumerate() {
            if let MenuItem::Sub(sub) = entry {
                if menu_fits(&needle, sub) {
                    let child = [path.as_slice(), &[index]].concat();
                    menu_rows(ctx, top, sub, child, depth + 1, out);
                }
            }
        }
        return;
    }
    for (index, entry) in menu.items.iter().enumerate() {
        let mut child = path.clone();
        child.push(index);
        match entry {
            MenuItem::Sub(sub) => menu_rows(ctx, top, sub, child, depth + 1, out),
            MenuItem::Item(tool) => out.push(drop_target(
                ctx,
                menu_item_icon(
                    ctx.row(crate::ui::menu_bar::shown_title(
                        &crate::ui::cui::tool_title(tool),
                    ))
                    .depth(ctx.indent(depth + 1))
                    .caret_room(),
                    tool,
                )
                .menu(ctx.row_menu(TreeTarget::Menu((top.to_string(), child.clone()))))
                .selected(
                    ctx.state
                        .menu
                        .as_ref()
                        .is_some_and(|(t, p)| t == top && *p == child),
                )
                .active(ctx.active)
                .on_press(msg(Msg::SelectMenu((top.to_string(), child.clone()))))
                .view(),
                TreeTarget::Menu((top.to_string(), child)),
            )),
            MenuItem::Separator | MenuItem::Kept(_) => out.push(drop_target(
                ctx,
                ctx.row(match entry {
                    MenuItem::Kept(text) => kept_label(text),
                    _ => "———".to_string(),
                })
                .depth(ctx.indent(depth + 1))
                .caret_room()
                .menu(ctx.row_menu(TreeTarget::Menu((top.to_string(), child.clone()))))
                .selected(
                    ctx.state
                        .menu
                        .as_ref()
                        .is_some_and(|(t, p)| t == top && *p == child),
                )
                .active(ctx.active)
                .on_press(msg(Msg::SelectMenu((top.to_string(), child.clone()))))
                .view(),
                TreeTarget::Menu((top.to_string(), child)),
            )),
        }
    }
}
