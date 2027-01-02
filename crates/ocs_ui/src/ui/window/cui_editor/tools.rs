//! The Command List (see [`list`]): the commands of each file, grouped by
//! their toolbox, and every registered command. A tool is dragged from
//! here into the tree on the left; a double-click adds it after the
//! picked row. The "Add tool" dialog lists the same toolboxes to pick
//! from ([`pick_rows`]).

use iced::widget::column;
use iced::Element;

use super::pick::Of;
use super::{msg, Ctx, Msg, State, ToolDraft, TreeTarget};
use crate::ui::cui::command::CommandDef;
use crate::ui::cui::edit_command::is_edited;
use crate::ui::cui::merge::without_group;
use crate::ui::cui::CuiFile;
use crate::ui::message::Message;
use crate::ui::ribbon::plugin_tools::{PluginBox, PluginTool};
use crate::ui::style::kit_metrics as km;

/// The files the toolboxes come from: the shipped file and the loaded
/// partial files, without the user's own changes.
pub fn sources(cui: &crate::ui::cui::merge::Cui) -> Vec<&CuiFile> {
    std::iter::once(cui.main()).chain(cui.partials()).collect()
}

/// A dragged tool's picture: its image, else its command's icon, else the
/// placeholder.
pub fn draft_picture(tool: &ToolDraft) -> &'static [u8] {
    crate::ui::cui::Image::from_attr(&tool.small)
        .and_then(|image| image.picture())
        .or_else(|| crate::ui::cui::command_icon(&tool.command))
        .unwrap_or_else(crate::ui::toolbars::button::placeholder_icon)
}

/// The key that folds a file group of the Add tool dialog's list (kept
/// apart from the window's own folds).
fn pick_group_key(group: Option<&str>) -> String {
    format!("\u{1}pick-group\u{0}{}", group.unwrap_or(""))
}

/// The key that unfolds a toolbox of the Add tool dialog's list.
fn pick_box_key(name: &str) -> String {
    format!("\u{1}pick-box\u{0}{}", name.to_lowercase())
}

/// The Add tool dialog's list to pick from: the same files and toolboxes
/// as the Command List, then the commands its search finds. A press picks
/// a tool (`picked` is lit).
pub fn pick_rows<'a>(ctx: &Ctx<'a>, picked: Option<&ToolDraft>) -> Vec<Element<'a, Message>> {
    ctx.new_tree();
    let state = ctx.state;
    let needle = state.dialog_search.trim().to_lowercase();
    let searching = !needle.is_empty();
    // A key or a mouse button runs a command, not a plugin's whole list.
    let lists = !matches!(state.dialog, Some(super::Dialog::Mouse { .. }));
    let fits =
        |tool: &&PluginTool| lists || !crate::ui::command_table::is_loaded_list(&tool.command);
    let mut out: Vec<Element<'a, Message>> = Vec::new();
    let tool_row =
        |draft: ToolDraft, toolbox: &str, depth: u16, out: &mut Vec<Element<'a, Message>>| {
            let lit = picked.is_some_and(|p| *p == draft);
            // Its command, right-aligned in the code font.
            let id = crate::ui::cui::xml::macro_command(&draft.command).unwrap_or_default();
            let row = ctx
                .row(draft.shown_title())
                .depth(depth)
                .caret_room()
                .icon(crate::ui::icons::tool(draft_picture(&draft), km::ROW_ICON))
                .trailing(
                    iced::widget::text(id)
                        .size(11)
                        .font(iced::Font::MONOSPACE)
                        .color(crate::ui::style::panel_look::FAINT()),
                )
                .selected(lit)
                .active(true)
                .on_press(msg(Msg::DialogPick(draft, toolbox.to_string())));
            out.push(row.view());
        };
    let groups = std::iter::once(None).chain(ctx.partials.iter().map(|g| Some(g.as_str())));
    for group in groups {
        let key = pick_group_key(group);
        let open = searching || !state.open_toolboxes.contains(&key);
        let name = match group {
            Some(group) => group.to_string(),
            None => super::tree::group_name(ctx.main),
        };
        out.push(ctx.row(name).fold(open, msg(Msg::FoldToolbox(key))).view());
        if !open {
            continue;
        }
        for (name, tools) in ctx
            .boxes
            .iter()
            .filter(|(n, _)| owner(&ctx.partials, n) == group)
        {
            let mut tools = matching(ctx.cui, tools, &needle).peekable();
            if tools.peek().is_none() {
                continue;
            }
            let key = pick_box_key(name);
            let open = searching || state.open_toolboxes.contains(&key);
            out.push(
                ctx.row(toolbox_title(&ctx.partials, name))
                    .depth(1)
                    .fold(open, msg(Msg::FoldToolbox(key)))
                    .view(),
            );
            if open {
                let title = toolbox_title(&ctx.partials, name);
                for command in tools {
                    tool_row(command_draft(command), &title, 2, &mut out);
                }
            }
        }
    }
    // The loaded plugins and the LISP files, a toolbox for each.
    let groups = [
        (plugins(ctx), PLUGINS_KEY, crate::t!("Plugins").into_owned()),
        (lisp_files(ctx), LISP_KEY, crate::tr!("cui", "tab-lisp")),
    ];
    for (boxes, key, title) in groups {
        let boxes: Vec<&PluginBox> = boxes
            .iter()
            .filter(|p| plugin_matching(p, &needle).any(|tool| fits(&tool)))
            .collect();
        if boxes.is_empty() {
            continue;
        }
        let key = format!("{key}-pick");
        let open = searching || !state.open_toolboxes.contains(&key);
        out.push(ctx.row(title).fold(open, msg(Msg::FoldToolbox(key))).view());
        for plugin in boxes.into_iter().filter(|_| open) {
            let key = format!("{}-pick", plugin_key(&plugin.name));
            let open = searching || state.open_toolboxes.contains(&key);
            out.push(
                ctx.row(plugin.name.clone())
                    .depth(1)
                    .fold(open, msg(Msg::FoldToolbox(key)))
                    .view(),
            );
            if open {
                for tool in plugin_matching(plugin, &needle).filter(fits) {
                    tool_row(plugin_draft(tool), &plugin.name, 2, &mut out);
                }
            }
        }
    }
    out
}

/// A plugin's tool to drag. It has no picture of its own: it shows the one
/// on the plugin's tab.
fn plugin_draft(tool: &PluginTool) -> ToolDraft {
    ToolDraft {
        title: tool.title.clone(),
        command: tool.command.clone(),
        ..ToolDraft::default()
    }
}

/// The tools of plugin `tools` the search's `needle` finds.
fn plugin_matching<'p, 'n>(
    tools: &'p PluginBox,
    needle: &'n str,
) -> impl Iterator<Item = &'p PluginTool> + use<'p, 'n> {
    tools
        .tools
        .iter()
        .filter(move |t| found(needle, &t.title) || found(needle, &t.command))
}

/// The key the Plugins group's fold is kept under in `State::folded`.
const PLUGINS_KEY: &str = "\u{1}plugins";

/// The same for the LISP group.
const LISP_KEY: &str = "\u{1}lisp";

/// The key a plugin's toolbox, or a LISP file's, is kept unfolded under.
fn plugin_key(name: &str) -> String {
    format!("{PLUGINS_KEY}\u{0}{}", name.to_lowercase())
}

/// The image a picked tool shows in the dialog: its own, else the name of
/// its command's built-in icon.
pub fn shown_image(tool: &ToolDraft) -> String {
    if !tool.small.trim().is_empty() {
        return tool.small.clone();
    }
    crate::ui::cui::command_icon(&tool.command)
        .and_then(crate::ui::icons::builtin_icon_name)
        .map(|name| crate::ui::icons::short_icon_name(name).to_string())
        .unwrap_or_default()
}

/// A command of the list as a tool to drag: placed, it refers to that
/// command again (nothing differs).
pub fn command_draft(command: &CommandDef) -> ToolDraft {
    ToolDraft::with_pictures(
        command.name.clone(),
        command.help.clone(),
        command.macro_.clone(),
        command.small.as_ref(),
        command.large.as_ref(),
    )
}

/// Whether `text` holds the search's `needle` (lower case), any case.
fn found(needle: &str, text: &str) -> bool {
    needle.is_empty() || text.to_lowercase().contains(needle)
}

/// The commands at `places` of `cui` that the search's `needle` finds: all
/// of them without one.
fn matching<'c, 'n>(
    cui: &'c CuiFile,
    places: &'c [usize],
    needle: &'n str,
) -> impl Iterator<Item = &'c CommandDef> + use<'c, 'n> {
    places
        .iter()
        .map(|place| &cui.commands[*place])
        .filter(move |c| found(needle, &c.name) || found(needle, &c.macro_))
}

/// The Command List's head: its title, and + (Create new tool) for the
/// picked toolbox, or the picked command's, or the first one.
pub fn head<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    use crate::ui::style::panel_look as pl;
    let new_tool = new_tool_box(ctx).map(|name| msg(Msg::NewToolIn(name, None)));
    super::layout::column_head(
        crate::tr!("cui", "command-list"),
        vec![pl::icon_button(
            pl::art::PLUS,
            crate::tr!("cui", "new-tool-tip"),
            new_tool,
        )],
    )
}

/// The toolbox Create new tool puts a tool in: the one picked, else the
/// picked command's, else the first toolbox.
fn new_tool_box(ctx: &Ctx<'_>) -> Option<String> {
    if let Some(TreeTarget::Toolbox(name)) = &ctx.state.tools_pick {
        return Some(name.clone());
    }
    let picked = ctx
        .state
        .command_pick
        .as_deref()
        .and_then(|id| ctx.cui.command(id))
        .map(|command| command.group.clone())
        .filter(|group| ctx.cui.toolbox(group).is_some());
    picked.or_else(|| ctx.boxes.first().map(|(name, _)| name.clone()))
}

/// The search at the top of the Command List: it filters the list as
/// one types; Enter stays with it.
pub fn search<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    crate::ui::style::panel_look::search_submit(
        &crate::tr!("cui", "search"),
        &ctx.state.search,
        |s| msg(Msg::Search(s)),
        Message::Noop,
    )
}

pub const LIST_ID: &str = "cui-command-list";

const OVERSCAN: usize = 4;

/// The key a toolbox's fold is kept under in `State::open_toolboxes`.
pub fn box_key(name: &str) -> String {
    format!("box:{}", name.to_lowercase())
}

/// The key a file group's fold is kept under in `State::folded` (open
/// unless there).
pub fn group_key(group: Option<&str>) -> String {
    format!("tools:file:{}", group.unwrap_or_default().to_lowercase())
}

/// A row of the tree.
enum Entry<'b> {
    Group(Option<&'b str>, bool),
    Toolbox(&'b str, bool),
    Command(&'b CommandDef),
    ControlsHead(bool),
    Control(crate::ui::cui::ControlKind),
    PluginsHead(bool),
    LispHead(bool),
    Plugin(&'b PluginBox, bool),
    PluginTool(&'b PluginTool),
}

/// The loaded plugins with tools.
fn plugins<'a>(ctx: &Ctx<'a>) -> &'a [PluginBox] {
    ctx.ribbon.map_or(&[], |ribbon| ribbon.plugin_tools())
}

/// The LISP files with commands, as [`plugins`].
fn lisp_files<'a>(ctx: &Ctx<'a>) -> &'a [PluginBox] {
    &ctx.lisp.boxes
}

/// The partial file toolbox `name` (as resolved) belongs to.
pub fn owner<'p>(partials: &'p [String], name: &str) -> Option<&'p str> {
    partials
        .iter()
        .find(|group| without_group(group, name).is_some())
        .map(String::as_str)
}

/// Toolbox `name` as shown: without its file's group, Custom for none.
pub fn toolbox_title(partials: &[String], name: &str) -> String {
    let plain = match owner(partials, name) {
        Some(group) => &name[group.len() + 1..],
        None => name,
    };
    group_title(plain)
}

/// The tree's rows from the top: the files, their toolboxes (those with
/// matches while searching, unfolded) and tools, then the controls, then
/// the loaded plugins, a toolbox for each.
fn entries<'a: 'c, 'c>(ctx: &'c Ctx<'a>) -> Vec<Entry<'c>> {
    let mut out = entries_of(ctx.cui, ctx.boxes, &ctx.partials, ctx.state);
    let state = ctx.state;
    let needle = state.search.trim().to_lowercase();
    let searching = !needle.is_empty();
    for (boxes, lisp) in [(plugins(ctx), false), (lisp_files(ctx), true)] {
        let boxes: Vec<&PluginBox> = boxes
            .iter()
            .filter(|p| plugin_matching(p, &needle).next().is_some())
            .collect();
        if boxes.is_empty() {
            continue;
        }
        let key = if lisp { LISP_KEY } else { PLUGINS_KEY };
        let open = searching || !state.folded.contains(key);
        out.push(if lisp {
            Entry::LispHead(open)
        } else {
            Entry::PluginsHead(open)
        });
        for plugin in boxes.into_iter().filter(|_| open) {
            let open = searching || state.open_toolboxes.contains(&plugin_key(&plugin.name));
            out.push(Entry::Plugin(plugin, open));
            if open {
                out.extend(plugin_matching(plugin, &needle).map(Entry::PluginTool));
            }
        }
    }
    out
}

/// [`entries`] of the resolved file `cui` with its `toolboxes`, and partial
/// files `partials`.
fn entries_of<'c>(
    cui: &'c CuiFile,
    toolboxes: &'c [(String, Vec<usize>)],
    partials: &'c [String],
    state: &State,
) -> Vec<Entry<'c>> {
    let needle = state.search.trim().to_lowercase();
    let searching = !needle.is_empty();
    let mut out = Vec::new();
    let groups = std::iter::once(None).chain(partials.iter().map(|g| Some(g.as_str())));
    for group in groups {
        let open = searching || !state.folded.contains(&group_key(group));
        out.push(Entry::Group(group, open));
        if !open {
            continue;
        }
        for (name, tools) in toolboxes
            .iter()
            .filter(|(n, _)| owner(partials, n) == group)
        {
            if searching && matching(cui, tools, &needle).next().is_none() {
                continue;
            }
            let open = searching || state.open_toolboxes.contains(&box_key(name));
            out.push(Entry::Toolbox(name, open));
            if open {
                out.extend(matching(cui, tools, &needle).map(Entry::Command));
            }
        }
    }
    // The controls, on the pages whose items can be one.
    let kinds = controls(state.node);
    if !kinds.is_empty() {
        let open = searching || state.open_toolboxes.contains(CONTROLS_KEY);
        let kinds: Vec<_> = kinds
            .into_iter()
            .filter(|kind| found(&needle, &super::tree::control_name(*kind)))
            .collect();
        if !(searching && kinds.is_empty()) {
            out.push(Entry::ControlsHead(open));
            if open {
                out.extend(kinds.into_iter().map(Entry::Control));
            }
        }
    }
    out
}

/// Shows command `id` in the Command List, lit: the toolbox it is in
/// (the first, in several) and its file fold open, and a search that
/// hides it cleared. Gives the offset to scroll the list to when the row
/// is out of view; `None` when it is in view or not in any toolbox.
pub fn reveal(
    state: &mut State,
    cui: &crate::ui::cui::merge::Cui,
    partials: &[String],
    id: &str,
) -> Option<f32> {
    state.command_shown = Some(id.to_string());
    let toolboxes = cui.toolboxes();
    let cui = cui.resolved();
    let (name, command) = toolboxes.iter().find_map(|(name, tools)| {
        matching(cui, tools, "")
            .find(|c| c.id.eq_ignore_ascii_case(id))
            .map(|c| (name, c))
    })?;
    let needle = state.search.trim().to_lowercase();
    if !(found(&needle, &command.name) || found(&needle, &command.macro_)) {
        state.search.clear();
    }
    state.folded.remove(&group_key(owner(partials, name)));
    state.open_toolboxes.insert(box_key(name));
    let row = entries_of(cui, toolboxes, partials, state)
        .iter()
        .position(|e| matches!(e, Entry::Command(c) if std::ptr::eq(*c, command)))?;
    offset_for(state, row)
}

/// The offset to scroll the list to for toolbox `name`, when its row is
/// out of view.
pub fn offset_of_toolbox(
    state: &State,
    cui: &crate::ui::cui::merge::Cui,
    partials: &[String],
    name: &str,
) -> Option<f32> {
    let row = entries_of(cui.resolved(), cui.toolboxes(), partials, state)
        .iter()
        .position(|e| matches!(e, Entry::Toolbox(n, _) if n.eq_ignore_ascii_case(name)))?;
    offset_for(state, row)
}

/// The offset that shows row `row` of the list in its middle; `None` when
/// it is in view.
pub(super) fn offset_for(state: &State, row: usize) -> Option<f32> {
    let top = row as f32 * km::TREE_ROW_H;
    let (offset, view_h) = state.list_view;
    let view_h = if view_h > 0.0 {
        view_h
    } else {
        km::LIST_FIRST_VIEW_H
    };
    let shown = top >= offset && top + km::TREE_ROW_H <= offset + view_h;
    (!shown).then(|| (top - (view_h - km::TREE_ROW_H) / 2.0).max(0.0))
}

/// The key the Controls node's fold is kept under.
const CONTROLS_KEY: &str = "\u{1}controls";

/// The controls page `node` can take: the Quick Access Toolbar its own,
/// a toolbar or ribbon panel the others.
pub(super) fn controls(node: super::Node) -> Vec<crate::ui::cui::ControlKind> {
    use super::Node;
    use crate::ui::cui::ControlKind;
    let all = ControlKind::ALL.into_iter();
    match node {
        Node::Qat => all
            .filter(|kind| crate::ui::cui::qat::shows(*kind))
            .collect(),
        // The text and block editor controls work on their own tab only.
        Node::Toolbars => all
            .filter(|kind| !kind.ribbon_only() && !kind.qat_only())
            .collect(),
        Node::RibbonPanels | Node::RibbonTabs => all.filter(|kind| kind.on_ribbon()).collect(),
        _ => Vec::new(),
    }
}

pub fn group_title(group: &str) -> String {
    if group.trim().is_empty() {
        crate::ui::cui::xml::CUSTOM_GROUP.to_string()
    } else {
        group.trim().to_string()
    }
}

/// What a press on the Command List's row `entry` sends, as the row sends
/// it: the toolboxes and commands pick, the rest has nothing to pick.
fn entry_press(entry: &Entry) -> Option<Message> {
    match entry {
        Entry::Group(group, _) => Some(msg(Msg::PickTools(TreeTarget::FileGroup(
            group.map(str::to_string),
        )))),
        Entry::Toolbox(name, _) => Some(msg(Msg::PickTools(TreeTarget::Toolbox(name.to_string())))),
        Entry::Command(command) => Some(msg(Msg::PickCommand(Some(command.id.clone())))),
        Entry::ControlsHead(_)
        | Entry::Control(_)
        | Entry::PluginsHead(_)
        | Entry::LispHead(_)
        | Entry::Plugin(..)
        | Entry::PluginTool(_) => None,
    }
}

/// A plugin's tool in the Command List. Held, it may be dragged into the
/// tree; a file has no such command, so it has no properties here.
fn plugin_row<'a>(ctx: &Ctx<'a>, tool: &PluginTool, depth: u16) -> Element<'a, Message> {
    let draft = plugin_draft(tool);
    ctx.row(tool.title.clone())
        .depth(depth)
        .caret_room()
        .icon(crate::ui::icons::tool(draft_picture(&draft), km::ROW_ICON))
        .active(ctx.active)
        .on_press(msg(Msg::DragTool(draft.clone())))
        .on_double_click(msg(Msg::AddTool(draft.clone())))
        .menu(ctx.row_menu(TreeTarget::PluginTool(Box::new(draft))))
        .no_step()
        .view()
}

/// The Command List's rows: only the rows in view are built.
pub fn list<'a>(ctx: &Ctx<'a>) -> Element<'a, Message> {
    ctx.new_keyed_tree(super::KeyList::Commands);
    let state = ctx.state;
    let entries = entries(ctx);
    let (offset, view_h) = state.list_view;
    let view_h = if view_h > 0.0 {
        view_h
    } else {
        km::LIST_FIRST_VIEW_H
    };
    let first = ((offset.max(0.0) / km::TREE_ROW_H) as usize).saturating_sub(OVERSCAN);
    let shown = (view_h / km::TREE_ROW_H).ceil() as usize + 2 * OVERSCAN;
    let first = first.min(entries.len());
    let last = (first + shown).min(entries.len());
    let edited_mark = crate::tr!("cui", "edited");
    let picked = |target: TreeTarget| state.tools_pick.as_ref() == Some(&target);
    let mut out: Vec<Element<'a, Message>> = Vec::with_capacity(last - first + 2);
    out.push(
        iced::widget::Space::new()
            .height(first as f32 * km::TREE_ROW_H)
            .into(),
    );
    let depth = |entry: &Entry| match entry {
        Entry::Group(..) | Entry::ControlsHead(_) | Entry::PluginsHead(_) | Entry::LispHead(_) => 0,
        Entry::Toolbox(..) | Entry::Control(_) | Entry::Plugin(..) => 1,
        Entry::Command(_) | Entry::PluginTool(_) => 2,
    };
    let lit = |entry: &Entry| match entry {
        Entry::Group(group, _) => picked(TreeTarget::FileGroup(group.map(str::to_string))),
        Entry::Toolbox(name, _) => {
            matches!(&state.tools_pick, Some(TreeTarget::Toolbox(picked)) if picked == name)
        }
        Entry::ControlsHead(_)
        | Entry::Control(_)
        | Entry::PluginsHead(_)
        | Entry::LispHead(_)
        | Entry::Plugin(..)
        | Entry::PluginTool(_) => false,
        Entry::Command(command) => match &state.command_pick {
            Some(picked) => *picked == command.id,
            None => state.command_shown.as_deref() == Some(command.id.as_str()),
        },
    };
    // The rows off screen count for the lines of those on it.
    // Only while the list has the arrow keys is what they press worked out.
    let keyed = state.list_keys == Some(super::KeyList::Commands);
    let skip = |entry: &Entry| {
        let press = || keyed.then(|| entry_press(entry)).flatten();
        ctx.guides.borrow().skip(depth(entry), lit(entry), press)
    };
    entries[..first].iter().for_each(skip);
    for entry in &entries[first..last] {
        out.push(match entry {
            Entry::Group(group, open) => {
                let name = match group {
                    Some(group) => ctx.partial_name(group),
                    None => super::tree::group_name(ctx.main),
                };
                let target = TreeTarget::FileGroup(group.map(str::to_string));
                ctx.row(name)
                    .depth(depth(entry))
                    .fold(*open, msg(Msg::FoldTree(group_key(*group))))
                    .selected(lit(entry))
                    .active(ctx.active)
                    .on_press(msg(Msg::PickTools(target.clone())))
                    .menu(ctx.row_menu(target))
                    .view()
            }
            Entry::Toolbox(name, open) => {
                let target = TreeTarget::Toolbox(name.to_string());
                let row = ctx
                    .row(toolbox_title(&ctx.partials, name))
                    .depth(depth(entry))
                    .fold(*open, msg(Msg::FoldToolbox(box_key(name))))
                    .selected(lit(entry))
                    .active(ctx.active)
                    .on_press(msg(Msg::PickTools(target.clone())))
                    .menu(ctx.row_menu(target.clone()))
                    .view();
                // A tool let go here goes to its end.
                super::tree::drop_target(ctx, row, target)
            }
            Entry::ControlsHead(open) => ctx
                .row(crate::tr!("cui", "controls"))
                .depth(depth(entry))
                .fold(*open, msg(Msg::FoldToolbox(CONTROLS_KEY.to_string())))
                .view(),
            Entry::Control(kind) => ctx
                .row(super::tree::control_name(*kind))
                .depth(depth(entry))
                .caret_room()
                .icon(super::tree::control_icon())
                .active(ctx.active)
                .on_press(msg(Msg::DragControl(*kind)))
                .on_double_click(msg(Msg::AddItem(Of::Controls, kind.key().to_string())))
                .menu(ctx.row_menu(TreeTarget::Listed(Of::Controls, kind.key().to_string())))
                .no_step()
                .view(),
            Entry::PluginsHead(open) => ctx
                .row(crate::t!("Plugins"))
                .depth(depth(entry))
                .fold(*open, msg(Msg::FoldTree(PLUGINS_KEY.to_string())))
                .view(),
            Entry::LispHead(open) => ctx
                .row(crate::tr!("cui", "tab-lisp"))
                .depth(depth(entry))
                .fold(*open, msg(Msg::FoldTree(LISP_KEY.to_string())))
                .view(),
            Entry::Plugin(plugin, open) => ctx
                .row(plugin.name.clone())
                .depth(depth(entry))
                .fold(*open, msg(Msg::FoldToolbox(plugin_key(&plugin.name))))
                .view(),
            Entry::PluginTool(tool) => plugin_row(ctx, tool, depth(entry)),
            Entry::Command(command) => {
                let mut title = command.shown_name();
                if is_edited(ctx.user, ctx.base, &command.id) {
                    title = format!("{title}  ({edited_mark})");
                }
                let draft = command_draft(command);
                let target = TreeTarget::Tool(command.id.clone());
                let row = ctx
                    .row(title)
                    .depth(depth(entry))
                    .caret_room()
                    .icon(crate::ui::icons::tool(draft_picture(&draft), km::ROW_ICON))
                    .selected(lit(entry))
                    .active(ctx.active)
                    .on_press(msg(Msg::PickCommand(Some(command.id.clone()))))
                    .on_double_click(msg(Msg::AddTool(draft)))
                    .menu(ctx.row_menu(target.clone()))
                    .view();
                // A tool let go here takes its place.
                super::tree::drop_target(ctx, row, target)
            }
        });
    }
    entries[last..].iter().for_each(skip);
    out.push(
        iced::widget::Space::new()
            .height((entries.len() - last) as f32 * km::TREE_ROW_H)
            .into(),
    );
    column(out).into()
}
