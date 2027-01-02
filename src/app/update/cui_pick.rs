//! The Customize window's lists to pick from (see
//! `ui::window::cui_editor::pick`): where a picked, double-clicked or
//! dropped one goes, and the way from a ribbon tab to its panel.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit_workspace::{panels_of, PaletteSide, WsList};
use crate::ui::cui::ribbon::Part;
use crate::ui::cui::ControlKind;
use crate::ui::message::Message;
use crate::ui::ribbon::tab_module_of;
use crate::ui::window::cui_editor::mouse::MouseEdit;
use crate::ui::window::cui_editor::pick::{self, Of, PickInto, Source};
use crate::ui::window::cui_editor::ribbon::{panel_key, Back, RibbonEdit};
use crate::ui::window::cui_editor::workspaces::WsEdit;
use crate::ui::window::cui_editor::{tools, Dialog, Drag, KeyList, Msg, Node, TreeTarget};
use crate::ui::window::shortcuts::ShortcutMsg;

/// The window's own message in what a row sends.
pub(super) fn editor_msg(press: &Message) -> Option<&Msg> {
    match press {
        Message::Cui(crate::ui::cui::Msg::Editor(msg)) => Some(msg),
        _ => None,
    }
}

/// Whether rows `a` and `b`, by what a press on them sends, are of one
/// kind: a panel's rows stand between its launcher and its slideout line.
fn same_kind(a: &Msg, b: &Msg) -> bool {
    use std::mem::discriminant;
    match (a, b) {
        (
            Msg::Ribbon(RibbonEdit::Select(TreeTarget::PanelPart(_, a))),
            Msg::Ribbon(RibbonEdit::Select(TreeTarget::PanelPart(_, b))),
        ) => discriminant(a) == discriminant(b),
        _ => discriminant(a) == discriminant(b),
    }
}

/// `next`, a row below its sibling `gone`, once that one is deleted: a row
/// known by its place is one place up.
fn moved_up(mut next: Msg, gone: &Msg) -> Msg {
    use TreeTarget as T;
    let up = |at: &mut usize, gone: usize| {
        if *at > gone {
            *at -= 1;
        }
    };
    let last = |at: &mut Vec<usize>, gone: &[usize]| {
        if let (Some(at), Some(gone)) = (at.last_mut(), gone.last()) {
            up(at, *gone);
        }
    };
    match (&mut next, gone) {
        (Msg::SelectItem(_, at), Msg::SelectItem(_, gone))
        | (Msg::SelectQat(at), Msg::SelectQat(gone))
        | (Msg::SelectKey(at), Msg::SelectKey(gone)) => up(at, *gone),
        (Msg::SelectMenu((_, at)), Msg::SelectMenu((_, gone))) => last(at, gone),
        (Msg::Ribbon(RibbonEdit::Select(next)), Msg::Ribbon(RibbonEdit::Select(gone))) => {
            match (next, gone) {
                (T::RibbonTabPanel(_, at), T::RibbonTabPanel(_, gone))
                | (T::TabRuleTab(_, at), T::TabRuleTab(_, gone))
                | (T::PanelPart(_, Part::Item(_, at)), T::PanelPart(_, Part::Item(_, gone)))
                | (
                    T::PanelPart(_, Part::Entry(_, _, at)),
                    T::PanelPart(_, Part::Entry(_, _, gone)),
                ) => up(at, *gone),
                (T::PanelPart(_, Part::Row(at)), T::PanelPart(_, Part::Row(gone))) => {
                    last(at, gone)
                }
                _ => {}
            }
        }
        (Msg::Ws(WsEdit::Select(next)), Msg::Ws(WsEdit::Select(gone))) => match (next, gone) {
            (T::WsEntry(at), T::WsEntry(gone)) => up(at, *gone),
            // A palette keeps its place in the workspace's list.
            (T::WsItem(_, WsList::Panels, _), _) => {}
            (T::WsItem(_, _, at), T::WsItem(_, _, gone)) => up(at, *gone),
            _ => {}
        },
        _ => {}
    }
    next
}

impl OpenCADStudio {
    /// A message of the lists on the right, and what is let go on the tree:
    /// `Err` gives back one that is not theirs.
    pub(super) fn update_cui_list(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        // These pick another row: what was typed for the one picked goes in.
        if matches!(
            msg,
            Msg::AddItem(..) | Msg::DropOn(_) | Msg::OpenTabPanel(..) | Msg::BackToTab
        ) {
            self.commit_ribbon_draft();
        }
        let Some(state) = self.cui_editor.as_mut() else {
            return Ok(Task::none());
        };
        match msg {
            Msg::PickItem(of, id) => {
                state.tools_pick = None;
                state.item_pick = Some(id.clone());
                state.drag = Some(Drag::Item(of, id));
                state.drag_at = None;
            }
            Msg::ItemSearch(text) => {
                state.item_search = text;
                return Ok(self.command_list_to_top());
            }
            Msg::AddItem(of, id) => {
                state.drag = None;
                state.drag_at = None;
                if of == Of::Controls {
                    let task = self.cui_put(PickInto::Control, &id);
                    return Ok(Task::batch([task, self.show_placed()]));
                }
                let picked = match state.node {
                    Node::Workspaces => state.ws_pick.clone(),
                    _ => state.ribbon_pick.clone(),
                };
                if let Some(target) = picked {
                    self.cui_drop_item(of, &id, target);
                }
            }
            Msg::OpenTabPanel(tab, index) => return Ok(self.open_tab_panel(tab, index)),
            Msg::BackToTab => return Ok(self.back_to_tab()),
            Msg::AddTool(tool) => {
                state.drag = None;
                state.drag_at = None;
                let task = self.add_tool_draft(tool);
                return Ok(Task::batch([task, self.show_placed()]));
            }
            Msg::DropOn(target) => {
                state.drag_at = None;
                return Ok(match state.drag.take() {
                    // Within the Command List nothing is placed.
                    Some(Drag::Tool(tool))
                        if matches!(target, TreeTarget::Toolbox(_) | TreeTarget::Tool(_)) =>
                    {
                        self.drop_tool(tool, target)
                    }
                    Some(Drag::Tool(tool)) => {
                        let task = self.drop_tool(tool, target);
                        Task::batch([task, self.show_placed()])
                    }
                    Some(Drag::Control(kind)) => {
                        self.drop_control(kind, target);
                        self.show_placed()
                    }
                    Some(Drag::Item(of, id)) => {
                        self.cui_drop_item(of, &id, target);
                        Task::none()
                    }
                    Some(Drag::Row(from)) => {
                        self.move_row(from, target);
                        Task::none()
                    }
                    None => Task::none(),
                });
            }
            other => return Err(Box::new(other)),
        }
        Ok(Task::none())
    }

    /// What picks the row to go on with once `msg` has deleted the picked
    /// one: the row that takes its place, the one above when it was the
    /// last, or the row it sat in when it was the only one. `None` when
    /// `msg` deletes nothing of the tree.
    pub(super) fn row_after_delete(&self, msg: &Msg) -> Option<Msg> {
        let deletes = matches!(
            msg,
            Msg::Delete
                | Msg::Ribbon(RibbonEdit::Delete)
                | Msg::Mouse(MouseEdit::Remove(_))
                | Msg::Key(ShortcutMsg::EditorRemove(_))
                | Msg::Ws(WsEdit::Remove(..) | WsEdit::Delete(_) | WsEdit::DeleteAnswer(true))
        );
        // The toolbar asked about first is deleted by the answer.
        let state = self.cui_editor.as_ref()?;
        let answers = matches!(
            (msg, &state.dialog),
            (Msg::DeleteAnswer(true), Some(Dialog::ConfirmToolbar(..)))
        );
        if !deletes && !answers {
            return None;
        }
        let around = state.key_rows(KeyList::Tree).around()?;
        let own = editor_msg(&around.picked)?;
        // A panel always has these rows: they are only emptied.
        if matches!(
            own,
            Msg::Ribbon(RibbonEdit::Select(TreeTarget::PanelPart(
                _,
                Part::Launcher | Part::Slideout
            )))
        ) {
            return Some(own.clone());
        }
        let sibling = |rows: &[Message]| {
            let alike = |row: &&Msg| same_kind(row, own);
            rows.iter().filter_map(editor_msg).find(alike).cloned()
        };
        sibling(&around.below)
            .map(|next| moved_up(next, own))
            .or_else(|| sibling(&around.above))
            .or_else(|| {
                // A row that only folds picks nothing.
                let picks = |row: &&Msg| !matches!(row, Msg::FoldTree(_));
                let mut parents = around.parents.iter().filter_map(editor_msg);
                parents.find(picks).cloned()
            })
    }

    /// Pick the row `press` stands for, as a click does, but with no button
    /// held to drag with.
    pub(super) fn pick_as_pressed(&mut self, press: Msg) -> Task<Message> {
        let task = self.update_cui_editor_msg(press);
        if let Some(state) = self.cui_editor.as_mut() {
            state.drag = None;
            state.drag_at = None;
        }
        task
    }

    /// OK in the window with a list to pick from: `id` goes `into` its
    /// place.
    pub(super) fn cui_put(&mut self, into: PickInto, id: &str) -> Task<Message> {
        match into {
            PickInto::Tab(tab, at) => self.ribbon_pick_panel_ok(tab, at, id),
            PickInto::State(key) => self.ribbon_move_row(
                TreeTarget::RibbonTab(id.to_string()),
                TreeTarget::TabRule(key),
            ),
            PickInto::Workspace(name, which, at) => self.ws_put(&name, which, at, id),
            PickInto::Side(name, side) => self.ws_place_palette(&name, side, id),
            PickInto::Replace(target) => return self.cui_replace(*target, id),
            PickInto::Flyout => return self.update_cui_node(Msg::AppendFlyout(id.to_string())),
            PickInto::Control => {
                let Some(kind) = ControlKind::from_key(id) else {
                    return Task::none();
                };
                let on_ribbon = self.cui_editor.as_ref().is_some_and(|state| {
                    matches!(state.node, Node::RibbonTabs | Node::RibbonPanels)
                });
                return self.update_cui_node(if on_ribbon {
                    Msg::Ribbon(RibbonEdit::AddControl(kind))
                } else {
                    Msg::AppendControl(kind)
                });
            }
        }
        Task::none()
    }

    /// `id` of the right column's list, let go on row `target`: after that
    /// row, or at the end of the list the row stands for.
    pub(super) fn cui_drop_item(&mut self, of: Of, id: &str, target: TreeTarget) {
        match (of, target) {
            (Of::Panels, TreeTarget::RibbonTab(tab)) => self.ribbon_pick_panel_ok(tab, None, id),
            (Of::Panels, TreeTarget::RibbonTabPanel(tab, index)) => {
                self.ribbon_pick_panel_ok(tab, Some(index + 1), id)
            }
            (Of::StateTabs, target @ (TreeTarget::TabRule(_) | TreeTarget::TabRuleTab(..))) => {
                self.ribbon_move_row(TreeTarget::RibbonTab(id.to_string()), target)
            }
            (Of::Palettes, TreeTarget::WsNode(name, WsList::Panels)) => {
                self.ws_place_palette(&name, PaletteSide::Right, id)
            }
            (Of::Palettes, TreeTarget::WsSide(name, side)) => {
                let side = placed(side);
                self.ws_place_palette(&name, side, id)
            }
            (Of::Palettes, TreeTarget::WsItem(name, WsList::Panels, index)) => {
                let side = self.cui.resolved().workspace(&name).and_then(|w| {
                    let panels = panels_of(w);
                    panels.get(index).map(PaletteSide::of)
                });
                let side = placed(side.unwrap_or(PaletteSide::Right));
                self.ws_place_palette(&name, side, id)
            }
            (Of::Menus | Of::Toolbars | Of::Tabs, TreeTarget::WsNode(name, which)) => {
                self.ws_put(&name, which, None, id)
            }
            (Of::Menus | Of::Toolbars | Of::Tabs, TreeTarget::WsItem(name, which, index)) => {
                self.ws_put(&name, which, Some(index + 1), id)
            }
            _ => {}
        }
    }

    /// A new menu, toolbar or ribbon tab called `title`, put in list
    /// `which` of workspace `name` at `at` and opened on its own page.
    pub(super) fn ws_new_item(
        &mut self,
        title: &str,
        name: &str,
        which: WsList,
        at: Option<usize>,
    ) -> Task<Message> {
        use crate::ui::cui::{edit, edit_ribbon};
        let made = self.edit_cui(|user, resolved| match which {
            WsList::Menus => edit::append_menu(user, resolved, title),
            WsList::Toolbars => edit::append_toolbar(user, resolved, title),
            _ => Ok(edit_ribbon::new_tab(user, resolved, title)),
        });
        let Some(alias) = made else {
            return Task::none();
        };
        self.ws_put(name, which, at, &alias);
        self.cui_reveal(match which {
            WsList::Menus => TreeTarget::Menu((alias, Vec::new())),
            WsList::Toolbars => TreeTarget::Toolbar(alias),
            _ => TreeTarget::RibbonTab(alias),
        })
    }

    /// Customize on the ribbon tab of module `id`: the window on that tab.
    /// A tab the customization files do not have, a plugin's, opens it on
    /// the first.
    pub(super) fn customize_ribbon_tab(&mut self, id: &str) -> Task<Message> {
        let tabs = &self.cui.resolved().ribbon_tabs;
        let tab = tabs
            .iter()
            .find(|tab| tab_module_of(&tab.alias) == id)
            .map(|tab| tab.alias.clone());
        let open = self.open_customize_at(Node::RibbonTabs);
        let Some(tab) = tab else {
            return open;
        };
        let show = self.update_cui_editor(Msg::Reveal(TreeTarget::RibbonTab(tab)));
        // Picked as a press on its row would, but no button is down: no
        // drag starts.
        if let Some(state) = self.cui_editor.as_mut() {
            state.drag = None;
        }
        Task::batch([open, show])
    }

    /// What was just put in the tree is the picked one, and its command
    /// the one lit in the Command List.
    pub(super) fn show_placed(&mut self) -> Task<Message> {
        if let Some(state) = self.cui_editor.as_mut() {
            state.command_pick = None;
            state.tools_pick = None;
        }
        self.reveal_tool()
    }

    /// Panel `index` on tab `tab`, opened under Panels; the preview keeps
    /// the way back.
    pub(super) fn open_tab_panel(&mut self, tab: String, index: usize) -> Task<Message> {
        let panel = self
            .cui
            .resolved()
            .ribbon_tab(&tab)
            .and_then(|t| t.panels.get(index).cloned());
        let Some(panel) = panel else {
            return Task::none();
        };
        let was_shut = self
            .cui_editor
            .as_ref()
            .is_some_and(|s| !s.open_ribbon.contains(&panel_key(&panel)));
        let task = self.cui_reveal(TreeTarget::RibbonPanel(panel.clone()));
        if let Some(state) = self.cui_editor.as_mut() {
            state.command_pick = None;
            state.tools_pick = None;
            state.ribbon_back = Some(Back {
                tab,
                index,
                panel,
                was_shut,
            });
        }
        task
    }

    /// Back to the tab the panel was opened from, the panel picked there;
    /// under Panels it folds shut again if it was.
    pub(super) fn back_to_tab(&mut self) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let Some(back) = state.ribbon_back.take() else {
            return Task::none();
        };
        if back.was_shut {
            state.open_ribbon.remove(&panel_key(&back.panel));
        }
        self.cui_reveal(TreeTarget::RibbonTabPanel(back.tab, back.index))
    }

    /// The right column scrolled to what the tree's picked row stands for,
    /// where it lists panels, toolbars and the like.
    pub(super) fn reveal_item(&mut self) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let source = Source {
            cui: &self.cui,
            ribbon: Some(&self.ribbon),
            node: state.node,
        };
        match pick::reveal(state, &source) {
            Some(y) => iced::widget::operation::scroll_to(
                iced::widget::Id::new(tools::LIST_ID),
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ),
            None => Task::none(),
        }
    }

    /// Another row of the tree is picked: the right column's own pick goes,
    /// and the way back to a tab once its panel is left.
    pub(super) fn cui_pick_moved(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        state.item_pick = None;
        let on = match &state.ribbon_pick {
            Some(TreeTarget::RibbonPanel(alias) | TreeTarget::PanelPart(alias, _)) => Some(alias),
            _ => None,
        };
        if !matches!((&state.ribbon_back, on), (Some(back), Some(on)) if back.panel == *on) {
            state.ribbon_back = None;
        }
    }
}

/// The side a palette dropped on `side` goes to.
fn placed(side: PaletteSide) -> PaletteSide {
    match side {
        PaletteSide::Unplaced => PaletteSide::Right,
        side => side,
    }
}
