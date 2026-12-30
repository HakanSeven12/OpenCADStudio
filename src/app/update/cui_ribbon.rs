//! The Customize window's Ribbon tab: the user's own tabs and panels,
//! edited on the window's working copy like the rest of the window.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit_ribbon as er;
use crate::ui::cui::ribbon::{
    row_at_mut, ButtonStyle, PanelItem, PanelRow, Part, SplitDef, SplitEntry,
};
use crate::ui::cui::{ControlKind, CuiFile, Image, Tool};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::ribbon::{panel_key, tab_key, AddKind, RibbonClip, RibbonEdit};
use crate::ui::window::cui_editor::{Dialog, Msg, Node, ToolDraft, TreeTarget};

/// Whether `target` is a row of the Ribbon tab.
pub(super) fn is_ribbon_target(target: &TreeTarget) -> bool {
    matches!(
        target,
        TreeTarget::RibbonTab(_)
            | TreeTarget::RibbonTabPanel(..)
            | TreeTarget::RibbonPanel(_)
            | TreeTarget::TabRule(_)
            | TreeTarget::TabRuleTab(..)
            | TreeTarget::PanelPart(..)
    )
}

/// The panel and part the picked row is in.
fn picked_part(target: Option<&TreeTarget>) -> Option<(String, Option<Part>)> {
    match target? {
        TreeTarget::RibbonPanel(alias) => Some((alias.clone(), None)),
        TreeTarget::PanelPart(alias, part) => Some((alias.clone(), Some(part.clone()))),
        _ => None,
    }
}

impl OpenCADStudio {
    pub(super) fn ribbon_pick(&self) -> Option<TreeTarget> {
        self.cui_editor.as_ref()?.ribbon_pick.clone()
    }

    /// On the Ribbon page with nothing picked yet, pick the first tab of the
    /// tree, so that the preview and the middle column are not empty.
    pub(in crate::app) fn pick_first_ribbon_tab(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        if state.node != Node::RibbonTabs || state.ribbon_pick.is_some() {
            return;
        }
        // While an edit runs, the draft stands in for the files in use.
        let cui = state.draft.as_ref().map_or(&self.cui, |draft| &draft.cui);
        let first = cui.resolved().ribbon_tabs.first();
        state.ribbon_pick = first.map(|tab| TreeTarget::RibbonTab(tab.alias.clone()));
    }

    /// Pick `target`, folding its panel or tab open, and show its node.
    fn set_ribbon_pick(&mut self, target: Option<TreeTarget>) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        match &target {
            Some(TreeTarget::RibbonTab(alias) | TreeTarget::RibbonTabPanel(alias, _)) => {
                state.node = Node::RibbonTabs;
                state.open_ribbon.insert(tab_key(alias));
            }
            Some(TreeTarget::TabRule(_) | TreeTarget::TabRuleTab(..)) => {
                state.node = Node::RibbonTabs;
                state
                    .open_ribbon
                    .insert(crate::ui::window::cui_editor::ribbon::STATES_KEY.to_string());
            }
            Some(TreeTarget::RibbonPanel(alias) | TreeTarget::PanelPart(alias, _)) => {
                state.node = Node::RibbonPanels;
                state.open_ribbon.insert(panel_key(alias));
            }
            _ => {}
        }
        // Its Tabs or Panels node unfolds too, in its file's group.
        let shown = match &target {
            Some(TreeTarget::RibbonTab(alias) | TreeTarget::RibbonTabPanel(alias, _)) => {
                Some((Node::RibbonTabs, alias))
            }
            Some(TreeTarget::RibbonPanel(alias) | TreeTarget::PanelPart(alias, _)) => {
                Some((Node::RibbonPanels, alias))
            }
            _ => None,
        };
        if let Some((node, alias)) = shown {
            let group = state
                .draft
                .as_ref()
                .and_then(|draft| {
                    draft.cui.partials().iter().find(|file| {
                        if node == Node::RibbonTabs {
                            file.ribbon_tab(alias).is_some()
                        } else {
                            file.ribbon_panel(alias).is_some()
                        }
                    })
                })
                .map_or("", |file| file.group.as_str());
            state
                .folded
                .remove(&crate::ui::window::cui_editor::tree::fold_key(&format!(
                    "node:{group}:{}",
                    node.key()
                )));
        }
        state.ribbon_pick = target;
        state.list = None;
    }

    /// The files other than the user's: their panels and tabs stay.
    fn other_cui_files(&self) -> Vec<CuiFile> {
        let mut out = vec![self.cui.main().clone()];
        // As they are in effect: a partial's aliases carry its group.
        out.extend(
            self.cui
                .partials()
                .iter()
                .map(crate::ui::cui::merge::prefixed),
        );
        out
    }

    /// A tool for `draft` in panel `alias`.
    fn panel_tool(&self, alias: &str, draft: &ToolDraft) -> Tool {
        Tool {
            id: er::fresh_tool_id(self.cui.resolved(), alias, &draft.command),
            ..draft.tool()
        }
    }

    /// A control let go over a ribbon panel or one of its parts: after
    /// that part, or at the panel's end.
    pub(super) fn ribbon_drop_control(&mut self, kind: ControlKind, target: TreeTarget) {
        let Some((alias, part)) = picked_part(Some(&target)) else {
            return;
        };
        if matches!(part, Some(Part::Entry(..))) {
            return;
        }
        self.insert_panel_item(alias, part.as_ref(), PanelItem::control(kind));
    }

    /// Put `draft` into the picked panel or onto `target`: after an item,
    /// at the end of a row, into a flyout's list.
    pub(super) fn ribbon_drop_tool(
        &mut self,
        draft: ToolDraft,
        target: TreeTarget,
    ) -> Task<Message> {
        let Some((alias, part)) = picked_part(Some(&target)) else {
            return Task::none();
        };
        if draft.command.trim().is_empty() {
            return Task::none();
        }
        let tool = self.panel_tool(&alias, &draft);
        // Onto an entry of a split button's list: after it.
        if let Some(Part::Entry(path, index, entry)) = &part {
            let (path, index, entry) = (path.clone(), *index, *entry);
            self.insert_split_entry(alias, &path, index, Some(entry), SplitEntry::Tool(tool));
            return Task::none();
        }
        // Onto a split button: at the end of its list.
        if let Some(Part::Item(path, index)) = &part {
            let flyout = self
                .cui
                .resolved()
                .ribbon_panel(&alias)
                .and_then(|p| p.item_at(path, *index))
                .is_some_and(|item| matches!(item, PanelItem::Split(_)));
            if flyout {
                let (path, index) = (path.clone(), *index);
                self.insert_split_entry(alias, &path, index, None, SplitEntry::Tool(tool));
                return Task::none();
            }
        }
        let style = match &part {
            Some(Part::Item(path, _) | Part::Row(path)) if path.len() > 1 => {
                ButtonStyle::SmallWithText
            }
            _ => ButtonStyle::LargeVertical,
        };
        let item = PanelItem::Button { tool, style };
        self.insert_panel_item(alias, part.as_ref(), item);
        Task::none()
    }

    /// A tree row on the Ribbon tab dragged onto another: an item takes the
    /// place of another, a panel goes onto a tab, a tab's panel moves.
    pub(super) fn ribbon_move_row(&mut self, from: TreeTarget, to: TreeTarget) {
        match (from, to) {
            (
                TreeTarget::RibbonTab(tab),
                TreeTarget::TabRule(key) | TreeTarget::TabRuleTab(key, _),
            ) => {
                let rule = crate::ui::cui::ribbon::ContextRule::from_key(&key);
                if let Some(index) =
                    self.edit_cui(|user, resolved| er::add_tab_to_rule(user, resolved, &rule, &tab))
                {
                    self.set_ribbon_pick(Some(TreeTarget::TabRuleTab(key, index)));
                }
            }
            (
                TreeTarget::PanelPart(from_alias, Part::Entry(from_path, from_index, from)),
                TreeTarget::PanelPart(to_alias, Part::Entry(to_path, to_index, to)),
            ) if from_alias == to_alias && from_path == to_path && from_index == to_index => {
                if let Some(at) = self.edit_cui(|user, resolved| {
                    er::move_entry_to(
                        user,
                        resolved,
                        &from_alias,
                        &from_path,
                        from_index,
                        from,
                        to,
                    )
                }) {
                    self.set_ribbon_pick(Some(TreeTarget::PanelPart(to_alias, at)));
                }
            }
            (TreeTarget::PanelPart(_, Part::Entry(..)), _) => {}
            (TreeTarget::PanelPart(from_alias, Part::Row(from)), to) => {
                let (to_alias, to_part) = match to {
                    TreeTarget::PanelPart(alias, part @ (Part::Row(_) | Part::Slideout)) => {
                        (alias, part)
                    }
                    // On an item: before its row.
                    TreeTarget::PanelPart(alias, Part::Item(path, _)) => (alias, Part::Row(path)),
                    TreeTarget::PanelPart(alias, _) | TreeTarget::RibbonPanel(alias) => {
                        (alias, Part::Launcher)
                    }
                    _ => return,
                };
                if let Some(at) = self.edit_cui(|user, resolved| {
                    er::move_row(user, resolved, &from_alias, &from, &to_alias, &to_part)
                }) {
                    self.set_ribbon_pick(Some(TreeTarget::PanelPart(to_alias, at)));
                }
            }
            (
                TreeTarget::PanelPart(from_alias, from_part),
                TreeTarget::PanelPart(to_alias, to_part),
            ) if from_alias == to_alias => {
                if let Some(at) = self.edit_cui(|user, resolved| {
                    er::move_item_to(user, resolved, &from_alias, &from_part, &to_part)
                }) {
                    self.set_ribbon_pick(Some(TreeTarget::PanelPart(to_alias, at)));
                }
            }
            (TreeTarget::PanelPart(from_alias, Part::Item(path, index)), to) => {
                // To another panel: a copy goes there, and leaves here.
                let Some((to_alias, to_part)) = picked_part(Some(&to)) else {
                    return;
                };
                let Some(item) = self
                    .cui
                    .resolved()
                    .ribbon_panel(&from_alias)
                    .and_then(|p| p.item_at(&path, index))
                    .cloned()
                else {
                    return;
                };
                let placed = self.edit_cui(|user, resolved| {
                    let at = er::insert_item(user, resolved, &to_alias, to_part.as_ref(), item)?;
                    er::delete_part(user, resolved, &from_alias, &Part::Item(path, index))?;
                    Ok(at)
                });
                if let Some(at) = placed {
                    self.set_ribbon_pick(Some(TreeTarget::PanelPart(to_alias, at)));
                }
            }
            (
                TreeTarget::RibbonPanel(panel),
                TreeTarget::RibbonTab(tab) | TreeTarget::RibbonTabPanel(tab, _),
            ) => {
                if let Some(index) = self.edit_cui(|user, resolved| {
                    er::tab_add_panel(user, resolved, &tab, &panel, None)
                }) {
                    self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(tab, index)));
                }
            }
            (
                TreeTarget::RibbonTabPanel(from_tab, from),
                TreeTarget::RibbonTabPanel(to_tab, to),
            ) => {
                if from_tab == to_tab {
                    if let Some(at) = self.edit_cui(|user, resolved| {
                        er::tab_move_panel(user, resolved, &from_tab, from, to)
                    }) {
                        self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(to_tab, at)));
                    }
                    return;
                }
                let Some(panel) = self
                    .cui
                    .resolved()
                    .ribbon_tab(&from_tab)
                    .and_then(|t| t.panels.get(from))
                    .cloned()
                else {
                    return;
                };
                if let Some(at) = self.edit_cui(|user, resolved| {
                    let at = er::tab_add_panel(user, resolved, &to_tab, &panel, Some(to))?;
                    er::tab_remove_panel(user, resolved, &from_tab, from)?;
                    Ok(at)
                }) {
                    self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(to_tab, at)));
                }
            }
            _ => {}
        }
    }

    /// A message for the Ribbon tab's nodes: `Err` gives back one that is
    /// not theirs.
    pub(super) fn update_cui_ribbon(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        match msg {
            Msg::Ribbon(edit) => Ok(self.ribbon_edit(edit)),
            Msg::Node(node) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ribbon_pick = None;
                }
                Err(Msg::Node(node))
            }
            Msg::AppendTool => {
                let command = self
                    .cui_editor
                    .as_ref()
                    .map(|s| s.command_draft.clone())
                    .unwrap_or_default();
                let Some(target) = self.ribbon_pick() else {
                    return Ok(Task::none());
                };
                let draft = ToolDraft {
                    command,
                    ..ToolDraft::default()
                };
                Ok(self.ribbon_drop_tool(draft, target))
            }
            // A tool added by a double-click is dressed through these.
            Msg::ToolTitle(text) => Ok(self.ribbon_edit(RibbonEdit::ToolTitle(text))),
            Msg::Help(text) => Ok(self.ribbon_edit(RibbonEdit::Help(text))),
            Msg::Image(text) => Ok(self.ribbon_edit(RibbonEdit::Image(text))),
            Msg::SmallImage(text) => Ok(self.ribbon_edit(RibbonEdit::SmallImage(text))),
            Msg::LargeImage(text) => Ok(self.ribbon_edit(RibbonEdit::LargeImage(text))),
            Msg::Delete => Ok(self.ribbon_edit(RibbonEdit::Delete)),
            Msg::Move(up) => Ok(self.ribbon_edit(RibbonEdit::Move(up))),
            msg => Err(msg),
        }
    }

    /// Put `item` into panel `alias` by `part` (see `insert_item`): picked.
    fn insert_panel_item(&mut self, alias: String, part: Option<&Part>, item: PanelItem) {
        let new =
            self.edit_cui(|user, resolved| er::insert_item(user, resolved, &alias, part, item));
        if let Some(new) = new {
            self.set_ribbon_pick(Some(TreeTarget::PanelPart(alias, new)));
        }
    }

    /// Put `entry` into the list of the split button that is item `index`
    /// of row `path`, after entry `after` (else at its end): picked.
    fn insert_split_entry(
        &mut self,
        alias: String,
        path: &[usize],
        index: usize,
        after: Option<usize>,
        entry: SplitEntry,
    ) {
        let new = self.edit_cui(|user, resolved| {
            er::insert_entry(user, resolved, &alias, path, index, after, entry)
        });
        if let Some(new) = new {
            self.set_ribbon_pick(Some(TreeTarget::PanelPart(alias, new)));
        }
    }

    /// Change the picked item of a panel.
    fn edit_picked_panel_item(&mut self, change: impl FnOnce(&mut PanelItem)) {
        let Some(TreeTarget::PanelPart(alias, Part::Item(path, index))) = self.ribbon_pick() else {
            return;
        };
        self.edit_cui(|user, resolved| er::set_item(user, resolved, &alias, &path, index, change));
    }

    /// Change the picked button's or flyout's tool (a flyout: its title).
    pub(super) fn edit_picked_tool(
        &mut self,
        change: impl FnOnce(&mut Tool),
        flyout_title: Option<String>,
    ) {
        // A tool of a split button's list.
        if let Some(TreeTarget::PanelPart(alias, Part::Entry(path, index, entry))) =
            self.ribbon_pick()
        {
            self.edit_cui(|user, resolved| {
                er::set_entry_tool(user, resolved, &alias, &path, index, entry, change)
            });
            return;
        }
        self.edit_picked_panel_item(|item| match item {
            PanelItem::Button { tool, .. } => change(tool),
            PanelItem::Split(flyout) => {
                if let Some(title) = flyout_title {
                    flyout.title = title;
                }
            }
            _ => {}
        });
    }

    /// A property typed and not yet entered takes effect.
    pub(super) fn commit_ribbon_draft(&mut self) {
        let draft = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.ribbon_draft.take());
        if let Some((field, text)) = draft {
            let _ = self.ribbon_edit(field.edit(text));
        }
    }

    /// A tool picked in the tool dialog opened by "Add … button…": after
    /// the picked part, as a button, a split button holding it, or a
    /// toggle button.
    pub(super) fn ribbon_add_tool(&mut self, draft: ToolDraft, kind: AddKind) -> Task<Message> {
        let Some(target) = self.ribbon_pick() else {
            return Task::none();
        };
        if kind == AddKind::Command {
            return self.ribbon_drop_tool(draft, target);
        }
        let Some((alias, part)) = picked_part(Some(&target)) else {
            return Task::none();
        };
        if draft.command.trim().is_empty() {
            return Task::none();
        }
        let mut tool = self.panel_tool(&alias, &draft);
        let item = if kind == AddKind::Toggle {
            tool.toggle = Some(String::new());
            PanelItem::Button {
                tool,
                style: ButtonStyle::SmallWithText,
            }
        } else {
            PanelItem::Split(SplitDef {
                id: er::fresh_tool_id(self.cui.resolved(), &alias, "split"),
                style: ButtonStyle::LargeVertical,
                tools: vec![tool],
                ..SplitDef::default()
            })
        };
        self.insert_panel_item(alias, part.as_ref(), item);
        Task::none()
    }

    /// "Add panel…" OK: panel `alias` on tab `tab` at `at`.
    pub(super) fn ribbon_pick_panel_ok(&mut self, tab: String, at: Option<usize>, alias: &str) {
        if let Some(index) =
            self.edit_cui(|user, resolved| er::tab_add_panel(user, resolved, &tab, alias, at))
        {
            self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(tab, index)));
        }
    }

    fn close_ribbon_menu(&mut self) {
        if let Some(state) = self.cui_editor.as_mut() {
            state.tree_menu = None;
            state.list = None;
        }
    }

    /// A new panel, tab, row, sub-panel, split button, control or
    /// separator, after the pick.
    fn ribbon_add_edit(&mut self, edit: RibbonEdit, picked: Option<TreeTarget>) {
        match edit {
            RibbonEdit::NewPanel => {
                self.close_ribbon_menu();
                let n = self.cui.resolved().ribbon_panels.len() + 1;
                let title = crate::tr!("cui", "new-panel-title", n = n);
                if let Some(alias) =
                    self.edit_cui(|user, resolved| Ok(er::new_panel(user, resolved, &title)))
                {
                    self.set_ribbon_pick(Some(TreeTarget::RibbonPanel(alias)));
                }
            }
            RibbonEdit::NewIn(group, tab) => {
                self.close_ribbon_menu();
                let resolved = self.cui.resolved();
                let title = if tab {
                    crate::tr!("cui", "new-tab-title", n = resolved.ribbon_tabs.len() + 1)
                } else {
                    crate::tr!(
                        "cui",
                        "new-panel-title",
                        n = resolved.ribbon_panels.len() + 1
                    )
                };
                let made = self.edit_toolboxes(|files, resolved| {
                    let file = files.partial(&group)?;
                    Ok(if tab {
                        er::new_tab(file, resolved, &title)
                    } else {
                        er::new_panel(file, resolved, &title)
                    })
                });
                if let Some(alias) = made {
                    let alias = crate::ui::cui::merge::group_alias(&group, &alias);
                    self.set_ribbon_pick(Some(if tab {
                        TreeTarget::RibbonTab(alias)
                    } else {
                        TreeTarget::RibbonPanel(alias)
                    }));
                }
            }
            RibbonEdit::NewTab => {
                self.close_ribbon_menu();
                let n = self.cui.resolved().ribbon_tabs.len() + 1;
                let title = crate::tr!("cui", "new-tab-title", n = n);
                let workspace = self.workspace_name();
                if let Some(alias) =
                    self.edit_cui(|user, resolved| Ok(er::new_tab(user, resolved, &title)))
                {
                    // The workspace in use shows it, when it lists its tabs.
                    let lists = self
                        .cui
                        .resolved()
                        .workspace(&workspace)
                        .is_some_and(|w| w.ribbon_tabs.is_some());
                    if lists {
                        let tab = alias.clone();
                        self.edit_cui(|user, resolved| {
                            crate::ui::cui::edit::edit_workspace(user, resolved, &workspace, |w| {
                                w.ribbon_tabs
                                    .get_or_insert_with(Vec::new)
                                    .push(crate::ui::cui::WsRef::new(tab));
                            })
                        });
                    }
                    self.set_ribbon_pick(Some(TreeTarget::RibbonTab(alias)));
                }
            }
            RibbonEdit::NewRow => {
                self.close_ribbon_menu();
                if let Some((alias, part)) = picked_part(picked.as_ref()) {
                    if let Some(new) = self.edit_cui(|user, resolved| {
                        er::new_row(user, resolved, &alias, part.as_ref())
                    }) {
                        self.set_ribbon_pick(Some(TreeTarget::PanelPart(alias, new)));
                    }
                }
            }
            // A separator in a split button's list goes after the entry.
            RibbonEdit::AddSeparator
                if matches!(picked, Some(TreeTarget::PanelPart(_, Part::Entry(..)))) =>
            {
                self.close_ribbon_menu();
                if let Some(TreeTarget::PanelPart(alias, Part::Entry(path, index, entry))) = picked
                {
                    self.insert_split_entry(
                        alias,
                        &path,
                        index,
                        Some(entry),
                        SplitEntry::Separator,
                    );
                }
            }
            RibbonEdit::NewSubPanel | RibbonEdit::AddControl | RibbonEdit::AddSeparator => {
                self.close_ribbon_menu();
                let Some((alias, part)) = picked_part(picked.as_ref()) else {
                    return;
                };
                let item = match edit {
                    RibbonEdit::NewSubPanel => PanelItem::sub(vec![PanelRow::default()]),
                    RibbonEdit::AddSeparator => PanelItem::Separator,
                    _ => PanelItem::control(ControlKind::Layer),
                };
                self.insert_panel_item(alias, part.as_ref(), item);
            }
            _ => {}
        }
    }

    /// Delete, duplicate, copy, paste or move the picked tab, panel or
    /// panel part.
    fn ribbon_part_edit(&mut self, edit: RibbonEdit, picked: Option<TreeTarget>) {
        match edit {
            RibbonEdit::Revert => {
                self.close_ribbon_menu();
                use crate::ui::cui::changes::Part as Changed;
                let part = match picked.clone() {
                    Some(TreeTarget::RibbonPanel(alias)) => Changed::RibbonPanel(alias),
                    Some(TreeTarget::RibbonTab(alias)) => Changed::RibbonTab(alias),
                    Some(TreeTarget::TabRule(key)) => Changed::TabRule(key),
                    _ => return,
                };
                let below = self.cui.below_user().clone();
                self.edit_cui(|user, _| {
                    crate::ui::cui::changes::revert(user, &below, &part);
                    Ok(())
                });
            }
            RibbonEdit::Delete => {
                self.close_ribbon_menu();
                self.ribbon_delete(picked);
            }
            RibbonEdit::Duplicate => {
                self.close_ribbon_menu();
                let panel = match picked {
                    Some(TreeTarget::RibbonPanel(alias)) => {
                        self.cui.resolved().ribbon_panel(&alias).cloned()
                    }
                    _ => None,
                };
                if let Some(panel) = panel {
                    if let Some(alias) = self
                        .edit_cui(|user, resolved| Ok(er::add_panel_copy(user, resolved, &panel)))
                    {
                        self.set_ribbon_pick(Some(TreeTarget::RibbonPanel(alias)));
                    }
                }
            }
            RibbonEdit::Copy => {
                self.close_ribbon_menu();
                let clip = match picked {
                    Some(TreeTarget::RibbonPanel(alias)) => self
                        .cui
                        .resolved()
                        .ribbon_panel(&alias)
                        .cloned()
                        .map(RibbonClip::Panel),
                    Some(TreeTarget::PanelPart(alias, Part::Item(path, index))) => self
                        .cui
                        .resolved()
                        .ribbon_panel(&alias)
                        .and_then(|p| p.item_at(&path, index))
                        .cloned()
                        .map(RibbonClip::Item),
                    _ => None,
                };
                if let (Some(clip), Some(state)) = (clip, self.cui_editor.as_mut()) {
                    state.ribbon_clip = Some(clip);
                }
            }
            RibbonEdit::Paste => {
                self.close_ribbon_menu();
                self.ribbon_paste(picked);
            }
            RibbonEdit::Move(up) => {
                self.close_ribbon_menu();
                match picked {
                    Some(TreeTarget::RibbonTabPanel(tab, index)) => {
                        let to = if up {
                            index.checked_sub(1)
                        } else {
                            Some(index + 1)
                        };
                        if let Some(to) = to {
                            if let Some(at) = self.edit_cui(|user, resolved| {
                                er::tab_move_panel(user, resolved, &tab, index, to)
                            }) {
                                self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(tab, at)));
                            }
                        }
                    }
                    Some(TreeTarget::PanelPart(alias, part)) => {
                        if let Some(at) = self.edit_cui(|user, resolved| {
                            er::move_part(user, resolved, &alias, &part, up)
                        }) {
                            self.set_ribbon_pick(Some(TreeTarget::PanelPart(alias, at)));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Delete the picked tab, panel, part or state's tab.
    fn ribbon_delete(&mut self, picked: Option<TreeTarget>) {
        let others = self.other_cui_files();
        let others: Vec<&CuiFile> = others.iter().collect();
        let done = match picked {
            Some(TreeTarget::TabRuleTab(key, index)) => self
                .edit_cui(|user, resolved| {
                    let rule = crate::ui::cui::ribbon::ContextRule::from_key(&key);
                    er::remove_tab_from_rule(user, resolved, &rule, index)
                })
                .is_some(),
            Some(TreeTarget::RibbonPanel(alias)) if self.cui.from_partial(&alias) => self
                .edit_toolboxes(|files, _| crate::ui::cui::partial::delete_panel(files, &alias))
                .is_some(),
            Some(TreeTarget::RibbonTab(alias)) if self.cui.from_partial(&alias) => self
                .edit_toolboxes(|files, _| crate::ui::cui::partial::delete_tab(files, &alias))
                .is_some(),
            Some(TreeTarget::RibbonPanel(alias)) => self
                .edit_cui(|user, resolved| er::delete_panel(user, resolved, &others, &alias))
                .is_some(),
            Some(TreeTarget::RibbonTab(alias)) => self
                .edit_cui(|user, _| er::delete_tab(user, &others, &alias))
                .is_some(),
            Some(TreeTarget::RibbonTabPanel(tab, index)) => self
                .edit_cui(|user, resolved| er::tab_remove_panel(user, resolved, &tab, index))
                .is_some(),
            Some(TreeTarget::PanelPart(alias, part)) => self
                .edit_cui(|user, resolved| er::delete_part(user, resolved, &alias, &part))
                .is_some(),
            _ => false,
        };
        if done {
            self.set_ribbon_pick(None);
        }
    }

    /// Paste the copied panel or item at the picked row.
    fn ribbon_paste(&mut self, picked: Option<TreeTarget>) {
        let clip = self.cui_editor.as_ref().and_then(|s| s.ribbon_clip.clone());
        match (clip, picked) {
            (Some(RibbonClip::Panel(panel)), Some(TreeTarget::RibbonTab(tab))) => {
                // A panel of the user's goes on the tab; a copied
                // shipped one is made first.
                let alias = if self.cui.resolved().ribbon_panel(&panel.alias).is_some() {
                    Some(panel.alias.clone())
                } else {
                    self.edit_cui(|user, resolved| Ok(er::add_panel_copy(user, resolved, &panel)))
                };
                if let Some(alias) = alias {
                    if let Some(index) = self.edit_cui(|user, resolved| {
                        er::tab_add_panel(user, resolved, &tab, &alias, None)
                    }) {
                        self.set_ribbon_pick(Some(TreeTarget::RibbonTabPanel(tab, index)));
                    }
                }
            }
            (Some(RibbonClip::Panel(panel)), _) => {
                if let Some(alias) =
                    self.edit_cui(|user, resolved| Ok(er::add_panel_copy(user, resolved, &panel)))
                {
                    self.set_ribbon_pick(Some(TreeTarget::RibbonPanel(alias)));
                }
            }
            (Some(RibbonClip::Item(item)), picked) => {
                if let Some((alias, part)) = picked_part(picked.as_ref()) {
                    self.insert_panel_item(alias, part.as_ref(), item);
                }
            }
            (None, _) => {}
        }
    }

    fn ribbon_edit(&mut self, edit: RibbonEdit) -> Task<Message> {
        match edit {
            RibbonEdit::Draft(field, text) => {
                // Typing in another field takes the first one's draft in,
                // as leaving the row would.
                let other = self
                    .cui_editor
                    .as_ref()
                    .and_then(|state| state.ribbon_draft.as_ref())
                    .is_some_and(|(was, _)| *was != field);
                if other {
                    self.commit_ribbon_draft();
                }
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ribbon_draft = Some((field, text));
                }
                return Task::none();
            }
            RibbonEdit::Commit => {
                self.commit_ribbon_draft();
                return Task::none();
            }
            // Any other edit takes the draft in first, to the row it was
            // typed for.
            RibbonEdit::Title(_)
            | RibbonEdit::TreeName(_)
            | RibbonEdit::KeyTip(_)
            | RibbonEdit::ItemKeyTip(_)
            | RibbonEdit::MinWidth(_)
            | RibbonEdit::MaxWidth(_)
            | RibbonEdit::LauncherKeyTip(_)
            | RibbonEdit::State(_)
            | RibbonEdit::Launcher(_)
            | RibbonEdit::ToolTitle(_)
            | RibbonEdit::Name(_)
            | RibbonEdit::Command(_)
            | RibbonEdit::Help(_)
            | RibbonEdit::Image(_)
            | RibbonEdit::SmallImage(_)
            | RibbonEdit::LargeImage(_) => {}
            _ => self.commit_ribbon_draft(),
        }
        let picked = self.ribbon_pick();
        match edit {
            RibbonEdit::Select(target) => {
                // A click picks a tab or panel; only its triangle or a
                // double click opens it.
                let own = match &target {
                    TreeTarget::RibbonTab(alias) => Some(tab_key(alias)),
                    TreeTarget::RibbonPanel(alias) => Some(panel_key(alias)),
                    _ => None,
                };
                let shut = own.filter(|key| {
                    self.cui_editor
                        .as_ref()
                        .is_some_and(|s| !s.open_ribbon.contains(key))
                });
                self.set_ribbon_pick(Some(target));
                if let (Some(key), Some(state)) = (shut, self.cui_editor.as_mut()) {
                    state.open_ribbon.remove(&key);
                }
            }
            RibbonEdit::Fold(key) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    super::cui_editor::toggle(&mut state.open_ribbon, key);
                }
            }
            RibbonEdit::NewPanel
            | RibbonEdit::NewTab
            | RibbonEdit::NewIn(..)
            | RibbonEdit::NewRow
            | RibbonEdit::NewSubPanel
            | RibbonEdit::AddControl
            | RibbonEdit::AddSeparator => self.ribbon_add_edit(edit, picked),
            RibbonEdit::Delete
            | RibbonEdit::Revert
            | RibbonEdit::Duplicate
            | RibbonEdit::Copy
            | RibbonEdit::Paste
            | RibbonEdit::Move(_) => self.ribbon_part_edit(edit, picked),
            RibbonEdit::TreeName(_)
            | RibbonEdit::Title(_)
            | RibbonEdit::KeyTip(_)
            | RibbonEdit::Launcher(_)
            | RibbonEdit::State(_)
            | RibbonEdit::ItemKeyTip(_)
            | RibbonEdit::MinWidth(_)
            | RibbonEdit::MaxWidth(_)
            | RibbonEdit::LauncherKeyTip(_)
            | RibbonEdit::ToolTitle(_)
            | RibbonEdit::Name(_)
            | RibbonEdit::Command(_)
            | RibbonEdit::Help(_)
            | RibbonEdit::Image(_)
            | RibbonEdit::SmallImage(_)
            | RibbonEdit::LargeImage(_) => self.ribbon_text_edit(edit, picked),
            RibbonEdit::AddPick(_)
            | RibbonEdit::PickPanel(_)
            | RibbonEdit::PanelPicked(_)
            | RibbonEdit::Collapse(_)
            | RibbonEdit::Style(_)
            | RibbonEdit::Behavior(_)
            | RibbonEdit::TopJustify(_)
            | RibbonEdit::Control(_) => return self.ribbon_menu_edit(edit, picked),
            RibbonEdit::Draft(..) | RibbonEdit::Commit => {}
        }
        Task::none()
    }

    /// A typed field of the picked tab, panel, button or command.
    fn ribbon_text_edit(&mut self, edit: RibbonEdit, picked: Option<TreeTarget>) {
        let keytip = matches!(edit, RibbonEdit::KeyTip(_));
        match edit {
            RibbonEdit::TreeName(text) => match picked {
                Some(TreeTarget::RibbonTab(alias)) => {
                    self.edit_cui(|user, resolved| {
                        er::set_tab(user, resolved, &alias, |tab| {
                            tab.tree_name = if text == tab.title {
                                String::new()
                            } else {
                                text
                            };
                        })
                    });
                }
                Some(TreeTarget::RibbonPanel(alias)) => {
                    self.edit_cui(|user, resolved| {
                        er::set_panel(user, resolved, &alias, |panel| {
                            panel.tree_name = if text == panel.title {
                                String::new()
                            } else {
                                text
                            };
                        })
                    });
                }
                _ => {}
            },
            RibbonEdit::Title(text) | RibbonEdit::KeyTip(text) => match picked {
                Some(TreeTarget::RibbonTab(alias)) => {
                    self.edit_cui(|user, resolved| {
                        er::set_tab(user, resolved, &alias, |tab| {
                            if keytip {
                                tab.keytip = text;
                            } else {
                                tab.title = text;
                            }
                        })
                    });
                }
                Some(TreeTarget::RibbonPanel(alias)) => {
                    self.edit_cui(|user, resolved| {
                        er::set_panel(user, resolved, &alias, |panel| {
                            if keytip {
                                panel.keytip = text;
                            } else {
                                panel.title = text;
                            }
                        })
                    });
                }
                // The heading above a row of the slideout.
                Some(TreeTarget::PanelPart(alias, Part::Row(path))) if !keytip => {
                    self.edit_cui(|user, resolved| {
                        er::set_panel(user, resolved, &alias, |panel| {
                            if let Some(row) = row_at_mut(&mut panel.rows, &path) {
                                row.title = text.trim().to_string();
                            }
                        })
                    });
                }
                _ => {}
            },
            RibbonEdit::Launcher(command) => {
                if let Some((alias, _)) = picked_part(picked.as_ref()) {
                    self.edit_cui(|user, resolved| {
                        er::set_panel(user, resolved, &alias, |panel| {
                            panel.launcher = Some(command).filter(|c| !c.trim().is_empty());
                        })
                    });
                }
            }
            // A button's own label (a split button's text); its command's
            // name, macro, help and pictures for every place that uses it.
            RibbonEdit::State(text) => {
                self.edit_picked_tool(|tool| tool.toggle = Some(text.trim().to_string()), None);
            }
            RibbonEdit::ItemKeyTip(text) => {
                let text = text.trim().to_uppercase();
                if matches!(picked, Some(TreeTarget::PanelPart(_, Part::Entry(..)))) {
                    self.edit_picked_tool(|tool| tool.keytip = text, None);
                } else {
                    self.edit_picked_panel_item(|item| match item {
                        PanelItem::Button { tool, .. } => tool.keytip = text,
                        PanelItem::Split(split) => split.keytip = text,
                        PanelItem::Control { keytip, .. } => *keytip = text,
                        _ => {}
                    });
                }
            }
            RibbonEdit::MinWidth(text) => {
                let value = text.trim().parse::<u16>().ok();
                self.edit_picked_panel_item(|item| {
                    if let PanelItem::Control { width, .. } = item {
                        width.min = value;
                    }
                });
            }
            RibbonEdit::MaxWidth(text) => {
                let value = text.trim().parse::<u16>().ok();
                self.edit_picked_panel_item(|item| {
                    if let PanelItem::Control { width, .. } = item {
                        width.max = value;
                    }
                });
            }
            RibbonEdit::LauncherKeyTip(text) => {
                let text = text.trim().to_uppercase();
                if let Some((alias, _)) = picked_part(picked.as_ref()) {
                    self.edit_cui(|user, resolved| {
                        er::set_panel(user, resolved, &alias, |panel| {
                            panel.launcher_keytip = text;
                        })
                    });
                }
            }
            RibbonEdit::ToolTitle(text) => {
                self.edit_picked_tool(|tool| tool.label = text.clone(), Some(text.clone()))
            }
            RibbonEdit::Name(text) => self.edit_picked_command(|command| command.name = text),
            RibbonEdit::Command(text) => self.edit_picked_command(|command| command.macro_ = text),
            RibbonEdit::Help(text) => self.edit_picked_command(|command| command.help = text),
            RibbonEdit::Image(text) => self.edit_picked_command(|command| {
                command.small = Image::from_attr(&text);
                command.large = command.small.clone();
            }),
            RibbonEdit::SmallImage(text) => {
                self.edit_picked_command(|command| command.small = Image::from_attr(&text))
            }
            RibbonEdit::LargeImage(text) => {
                self.edit_picked_command(|command| command.large = Image::from_attr(&text))
            }
            _ => {}
        }
    }

    /// A pick from a right-click menu or a dialog: what to add, where, and
    /// how a panel or button looks.
    fn ribbon_menu_edit(&mut self, edit: RibbonEdit, picked: Option<TreeTarget>) -> Task<Message> {
        match edit {
            RibbonEdit::AddPick(kind) => {
                self.close_ribbon_menu();
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ribbon_add = Some(kind);
                    state.dialog = Some(Dialog::Tool {
                        create: false,
                        picked: None,
                        toolbox: String::new(),
                        draft: ToolDraft::default(),
                    });
                }
            }
            RibbonEdit::PickPanel(at) => {
                self.close_ribbon_menu();
                let tab = match picked {
                    Some(TreeTarget::RibbonTab(tab) | TreeTarget::RibbonTabPanel(tab, _)) => tab,
                    _ => return Task::none(),
                };
                if let Some(state) = self.cui_editor.as_mut() {
                    state.dialog = Some(Dialog::PickPanel(tab, at, None));
                    state.dialog_search.clear();
                }
            }
            RibbonEdit::PanelPicked(alias) => {
                if let Some(Some(Dialog::PickPanel(_, _, picked))) =
                    self.cui_editor.as_mut().map(|s| s.dialog.as_mut())
                {
                    *picked = Some(alias);
                }
            }
            RibbonEdit::Collapse(how) => {
                if let Some(TreeTarget::RibbonTabPanel(tab, index)) = picked {
                    self.edit_cui(|user, resolved| {
                        let alias = resolved
                            .ribbon_tab(&tab)
                            .and_then(|t| t.panels.get(index).cloned())
                            .ok_or(crate::ui::cui::edit::EditError::Missing)?;
                        er::set_tab(user, resolved, &tab, |t| t.set_collapse(&alias, how))
                    });
                }
                self.close_ribbon_menu();
            }
            RibbonEdit::Style(style) => {
                self.edit_picked_panel_item(|item| match item {
                    PanelItem::Button { style: s, .. } => *s = style,
                    PanelItem::Split(flyout) => flyout.style = style,
                    _ => {}
                });
                self.close_ribbon_menu();
            }
            RibbonEdit::Behavior(behavior) => {
                self.edit_picked_panel_item(|item| {
                    if let PanelItem::Split(split) = item {
                        split.behavior = behavior;
                    }
                });
                self.close_ribbon_menu();
            }
            RibbonEdit::TopJustify(top) => {
                self.edit_picked_panel_item(|item| {
                    if let PanelItem::SubPanel(sub) = item {
                        sub.top_justify = top;
                    }
                });
                self.close_ribbon_menu();
            }
            RibbonEdit::Control(kind) => {
                self.edit_picked_panel_item(|item| {
                    if let PanelItem::Control { kind: k, .. } = item {
                        *k = kind;
                    }
                });
                self.close_ribbon_menu();
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::cui::ribbon::{ButtonStyle, PanelItem, Part, MY_TOOLS};
    use crate::ui::window::cui_editor::ribbon::RibbonEdit;
    use crate::ui::window::cui_editor::{Drag, Msg, Node, Tab, ToolDraft, TreeTarget};

    fn send(app: &mut OpenCADStudio, msg: Msg) {
        let _ = app.update_cui_editor(msg);
    }

    fn ribbon(app: &mut OpenCADStudio, edit: RibbonEdit) {
        send(app, Msg::Ribbon(edit));
    }

    fn pick(app: &OpenCADStudio) -> Option<TreeTarget> {
        app.cui_editor.as_ref().and_then(|s| s.ribbon_pick.clone())
    }

    /// Coming to the page picks the first tab; the Tabs row itself still
    /// picks nothing, and a pick made before stays.
    #[test]
    fn the_ribbon_page_opens_with_its_first_tab_picked() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.open_customize_at(Node::Toolbars);
        send(&mut app, Msg::Tab(Tab::Ribbon));
        let first = app.cui.resolved().ribbon_tabs[0].alias.clone();
        assert_eq!(pick(&app), Some(TreeTarget::RibbonTab(first.clone())));
        let _ = app.view_main();
        send(&mut app, Msg::Node(Node::RibbonTabs));
        assert_eq!(pick(&app), None);
        let _ = app.open_customize_at(Node::RibbonTabs);
        assert_eq!(pick(&app), Some(TreeTarget::RibbonTab(first)));
    }

    /// A panel is made, a dragged command goes in, its style changes, it is
    /// put on a new tab; Cancel drops it all, Apply keeps it.
    /// A double-click on a tab's panel opens it on the Panels node, picked
    /// and unfolded.
    #[test]
    fn a_tabs_panel_opens_on_the_panels_node() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.open_customize(None);
        let alias = crate::ui::ribbon::native::panel_alias("surface", "Edit");
        // Panels folded shut.
        if let Some(state) = app.cui_editor.as_mut() {
            state
                .folded
                .insert(crate::ui::window::cui_editor::tree::fold_key(&format!(
                    "node::{}",
                    Node::RibbonPanels.key()
                )));
        }
        send(
            &mut app,
            Msg::Reveal(TreeTarget::RibbonPanel(alias.clone())),
        );
        let state = app.cui_editor.as_ref().expect("open");
        assert_eq!(state.node, Node::RibbonPanels);
        assert!(state.folded.is_empty(), "Panels unfolds");
        assert!(state
            .open_ribbon
            .contains(&crate::ui::window::cui_editor::ribbon::panel_key(&alias)));
        assert_eq!(pick(&app), Some(TreeTarget::RibbonPanel(alias)));
        // Was `a_panel_is_built_in_the_tree_and_kept_on_apply`.
        {
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let _ = app.open_customize(None);
            send(&mut app, Msg::Node(Node::RibbonPanels));
            ribbon(&mut app, RibbonEdit::NewPanel);
            let Some(TreeTarget::RibbonPanel(alias)) = pick(&app) else {
                panic!("the new panel is picked");
            };
            // CIRCLE dragged from the Command List onto the panel.
            if let Some(state) = app.cui_editor.as_mut() {
                state.drag = Some(Drag::Tool(ToolDraft {
                    title: "Circle".into(),
                    command: "CIRCLE".into(),
                    ..ToolDraft::default()
                }));
            }
            send(
                &mut app,
                Msg::DropOn(TreeTarget::RibbonPanel(alias.clone())),
            );
            assert_eq!(
                pick(&app),
                Some(TreeTarget::PanelPart(alias.clone(), Part::Item(vec![0], 0)))
            );
            ribbon(&mut app, RibbonEdit::Style(ButtonStyle::SmallWithText));
            // The panel dragged onto My Tools.
            send(
                &mut app,
                Msg::Ribbon(RibbonEdit::Select(TreeTarget::RibbonPanel(alias.clone()))),
            );
            send(
                &mut app,
                Msg::DropOn(TreeTarget::RibbonTab(MY_TOOLS.into())),
            );
            assert_eq!(
                pick(&app),
                Some(TreeTarget::RibbonTabPanel(MY_TOOLS.into(), 0))
            );
            // Not in effect yet.
            assert!(app.cui.resolved().ribbon_panel(&alias).is_none());
            send(&mut app, Msg::Apply);
            let panel = app
                .cui
                .resolved()
                .ribbon_panel(&alias)
                .expect("applied")
                .clone();
            assert!(matches!(
                &panel.rows[0].items[0],
                PanelItem::Button { tool, style: ButtonStyle::SmallWithText } if crate::ui::cui::command::same_macro(&tool.command, "CIRCLE")
            ));
            assert_eq!(
                app.cui
                    .resolved()
                    .ribbon_tab(MY_TOOLS)
                    .map(|t| t.panels.clone()),
                Some(vec![alias.clone()])
            );
            // Duplicate a shipped panel; then close without applying.
            let shipped = crate::ui::ribbon::native::panel_alias("draw", "Draw");
            ribbon(
                &mut app,
                RibbonEdit::Select(TreeTarget::RibbonPanel(shipped)),
            );
            ribbon(&mut app, RibbonEdit::Duplicate);
            let Some(TreeTarget::RibbonPanel(copy)) = pick(&app) else {
                panic!("the copy is picked");
            };
            send(&mut app, Msg::CloseAnswer(Some(false)));
            assert!(app.cui.resolved().ribbon_panel(&copy).is_none());
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        }
        // Was `a_partial_files_tabs_and_panels_take_new_ones`.
        {
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.open_customize(None);
            if let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) {
                draft.cui.load_partial(crate::ui::cui::CuiFile {
                    group: "MINE".into(),
                    ..Default::default()
                });
            }
            send(&mut app, Msg::Node(Node::RibbonPanels));
            ribbon(&mut app, RibbonEdit::NewIn("MINE".into(), false));
            let Some(TreeTarget::RibbonPanel(panel)) = pick(&app) else {
                panic!("the new panel is picked");
            };
            ribbon(&mut app, RibbonEdit::NewIn("MINE".into(), true));
            let Some(TreeTarget::RibbonTab(tab)) = pick(&app) else {
                panic!("the new tab is picked");
            };
            let state = app.cui_editor.as_ref().expect("Customize");
            let cui = &state.draft.as_ref().expect("a working copy").cui;
            let mine = &cui.partials()[0];
            // Picked as they are in effect: with the group in front.
            let own = |alias: &str| {
                let own = crate::ui::cui::merge::without_group("MINE", alias);
                own.expect("of the file").to_string()
            };
            assert!(mine.ribbon_panel(&own(&panel)).is_some());
            assert!(mine.ribbon_tab(&own(&tab)).is_some());
            assert!(cui.user().ribbon_panels.is_empty() && cui.user().ribbon_tabs.is_empty());
        }
    }

    /// A panel that comes with OCS is changed like any other: the ribbon
    /// shows the change after Apply, and Revert brings back the shipped one.
    /// A style list's key tip, the key tip of the layer list beside it and
    /// the panel's launcher's key tip go into the customization file.
    #[test]
    fn a_control_and_a_launcher_take_a_key_tip() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let alias = crate::ui::ribbon::native::panel_alias("annotate", "Dimensions");
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonPanels));
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::PanelPart(
                alias.clone(),
                Part::Item(vec![0, 1, 0], 0),
            )),
        );
        ribbon(&mut app, RibbonEdit::ItemKeyTip("dq".into()));
        ribbon(&mut app, RibbonEdit::MinWidth("240".into()));
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::PanelPart(alias.clone(), Part::Launcher)),
        );
        ribbon(&mut app, RibbonEdit::LauncherKeyTip("dx".into()));
        send(&mut app, Msg::Apply);
        let panel = app.cui.user().ribbon_panel(&alias).cloned().expect("panel");
        assert_eq!(panel.launcher_keytip, "DX");
        let PanelItem::SubPanel(rows) = &panel.rows[0].items[1] else {
            panic!("the style list's sub-panel");
        };
        assert!(matches!(
            &rows[0].items[0],
            PanelItem::Control { keytip, width, .. } if keytip == "DQ" && width.min == Some(240)
        ));
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    #[test]
    fn a_shipped_panel_is_changed_then_reverted() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let titles = |app: &OpenCADStudio| -> Vec<&'static str> {
            app.ribbon
                .module_groups("draw")
                .iter()
                .map(|g| g.title)
                .collect()
        };
        assert_eq!(titles(&app)[0], "Draw");
        let shipped = crate::ui::ribbon::native::panel_alias("draw", "Draw");
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonPanels));
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonPanel(shipped.clone())),
        );
        ribbon(&mut app, RibbonEdit::Title("Shapes".into()));
        send(&mut app, Msg::Apply);
        assert!(app.cui.user().ribbon_panel(&shipped).is_some());
        assert_eq!(titles(&app)[0], "Shapes");
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonPanel(shipped.clone())),
        );
        ribbon(&mut app, RibbonEdit::Revert);
        send(&mut app, Msg::Apply);
        assert!(app.cui.user().ribbon_panel(&shipped).is_none());
        assert_eq!(titles(&app)[0], "Draw");
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        // Was `a_shipped_panel_row_is_dragged_then_reverted`.
        {
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let shipped = crate::ui::ribbon::native::panel_alias("draw", "Modify");
            let rows = |app: &OpenCADStudio| {
                app.cui
                    .resolved()
                    .ribbon_panel(&shipped)
                    .map(|p| p.rows.clone())
                    .expect("Modify")
            };
            let before = rows(&app);
            assert!(before.len() >= 2);
            let _ = app.open_customize(None);
            send(&mut app, Msg::Node(Node::RibbonPanels));
            ribbon(
                &mut app,
                RibbonEdit::Select(TreeTarget::PanelPart(shipped.clone(), Part::Row(vec![1]))),
            );
            send(
                &mut app,
                Msg::DropOn(TreeTarget::PanelPart(shipped.clone(), Part::Row(vec![0]))),
            );
            send(&mut app, Msg::Apply);
            assert!(app.cui.user().ribbon_panel(&shipped).is_some());
            let after = rows(&app);
            assert_eq!((&after[0], &after[1]), (&before[1], &before[0]));
            ribbon(
                &mut app,
                RibbonEdit::Select(TreeTarget::RibbonPanel(shipped.clone())),
            );
            ribbon(&mut app, RibbonEdit::Revert);
            send(&mut app, Msg::Apply);
            assert!(app.cui.user().ribbon_panel(&shipped).is_none());
            send(&mut app, Msg::CloseAnswer(Some(false)));
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        }
    }

    /// A panel on a shipped tab is set never to collapse: the user's file
    /// gets the tab with it, and Revert takes it away again.
    #[test]
    fn a_panel_on_a_shipped_tab_never_collapses_then_reverts() {
        use crate::ui::cui::ribbon::Collapse;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tab = crate::ui::ribbon::native::tab_alias("draw");
        let panel = crate::ui::ribbon::native::panel_alias("draw", "Modify");
        let index = app
            .cui
            .resolved()
            .ribbon_tab(&tab)
            .and_then(|t| t.panels.iter().position(|a| *a == panel))
            .expect("Modify is on Draw");
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonTabs));
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonTabPanel(tab.clone(), index)),
        );
        ribbon(&mut app, RibbonEdit::Collapse(Collapse::Never));
        send(&mut app, Msg::Apply);
        let user_tab = app
            .cui
            .user()
            .ribbon_tab(&tab)
            .expect("the tab is the user's");
        assert_eq!(user_tab.collapse_of(&panel), Collapse::Never);
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonTab(tab.clone())),
        );
        ribbon(&mut app, RibbonEdit::Revert);
        send(&mut app, Msg::Apply);
        assert!(app.cui.user().ribbon_tab(&tab).is_none());
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// "Add panel…" on a tab puts the picked panel at its end, and "Insert
    /// panel…" before the picked one; Cancel changes nothing.
    #[test]
    fn a_panel_is_picked_from_the_list_onto_a_tab() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonPanels));
        ribbon(&mut app, RibbonEdit::NewPanel);
        let Some(TreeTarget::RibbonPanel(alias)) = pick(&app) else {
            panic!("the new panel is picked");
        };
        let user_panels = |app: &OpenCADStudio| {
            app.cui
                .resolved()
                .ribbon_tab(MY_TOOLS)
                .map(|t| t.panels.clone())
                .unwrap_or_default()
        };
        let before = user_panels(&app);
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonTab(MY_TOOLS.into())),
        );
        // Cancel: nothing changes.
        ribbon(&mut app, RibbonEdit::PickPanel(None));
        ribbon(&mut app, RibbonEdit::PanelPicked(alias.clone()));
        send(&mut app, Msg::Dialog(None));
        send(&mut app, Msg::Apply);
        assert_eq!(user_panels(&app), before);
        // OK: at the end.
        ribbon(&mut app, RibbonEdit::PickPanel(None));
        ribbon(&mut app, RibbonEdit::PanelPicked(alias.clone()));
        send(&mut app, Msg::DialogOk);
        send(&mut app, Msg::Apply);
        let after = user_panels(&app);
        assert_eq!(after.last(), Some(&alias));
        assert_eq!(after.len(), before.len() + 1);
        // Beside the first panel: a second one goes after it.
        ribbon(&mut app, RibbonEdit::NewPanel);
        let Some(TreeTarget::RibbonPanel(second)) = pick(&app) else {
            panic!("the new panel is picked");
        };
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::RibbonTabPanel(MY_TOOLS.into(), 0)),
        );
        ribbon(&mut app, RibbonEdit::PickPanel(Some(1)));
        ribbon(&mut app, RibbonEdit::PanelPicked(second.clone()));
        send(&mut app, Msg::DialogOk);
        send(&mut app, Msg::Apply);
        assert_eq!(user_panels(&app).get(1), Some(&second));
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// A tool picked in the tool dialog lands after the pick as the kind
    /// of button the menu asked for.
    #[test]
    fn a_picked_tool_lands_as_the_kind_asked_for() {
        use crate::ui::window::cui_editor::ribbon::AddKind;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonPanels));
        ribbon(&mut app, RibbonEdit::NewPanel);
        let Some(TreeTarget::RibbonPanel(alias)) = pick(&app) else {
            panic!("the new panel is picked");
        };
        let circle = ToolDraft {
            title: "Circle".into(),
            command: "CIRCLE".into(),
            ..ToolDraft::default()
        };
        for kind in [AddKind::Command, AddKind::Split, AddKind::Toggle] {
            ribbon(
                &mut app,
                RibbonEdit::Select(TreeTarget::RibbonPanel(alias.clone())),
            );
            ribbon(&mut app, RibbonEdit::AddPick(kind));
            if let Some(Some(crate::ui::window::cui_editor::Dialog::Tool { picked, .. })) =
                app.cui_editor.as_mut().map(|s| s.dialog.as_mut())
            {
                *picked = Some(circle.clone());
            } else {
                panic!("the tool dialog is open");
            }
            send(&mut app, Msg::DialogOk);
        }
        // The row: then a row after it.
        ribbon(
            &mut app,
            RibbonEdit::Select(TreeTarget::PanelPart(alias.clone(), Part::Row(vec![0]))),
        );
        ribbon(&mut app, RibbonEdit::NewRow);
        send(&mut app, Msg::Apply);
        let panel = app
            .cui
            .user()
            .ribbon_panel(&alias)
            .expect("the panel")
            .clone();
        assert!(panel.rows[1].items.is_empty(), "the new row is next");
        let items = &panel.rows[0].items;
        assert!(matches!(&items[0], PanelItem::Button { tool, .. } if tool.toggle.is_none()));
        assert!(matches!(&items[1], PanelItem::Split(s) if s.tools.len() == 1));
        assert!(matches!(&items[2], PanelItem::Button { tool, .. } if tool.toggle.is_some()));
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        // Was `a_split_buttons_picture_is_picked`.
        {
            use crate::ui::window::cui_editor::picture::{PicDraft, PicEdit, PicKind};
            use crate::ui::window::cui_editor::ribbon::AddKind;
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let _ = app.open_customize(None);
            send(&mut app, Msg::Node(Node::RibbonPanels));
            ribbon(&mut app, RibbonEdit::NewPanel);
            let Some(TreeTarget::RibbonPanel(alias)) = pick(&app) else {
                panic!("the new panel is picked");
            };
            ribbon(&mut app, RibbonEdit::AddPick(AddKind::Split));
            if let Some(Some(crate::ui::window::cui_editor::Dialog::Tool { picked, .. })) =
                app.cui_editor.as_mut().map(|s| s.dialog.as_mut())
            {
                *picked = Some(ToolDraft {
                    title: "Circle".into(),
                    command: "CIRCLE".into(),
                    ..ToolDraft::default()
                });
            }
            send(&mut app, Msg::DialogOk);
            let Some(TreeTarget::PanelPart(_, Part::Item(path, index))) = pick(&app) else {
                panic!("the split is picked");
            };
            let mut open = PicDraft::of("split", None, None, None);
            open.split = Some((alias.clone(), path.clone(), index));
            send(
                &mut app,
                Msg::Dialog(Some(crate::ui::window::cui_editor::Dialog::Picture(
                    Box::new(open),
                ))),
            );
            send(&mut app, Msg::Pic(PicEdit::Kind(PicKind::Builtin)));
            send(&mut app, Msg::Pic(PicEdit::Pick("draw/circle".into())));
            send(&mut app, Msg::Pic(PicEdit::Ok));
            send(&mut app, Msg::Apply);
            let panel = app
                .cui
                .user()
                .ribbon_panel(&alias)
                .expect("the panel")
                .clone();
            let image = crate::ui::cui::ribbon::row_at(&panel.rows, &path)
                .and_then(|row| row.items.get(index))
                .and_then(|item| match item {
                    PanelItem::Split(split) => split.image.clone(),
                    _ => None,
                });
            assert_eq!(
                image,
                Some(crate::ui::cui::Image::Builtin("draw/circle".into()))
            );
            let back = crate::ui::cui::xml::read(&crate::ui::cui::xml::write(app.cui.user()))
                .expect("reads back");
            let kept = back
                .ribbon_panel(&alias)
                .and_then(|p| p.item_at(&path, index))
                .and_then(|item| match item {
                    PanelItem::Split(split) => split.image.clone(),
                    _ => None,
                });
            assert_eq!(kept, image);
            send(&mut app, Msg::CloseAnswer(Some(false)));
            let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        }
    }

    /// A toggle button added with the tool dialog, given a state: the file
    /// keeps it, and the ribbon asks for its state.
    #[test]
    fn a_toggle_button_is_added_with_its_state() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::RibbonPanels));
        ribbon(&mut app, RibbonEdit::NewPanel);
        let Some(TreeTarget::RibbonPanel(alias)) = pick(&app) else {
            panic!("the new panel is picked");
        };
        let circle = ToolDraft {
            title: "Circle".into(),
            command: "CIRCLE".into(),
            ..ToolDraft::default()
        };
        let _ = app.with_cui_draft(|app| {
            app.ribbon_add_tool(
                circle,
                crate::ui::window::cui_editor::ribbon::AddKind::Toggle,
            )
        });
        assert!(matches!(
            pick(&app),
            Some(TreeTarget::PanelPart(_, Part::Item(..)))
        ));
        let grid = "$(if,$(getvar,GRIDMODE),!.)";
        ribbon(&mut app, RibbonEdit::State(grid.into()));
        send(
            &mut app,
            Msg::Ribbon(RibbonEdit::Select(TreeTarget::RibbonPanel(alias.clone()))),
        );
        send(
            &mut app,
            Msg::DropOn(TreeTarget::RibbonTab(MY_TOOLS.into())),
        );
        send(&mut app, Msg::Apply);
        let panel = app.cui.user().ribbon_panel(&alias).expect("kept").clone();
        let toggle = panel
            .rows
            .iter()
            .flat_map(|r| &r.items)
            .find_map(|item| match item {
                PanelItem::Button { tool, .. } => tool.toggle.clone(),
                _ => None,
            });
        assert_eq!(toggle.as_deref(), Some(grid));
        assert!(app.ribbon.toggle_states().iter().any(|s| s == grid));
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// After Apply the ribbon has the tab, with the panel; a workspace that
    /// leaves the tab out hides it, and adding it back shows it; Add to My Tools from a ribbon button
    /// changes the customization file.
    #[test]
    fn the_ribbon_shows_the_users_tabs_by_workspace() {
        use crate::ui::message::Message;
        use crate::ui::ribbon::RibbonMsg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::Ribbon(RibbonMsg::MyToolsToggle("CIRCLE".into())));
        assert!(app.ribbon.my_tools_has("circle"));
        assert!(app.ribbon.user_panels().len() == 1);
        let has_tab = |app: &OpenCADStudio| {
            app.ribbon
                .tab_titles()
                .iter()
                .any(|title| title == "My Tools")
        };
        assert!(has_tab(&app), "My Tools shows once it has a panel");
        // A workspace that leaves the tab out of its list hides it.
        let workspace = app.workspace_name();
        app.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, &workspace, |w| {
                w.ribbon_tabs = Some(vec![crate::ui::cui::WsRef::new("rtDraw")]);
            })
        });
        assert!(!has_tab(&app));
        let _ = app.open_customize(None);
        send(&mut app, Msg::Node(Node::Workspaces));
        let add_tab = |app: &mut OpenCADStudio, id: &str| {
            use crate::ui::window::cui_editor::workspaces::WsEdit;
            let ribbon = crate::ui::cui::edit_workspace::WsList::Ribbon;
            send(app, Msg::Ws(WsEdit::Add(workspace.clone(), ribbon, None)));
            send(app, Msg::Ws(WsEdit::PickTab(id.into())));
            send(app, Msg::DialogOk);
            send(app, Msg::Apply);
        };
        add_tab(&mut app, MY_TOOLS);
        assert!(has_tab(&app));
        // Customize on the ribbon opens the window on its panels, the panel
        // of the tab on show picked.
        send(&mut app, Msg::CloseAnswer(Some(false)));
        let index = app.ribbon.user_tab_index(MY_TOOLS).expect("tab");
        let _ = app.update(Message::Ribbon(RibbonMsg::SelectTab(index)));
        let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
        assert!(matches!(pick(&app), Some(TreeTarget::RibbonPanel(_))));
        let _ = app.update(Message::Ribbon(RibbonMsg::MyToolsToggle("CIRCLE".into())));
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// The panels an older settings file kept move to My Tools once.
    #[test]
    fn old_panels_move_into_the_customization_file_once() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        let mut layout = app.ribbon.layout().clone();
        layout.custom_panels = vec![crate::ui::ribbon::CustomPanel {
            title: "Mine".into(),
            commands: vec!["LINE".into(), "CIRCLE".into()],
        }];
        app.ribbon.set_layout(layout);
        app.load_customization();
        assert!(app.ribbon.layout().custom_panels.is_empty());
        let tab = app
            .cui
            .resolved()
            .ribbon_tab(MY_TOOLS)
            .expect("tab")
            .clone();
        assert_eq!(tab.panels.len(), 1);
        let panel = app
            .cui
            .resolved()
            .ribbon_panel(&tab.panels[0])
            .expect("panel");
        assert_eq!(panel.title, "Mine");
        assert_eq!(panel.tools().len(), 2);
        // Read again: nothing more comes over.
        app.load_customization();
        assert_eq!(
            app.cui
                .resolved()
                .ribbon_tab(MY_TOOLS)
                .map(|t| t.panels.len()),
            Some(1)
        );
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }
}
