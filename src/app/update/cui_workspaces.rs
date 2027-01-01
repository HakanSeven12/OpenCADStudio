//! The Workspaces page of the Customize window: the switch list, each
//! workspace's lists and their properties (see
//! `ui::window::cui_editor::workspaces`).

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit_workspace::{self as ew, PaletteSide, WsList};
use crate::ui::cui::Tristate;
use crate::ui::message::Message;
use crate::ui::window::cui_editor::pick::PickInto;
use crate::ui::window::cui_editor::workspaces::{
    entry_workspace, fold_key, keep_panels, picked_list, side_key, tool_dialog, WsEdit, WsField,
};
use crate::ui::window::cui_editor::{Dialog, Msg, Node, ToolDraft, TreeTarget};

impl OpenCADStudio {
    /// A message for the Workspaces node: `Err` gives back one that is not
    /// its.
    pub(super) fn update_cui_workspaces(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        match msg {
            Msg::Ws(edit) => Ok(self.ws_edit(edit)),
            Msg::Node(node) => {
                self.commit_ws_draft();
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ws_pick = None;
                }
                Err(Box::new(Msg::Node(node)))
            }
            other => Err(Box::new(other)),
        }
    }

    /// WSSETTINGS: the Customize window on the Workspaces page, the
    /// workspace in use picked and unfolded.
    pub(crate) fn open_workspace_settings(&mut self) -> Task<Message> {
        let task = self.open_customize_at(Node::Workspaces);
        let current = self.workspace_name();
        let index = self
            .cui
            .resolved()
            .switch_list()
            .iter()
            .position(|e| !e.is_separator() && e.name.eq_ignore_ascii_case(&current));
        if let Some(index) = index {
            self.set_ws_pick(Some(TreeTarget::WsEntry(index)));
            if let Some(state) = self.cui_editor.as_mut() {
                state.open_ws.insert(fold_key(&current, None));
            }
            self.show_cui_long_text();
        }
        task
    }

    pub(super) fn ws_pick(&self) -> Option<TreeTarget> {
        self.cui_editor.as_ref()?.ws_pick.clone()
    }

    /// Pick `target`; the workspace and list it is in fold open.
    pub(super) fn set_ws_pick(&mut self, target: Option<TreeTarget>) {
        self.commit_ws_draft();
        let name = match &target {
            Some(
                TreeTarget::WsNode(name, _)
                | TreeTarget::WsItem(name, ..)
                | TreeTarget::WsSide(name, _),
            ) => Some(name.clone()),
            _ => None,
        };
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        if let Some(name) = name {
            state.open_ws.insert(fold_key(&name, None));
        }
        if let Some(TreeTarget::WsItem(name, which, _)) = &target {
            state.open_ws.insert(fold_key(name, Some(*which)));
        }
        state.node = Node::Workspaces;
        state.ws_pick = target;
        state.command_pick = None;
        state.tools_pick = None;
        state.list = None;
    }

    /// The workspace the picked row belongs to.
    fn ws_picked_name(&self) -> Option<String> {
        match self.ws_pick()? {
            TreeTarget::WsEntry(index) => entry_workspace(self.cui.resolved(), index),
            TreeTarget::WsNode(name, _) | TreeTarget::WsItem(name, ..) => Some(name),
            _ => None,
        }
    }

    fn ws_edit(&mut self, edit: WsEdit) -> Task<Message> {
        match edit {
            WsEdit::Select(target) => self.set_ws_pick(Some(target)),
            WsEdit::MoveTo(from, to) => self.ws_move_row(from, to),
            WsEdit::Fold(key) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    super::cui_editor::toggle(&mut state.open_ws, key);
                }
            }
            WsEdit::AddCopy(index) => {
                if let Some(name) = entry_workspace(self.cui.resolved(), index) {
                    if let Some(at) = self.edit_cui(|user, resolved| {
                        ew::copy_workspace(user, resolved, &name, Some(index + 1))
                    }) {
                        self.set_ws_pick(Some(TreeTarget::WsEntry(at)));
                    }
                }
            }
            WsEdit::AddSeparator(at) => {
                if let Some(at) =
                    self.edit_cui(|user, resolved| ew::add_separator(user, resolved, at))
                {
                    self.set_ws_pick(Some(TreeTarget::WsEntry(at)));
                }
            }
            WsEdit::Delete(index) => {
                let separator = self
                    .cui
                    .resolved()
                    .switch_list()
                    .get(index)
                    .is_some_and(|e| e.is_separator());
                if separator {
                    self.ws_remove_entry(index);
                } else if let Some(state) = self.cui_editor.as_mut() {
                    state.tree_menu = None;
                    state.dialog = Some(Dialog::ConfirmWorkspace(index));
                }
            }
            WsEdit::DeleteAnswer(yes) => {
                let asked = match self.cui_editor.as_mut().map(|s| s.dialog.take()) {
                    Some(Some(Dialog::ConfirmWorkspace(index))) => Some(index),
                    _ => None,
                };
                if let (true, Some(index)) = (yes, asked) {
                    self.ws_remove_entry(index);
                }
            }
            WsEdit::Add(name, which, at) => return self.ws_add(name, which, at),
            WsEdit::Remove(name, WsList::Panels, index) => {
                self.ws_set_side(&name, index, None);
                self.set_ws_pick(Some(TreeTarget::WsNode(name, WsList::Panels)));
            }
            WsEdit::Remove(name, which, index) => {
                if self
                    .edit_cui(|user, resolved| ew::remove_ref(user, resolved, &name, which, index))
                    .is_some()
                {
                    self.set_ws_pick(Some(TreeTarget::WsNode(name, which)));
                }
            }
            WsEdit::Show(name, which, index, shown) => {
                self.edit_cui(|user, resolved| {
                    ew::set_ref_shown(user, resolved, &name, which, index, shown)
                });
                // It may come up under Not placed: picked there.
                if which == WsList::Panels {
                    let resolved = self.cui.resolved();
                    let panels = resolved.workspace(&name).map(ew::panels_of);
                    let side = panels.and_then(|p| p.get(index).map(PaletteSide::of));
                    if let (Some(side), Some(state)) = (side, self.cui_editor.as_mut()) {
                        state.open_ws.insert(side_key(&name, side));
                    }
                    self.set_ws_pick(Some(TreeTarget::WsItem(name, which, index)));
                }
            }
            WsEdit::Draft(field, text) => {
                // Typing in another field takes the first one's draft in.
                let other = self
                    .cui_editor
                    .as_ref()
                    .and_then(|state| state.ws_draft.as_ref())
                    .is_some_and(|(was, _)| *was != field);
                if other {
                    self.commit_ws_draft();
                }
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ws_draft = Some((field, text));
                }
            }
            WsEdit::Commit => self.commit_ws_draft(),
            other => self.ws_set(other),
        }
        Task::none()
    }

    /// Take switch-list entry `index` out; when it was the workspace in
    /// use, the default one is used instead.
    fn ws_remove_entry(&mut self, index: usize) {
        if !self.remove_switch_entry(index) {
            return;
        }
        let len = self.cui.resolved().switch_list().len();
        let pick = (len > 0).then(|| TreeTarget::WsEntry(index.min(len - 1)));
        self.set_ws_pick(pick.or(Some(TreeTarget::WsRoot)));
    }

    /// Take switch-list entry `index` out (in the window's working copy
    /// while it is open); when it was the workspace in use, the default
    /// one is used instead. `false` when it cannot go.
    fn remove_switch_entry(&mut self, index: usize) -> bool {
        let current = self.workspace_name();
        let resolved = self.cui.resolved();
        let id = resolved
            .switch_list()
            .get(index)
            .and_then(|entry| resolved.workspace(&entry.name))
            .map(|w| w.uid().to_string())
            .unwrap_or_default();
        let removed = self.edit_cui(|user, resolved| ew::remove_entry(user, resolved, index));
        let Some(removed) = removed else {
            return false;
        };
        if let Some(name) = removed {
            // One of a partial file goes from that file.
            if self.cui_editor.is_some() {
                self.edit_toolboxes(|files, _| {
                    crate::ui::cui::partial::delete_workspace(files.partials, &id);
                    Ok(())
                });
            }
            self.prefs.toolbar_layouts.remove(&name);
            self.prefs.toolbar_button_sizes.remove(&name);
            if name.eq_ignore_ascii_case(&current) {
                if let Some(default) = self.cui.resolved().default_workspace() {
                    let default = default.name.clone();
                    if self.cui_editor.is_some() {
                        self.prefs.workspace = default;
                    } else {
                        let _ = self.set_workspace(&default);
                    }
                }
            }
        }
        true
    }

    /// Delete workspace `name` (WORKSPACE Delete). `false` when it is the
    /// last one.
    pub(crate) fn delete_workspace(&mut self, name: &str) -> bool {
        let index = self
            .cui
            .resolved()
            .switch_list()
            .iter()
            .position(|e| !e.is_separator() && e.name.eq_ignore_ascii_case(name));
        index.is_some_and(|index| self.remove_switch_entry(index))
    }

    /// Rename workspace `name` to `to`; it keeps its ID, its toolbars and
    /// whether it is in use. The new name, or `None` when `to` is empty or
    /// taken.
    pub(crate) fn rename_workspace(&mut self, name: &str, to: &str) -> Option<String> {
        let to = self.edit_cui(|user, resolved| ew::rename_workspace(user, resolved, name, to))?;
        if let Some(layout) = self.prefs.toolbar_layouts.remove(name) {
            self.prefs.toolbar_layouts.insert(to.clone(), layout);
        }
        if let Some(size) = self.prefs.toolbar_button_sizes.remove(name) {
            self.prefs.toolbar_button_sizes.insert(to.clone(), size);
        }
        if name.eq_ignore_ascii_case(&self.prefs.workspace) {
            self.prefs.workspace = to.clone();
            if self.cui_editor.is_none() {
                self.ribbon.current_workspace = to.clone();
                self.show_user_ribbon();
            }
        }
        self.save_config();
        Some(to)
    }

    /// Add to a list: a tool through its dialog, anything else picked from
    /// a list of all there are.
    fn ws_add(&mut self, name: String, which: WsList, at: Option<usize>) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let dialog = match which {
            WsList::OnSwitch => {
                state.ws_tool_at = Some((name, at));
                tool_dialog()
            }
            WsList::Panels => Dialog::Pick(PickInto::Side(name, PaletteSide::Right), None),
            _ => Dialog::Pick(PickInto::Workspace(name, which, at), None),
        };
        self.update_cui_editor(Msg::Dialog(Some(dialog)))
    }

    /// `id` into list `which` of workspace `name`: picked. One already
    /// there is only picked.
    pub(super) fn ws_put(&mut self, name: &str, which: WsList, at: Option<usize>, id: &str) {
        let resolved = self.cui.resolved();
        let there = resolved.workspace(name).and_then(|w| {
            let ids = ew::ref_ids(resolved, w, which);
            ids.iter().position(|have| have.eq_ignore_ascii_case(id))
        });
        match there {
            Some(index) => {
                self.set_ws_pick(Some(TreeTarget::WsItem(name.to_string(), which, index)))
            }
            None => self.ws_insert(name, which, at, id),
        }
    }

    /// Palette `id` to side `side` of workspace `name`: picked there.
    pub(super) fn ws_place_palette(&mut self, name: &str, side: PaletteSide, id: &str) {
        let found = self.cui.resolved().workspace(name).and_then(|w| {
            let panels = ew::panels_of(w);
            let index = panels.iter().position(|p| p.id.eq_ignore_ascii_case(id))?;
            let there = PaletteSide::of(&panels[index]) == side
                && panels[index].display == crate::ui::cui::Tristate::On;
            Some((index, there))
        });
        let Some((index, there)) = found else {
            return;
        };
        // One that is there already is only picked: it keeps its place.
        if !there {
            self.ws_set_side(name, index, Some(side));
        }
        if let Some(state) = self.cui_editor.as_mut() {
            state.open_ws.insert(side_key(name, side));
        }
        self.set_ws_pick(Some(TreeTarget::WsItem(
            name.to_string(),
            WsList::Panels,
            index,
        )));
    }

    /// Palette `index` of workspace `name` to `side`; `None`: a switch
    /// leaves it as it is.
    fn ws_set_side(&mut self, name: &str, index: usize, side: Option<PaletteSide>) {
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, name, |w| {
                ew::place_panel(w, index, side)
            })
        });
    }

    fn ws_insert(&mut self, name: &str, which: WsList, at: Option<usize>, id: &str) {
        if let Some(index) =
            self.edit_cui(|user, resolved| ew::insert_ref(user, resolved, name, which, at, id))
        {
            self.set_ws_pick(Some(TreeTarget::WsItem(name.to_string(), which, index)));
        }
    }

    /// OK in "Add workspace": a new workspace called `title`.
    pub(super) fn ws_add_workspace(&mut self, title: &str, at: Option<usize>) {
        let workspace = ew::new_workspace(self.cui.resolved(), title, keep_panels());
        if let Some(index) =
            self.edit_cui(|user, resolved| ew::add_workspace(user, resolved, workspace, at))
        {
            self.set_ws_pick(Some(TreeTarget::WsEntry(index)));
        }
    }

    /// An On Switch tool (from "Add OnSwitch tool", or dragged from the
    /// Command List onto a workspace's On Switch list): its command, a new
    /// one when the file has none that runs it.
    pub(super) fn ws_add_tool(
        &mut self,
        draft: ToolDraft,
        target: Option<TreeTarget>,
    ) -> Task<Message> {
        let at = match target {
            Some(TreeTarget::WsNode(name, WsList::OnSwitch)) => Some((name, None)),
            Some(TreeTarget::WsItem(name, WsList::OnSwitch, index)) => {
                Some((name, Some(index + 1)))
            }
            Some(_) => None,
            None => self.cui_editor.as_mut().and_then(|s| s.ws_tool_at.take()),
        };
        let Some((name, at)) = at else {
            return Task::none();
        };
        if draft.command.trim().is_empty() {
            return Task::none();
        }
        let tool = draft.tool();
        let index = self.edit_cui(|user, resolved| {
            let id = ew::command_for(user, resolved, &tool);
            ew::insert_ref(user, resolved, &name, WsList::OnSwitch, at, &id)
        });
        if let Some(index) = index {
            self.set_ws_pick(Some(TreeTarget::WsItem(name, WsList::OnSwitch, index)));
        }
        Task::none()
    }

    /// A row of the Workspaces page dragged onto another of its list takes
    /// its place.
    pub(super) fn ws_move_row(&mut self, from: TreeTarget, to: TreeTarget) {
        match (from, to) {
            (TreeTarget::WsEntry(from), TreeTarget::WsEntry(to)) => {
                if let Some(at) =
                    self.edit_cui(|user, resolved| ew::move_entry(user, resolved, from, to))
                {
                    self.set_ws_pick(Some(TreeTarget::WsEntry(at)));
                }
            }
            (TreeTarget::WsItem(name, which, from), TreeTarget::WsItem(to_name, to_which, to))
                if name.eq_ignore_ascii_case(&to_name) && which == to_which =>
            {
                if let Some(at) = self
                    .edit_cui(|user, resolved| ew::move_ref(user, resolved, &name, which, from, to))
                {
                    self.set_ws_pick(Some(TreeTarget::WsItem(name, which, at)));
                }
            }
            _ => {}
        }
    }

    /// The typed property takes effect.
    pub(super) fn commit_ws_draft(&mut self) {
        let Some((field, text)) = self.cui_editor.as_mut().and_then(|s| s.ws_draft.take()) else {
            return;
        };
        let Some(pick) = self.ws_pick() else {
            return;
        };
        let number = text.trim().parse::<f32>().ok();
        match (field, &pick) {
            (WsField::Name, TreeTarget::WsEntry(_)) => {
                let Some(name) = self.ws_picked_name() else {
                    return;
                };
                if let Some(to) = self.rename_workspace(&name, &text) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        let (old, new) = (fold_key(&name, None), fold_key(&to, None));
                        if state.open_ws.remove(&old) {
                            state.open_ws.insert(new);
                        }
                    }
                }
            }
            (WsField::Description, TreeTarget::WsEntry(_)) => {
                let text = text.trim().to_string();
                self.ws_change(|w| {
                    // The shipped one, shown translated, stays as it is.
                    if text != crate::ui::cui::workspace_description(w) {
                        w.description = text;
                    }
                });
            }
            (
                WsField::Row | WsField::Column | WsField::X | WsField::Y,
                TreeTarget::WsItem(name, WsList::Toolbars, index),
            ) => {
                let Some(value) = number else {
                    return;
                };
                let index = *index;
                let name = name.clone();
                self.edit_cui(|user, resolved| {
                    crate::ui::cui::edit::edit_workspace(user, resolved, &name, |w| {
                        if let Some(bar) = w.toolbars.get_mut(index) {
                            match field {
                                WsField::Row => bar.row = value.max(0.0) as u16,
                                WsField::Column => bar.offset = value,
                                WsField::X => bar.x = value,
                                _ => bar.y = value,
                            }
                        }
                    })
                });
            }
            (_, TreeTarget::WsItem(name, WsList::Panels, index)) => {
                let (name, index) = (name.clone(), *index);
                let text = text.trim().to_string();
                self.edit_cui(|user, resolved| {
                    crate::ui::cui::edit::edit_workspace(user, resolved, &name, |w| {
                        let Some(panel) = ew::panel_mut(w, index) else {
                            return;
                        };
                        let id = panel.id.clone();
                        // Group and place are counted from 1 on the page.
                        if matches!(field, WsField::Group | WsField::Place) {
                            let Some(typed) = text.parse::<u32>().ok().map(|n| n.saturating_sub(1))
                            else {
                                return;
                            };
                            let (group, _) = ew::palette_place(w, &id).unwrap_or_default();
                            match field {
                                // Into another group: at its bottom.
                                WsField::Group => ew::move_palette(w, &id, typed, u32::MAX),
                                _ => ew::move_palette(w, &id, group, typed),
                            }
                            return;
                        }
                        // A palette's positions and sizes are whole pixels.
                        let number = number.map(f32::round);
                        match field {
                            WsField::DockWidth => panel.dock_width = number,
                            WsField::DockHeight => panel.dock_height = number,
                            WsField::FloatLeft => panel.float_x = number,
                            WsField::FloatTop => panel.float_y = number,
                            WsField::FloatWidth => panel.float_width = number,
                            WsField::FloatHeight => panel.float_height = number,
                            _ => {}
                        }
                    })
                });
            }
            _ => {}
        }
    }

    /// Change the workspace the picked row belongs to.
    fn ws_change(&mut self, change: impl FnOnce(&mut crate::ui::cui::Workspace)) {
        let Some(name) = self.ws_picked_name() else {
            return;
        };
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, &name, change)
        });
    }

    /// A list property of the picked row.
    fn ws_set(&mut self, edit: WsEdit) {
        let pick = self.ws_pick();
        if let Some(state) = self.cui_editor.as_mut() {
            state.list = None;
        }
        match (edit, pick) {
            (WsEdit::Display(on), Some(TreeTarget::WsEntry(index))) => {
                self.edit_cui(|user, resolved| ew::set_entry_display(user, resolved, index, on));
            }
            (WsEdit::Display(on), Some(TreeTarget::WsItem(name, which, index))) => {
                self.edit_cui(|user, resolved| {
                    ew::set_ref_shown(user, resolved, &name, which, index, on)
                });
            }
            (WsEdit::Default(on), Some(TreeTarget::WsEntry(_))) => {
                if let Some(name) = self.ws_picked_name() {
                    self.edit_cui(|user, resolved| ew::set_default(user, resolved, &name, on));
                }
            }
            (WsEdit::Menubar(value), _) => self.ws_change(|w| w.menubar = value),
            (WsEdit::Ribbon(value), _) => self.ws_change(|w| w.ribbon = value),
            (WsEdit::Qat(value), _) => self.ws_change(|w| w.qat = value),
            (WsEdit::Size(size), _) => {
                if let Some(name) = self.ws_picked_name() {
                    self.prefs.toolbar_button_sizes.remove(&name);
                }
                self.ws_change(|w| w.button_size = size);
            }
            (WsEdit::RefId(id), Some(TreeTarget::WsItem(name, which, index))) => {
                self.edit_cui(|user, resolved| {
                    ew::set_ref_id(user, resolved, &name, which, index, &id)
                });
            }
            (WsEdit::ToolbarPos(pos), Some(TreeTarget::WsItem(name, WsList::Toolbars, index))) => {
                self.edit_cui(|user, resolved| {
                    crate::ui::cui::edit::edit_workspace(user, resolved, &name, |w| {
                        if let Some(bar) = w.toolbars.get_mut(index) {
                            bar.pos = pos;
                        }
                    })
                });
            }
            (
                WsEdit::PanelDisplay(value),
                Some(TreeTarget::WsItem(name, WsList::Panels, index)),
            ) => {
                self.ws_panel(&name, index, |p| p.display = value);
            }
            (WsEdit::SideFront(id), Some(TreeTarget::WsSide(name, side))) => {
                self.ws_side(&name, side, |s| s.active = id);
            }
            (WsEdit::SideFold(fold), Some(TreeTarget::WsSide(name, side))) => {
                self.ws_side(&name, side, |s| s.collapse = fold.key().to_string());
            }
            (WsEdit::PanelState(value), Some(TreeTarget::WsItem(name, WsList::Panels, index))) => {
                self.ws_panel(&name, index, |p| {
                    p.state = value;
                    // A docked panel joins its side's stack.
                    match value {
                        Some(crate::ui::cui::PanelState::Left) if p.stack.is_empty() => {
                            p.stack = crate::ui::cui::palette_layout::LEFT_STACK.into()
                        }
                        Some(crate::ui::cui::PanelState::Right) if p.stack.is_empty() => {
                            p.stack = crate::ui::cui::palette_layout::RIGHT_STACK.into()
                        }
                        _ => {}
                    }
                    if value.is_some() && p.display == Tristate::Keep {
                        p.display = Tristate::On;
                    }
                });
            }
            _ => {}
        }
    }

    fn ws_panel(
        &mut self,
        name: &str,
        index: usize,
        change: impl FnOnce(&mut crate::ui::cui::WsPanel),
    ) {
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, name, |w| {
                if let Some(panel) = ew::panel_mut(w, index) {
                    change(panel);
                }
            })
        });
    }

    /// Change docked side `side`'s settings in workspace `name`.
    fn ws_side(
        &mut self,
        name: &str,
        side: crate::ui::cui::edit_workspace::PaletteSide,
        change: impl FnOnce(&mut crate::ui::cui::WsStack),
    ) {
        let Some(stack) = side.stack() else {
            return;
        };
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, name, |w| {
                change(ew::stack_mut(w, stack));
            })
        });
    }

    /// The list a picked row of the Workspaces page belongs to, for the
    /// "Add tool" dialog's OK.
    pub(super) fn ws_tool_target(&self) -> Option<TreeTarget> {
        let (name, which, index) = picked_list(self.ws_pick().as_ref())?;
        (which == WsList::OnSwitch).then_some(match index {
            Some(index) => TreeTarget::WsItem(name, which, index),
            None => TreeTarget::WsNode(name, which),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cui::workspace::SEPARATOR;

    fn editor(app: &mut OpenCADStudio, m: Msg) {
        let _ = app.update(Message::Cui(crate::ui::cui::Msg::Editor(Box::new(m))));
    }

    fn ws(app: &mut OpenCADStudio, e: WsEdit) {
        editor(app, Msg::Ws(e));
    }

    fn open() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        editor(
            &mut app,
            Msg::Tab(crate::ui::window::cui_editor::Tab::Workspaces),
        );
        app
    }

    fn names(app: &OpenCADStudio) -> Vec<String> {
        app.cui
            .resolved()
            .switch_list()
            .into_iter()
            .map(|e| e.name)
            .collect()
    }

    #[test]
    fn append_workspace_and_separator_then_apply() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        editor(
            &mut app,
            Msg::Dialog(Some(Dialog::Title(
                crate::ui::window::cui_editor::TitleFor::Workspace(None),
                String::new(),
            ))),
        );
        editor(&mut app, Msg::DialogTitle("Test".into()));
        editor(&mut app, Msg::DialogOk);
        ws(&mut app, WsEdit::AddSeparator(None));
        editor(&mut app, Msg::Apply);
        let list = names(&app);
        assert_eq!(
            list[list.len() - 2..],
            ["Test".to_string(), SEPARATOR.to_string()]
        );
        assert_eq!(app.cui.resolved().workspace("Test").unwrap().id, "wsTest");
    }

    #[test]
    fn a_workspace_is_renamed_and_deleted_after_asking() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = open();
        let index = names(&app).iter().position(|n| n == "Classic").unwrap();
        ws(&mut app, WsEdit::Select(TreeTarget::WsEntry(index)));
        ws(&mut app, WsEdit::Draft(WsField::Name, "Bars".into()));
        ws(&mut app, WsEdit::Commit);
        editor(&mut app, Msg::Apply);
        assert!(names(&app).contains(&"Bars".to_string()));
        assert_eq!(
            app.cui.resolved().workspace("Bars").unwrap().id,
            "wsClassic"
        );
        ws(&mut app, WsEdit::Delete(index));
        assert!(matches!(
            app.cui_editor.as_ref().unwrap().dialog,
            Some(Dialog::ConfirmWorkspace(_))
        ));
        ws(&mut app, WsEdit::DeleteAnswer(true));
        editor(&mut app, Msg::Apply);
        assert!(app.cui.resolved().workspace("Bars").is_none());
        assert!(!names(&app).contains(&"Classic".to_string()));
    }
}
