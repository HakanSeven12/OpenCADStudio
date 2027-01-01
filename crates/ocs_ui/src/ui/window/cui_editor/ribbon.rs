//! The Ribbon tab of the Customize window: the user's tabs and panels in
//! the tree, their right-click menus, their properties and the panel
//! preview. The panels that come with OCS are listed greyed: they can be
//! duplicated or copied, not changed.

use iced::widget::Space;
use iced::Element;

use super::pick::PickInto;
use super::props::{places_prop, prop_head, prop_head_edited, prop_note, prop_row, Prop, UsedAt};
use super::tree_search::fits;
use super::{look, msg, Ctx, Dialog, Msg, Node, TreeTarget};
use crate::ui::cui::edit_workspace::WsList;
use crate::ui::cui::partial_move::What;
use crate::ui::cui::ribbon::{
    ButtonStyle, ContextRule, PanelItem, PanelRow, Part, RibbonPanelDef, SplitEntry, MY_TOOLS,
};
use crate::ui::cui::ControlKind;
use crate::ui::kit::menu::Item;
use crate::ui::message::Message;

/// A panel opened from a tab, to go back to that tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Back {
    pub tab: String,
    /// The panel's place on the tab.
    pub index: usize,
    pub panel: String,
    /// It was folded shut under Panels: going back folds it again.
    pub was_shut: bool,
}

/// An edit on the Ribbon tab.
#[derive(Clone, Debug)]
pub enum RibbonEdit {
    /// A row of the tree was pressed: it is picked, and may be dragged.
    Select(TreeTarget),
    /// Fold a tab, a panel or the shipped panels open or shut.
    Fold(String),
    NewPanel,
    NewTab,
    /// A new panel (`false`) or tab (`true`) in partial file `group`.
    NewIn(String, bool),
    NewRow,
    NewSubPanel,
    /// A control, after the picked part.
    AddControl(ControlKind),
    Delete,
    /// A tab or panel of the files below the user's back as they have it.
    Revert,
    Duplicate,
    Copy,
    Paste,
    /// Move the picked part up (`true`) or down.
    Move(bool),
    // Panel and tab.
    /// The text on the ribbon (the label).
    Title(String),
    /// The picked button's, split button's or control's key tip.
    ItemKeyTip(String),
    /// The least width of the picked list (empty: its own width).
    MinWidth(String),
    /// The most width of the picked list (empty: its own width).
    MaxWidth(String),
    /// The picked panel's launcher's key tip.
    LauncherKeyTip(String),
    /// The picked toggle button's state (DIESEL).
    State(String),
    /// "Add command/split/toggle button…": a tool picked in the tool
    /// dialog goes in after the picked part, as that kind of button.
    AddPick(AddKind),
    /// The title in the Customize tree.
    TreeName(String),
    KeyTip(String),
    Launcher(String),
    // Button, flyout, control.
    Style(ButtonStyle),
    /// The picked button's command's name.
    Name(String),
    ToolTitle(String),
    Command(String),
    Help(String),
    /// The picked button's command's small and large picture at once.
    Image(String),
    SmallImage(String),
    LargeImage(String),
    Behavior(crate::ui::cui::ribbon::SplitBehavior),
    /// Whether the picked sub-panel sits at the top of the panel's height.
    TopJustify(bool),
    /// How the picked panel on a tab gives way when the ribbon narrows.
    Collapse(crate::ui::cui::ribbon::Collapse),
    AddSeparator,
    Control(ControlKind),
    /// Text typed into a property, waiting for Enter.
    Draft(Field, String),
    /// Enter in a property: the draft takes effect.
    Commit,
}

/// What kind of button a tool picked in the tool dialog becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddKind {
    Command,
    Split,
    Toggle,
}

/// A text property of the Ribbon tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// A button's command's name.
    Name,
    Title,
    TreeName,
    KeyTip,
    /// A button's, split button's or control's key tip.
    ItemKeyTip,
    /// A list's least and most width.
    MinWidth,
    MaxWidth,
    LauncherKeyTip,
    /// A toggle button's state.
    State,
    Launcher,
    ToolTitle,
    Command,
    Help,
    Image,
    SmallImage,
    LargeImage,
}

impl Field {
    /// The edit that puts `text` in this property.
    pub fn edit(self, text: String) -> RibbonEdit {
        match self {
            Field::Name => RibbonEdit::Name(text),
            Field::Title => RibbonEdit::Title(text),
            Field::TreeName => RibbonEdit::TreeName(text),
            Field::KeyTip => RibbonEdit::KeyTip(text),
            Field::ItemKeyTip => RibbonEdit::ItemKeyTip(text),
            Field::MinWidth => RibbonEdit::MinWidth(text),
            Field::MaxWidth => RibbonEdit::MaxWidth(text),
            Field::LauncherKeyTip => RibbonEdit::LauncherKeyTip(text),
            Field::State => RibbonEdit::State(text),
            Field::Launcher => RibbonEdit::Launcher(text),
            Field::ToolTitle => RibbonEdit::ToolTitle(text),
            Field::Command => RibbonEdit::Command(text),
            Field::Help => RibbonEdit::Help(text),
            Field::Image => RibbonEdit::Image(text),
            Field::SmallImage => RibbonEdit::SmallImage(text),
            Field::LargeImage => RibbonEdit::LargeImage(text),
        }
    }
}

/// What Copy put aside, for Paste.
#[derive(Clone, Debug, PartialEq)]
pub enum RibbonClip {
    Panel(RibbonPanelDef),
    Item(PanelItem),
}

fn edit(e: RibbonEdit) -> Message {
    msg(Msg::Ribbon(e))
}

/// The fold key of panel `alias`.
pub fn panel_key(alias: &str) -> String {
    format!("p:{alias}")
}

/// The fold key of the Contextual Tab States.
pub const STATES_KEY: &str = "states";

/// The fold key of row `path` of panel `alias`: in the open set when the
/// row is folded shut.
pub fn row_key(alias: &str, path: &[usize]) -> String {
    format!("row:{alias}/{path:?}")
}

/// The fold key of tab `alias`.
pub fn tab_key(alias: &str) -> String {
    format!("t:{alias}")
}

/// A style's name.
pub fn style_name(style: ButtonStyle) -> String {
    match style {
        ButtonStyle::LargeVertical => crate::tr!("cui", "style-large-vertical"),
        ButtonStyle::LargeHorizontal => crate::tr!("cui", "style-large-horizontal"),
        ButtonStyle::SmallWithText => crate::tr!("cui", "style-small-text"),
        ButtonStyle::SmallWithoutText => crate::tr!("cui", "style-small"),
        ButtonStyle::LargeWithoutText => crate::tr!("cui", "style-large"),
    }
}

/// A split button behaviour's name.
pub fn behavior_name(behavior: crate::ui::cui::ribbon::SplitBehavior) -> String {
    use crate::ui::cui::ribbon::SplitBehavior;
    match behavior {
        SplitBehavior::Follow => crate::tr!("cui", "split-follow"),
        SplitBehavior::FollowStaticText => crate::tr!("cui", "split-follow-static"),
        SplitBehavior::NoFollow => crate::tr!("cui", "split-no-follow"),
        SplitBehavior::DropDown => crate::tr!("cui", "split-list"),
        SplitBehavior::DropDownFollow => crate::tr!("cui", "split-list-follow"),
    }
}

/// A panel item's line in the tree.
fn item_label(item: &PanelItem) -> String {
    match item {
        PanelItem::Button { tool, .. } => crate::ui::ribbon::tool_label(tool),
        PanelItem::Split(flyout) => {
            let title = if flyout.title.trim().is_empty() {
                flyout
                    .tools
                    .first()
                    .map(crate::ui::ribbon::tool_label)
                    .unwrap_or_default()
            } else {
                crate::ui::toolbars::button::title(&flyout.title)
            };
            crate::tr!("cui", "item-split", target = title)
        }
        PanelItem::Control { kind, .. } => {
            crate::tr!(
                "cui",
                "item-control",
                kind = super::tree::control_name(*kind)
            )
        }
        PanelItem::SubPanel(_) => crate::tr!("cui", "sub-panel"),
        PanelItem::Separator | PanelItem::Spacer => "———".to_string(),
        PanelItem::Kept(text) => super::tree::kept_label(text),
    }
}

/// A tool's picture in the tree.
fn tool_icon<'a>(tool: &crate::ui::cui::Tool) -> Element<'a, Message> {
    crate::ui::icons::tool(
        crate::ui::toolbars::button::tool_picture(tool, None),
        crate::ui::style::kit_metrics::ROW_ICON,
    )
}

fn item_icon<'a>(item: &PanelItem) -> Element<'a, Message> {
    let size = crate::ui::style::kit_metrics::ROW_ICON;
    item_picture(item).unwrap_or_else(|| Space::new().width(size).height(size).into())
}

/// [`item_icon`], `None` for an item without a picture.
fn item_picture<'a>(item: &PanelItem) -> Option<Element<'a, Message>> {
    let tool = match item {
        PanelItem::Button { tool, .. } => Some(tool),
        PanelItem::Split(flyout) => flyout.tools.first(),
        PanelItem::Control { .. } => return Some(super::tree::control_icon()),
        _ => None,
    };
    tool.map(tool_icon)
}

/// A panel's name in the tree, by its alias.
fn panel_title(ctx: &Ctx<'_>, alias: &str) -> String {
    ctx.cui.ribbon_panel(alias).map_or_else(
        || alias.to_string(),
        |p| crate::ui::toolbars::button::title(p.tree_title()),
    )
}

/// A tab's name in the tree.
fn tab_title(tab: &crate::ui::cui::ribbon::RibbonTabDef) -> String {
    if tab.tree_title().trim().is_empty() {
        tab.alias.clone()
    } else {
        crate::ui::toolbars::button::title(tab.tree_title())
    }
}

/// Where panel `alias` is used: on which tabs.
fn panel_uses(ctx: &Ctx<'_>, alias: &str) -> Vec<UsedAt> {
    let on = |tab: &crate::ui::cui::ribbon::RibbonTabDef| {
        let mut panels = tab.panels.iter();
        let at = panels.position(|p| p.eq_ignore_ascii_case(alias))?;
        Some((
            crate::tr!("cui", "tab-props"),
            tab_title(tab),
            TreeTarget::RibbonTabPanel(tab.alias.clone(), at),
        ))
    };
    ctx.cui.ribbon_tabs.iter().filter_map(on).collect()
}

/// Where tab `alias` is used: the states it shows for, and the workspaces
/// that show it.
fn tab_uses(ctx: &Ctx<'_>, alias: &str) -> Vec<UsedAt> {
    let mut out = Vec::new();
    for rule in &ContextRule::KNOWN {
        let mut tabs = ctx.cui.tab_rule(rule).into_iter().flat_map(|r| &r.tabs);
        if let Some(at) = tabs.position(|tab| tab.eq_ignore_ascii_case(alias)) {
            out.push((
                crate::tr!("cui", "contextual-states"),
                rule.label(),
                TreeTarget::TabRuleTab(rule.key().to_string(), at),
            ));
        }
    }
    let for_state = !out.is_empty();
    let shown = super::workspaces::uses_in(ctx, WsList::Ribbon, alias);
    // One without a list shows every tab but those of a state.
    out.extend(
        shown
            .into_iter()
            .filter(|(_, _, target)| !for_state || !matches!(target, TreeTarget::WsNode(..))),
    );
    out
}

/// The picture (if it has one) and the title of row `target` of this page,
/// for its preview as it is dragged.
pub(super) fn dragged<'a>(
    ctx: &Ctx<'_>,
    target: &TreeTarget,
) -> Option<(Option<Element<'a, Message>>, String)> {
    let panel_named = |alias: &str| (Some(super::tree::panel_icon()), panel_title(ctx, alias));
    Some(match target {
        TreeTarget::RibbonTab(alias) => (None, tab_title(ctx.cui.ribbon_tab(alias)?)),
        TreeTarget::RibbonPanel(alias) => panel_named(alias),
        TreeTarget::RibbonTabPanel(tab, index) => {
            panel_named(ctx.cui.ribbon_tab(tab)?.panels.get(*index)?)
        }
        TreeTarget::PanelPart(_, Part::Row(_)) => (None, crate::tr!("cui", "row")),
        TreeTarget::PanelPart(alias, Part::Item(path, index)) => {
            let item = ctx.cui.ribbon_panel(alias)?.item_at(path, *index)?;
            (item_picture(item), item_label(item))
        }
        TreeTarget::PanelPart(alias, Part::Entry(path, index, entry)) => {
            let PanelItem::Split(split) = ctx.cui.ribbon_panel(alias)?.item_at(path, *index)?
            else {
                return None;
            };
            match split.entries().get(*entry)? {
                SplitEntry::Tool(tool) => {
                    (Some(tool_icon(tool)), crate::ui::ribbon::tool_label(tool))
                }
                SplitEntry::Separator => (None, "———".to_string()),
            }
        }
        _ => return None,
    })
}

/// Whether ribbon tab or panel `alias` (as resolved) comes from the
/// partial file of `group`, or (`None`) from no partial file.
fn from_group(ctx: &Ctx<'_>, alias: &str, group: Option<&str>) -> bool {
    super::tools::owner(&ctx.partials, alias) == group
}

/// The panels in effect of `group` (see [`from_group`]).
fn own_panels<'a, 'c>(
    ctx: &'c Ctx<'a>,
    group: Option<&'c str>,
) -> impl Iterator<Item = &'a RibbonPanelDef> + 'c {
    ctx.cui
        .ribbon_panels
        .iter()
        .filter(move |p| from_group(ctx, &p.alias, group))
}

fn row_line<'a>(
    ctx: &Ctx<'a>,
    label: String,
    depth: u16,
    target: TreeTarget,
) -> crate::ui::kit::TreeRow<'a> {
    ctx.row(label)
        .depth(depth)
        .caret_room()
        .selected(ctx.state.ribbon_pick.as_ref() == Some(&target))
        .active(ctx.active)
        .on_press(edit(RibbonEdit::Select(target.clone())))
        .menu(ctx.row_menu(target))
}

/// The rows `rows` of panel `alias` (numbered from `first`), their items
/// and sub-panels, `depth` deep.
fn panel_rows<'a>(
    ctx: &Ctx<'a>,
    alias: &str,
    rows: &'a [PanelRow],
    prefix: &[usize],
    first: usize,
    depth: u16,
    out: &mut Vec<Element<'a, Message>>,
) {
    for (offset, row) in rows.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(first + offset);
        let target = TreeTarget::PanelPart(alias.to_string(), Part::Row(path.clone()));
        // Rows are open until folded shut.
        let key = row_key(alias, &path);
        let open = !ctx.state.open_ribbon.contains(&key);
        out.push(super::tree::drop_target(
            ctx,
            row_line(ctx, crate::tr!("cui", "row"), depth, target.clone())
                .fold(open, edit(RibbonEdit::Fold(key.clone())))
                .view(),
            target,
        ));
        if !open {
            continue;
        }
        for (index, item) in row.items.iter().enumerate() {
            let target = TreeTarget::PanelPart(alias.to_string(), Part::Item(path.clone(), index));
            let line =
                row_line(ctx, item_label(item), depth + 1, target.clone()).icon(item_icon(item));
            // A sub-panel and a split button fold their rows and tools
            // away; open until folded shut, as rows are.
            let item_key = format!("{key}/{index}");
            let item_open = !ctx.state.open_ribbon.contains(&item_key);
            let line = match item {
                PanelItem::SubPanel(_) | PanelItem::Split(_) => {
                    line.fold(item_open, edit(RibbonEdit::Fold(item_key)))
                }
                _ => line,
            };
            out.push(super::tree::drop_target(ctx, line.view(), target));
            if !item_open {
                continue;
            }
            if let PanelItem::SubPanel(sub) = item {
                let mut inner = path.clone();
                inner.push(index);
                panel_rows(ctx, alias, sub, &inner, 0, depth + 2, out);
            }
            // A split button's list under it: its tools and separators.
            if let PanelItem::Split(split) = item {
                for (entry_index, entry) in split.entries().iter().enumerate() {
                    let target = TreeTarget::PanelPart(
                        alias.to_string(),
                        Part::Entry(path.clone(), index, entry_index),
                    );
                    let line = match entry {
                        SplitEntry::Tool(tool) => row_line(
                            ctx,
                            crate::ui::ribbon::tool_label(tool),
                            depth + 2,
                            target.clone(),
                        )
                        .icon(tool_icon(tool)),
                        SplitEntry::Separator => {
                            row_line(ctx, "———".to_string(), depth + 2, target.clone())
                        }
                    };
                    out.push(super::tree::drop_target(ctx, line.view(), target));
                }
            }
        }
    }
}

/// Whether tab `tab`, or a panel on it, is kept by the search.
fn tab_fits(ctx: &Ctx<'_>, tab: &crate::ui::cui::ribbon::RibbonTabDef, needle: &str) -> bool {
    let panel = |alias: &String| fits(needle, &panel_title(ctx, alias));
    fits(needle, &tab_title(tab)) || tab.panels.iter().any(panel)
}

/// Whether the search keeps a tab or a panel (`node`) of `group`.
pub(super) fn finds(ctx: &Ctx<'_>, node: Node, group: Option<&str>, needle: &str) -> bool {
    if node == Node::RibbonTabs {
        let mut tabs = ctx.cui.ribbon_tabs.iter();
        return tabs.any(|t| from_group(ctx, &t.alias, group) && tab_fits(ctx, t, needle));
    }
    own_panels(ctx, group)
        .any(|p| fits(needle, &crate::ui::toolbars::button::title(p.tree_title())))
}

/// The tree's rows under Tabs or Panels.
pub fn tree_rows<'a>(
    ctx: &Ctx<'a>,
    node: Node,
    group: Option<&str>,
    out: &mut Vec<Element<'a, Message>>,
) {
    let state = ctx.state;
    let needle = super::tree_search::needle(ctx);
    match node {
        Node::RibbonTabs => {
            for tab in ctx
                .cui
                .ribbon_tabs
                .iter()
                .filter(|t| from_group(ctx, &t.alias, group) && tab_fits(ctx, t, &needle))
            {
                let key = tab_key(&tab.alias);
                let open = state.open_ribbon.contains(&key);
                let target = TreeTarget::RibbonTab(tab.alias.clone());
                out.push(super::tree::drop_target(
                    ctx,
                    row_line(ctx, tab_title(tab), 2, target.clone())
                        .fold(open, edit(RibbonEdit::Fold(key)))
                        .view(),
                    target,
                ));
                // Shut, it still shows the panels the search finds.
                if !open && needle.is_empty() {
                    continue;
                }
                for (index, alias) in tab.panels.iter().enumerate() {
                    let label = panel_title(ctx, alias);
                    if !open && !fits(&needle, &label) {
                        continue;
                    }
                    let target = TreeTarget::RibbonTabPanel(tab.alias.clone(), index);
                    // A double-click opens the panel on the Panels node.
                    let reveal = msg(Msg::OpenTabPanel(tab.alias.clone(), index));
                    out.push(super::tree::drop_target(
                        ctx,
                        row_line(ctx, label, 3, target.clone())
                            .icon(super::tree::panel_icon())
                            .on_double_click(reveal)
                            .view(),
                        target,
                    ));
                }
            }
        }
        Node::RibbonPanels => {
            // By their shown title: a tab has the order.
            let title = |p: &RibbonPanelDef| crate::ui::toolbars::button::title(p.tree_title());
            let mut panels: Vec<&RibbonPanelDef> = own_panels(ctx, group)
                .filter(|p| fits(&needle, &title(p)))
                .collect();
            panels.sort_by_cached_key(|p| {
                crate::ui::toolbars::button::title(p.tree_title()).to_lowercase()
            });
            for panel in panels {
                let key = panel_key(&panel.alias);
                let open = state.open_ribbon.contains(&key);
                let target = TreeTarget::RibbonPanel(panel.alias.clone());
                out.push(super::tree::drop_target(
                    ctx,
                    row_line(
                        ctx,
                        crate::ui::toolbars::button::title(panel.tree_title()),
                        2,
                        target.clone(),
                    )
                    .icon(super::tree::panel_icon())
                    .fold(open, edit(RibbonEdit::Fold(key)))
                    .view(),
                    target,
                ));
                if !open {
                    continue;
                }
                let alias = panel.alias.as_str();
                let launcher = TreeTarget::PanelPart(alias.to_string(), Part::Launcher);
                out.push(
                    row_line(ctx, crate::tr!("cui", "launcher"), 3, launcher)
                        .muted(panel.launcher.is_none())
                        .view(),
                );
                let main = panel.main_rows().len();
                panel_rows(ctx, alias, &panel.rows[..main], &[], 0, 3, out);
                let slide = TreeTarget::PanelPart(alias.to_string(), Part::Slideout);
                out.push(super::tree::drop_target(
                    ctx,
                    row_line(ctx, crate::tr!("cui", "slideout"), 3, slide.clone())
                        .muted(panel.slideout_from.is_none())
                        .view(),
                    slide,
                ));
                panel_rows(ctx, alias, &panel.rows[main..], &[], main, 3, out);
            }
        }
        _ => {}
    }
    // After Panels, a node of its own, as Tabs and Panels are. The search
    // is for those two.
    if node == Node::RibbonPanels && group.is_none() && needle.is_empty() {
        state_rows(ctx, out);
    }
}

macro_rules! item {
    ($key:literal, $e:expr) => {
        Item::new(crate::tr!("cui", $key), edit($e))
    };
}

/// A menu row that opens a list to pick from.
fn pick_item(label: String, into: PickInto) -> Item {
    Item::new(label, msg(Msg::Dialog(Some(Dialog::Pick(into, None)))))
}

/// The Contextual Tab States: each state, and the tabs that show while it
/// holds; a tab dragged onto a state shows for it too.
pub(super) fn state_rows<'a>(ctx: &Ctx<'a>, out: &mut Vec<Element<'a, Message>>) {
    let open = ctx.state.open_ribbon.contains(STATES_KEY);
    out.push(
        ctx.row(crate::tr!("cui", "contextual-states"))
            .depth(1)
            .fold(open, edit(RibbonEdit::Fold(STATES_KEY.to_string())))
            .view(),
    );
    if !open {
        return;
    }
    for rule in &ContextRule::KNOWN {
        let key = rule.key().to_string();
        let target = TreeTarget::TabRule(key.clone());
        out.push(super::tree::drop_target(
            ctx,
            row_line(ctx, rule.label(), 2, target.clone()).view(),
            target,
        ));
        let tabs = ctx
            .cui
            .tab_rule(rule)
            .map(|r| r.tabs.as_slice())
            .unwrap_or(&[]);
        for (index, alias) in tabs.iter().enumerate() {
            let label = ctx.cui.ribbon_tab(alias).map_or_else(
                || alias.clone(),
                |t| crate::ui::toolbars::button::title(t.tree_title()),
            );
            out.push(
                row_line(ctx, label, 3, TreeTarget::TabRuleTab(key.clone(), index))
                    .on_double_click(msg(Msg::Reveal(TreeTarget::RibbonTab(alias.clone()))))
                    .view(),
            );
        }
    }
}

/// The right-click menu of a panel's `part`: a row, an item, an entry of a
/// split button's list, the launcher or the slideout line. `paste_item`: an
/// item was copied.
fn part_items(ctx: &Ctx<'_>, alias: &str, part: &Part, paste_item: bool) -> Vec<Item> {
    if *part == Part::Launcher {
        let pick = RibbonEdit::AddPick(AddKind::Command);
        let mut out = vec![dialog_item(crate::tr!("cui", "pick-launcher"), pick)];
        if ctx
            .cui
            .ribbon_panel(alias)
            .is_some_and(|p| p.launcher.is_some())
        {
            out.push(item!("remove", RibbonEdit::Delete));
        }
        return out;
    }
    let panel = ctx.cui.ribbon_panel(alias);
    let is_control = match part {
        Part::Item(path, index) => panel
            .and_then(|p| p.item_at(path, *index))
            .is_some_and(|item| matches!(item, PanelItem::Control { .. })),
        _ => false,
    };
    // A button, or a command in a split button's list: it can run another.
    let is_button =
        match part {
            Part::Item(path, index) => panel
                .and_then(|p| p.item_at(path, *index))
                .is_some_and(|item| matches!(item, PanelItem::Button { .. })),
            Part::Entry(path, index, entry) => panel
                .and_then(|p| p.item_at(path, *index))
                .is_some_and(|item| match item {
                    PanelItem::Split(split) => {
                        let entries = split.entries();
                        matches!(entries.get(*entry), Some(SplitEntry::Tool(_)))
                    }
                    _ => false,
                }),
            _ => false,
        };
    let mut out = vec![
        item!("add-row", RibbonEdit::NewRow),
        item!("add-sub-panel", RibbonEdit::NewSubPanel),
        item!("add-command", RibbonEdit::AddPick(AddKind::Command)),
        item!("add-split", RibbonEdit::AddPick(AddKind::Split)),
        item!("add-toggle", RibbonEdit::AddPick(AddKind::Toggle)),
        pick_item(
            format!("{}…", crate::tr!("cui", "add-control")),
            PickInto::Control,
        ),
        item!("add-separator", RibbonEdit::AddSeparator),
        item!("paste", RibbonEdit::Paste).enabled(paste_item),
    ];
    match part {
        Part::Item(..) => {
            out.insert(7, item!("copy", RibbonEdit::Copy));
            out.push(Item::Separator);
            out.extend(super::tree_menu::replace_command(is_button));
            out.extend(super::tree_menu::replace_control(
                &TreeTarget::PanelPart(alias.to_string(), part.clone()),
                is_control,
            ));
            out.push(item!("move-up", RibbonEdit::Move(true)));
            out.push(item!("move-down", RibbonEdit::Move(false)));
            out.push(item!("delete", RibbonEdit::Delete));
        }
        Part::Row(_) => {
            out.push(Item::Separator);
            out.push(item!("move-up", RibbonEdit::Move(true)));
            out.push(item!("move-down", RibbonEdit::Move(false)));
            out.push(item!("delete", RibbonEdit::Delete));
        }
        // The launcher has a menu of its own, above.
        Part::Launcher | Part::Slideout => {
            out.push(Item::Separator);
            out.push(item!("delete", RibbonEdit::Delete));
        }
        Part::Entry(..) => {
            return vec![
                dialog_item(
                    crate::tr!("cui", "add-entry"),
                    RibbonEdit::AddPick(AddKind::Command),
                ),
                item!("add-separator", RibbonEdit::AddSeparator),
                Item::Separator,
                item!("move-up", RibbonEdit::Move(true)),
                item!("move-down", RibbonEdit::Move(false)),
                item!("delete", RibbonEdit::Delete),
            ]
            .into_iter()
            .chain(super::tree_menu::replace_command(is_button))
            .collect();
        }
    }
    out
}

/// "Add ribbon tab…" to those shown for the state of rule `key`.
fn add_state_tab(key: &str) -> Item {
    let label = format!("{}…", crate::tr!("cui", "ws-add-tab"));
    pick_item(label, PickInto::State(key.to_string()))
}

/// A row that opens a dialog, which its "…" says.
fn dialog_item(label: String, e: RibbonEdit) -> Item {
    Item::new(format!("{label}…"), edit(e))
}

/// The right-click menu of a ribbon row; `None` when `target` is none.
pub fn menu_items(ctx: &Ctx<'_>, target: &TreeTarget) -> Option<Vec<Item>> {
    let paste_panel = matches!(ctx.state.ribbon_clip, Some(RibbonClip::Panel(_)));
    let paste_item = matches!(ctx.state.ribbon_clip, Some(RibbonClip::Item(_)));
    Some(match target {
        // The main file's row only loads or starts a partial file (added
        // by the caller); its Tabs and Panels make new ones.
        TreeTarget::Group if ctx.state.node.tab() == super::Tab::Ribbon => Vec::new(),
        TreeTarget::RibbonNode(Node::RibbonPanels, None) => vec![
            item!("new-panel", RibbonEdit::NewPanel),
            item!("paste", RibbonEdit::Paste).enabled(paste_panel),
        ],
        TreeTarget::RibbonNode(Node::RibbonTabs, None) => {
            vec![item!("new-tab", RibbonEdit::NewTab)]
        }
        // A partial file's: a new one in that file.
        TreeTarget::RibbonNode(node @ (Node::RibbonTabs | Node::RibbonPanels), Some(group)) => {
            let tab = *node == Node::RibbonTabs;
            let label = if tab {
                crate::tr!("cui", "new-tab")
            } else {
                crate::tr!("cui", "new-panel")
            };
            vec![Item::new(
                label,
                edit(RibbonEdit::NewIn(group.clone(), tab)),
            )]
        }
        TreeTarget::RibbonTab(alias) => {
            let shipped = ctx.below_user.ribbon_tab(alias).is_some();
            let my_tools = alias.eq_ignore_ascii_case(MY_TOOLS);
            let mut out = vec![
                pick_item(
                    crate::tr!("cui", "add-panel"),
                    PickInto::Tab(alias.clone(), None),
                ),
                Item::Separator,
                item!("duplicate", RibbonEdit::Duplicate),
                item!("paste", RibbonEdit::Paste).enabled(paste_panel),
                Item::Separator,
                item!("revert", RibbonEdit::Revert)
                    .enabled(shipped && ctx.user.ribbon_tab(alias).is_some()),
                item!("delete", RibbonEdit::Delete)
                    .enabled(!crate::ui::cui::edit_ribbon::tab_stays(ctx.main, alias)),
            ];
            if !my_tools {
                let what = What::Tab(alias.clone());
                let at = out.len() - 1;
                out.insert(at, super::tree_menu::to_partial(ctx, what, alias, !shipped));
            }
            out
        }
        TreeTarget::TabRule(key) => {
            let rule = ContextRule::from_key(key);
            vec![
                add_state_tab(key),
                Item::Separator,
                item!("revert", RibbonEdit::Revert).enabled(
                    ctx.user.tab_rule(&rule).is_some() && ctx.below_user.tab_rule(&rule).is_some(),
                ),
            ]
        }
        TreeTarget::TabRuleTab(key, _) => vec![
            add_state_tab(key),
            Item::Separator,
            item!("remove-from-state", RibbonEdit::Delete),
        ]
        .into_iter()
        .chain(super::tree_menu::replace_item(target))
        .collect(),
        TreeTarget::RibbonTabPanel(tab, index) => {
            // Edit panel…: the panel itself, picked in the Panels list.
            let panel = ctx
                .cui
                .ribbon_tab(tab)
                .and_then(|tab| tab.panels.get(*index))
                .cloned();
            let edit_panel = match panel {
                Some(_) => Item::new(
                    crate::tr!("cui", "edit-panel"),
                    msg(Msg::OpenTabPanel(tab.clone(), *index)),
                ),
                None => {
                    Item::new(crate::tr!("cui", "edit-panel"), msg(Msg::MenuClose)).enabled(false)
                }
            };
            vec![
                pick_item(
                    crate::tr!("cui", "add-panel"),
                    PickInto::Tab(tab.clone(), Some(*index + 1)),
                ),
                edit_panel,
                Item::Separator,
                item!("duplicate", RibbonEdit::Duplicate),
                item!("move-up", RibbonEdit::Move(true)),
                item!("move-down", RibbonEdit::Move(false)),
                item!("remove", RibbonEdit::Delete),
            ]
            .into_iter()
            .chain(super::tree_menu::replace_item(target))
            .collect()
        }
        TreeTarget::RibbonPanel(alias) => {
            let shipped = ctx.below_user.ribbon_panel(alias).is_some();
            vec![
                item!("new-panel", RibbonEdit::NewPanel),
                item!("add-row", RibbonEdit::NewRow),
                Item::Separator,
                item!("duplicate", RibbonEdit::Duplicate),
                item!("copy", RibbonEdit::Copy),
                item!("paste", RibbonEdit::Paste).enabled(paste_panel || paste_item),
                Item::Separator,
                item!("revert", RibbonEdit::Revert)
                    .enabled(shipped && ctx.user.ribbon_panel(alias).is_some()),
                super::tree_menu::to_partial(ctx, What::Panel(alias.clone()), alias, !shipped),
                item!("delete", RibbonEdit::Delete),
            ]
        }
        TreeTarget::PanelPart(alias, part) => part_items(ctx, alias, part, paste_item),
        _ => return None,
    })
}

/// The top of the tool dialog while it picks the command of the picked
/// panel's launcher: which panel.
pub(super) fn launcher_dialog<'a>(ctx: &Ctx<'a>) -> Option<super::mouse::DialogTop<'a>> {
    if !matches!(ctx.state.node, Node::RibbonTabs | Node::RibbonPanels) {
        return None;
    }
    let Some(TreeTarget::PanelPart(alias, Part::Launcher)) = &ctx.state.ribbon_pick else {
        return None;
    };
    let panel = ctx.cui.ribbon_panel(alias)?;
    let name = crate::ui::toolbars::button::title(panel.tree_title());
    let name = iced::widget::text(name)
        .size(crate::ui::style::text::UI)
        .color(crate::ui::style::panel_look::MUTED());
    Some(super::mouse::DialogTop {
        title: crate::tr!("cui", "pick-launcher"),
        rows: vec![(crate::tr!("cui", "panel-props"), name.into())],
        note: None,
        ready: true,
        change: true,
    })
}

/// A text field of the properties. What is typed waits as a draft and
/// takes effect on Enter (or when another row is picked, or on Apply).
fn field<'a>(ctx: &Ctx<'a>, which: Field, value: &str) -> Element<'a, Message> {
    hinted_field(ctx, which, value, "")
}

/// The help text in its field: as typed, else `help`.
pub fn shown_help<'s>(state: &'s super::State, help: &'s str) -> &'s str {
    match &state.ribbon_draft {
        Some((Field::Help, text)) => text,
        _ => help,
    }
}

/// [`field`] showing `hint` greyed while it is empty.
fn hinted_field<'a>(ctx: &Ctx<'a>, which: Field, value: &str, hint: &str) -> Element<'a, Message> {
    look::draft_input(
        &ctx.state.ribbon_draft,
        &which,
        value,
        hint,
        move |s| edit(RibbonEdit::Draft(which, s)),
        edit(RibbonEdit::Commit),
    )
}

/// A list of `options`; picking sends `pick(value)`.
fn select<'a, T: Copy + PartialEq + 'a>(
    current: T,
    options: Vec<(T, String)>,
    pick: impl Fn(T) -> RibbonEdit + 'a,
) -> Element<'a, Message> {
    super::props::select(current, options, move |v| Msg::Ribbon(pick(v)))
}

/// The properties of panel `alias` on `tab`: its id, how it collapses
/// there, and the panel's own names (changed under Panels).
fn tab_panel_props<'a>(
    ctx: &Ctx<'a>,
    tab: &crate::ui::cui::ribbon::RibbonTabDef,
    alias: &str,
) -> Vec<Prop<'a>> {
    use crate::ui::cui::ribbon::Collapse;
    let mut out = vec![
        prop_head(crate::tr!("cui", "panel-ref-props")),
        super::props::element_id(alias),
    ];
    let options = Collapse::ALL
        .into_iter()
        .map(|how| (how, collapse_name(how)))
        .collect();
    out.push(prop_row(
        crate::tr!("cui", "prop-collapse"),
        select(tab.collapse_of(alias), options, RibbonEdit::Collapse),
    ));
    if let Some(panel) = ctx.cui.ribbon_panel(alias) {
        out.push(super::props::read_only(
            crate::tr!("cui", "prop-label"),
            &panel.title,
        ));
        out.push(super::props::read_only(
            crate::tr!("cui", "prop-title"),
            panel.tree_title(),
        ));
        out.push(super::props::read_only(
            crate::tr!("cui", "keytip"),
            &panel.keytip,
        ));
    }
    out
}

/// How a panel collapses, by name.
pub fn collapse_name(how: crate::ui::cui::ribbon::Collapse) -> String {
    use crate::ui::cui::ribbon::Collapse;
    match how {
        Collapse::Auto => crate::tr!("cui", "collapse-auto"),
        Collapse::Never => crate::tr!("cui", "collapse-never"),
        Collapse::Last => crate::tr!("cui", "collapse-last"),
    }
}

fn style_select<'a>(current: ButtonStyle) -> Prop<'a> {
    let styles = ButtonStyle::ALL
        .into_iter()
        .map(|style| (style, style_name(style)))
        .collect();
    prop_row(
        crate::tr!("cui", "button-style"),
        select(current, styles, RibbonEdit::Style),
    )
}

/// A button's own label, then its command's properties, each taking
/// effect on Enter.
fn tool_props<'a>(ctx: &Ctx<'a>, tool: &crate::ui::cui::Tool) -> Vec<Prop<'a>> {
    use super::props::CmdField;
    let mut out = vec![
        prop_head(crate::tr!("cui", "tool-props")),
        prop_row(
            crate::tr!("cui", "prop-label"),
            // Without a label of its own, the command's name, greyed.
            hinted_field(
                ctx,
                Field::ToolTitle,
                &tool.label,
                &crate::ui::toolbars::button::title(&crate::ui::cui::tool_title(tool)),
            ),
        ),
        prop_row(
            crate::tr!("cui", "keytip"),
            field(ctx, Field::ItemKeyTip, &tool.keytip),
        ),
    ];
    let draft = |which: CmdField, value: &str, hint: &str| {
        let which = match which {
            CmdField::Name => Field::Name,
            CmdField::Macro => Field::Command,
            CmdField::Help => Field::Help,
            CmdField::Image => Field::Image,
            CmdField::Small => Field::SmallImage,
            CmdField::Large => Field::LargeImage,
        };
        if which == Field::Help {
            return super::props::long_field(
                ctx,
                shown_help(ctx.state, value),
                hint,
                |text| Msg::Ribbon(RibbonEdit::Draft(Field::Help, text)),
                Some(edit(RibbonEdit::Commit)),
            );
        }
        hinted_field(ctx, which, value, hint)
    };
    out.extend(super::props::command_props(ctx, &tool.cmd, &draft));
    out
}

/// A split button's own picture, with "…" to pick it from the built-in
/// icons or a file. Empty: its first tool's.
fn split_picture<'a>(ctx: &Ctx<'a>, split: &crate::ui::cui::ribbon::SplitDef) -> Prop<'a> {
    let shown = split
        .image
        .as_ref()
        .map(crate::ui::cui::Image::to_attr)
        .unwrap_or_default();
    let Some(TreeTarget::PanelPart(alias, Part::Item(path, index))) = ctx.state.ribbon_pick.clone()
    else {
        return super::props::read_only(crate::tr!("cui", "prop-image"), &shown);
    };
    let mut open = super::picture::PicDraft::of(&split.id, split.image.as_ref(), None, None);
    open.split = Some((alias, path, index));
    prop_row(
        crate::tr!("cui", "prop-image"),
        iced::widget::row![
            look::input("", &shown),
            super::props::more_button(msg(Msg::Dialog(Some(super::Dialog::Picture(Box::new(
                open
            )))))),
        ]
        .spacing(crate::ui::style::kit_metrics::FORM_BUTTON_GAP)
        .align_y(iced::alignment::Vertical::Center)
        .into(),
    )
}

fn item_props<'a>(ctx: &Ctx<'a>, item: &'a PanelItem) -> Vec<Prop<'a>> {
    match item {
        PanelItem::Button { tool, style } => {
            let mut out = Vec::new();
            if let Some(state) = &tool.toggle {
                out.push(prop_head(crate::tr!("cui", "toggle-props")));
                out.push(prop_row(
                    crate::tr!("cui", "prop-diesel"),
                    field(ctx, Field::State, state),
                ));
                out.push(prop_note(crate::tr!("cui", "toggle-hint"), false));
            }
            out.push(style_select(*style));
            out.extend(tool_props(ctx, tool));
            out
        }
        PanelItem::Split(flyout) => {
            let mut out = vec![
                prop_head(crate::tr!("cui", "flyout-props")),
                style_select(flyout.style),
                prop_row(
                    crate::tr!("cui", "prop-title"),
                    field(ctx, Field::ToolTitle, &flyout.title),
                ),
                prop_row(
                    crate::tr!("cui", "keytip"),
                    field(ctx, Field::ItemKeyTip, &flyout.keytip),
                ),
                split_picture(ctx, flyout),
                prop_row(
                    crate::tr!("cui", "split-behavior"),
                    select(
                        flyout.behavior,
                        crate::ui::cui::ribbon::SplitBehavior::ALL
                            .into_iter()
                            .map(|b| (b, behavior_name(b)))
                            .collect(),
                        RibbonEdit::Behavior,
                    ),
                ),
            ];
            out.push(prop_note(crate::tr!("cui", "flyout-tools-hint"), false));
            out
        }
        PanelItem::Control {
            kind,
            keytip,
            width,
            ..
        } => {
            let kinds = ControlKind::ALL
                .into_iter()
                .filter(|k| k.on_ribbon())
                .map(|k| (k, super::tree::control_name(k)))
                .collect();
            let mut out = vec![
                prop_head(crate::tr!("cui", "control-props")),
                prop_row(
                    crate::tr!("cui", "prop-control"),
                    select(*kind, kinds, RibbonEdit::Control),
                ),
                prop_row(
                    crate::tr!("cui", "keytip"),
                    field(ctx, Field::ItemKeyTip, keytip),
                ),
            ];
            // How wide the list may be; empty sets no limit.
            let no_limit = crate::tr!("cui", "value-no-limit");
            let number = |value: Option<u16>| value.map(|v| v.to_string()).unwrap_or_default();
            out.push(prop_row(
                crate::tr!("cui", "min-width"),
                hinted_field(ctx, Field::MinWidth, &number(width.min), &no_limit),
            ));
            out.push(prop_row(
                crate::tr!("cui", "max-width"),
                hinted_field(ctx, Field::MaxWidth, &number(width.max), &no_limit),
            ));
            out
        }
        PanelItem::SubPanel(sub) => vec![
            prop_head(crate::tr!("cui", "sub-panel")),
            prop_row(
                crate::tr!("cui", "justify-top"),
                select(
                    sub.top_justify,
                    vec![
                        (true, crate::tr!("cui", "ws-yes")),
                        (false, crate::tr!("cui", "ws-no")),
                    ],
                    RibbonEdit::TopJustify,
                ),
            ),
            prop_note(crate::tr!("cui", "sub-panel-hint"), false),
        ],
        PanelItem::Separator => vec![prop_note(crate::tr!("cui", "separator-hint"), false)],
        PanelItem::Spacer => vec![prop_note(crate::tr!("cui", "spacer-hint"), false)],
        PanelItem::Kept(_) => vec![prop_note(crate::tr!("cui", "kept-hint"), false)],
    }
}

/// The panel `alias` the picked row belongs to.
fn picked_panel<'a>(ctx: &Ctx<'a>) -> Option<&'a RibbonPanelDef> {
    match ctx.state.ribbon_pick.as_ref()? {
        TreeTarget::RibbonPanel(alias) | TreeTarget::PanelPart(alias, _) => {
            ctx.cui.ribbon_panel(alias)
        }
        TreeTarget::RibbonTabPanel(tab, index) => ctx
            .cui
            .ribbon_tab(tab)
            .and_then(|tab| tab.panels.get(*index))
            .and_then(|alias| ctx.cui.ribbon_panel(alias)),
        _ => None,
    }
}

/// The preview of the picked row, as the ribbon draws it: a panel or a
/// part of one shows that panel with its slide-out beside it (and says so,
/// as it may be higher than the others); a tab, or a panel picked on a tab, shows the
/// whole tab, its panels in a row.
pub fn preview<'a>(ctx: &Ctx<'a>) -> Option<(Element<'a, Message>, bool)> {
    let ribbon = ctx.ribbon?;
    let tab = match ctx.state.ribbon_pick.as_ref()? {
        TreeTarget::RibbonTab(alias) | TreeTarget::RibbonTabPanel(alias, _) => {
            ctx.cui.ribbon_tab(alias)
        }
        _ => None,
    };
    if let Some(tab) = tab {
        return Some((tab_preview(ctx, ribbon, tab), false));
    }
    let panel = picked_panel(ctx)?;
    // Its items picked here are picked in the tree, and the other way.
    let picked = match ctx.state.ribbon_pick.as_ref() {
        Some(TreeTarget::PanelPart(_, part)) => Some(part),
        _ => None,
    };
    let alias = panel.alias.clone();
    let on_pick = move |part| super::msg(Msg::Reveal(TreeTarget::PanelPart(alias.clone(), part)));
    let pick = || crate::ui::ribbon::PanelPick {
        picked,
        on_pick: &on_pick,
    };
    let body = ribbon.user_panel_preview(panel, false, true, Some(pick()));
    // The slide-out beside the panel under its own heading; it may be
    // taller than the row, which then grows with it.
    let slide = panel
        .slideout_from
        .is_some()
        .then(|| ribbon.user_slide_preview(panel, Some(pick())))
        .flatten();
    let Some(slide) = slide else {
        return Some((body, false));
    };
    let heading = iced::widget::text(crate::tr!("cui", "preview-slideout"))
        .size(11)
        .color(crate::ui::style::panel_look::MUTED());
    let beside = iced::widget::column![heading, slide].spacing(SLIDE_HEADING_GAP);
    Some((
        iced::widget::row![body, beside]
            .spacing(SLIDE_GAP)
            .align_y(iced::Alignment::Start)
            .into(),
        true,
    ))
}

/// "‹ Back to Home", under the page's title: the tab the panel was opened
/// from, the panel picked there.
pub(super) fn back_link<'a>(ctx: &Ctx<'a>) -> Option<Element<'a, Message>> {
    let back = ctx.state.ribbon_back.as_ref()?;
    let tab = tab_title(ctx.cui.ribbon_tab(&back.tab)?);
    let label = format!("‹ {}", crate::tr!("cui", "back-to-tab", tab = tab));
    // As high as the hint it stands in for, so nothing below moves.
    let words = move |color: iced::Color| {
        iced::widget::text(label.clone())
            .size(crate::ui::style::text::UI_LARGE)
            .line_height(iced::Pixels(crate::ui::style::panel_look::PAGE_HINT_LINE))
            .color(color)
    };
    Some(super::props::quiet_link(words, msg(Msg::BackToTab)))
}

/// The room between a panel and its slide-out in the preview, and under
/// the slide-out's heading.
const SLIDE_GAP: f32 = 16.0;
const SLIDE_HEADING_GAP: f32 = 4.0;

/// Tab `tab` as the ribbon draws it: each of its panels of the working
/// copy, side by side and touching as on the ribbon, one shadow round
/// them all.
fn tab_preview<'a>(
    ctx: &Ctx<'a>,
    ribbon: &'a crate::ui::ribbon::Ribbon,
    tab: &crate::ui::cui::ribbon::RibbonTabDef,
) -> Element<'a, Message> {
    // A panel picked here is picked in the tree, and the other way.
    let picked = match ctx.state.ribbon_pick.as_ref() {
        Some(TreeTarget::RibbonTabPanel(_, index)) => Some(*index),
        _ => None,
    };
    let panels: Vec<Element<'a, Message>> = tab
        .panels
        .iter()
        .enumerate()
        .filter_map(|(index, alias)| Some((index, ctx.cui.ribbon_panel(alias)?)))
        .map(|(index, panel)| {
            // A double click opens the panel itself, as Edit panel… does.
            crate::ui::kit::pick_target_opening(
                ribbon.user_panel_preview(panel, false, false, None),
                super::msg(Msg::Reveal(TreeTarget::RibbonTabPanel(
                    tab.alias.clone(),
                    index,
                ))),
                Some(super::msg(Msg::OpenTabPanel(tab.alias.clone(), index))),
                picked == Some(index),
            )
        })
        .collect();
    iced::widget::container(
        iced::widget::Row::with_children(panels).align_y(iced::Alignment::Start),
    )
    .style(|theme: &iced::Theme| iced::widget::container::Style {
        background: Some(iced::Background::Color(crate::ui::style::chrome::panel(
            theme,
        ))),
        shadow: crate::ui::style::chrome::shadow(theme),
        ..Default::default()
    })
    .into()
}

/// The properties of the picked row on the Ribbon tab.
pub(super) fn props<'a>(ctx: &Ctx<'a>) -> Vec<Prop<'a>> {
    let mut out = Vec::new();
    let Some(picked) = ctx.state.ribbon_pick.as_ref() else {
        out.push(prop_note(crate::tr!("cui", "pick-ribbon"), false));
        return out;
    };
    match picked {
        TreeTarget::RibbonTab(alias) => {
            if let Some(tab) = ctx.cui.ribbon_tab(alias) {
                let edited = ctx.below_user.ribbon_tab(alias).is_some()
                    && ctx.user.ribbon_tab(alias).is_some();
                out.push(prop_head_edited(
                    crate::tr!("cui", "tab-props"),
                    edited.then(|| edit(RibbonEdit::Revert)),
                ));
                out.push(super::props::element_id(&tab.alias));
                out.push(prop_row(
                    crate::tr!("cui", "prop-label"),
                    field(ctx, Field::Title, &tab.title),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "prop-title"),
                    field(ctx, Field::TreeName, tab.tree_title()),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "keytip"),
                    field(ctx, Field::KeyTip, &tab.keytip),
                ));
                out.push(places_prop(ctx, alias, tab_uses(ctx, alias)));
                out.push(prop_note(crate::tr!("cui", "tab-hint"), false));
            }
        }
        TreeTarget::RibbonTabPanel(tab, index) => {
            if let Some(tab) = ctx.cui.ribbon_tab(tab) {
                if let Some(alias) = tab.panels.get(*index) {
                    out.extend(tab_panel_props(ctx, tab, alias));
                }
            }
            out.push(prop_note(crate::tr!("cui", "tab-panel-hint"), false));
        }
        TreeTarget::TabRule(_) | TreeTarget::TabRuleTab(..) => {
            out.push(prop_note(crate::tr!("cui", "states-hint"), false));
        }
        TreeTarget::RibbonPanel(alias) => {
            if let Some(panel) = ctx.cui.ribbon_panel(alias) {
                let edited = ctx.below_user.ribbon_panel(alias).is_some()
                    && ctx.user.ribbon_panel(alias).is_some();
                out.push(prop_head_edited(
                    crate::tr!("cui", "panel-props"),
                    edited.then(|| edit(RibbonEdit::Revert)),
                ));
                out.push(super::props::element_id(&panel.alias));
                out.push(prop_row(
                    crate::tr!("cui", "prop-label"),
                    field(ctx, Field::Title, &panel.title),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "prop-title"),
                    field(ctx, Field::TreeName, panel.tree_title()),
                ));
                out.push(prop_row(
                    crate::tr!("cui", "keytip"),
                    field(ctx, Field::KeyTip, &panel.keytip),
                ));
                out.push(places_prop(ctx, alias, panel_uses(ctx, alias)));
            }
        }
        TreeTarget::PanelPart(alias, part) => {
            let Some(panel) = ctx.cui.ribbon_panel(alias) else {
                return out;
            };
            match part {
                Part::Launcher => {
                    out.push(prop_head(crate::tr!("cui", "launcher")));
                    out.push(prop_row(
                        crate::tr!("cui", "launcher-command"),
                        iced::widget::row![
                            field(
                                ctx,
                                Field::Launcher,
                                panel.launcher.as_deref().unwrap_or(""),
                            ),
                            super::props::more_button(edit(RibbonEdit::AddPick(AddKind::Command))),
                        ]
                        .spacing(4)
                        .align_y(iced::Center)
                        .into(),
                    ));
                    out.push(prop_row(
                        crate::tr!("cui", "keytip"),
                        field(ctx, Field::LauncherKeyTip, &panel.launcher_keytip),
                    ));
                }
                Part::Slideout => out.push(prop_note(crate::tr!("cui", "slideout-hint"), false)),
                Part::Row(path) => {
                    // A row of the slideout has a heading.
                    let heading = match path.as_slice() {
                        [row] if panel.slideout_from.is_some_and(|from| *row >= from) => {
                            panel.rows.get(*row)
                        }
                        _ => None,
                    };
                    if let Some(row) = heading {
                        out.push(prop_head(crate::tr!("cui", "row")));
                        out.push(prop_row(
                            crate::tr!("cui", "prop-title"),
                            field(ctx, Field::Title, &row.title),
                        ));
                        out.push(prop_note(crate::tr!("cui", "row-title-hint"), false));
                    }
                    out.push(prop_note(crate::tr!("cui", "row-hint"), false));
                }
                Part::Item(path, index) => {
                    if let Some(item) = panel.item_at(path, *index) {
                        out.extend(item_props(ctx, item));
                    }
                }
                Part::Entry(path, index, entry) => {
                    let entry = match panel.item_at(path, *index) {
                        Some(PanelItem::Split(split)) => split.entries().get(*entry).cloned(),
                        _ => None,
                    };
                    match entry {
                        Some(SplitEntry::Tool(tool)) => out.extend(tool_props(ctx, &tool)),
                        Some(SplitEntry::Separator) => {
                            out.push(prop_note(crate::tr!("cui", "separator-hint"), false))
                        }
                        None => {}
                    }
                }
            }
        }
        _ => out.push(prop_note(crate::tr!("cui", "pick-ribbon"), false)),
    }
    out
}
