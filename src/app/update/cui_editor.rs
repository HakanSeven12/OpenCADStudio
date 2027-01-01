//! The Customize window: its edits, made on a working copy of the
//! customization (and of the toolbar layouts) that Apply and OK put in
//! effect and keep in the user's customization file.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit::{self, EditError};
use crate::ui::cui::partial_move::What;
use crate::ui::cui::{partial, ControlKind, CuiFile, Image, Toolbar, ToolbarItem};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::mouse::{MouseEdit, Place};
use crate::ui::window::cui_editor::pick;
use crate::ui::window::cui_editor::tree::menu_key;
use crate::ui::window::cui_editor::workspaces::WsEdit;
use crate::ui::window::cui_editor::{
    Dialog, Draft, Drag, LoadedFile, Msg, Node, Then, TitleFor, ToolDraft, ToolField, TreeTarget,
};

/// Tool image's grid scrolled to its picked icon, once drawn.
pub(super) fn reveal_picked_icon() -> Task<Message> {
    crate::ui::kit::reveal_picked(crate::ui::window::cui_editor::picture::PIC_GRID_ID)
}

/// The tool dialog's image button: the picture dialog opens on the tool's
/// images, and goes back to the tool dialog when it closes.
fn pick_tool_image(state: &mut crate::ui::window::cui_editor::State) {
    if let Some(back @ (Dialog::Tool { .. } | Dialog::NewTool { .. } | Dialog::Mouse { .. })) =
        state.dialog.take()
    {
        let (small, large) = match &back {
            Dialog::Tool { draft, .. }
            | Dialog::NewTool { draft, .. }
            | Dialog::Mouse { draft, .. } => {
                (draft.small.clone(), draft.large_or_small().to_string())
            }
            _ => Default::default(),
        };
        state.dialog = Some(Dialog::Picture(Box::new(
            crate::ui::window::cui_editor::picture::PicDraft::for_new_tool(&small, &large, back),
        )));
    } else {
        state.dialog = None;
    }
}

/// An edit of the open dialog: shown, moved by its head, or its fields.
fn dialog_edit(state: &mut crate::ui::window::cui_editor::State, msg: Msg) {
    match msg {
        Msg::Dialog(dialog) => {
            state.tree_menu = None;
            state.list = None;
            if dialog == Some(Dialog::Manage) {
                state.manage = Default::default();
            }
            state.dialog = dialog;
            state.dialog_search.clear();
            state.dialog_scroll = 0.0;
            state.dialog_at = iced::Vector::ZERO;
            state.dialog_grab = None;
        }
        Msg::DialogGrab => state.dialog_grab = Some(None),
        Msg::DialogMove(at) => {
            if let Some(last) = state.dialog_grab.as_mut() {
                // The pointer's moves are only heard over the window,
                // so the head under it stays inside.
                if let Some(from) = *last {
                    state.dialog_at += at - from;
                }
                *last = Some(at);
            }
        }
        Msg::DialogDrop => state.dialog_grab = None,
        Msg::DialogTitle(text) => {
            if let Some(Dialog::Title(_, title)) = state.dialog.as_mut() {
                *title = text;
            }
        }
        Msg::DialogScroll(offset) => state.dialog_scroll = offset,
        Msg::DialogPicked(id) => {
            if let Some(Dialog::Pick(_, picked)) = state.dialog.as_mut() {
                *picked = Some(id);
            }
        }
        Msg::DialogCreate(on) => {
            if let Some(
                Dialog::Tool {
                    create,
                    picked,
                    draft,
                    ..
                }
                | Dialog::NewTool {
                    create,
                    picked,
                    draft,
                    ..
                }
                | Dialog::Mouse {
                    create,
                    picked,
                    draft,
                    ..
                },
            ) = state.dialog.as_mut()
            {
                *create = on;
                // The picked tool's text, now to edit into a new one.
                if on && *draft == ToolDraft::default() {
                    if let Some(picked) = picked {
                        *draft = picked.clone();
                        // The picture it shows, kept to edit too.
                        draft.small = crate::ui::window::cui_editor::tools::shown_image(picked);
                        if picked.large.trim().is_empty() {
                            draft.large.clear();
                        }
                    }
                }
            }
        }
        Msg::DialogPick(tool, from) => match state.dialog.as_mut() {
            Some(Dialog::Tool {
                picked, toolbox, ..
            }) => {
                *picked = Some(tool);
                *toolbox = from;
            }
            Some(Dialog::NewTool { picked, .. } | Dialog::Mouse { picked, .. }) => {
                *picked = Some(tool)
            }
            _ => {}
        },
        Msg::DialogField(field, text) => {
            if let Some(
                Dialog::Tool { draft, .. }
                | Dialog::NewTool { draft, .. }
                | Dialog::Mouse { draft, .. },
            ) = state.dialog.as_mut()
            {
                match field {
                    ToolField::Title => draft.title = text,
                    ToolField::Help => draft.help = text,
                    ToolField::Command => draft.command = text,
                    ToolField::Image => {
                        draft.small = text;
                        draft.large.clear();
                    }
                    ToolField::SmallImage => {
                        // The large one keeps its picture.
                        if draft.large.trim().is_empty() {
                            draft.large = draft.small.clone();
                        }
                        draft.small = text;
                    }
                    ToolField::LargeImage => draft.large = text,
                }
            }
        }
        _ => {}
    }
}

fn error_text(error: EditError) -> String {
    match error {
        EditError::BadTitle => crate::tr!("cui", "bad-title"),
        EditError::AliasTaken => crate::tr!("cui", "alias-taken"),
        EditError::Shipped => crate::tr!("cui", "shipped"),
        EditError::NameTaken => crate::tr!("cui", "ws-name-taken"),
        EditError::LastWorkspace => crate::tr!("cui", "ws-last"),
        EditError::NotEmpty => crate::tr!("cui", "toolbox-not-empty"),
        EditError::InUse(places) => crate::tr!("cui", "tool-in-use", places = places.join(", ")),
        EditError::Missing => String::new(),
    }
}

impl OpenCADStudio {
    /// Run `change` on the user's customization file; on success keep it
    /// (in the window's working copy while it is open, see
    /// [`Self::with_cui_draft`]; else in effect and written), else say why
    /// in the window.
    pub(in crate::app) fn edit_cui<T>(
        &mut self,
        change: impl FnOnce(&mut CuiFile, &CuiFile) -> Result<T, EditError>,
    ) -> Option<T> {
        let mut user = self.cui.user().clone();
        match change(&mut user, self.cui.resolved()) {
            Ok(value) => {
                // In the Customize window what is changed of a partial
                // file is kept in that file.
                if self.cui_editor.is_some() && !self.cui.partials().is_empty() {
                    let mut partials = self.cui.partials().to_vec();
                    crate::ui::cui::partial::settle(
                        self.cui.main(),
                        self.cui.user(),
                        self.cui.resolved(),
                        &mut user,
                        &mut partials,
                    );
                    self.cui.set_edited(user, partials);
                } else {
                    self.cui.set_user(user);
                }
                match self.cui_editor.as_mut() {
                    Some(state) => state.error = None,
                    None => {
                        self.cui_changed();
                        self.save_cui_user();
                    }
                }
                Some(value)
            }
            Err(error) => {
                self.cui_edit_failed(error);
                None
            }
        }
    }

    /// Say in the window why an edit was refused.
    fn cui_edit_failed(&mut self, error: EditError) {
        if let Some(state) = self.cui_editor.as_mut() {
            let text = error_text(error);
            state.error = (!text.is_empty()).then_some(text);
        }
    }

    /// Run a toolbox edit on the user's and the partial files, as
    /// [`Self::edit_cui`] does on the user's: the partial files it changes
    /// are written on Apply.
    pub(in crate::app) fn edit_toolboxes<T>(
        &mut self,
        change: impl FnOnce(crate::ui::cui::edit_toolbox::Files<'_>, &CuiFile) -> Result<T, EditError>,
    ) -> Option<T> {
        let mut user = self.cui.user().clone();
        let mut partials = self.cui.partials().to_vec();
        let result = change(
            crate::ui::cui::edit_toolbox::Files {
                user: &mut user,
                partials: &mut partials,
            },
            self.cui.resolved(),
        );
        match result {
            Ok(value) => {
                self.cui.set_edited(user, partials);
                match self.cui_editor.as_mut() {
                    Some(state) => state.error = None,
                    None => {
                        self.cui_changed();
                        self.save_cui_user();
                        self.save_cui_partials();
                    }
                }
                Some(value)
            }
            Err(error) => {
                self.cui_edit_failed(error);
                None
            }
        }
    }

    /// A new toolbar (`toolbar`) or menu titled `title` in the partial
    /// file of `group`: shown and picked.
    pub(super) fn cui_append_in_partial(&mut self, group: &str, title: &str, toolbar: bool) {
        let made = self.edit_toolboxes(|files, resolved| {
            let file = files.partial(group)?;
            if toolbar {
                edit::append_toolbar(file, resolved, title)
            } else {
                edit::append_menu(file, resolved, title)
            }
        });
        let Some(alias) = made.map(|alias| crate::ui::cui::merge::group_alias(group, &alias))
        else {
            return;
        };
        if toolbar {
            self.show_toolbar(&alias, None);
            self.save_config();
        }
        if let Some(state) = self.cui_editor.as_mut() {
            if toolbar {
                state.open.insert(alias.clone());
                state.toolbar = Some(alias);
                state.item = None;
            } else {
                state.menu = Some((alias, Vec::new()));
            }
        }
    }

    /// Write the loaded partial files (a toolbox edit changes them).
    pub(in crate::app) fn save_cui_partials(&mut self) {
        let saved = crate::ui::cui::store::save_loaded(&self.cui);
        self.note_cui_save(saved);
    }

    /// Say so when a customization file could not be written.
    pub(in crate::app) fn note_cui_save(&mut self, saved: Result<(), String>) {
        if let Err(error) = saved {
            self.command_line
                .push_error(&crate::tr!("cui", "save-failed", error = error));
        }
    }

    /// Write the user's customization file.
    pub(in crate::app) fn save_cui_user(&mut self) {
        let saved = crate::ui::cui::store::save_user(self.cui.user());
        self.note_cui_save(saved);
    }

    /// An edit of the Customize window is running on its working copy:
    /// nothing is put in effect or written meanwhile.
    pub(in crate::app) fn cui_drafting(&self) -> bool {
        self.cui_editor.as_ref().is_some_and(|state| state.drafting)
    }

    /// Swap the window's working copy with what is in effect.
    fn swap_cui_draft(&mut self, draft: &mut Draft) {
        std::mem::swap(&mut self.cui, &mut draft.cui);
        std::mem::swap(&mut self.prefs.toolbar_layouts, &mut draft.layouts);
        std::mem::swap(&mut self.prefs.toolbar_button_sizes, &mut draft.sizes);
    }

    /// Run `edit` on the window's working copy: swapped in for what is in
    /// effect while it runs, so the window's edits read and change the
    /// customization and the toolbar layouts as ever, and swapped out after.
    pub(in crate::app) fn with_cui_draft<T>(&mut self, edit: impl FnOnce(&mut Self) -> T) -> T {
        let Some(mut draft) = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.take())
        else {
            // No window, or an edit already running on the working copy.
            return edit(self);
        };
        self.swap_cui_draft(&mut draft);
        if let Some(state) = self.cui_editor.as_mut() {
            state.drafting = true;
        }
        let out = edit(self);
        self.swap_cui_draft(&mut draft);
        if let Some(state) = self.cui_editor.as_mut() {
            state.drafting = false;
            state.draft = Some(draft);
        }
        out
    }

    /// The window has changes that are not in effect yet.
    pub(in crate::app) fn cui_draft_changed(&self) -> bool {
        self.cui_editor.as_ref().is_some_and(|state| {
            // A typed value waiting for Enter: Apply takes it.
            state.ws_draft.is_some()
                || state.ribbon_draft.is_some()
                || !state.import_keys.is_empty()
                || !state.import_aliases.is_empty()
        }) || self.cui_copy_changed()
            || self.cui_pages_changed()
    }

    /// The window's working copy differs from what is in effect.
    fn cui_copy_changed(&self) -> bool {
        let draft = self
            .cui_editor
            .as_ref()
            .and_then(|state| state.draft.as_ref());
        draft.is_some_and(|draft| {
            draft.cui.user() != self.cui.user()
                || draft.cui.partials() != self.cui.partials()
                || draft.cui.origins() != self.cui.origins()
                || draft.layouts != self.prefs.toolbar_layouts
                || draft.sizes != self.prefs.toolbar_button_sizes
        })
    }

    /// Apply: what the window changed goes in effect, and is written. `None`
    /// when a key or an alias is used twice: nothing is applied, and the
    /// window says which.
    fn apply_cui_draft(&mut self) -> Option<Task<Message>> {
        if !self.cui_draft_changed() {
            return Some(Task::none());
        }
        if self.refuse_used_twice() {
            return None;
        }
        // The working copy first, so a key can go to a command made in it.
        let (mut keys, aliases) = self.cui_page_edits();
        let shown = if self.cui_copy_changed() {
            self.apply_cui_copy(&mut keys)
        } else {
            Task::none()
        };
        self.take_in_page_edits(&keys, &aliases);
        if let Some(state) = self.cui_editor.as_mut() {
            let keys = std::mem::take(&mut state.import_keys);
            let aliases = std::mem::take(&mut state.import_aliases);
            self.take_in_keys(&keys);
            self.take_in_aliases(&aliases);
        }
        self.reload_cui_keys_and_aliases();
        self.show_applied_cui();
        Some(shown)
    }

    /// The working copy goes in effect, and is written. `keys`, about to be
    /// applied, follow the commands it renames.
    fn apply_cui_copy(
        &mut self,
        keys: &mut std::collections::BTreeMap<String, String>,
    ) -> Task<Message> {
        let mut shown = Task::none();
        let Some(mut draft) = self
            .cui_editor
            .as_ref()
            .and_then(|state| state.draft.clone())
        else {
            return shown;
        };
        if self.prefs.ws_autosave {
            self.keep_live_palettes(&mut draft.cui);
        }
        let user_changed = draft.cui.user() != self.cui.user();
        let partials_changed = draft.cui.partials() != self.cui.partials()
            || draft.cui.origins() != self.cui.origins();
        let current = |app: &Self| {
            let name = app.workspace_name();
            app.cui.resolved().workspace(&name).cloned()
        };
        let before = current(self);
        let old_user = self.cui.user().clone();
        let same_sizes = draft.sizes == self.prefs.toolbar_button_sizes;
        self.cui = draft.cui;
        self.prefs.toolbar_layouts = draft.layouts;
        self.prefs.toolbar_button_sizes = draft.sizes;
        self.cui_changed();
        if user_changed {
            self.keys_follow_names(&old_user, keys);
            self.save_cui_user();
        }
        if partials_changed {
            self.save_cui_partials();
        }
        // The workspace in use, changed, shows as it is now defined (its
        // toolbars too); its On Switch commands do not run.
        let after = current(self);
        if let (Some(after), true) = (&after, before != after) {
            if before.as_ref().is_none_or(|b| b.toolbars != after.toolbars) {
                self.prefs.toolbar_layouts.remove(&after.name);
            }
            // So does its button size, unless this session's was edited.
            if same_sizes
                && before
                    .as_ref()
                    .is_some_and(|b| b.button_size != after.button_size)
            {
                self.prefs.toolbar_button_sizes.remove(&after.name);
            }
            let closed = match &before {
                Some(before) => self.close_unnamed_palettes(before, after),
                None => Task::none(),
            };
            shown = Task::batch([closed, self.set_workspace(&after.name)]);
        }
        self.save_config();
        shown
    }

    /// Apply, for what acts on the customization in effect: with the window
    /// closed there is nothing to do. False when it could not be applied (see
    /// [`Self::apply_cui_draft`]).
    pub(in crate::app) fn apply_open_customize(&mut self) -> bool {
        if self.cui_editor.is_none() {
            return true;
        }
        // A property typed and not entered counts as entered.
        self.with_cui_draft(|app| {
            app.commit_ribbon_draft();
            app.commit_ws_draft();
        });
        self.apply_cui_draft().is_some()
    }

    /// What was changed in effect, just after an Apply, shows in the
    /// window: its working copy starts again from it.
    pub(in crate::app) fn show_applied_cui(&mut self) {
        if let Some(state) = self.cui_editor.as_mut() {
            state.draft = Some(Draft {
                cui: self.cui.clone(),
                layouts: self.prefs.toolbar_layouts.clone(),
                sizes: self.prefs.toolbar_button_sizes.clone(),
            });
        }
    }

    /// Ask `dialog` in the Customize window.
    pub(in crate::app) fn ask_in_customize(&mut self, dialog: Dialog) {
        if let Some(state) = self.cui_editor.as_mut() {
            dialog_edit(state, Msg::Dialog(Some(dialog)));
        }
    }

    /// Close the window; edits not applied are dropped.
    fn close_cui_editor(&mut self) -> Task<Message> {
        // It opens on the same page next time.
        if let Some(state) = self.cui_editor.take() {
            let page = state.node.key();
            if self.prefs.cui_page != page {
                self.prefs.cui_page = page.to_string();
                self.save_config();
            }
        }
        self.update(Message::CloseModal)
    }

    /// The picked toolbar and item.
    fn cui_pick(&self) -> (Option<String>, Option<usize>) {
        self.cui_editor
            .as_ref()
            .map_or((None, None), |s| (s.toolbar.clone(), s.item))
    }

    /// The picked item, changed by `change`.
    pub(super) fn edit_picked_item(&mut self, change: impl FnOnce(&mut ToolbarItem)) {
        let (Some(alias), Some(index)) = self.cui_pick() else {
            return;
        };
        let Some(mut item) = self
            .cui
            .resolved()
            .toolbar(&alias)
            .and_then(|t| t.items.get(index).cloned())
        else {
            return;
        };
        change(&mut item);
        self.edit_cui(|user, resolved| edit::set_item(user, resolved, &alias, index, item));
    }

    /// The picked toolbar's properties, changed by `change`.
    fn edit_picked_toolbar(&mut self, change: impl FnOnce(&mut Toolbar)) {
        let (Some(alias), _) = self.cui_pick() else {
            return;
        };
        let Some(mut props) = self.cui.resolved().toolbar(&alias).cloned() else {
            return;
        };
        change(&mut props);
        let mut new_alias = props.alias.clone();
        let of_partial = self.cui.from_partial(&alias);
        if !new_alias.eq_ignore_ascii_case(&alias) {
            // A layout still the file's default is stored first, so the
            // rename below reaches it.
            let _ = self.toolbar_layout_mut();
        }
        // A partial file's gets its new alias in that file.
        let done = if of_partial && !new_alias.eq_ignore_ascii_case(&alias) {
            self.edit_toolboxes(|files, resolved| {
                partial::rename_toolbar(files, resolved, &alias, &new_alias)
            })
            .map(|named| new_alias = named)
        } else {
            self.edit_cui(|user, resolved| edit::set_toolbar(user, resolved, &alias, &props))
        };
        if done.is_some() {
            if let Some(state) = self.cui_editor.as_mut() {
                if !new_alias.eq_ignore_ascii_case(&alias) {
                    state.open.remove(&alias);
                    state.open.insert(new_alias.clone());
                    // Shown under its old alias: shown under the new one.
                    for layout in self.prefs.toolbar_layouts.values_mut() {
                        for (shown, _) in &mut layout.shown {
                            if shown.eq_ignore_ascii_case(&alias) {
                                *shown = new_alias.clone();
                            }
                        }
                    }
                }
                state.toolbar = Some(new_alias);
                state.alias_draft = None;
            }
        }
    }

    /// Put `item` after the picked item (at the end without one), and pick it.
    fn append_item(&mut self, item: ToolbarItem) {
        let (Some(alias), picked) = self.cui_pick() else {
            return;
        };
        let at = picked.map_or(usize::MAX, |index| index + 1);
        if let Some(index) =
            self.edit_cui(|user, resolved| edit::insert_item(user, resolved, &alias, at, item))
        {
            if let Some(state) = self.cui_editor.as_mut() {
                state.open.insert(alias);
                state.item = Some(index);
            }
        }
    }

    pub(in crate::app) fn update_cui_editor(&mut self, msg: Msg) -> Task<Message> {
        // Every click ends with one: with nothing held it changes nothing.
        let held = self.cui_editor.as_ref().is_some_and(|s| s.drag.is_some());
        if matches!(msg, Msg::DragEnd) && !held {
            return Task::none();
        }
        // Another page or row picked shows another preview: it starts at its
        // left end, without the left fade (a preview that fits reports no
        // scroll, so the old offset would keep it).
        let shown = |app: &Self| {
            app.cui_editor.as_ref().map(|state| {
                let ribbon = match &state.ribbon_pick {
                    // A panel on a tab, a part of a panel: the same preview.
                    Some(TreeTarget::RibbonTabPanel(alias, _)) => {
                        Some(TreeTarget::RibbonTab(alias.clone()))
                    }
                    Some(TreeTarget::PanelPart(alias, _)) => {
                        Some(TreeTarget::RibbonPanel(alias.clone()))
                    }
                    other => other.clone(),
                };
                (state.node, ribbon, state.toolbar.clone())
            })
        };
        // The row picked in the tree.
        let picked = |app: &Self| {
            app.cui_editor.as_ref().map(|state| {
                (
                    (state.toolbar.clone(), state.item, state.menu.clone()),
                    (
                        state.qat_item,
                        state.ws_pick.clone(),
                        state.mouse_pick.clone(),
                    ),
                    (state.ribbon_pick.clone(), state.tools_pick.clone()),
                    // The picked key.
                    app.shortcut_editor.shortcut_selected,
                )
            })
        };
        // What the right column lists.
        let listed = |app: &Self| app.cui_editor.as_ref().map(|state| pick::column_of(state));
        // What the search above the tree looks for: the parts of the page.
        let part = |app: &Self| {
            app.cui_editor.as_ref().map(|state| {
                (
                    state.toolbar.clone(),
                    state.menu.clone(),
                    state.qat_item,
                    (state.ws_pick.clone(), state.mouse_pick.clone()),
                    (state.ribbon_pick.clone(), state.lisp_pick.clone()),
                )
            })
        };
        let before_part = part(self);
        let before_tab = self.cui_editor.as_ref().map(|s| s.node.tab());
        // A right-click picks a row in view, another page keeps its search.
        let keeps_search = matches!(msg, Msg::TreeMenu(_) | Msg::MoreMenu(..) | Msg::Tab(_));
        let reveals = matches!(msg, Msg::Reveal(_) | Msg::OpenTabPanel(..) | Msg::BackToTab);
        let before = shown(self);
        let before_list = listed(self);
        let before_pick = picked(self);
        let next = self.row_after_delete(&msg);
        let mut task = self.update_cui_editor_msg(msg);
        // The picked row was deleted: on with the next, which may be picked
        // by the same place.
        let next = next.filter(|_| picked(self) != before_pick);
        let deleted = next.is_some();
        if let Some(next) = next {
            task = Task::batch([task, self.pick_as_pressed(next)]);
        }
        let pressed = self.cui_editor.as_ref().is_none_or(|s| s.row_pressed);
        if !pressed {
            // A tree row made or moved is the one picked now: the file or
            // toolbox picked before it is not.
            if let (Some(before), Some(now)) = (&before_pick, picked(self)) {
                let made = (&before.0, &before.1, &before.2 .0) != (&now.0, &now.1, &now.2 .0)
                    && (now.0 .0.is_some()
                        || now.0 .2.is_some()
                        || now.1 .0.is_some()
                        || now.1 .1.is_some()
                        || now.1 .2.is_some()
                        || now.2 .0.is_some());
                if let Some(state) = self.cui_editor.as_mut().filter(|_| made) {
                    state.command_pick = None;
                    if state.tools_pick == before.2 .1 {
                        state.tools_pick = None;
                    }
                }
            }
        }
        let moved = deleted || picked(self) != before_pick;
        if moved {
            self.cui_pick_moved();
        }
        self.with_cui_draft(Self::show_cui_long_text);
        if !matches!(
            listed(self),
            None | Some(pick::Column::Hint | pick::Column::None)
        ) && listed(self) != before_list
        {
            // Another list there: from its top, then to what is lit.
            if let Some(state) = self.cui_editor.as_mut() {
                state.item_search.clear();
            }
            let top = self.command_list_to_top();
            let lit = if listed(self) == Some(pick::Column::Commands) {
                self.with_cui_draft(Self::reveal_tool)
            } else {
                self.with_cui_draft(Self::reveal_item)
            };
            task = Task::batch([task, top.chain(lit)]);
        } else if moved {
            // The same list: to what the row picked now stands for.
            task = Task::batch([task, self.with_cui_draft(Self::reveal_item)]);
        }
        if !pressed && !deleted && !keeps_search && part(self) != before_part {
            if let Some(state) = self.cui_editor.as_mut() {
                let tab = state.node.tab();
                if state.tree_searching() && (reveals || before_tab == Some(tab)) {
                    // What was just made, or opened from elsewhere, shows,
                    // whatever was searched for.
                    state.set_tree_search(tab, String::new());
                    task = task.chain(crate::ui::kit::reveal_picked(
                        crate::ui::window::cui_editor::tree::TREE_ID,
                    ));
                }
            }
        }
        if !pressed && moved {
            // What was just made or moved: in view, its command lit.
            let row = self.with_cui_draft(Self::show_picked_row);
            let command = self.with_cui_draft(Self::reveal_tool);
            task = Task::batch([task, row, command]);
        }
        use crate::ui::window::cui_editor::PREVIEW_ID;
        // What is picked in the tree comes in view in the preview.
        let picked = crate::ui::kit::show_picked_target(
            PREVIEW_ID,
            crate::ui::style::kit_metrics::CUI_FADE_W,
        );
        if shown(self) == before {
            return if moved {
                Task::batch([task, picked])
            } else {
                task
            };
        }
        let start = iced::widget::operation::scroll_to(
            iced::widget::Id::new(PREVIEW_ID),
            iced::widget::scrollable::AbsoluteOffset {
                x: Some(0.0),
                y: None,
            },
        );
        Task::batch([task, start.chain(picked)])
    }

    /// The editor of a description or help text holds the one the
    /// properties show now.
    pub(super) fn show_cui_long_text(&mut self) {
        use crate::ui::window::cui_editor::{ribbon, workspaces};
        let resolved = self.cui.resolved();
        let Some(state) = self.cui_editor.as_ref() else {
            return;
        };
        let command = self.picked_command_id();
        let text = match (&command, &state.ws_pick) {
            (None, Some(TreeTarget::WsEntry(index))) if state.node == Node::Workspaces => {
                workspaces::entry_workspace(resolved, *index)
                    .and_then(|name| resolved.workspace(&name))
                    .map(|w| workspaces::shown_description(state, w))
            }
            (Some(id), _) => resolved
                .command(id)
                .map(|c| ribbon::shown_help(state, &c.help).to_string()),
            _ => None,
        };
        let Some(text) = text.filter(|t| t.trim() != state.long_text.text().trim()) else {
            return;
        };
        if let Some(state) = self.cui_editor.as_mut() {
            use iced::widget::text_editor::{Content, Cursor, Position};
            state.long_text = Content::with_text(&text);
            // The caret at the end. Placed, not moved there: a move scrolls
            // the text sideways, as the field has no width yet.
            let line = state.long_text.line_count().saturating_sub(1);
            let column = state.long_text.line(line).map_or(0, |l| l.text.len());
            state.long_text.move_to(Cursor {
                position: Position { line, column },
                selection: None,
            });
        }
    }

    /// The picked row in view: its file and kind unfolded, the lists
    /// scrolled to it.
    pub(super) fn show_picked_row(&mut self) -> Task<Message> {
        use crate::ui::window::cui_editor::{tools, tree};
        let groups: Vec<String> = self
            .cui
            .partials()
            .iter()
            .map(|p| p.group.clone())
            .collect();
        let resolved = self.cui.resolved();
        let Some(state) = self.cui_editor.as_ref() else {
            return Task::none();
        };
        if let Some(TreeTarget::Toolbox(name)) = &state.tools_pick {
            let offset = tools::offset_of_toolbox(state, &self.cui, &groups, name);
            return offset.map_or_else(Task::none, |y| {
                iced::widget::operation::scroll_to(
                    iced::widget::Id::new(tools::LIST_ID),
                    iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                )
            });
        }
        // A file's own row, or a node of it: nothing below it to unfold.
        if state.toolbar.is_none()
            && state.menu.is_none()
            && state.qat_item.is_none()
            && state.ribbon_pick.is_none()
            && state.ws_pick.is_none()
            && state.mouse_pick.is_none()
            && (state.node != Node::Keyboard
                || self.shortcut_editor.shortcut_selected.is_none())
        {
            return Task::none();
        }
        let key = match (&state.node, &state.ribbon_pick, &state.ws_pick) {
            (Node::Toolbars, ..) => state.toolbar.clone(),
            (Node::Menus | Node::ShortcutMenus, ..) => state.menu.as_ref().map(|m| m.0.clone()),
            (
                Node::RibbonTabs | Node::RibbonPanels,
                Some(
                    TreeTarget::RibbonTab(alias)
                    | TreeTarget::RibbonTabPanel(alias, _)
                    | TreeTarget::RibbonPanel(alias)
                    | TreeTarget::PanelPart(alias, _),
                ),
                _,
            ) => Some(alias.clone()),
            (Node::Workspaces, _, Some(TreeTarget::WsEntry(index))) => {
                crate::ui::window::cui_editor::workspaces::entry_workspace(resolved, *index)
            }
            (
                Node::Workspaces,
                _,
                Some(
                    TreeTarget::WsNode(name, _)
                    | TreeTarget::WsSide(name, _)
                    | TreeTarget::WsItem(name, ..),
                ),
            ) => Some(name.clone()),
            (Node::MouseButtons | Node::DoubleClick, ..) => {
                self.unfold_mouse_row();
                return crate::ui::kit::reveal_picked(tree::TREE_ID);
            }
            (Node::Keyboard, ..) => {
                self.unfold_key_row();
                return crate::ui::kit::reveal_picked(tree::TREE_ID);
            }
            _ => None,
        };
        let general = key
            .as_deref()
            .and_then(|key| resolved.shortcut_menu(key))
            .map(tree::is_general);
        let group = key
            .and_then(|key| tree::file_of(&self.cui, state.node, &key))
            .unwrap_or_default()
            .to_string();
        if let Some(state) = self.cui_editor.as_mut() {
            state.folded.remove(&tree::group_fold(&group));
            state.folded.remove(&tree::node_fold(&group, state.node));
            if let Some(general) = general {
                state.folded.remove(&tree::shortcut_fold(&group, general));
            }
        }
        crate::ui::kit::reveal_picked(tree::TREE_ID)
    }

    pub(super) fn update_cui_editor_msg(&mut self, msg: Msg) -> Task<Message> {
        if let Msg::LongText(action, to) = msg {
            let Some(state) = self.cui_editor.as_mut() else {
                return Task::none();
            };
            let typed = action.is_edit();
            state.long_text.perform(action);
            // One paragraph: a pasted line break becomes a space.
            let text = state
                .long_text
                .text()
                .replace("\r\n", " ")
                .replace('\n', " ");
            return if typed {
                self.update_cui_editor_msg(to(text))
            } else {
                Task::none()
            };
        }
        // A press on a row gives its list the arrow keys; anything else
        // clicked or typed in the window takes them away again.
        if let Msg::Keyed(list, press) = msg {
            if let Some(state) = self.cui_editor.as_mut() {
                state.row_pressed = true;
            }
            let task = self.update(*press);
            if let Some(state) = self.cui_editor.as_mut() {
                state.row_pressed = false;
                state.list_keys = Some(list);
            }
            return task;
        }
        if let Some(state) = self.cui_editor.as_mut() {
            // A row of a menu (a row's right-click or ⋯ menu, or the + menu)
            // picked closes it, as anything else done in the window does.
            if !matches!(
                msg,
                Msg::AddMenu
                    | Msg::PartialMenu
                    | Msg::TreeMenu(_)
                    | Msg::MoreMenu(..)
                    | Msg::PressAt(..)
                    | Msg::FilesAt(_)
                    | Msg::DragMove(_)
                    | Msg::ListScroll(..)
                    | Msg::TreeScroll(_)
                    | Msg::TreeHeight(_)
            ) {
                state.add_menu = false;
                state.tree_menu = None;
                state.partial_menu = false;
            }
            // A row of the files menu picked closes it too.
            if state.list == Some("file")
                && !matches!(msg, Msg::List(_) | Msg::PressAt(..) | Msg::FilesAt(_))
            {
                state.list = None;
            }
            // A click let go on the row it pressed is no drop: the row
            // keeps the keys its press gave its list.
            let back_home = matches!(
                (&msg, &state.drag),
                (Msg::DropOn(on), Some(Drag::Row(from))) if on == from
            );
            if !back_home && !keeps_list_keys(&msg) {
                state.list_keys = None;
            }
        }
        // A Ribbon tab property typed and not entered counts as entered.
        if matches!(
            msg,
            Msg::Ok | Msg::Apply | Msg::Cancel | Msg::Close | Msg::Tab(_)
        ) {
            self.with_cui_draft(|app| {
                app.commit_ribbon_draft();
                app.commit_ws_draft();
            });
        }
        // Applying, closing and the partial files act on what is in effect;
        // every other message edits the working copy.
        match msg {
            Msg::Ok => {
                let Some(shown) = self.apply_cui_draft() else {
                    return Task::none();
                };
                Task::batch([shown, self.close_cui_editor()])
            }
            Msg::Apply => self.apply_cui_draft().unwrap_or_else(Task::none),
            // Cancel, ✕ and Esc close the window, asking first when there
            // are changes not applied.
            Msg::Cancel | Msg::Close => {
                let Some(state) = self.cui_editor.as_mut() else {
                    return Task::none();
                };
                if state.dialog == Some(Dialog::ConfirmClose) {
                    // Esc again: back to the window.
                    state.dialog = None;
                    return Task::none();
                }
                if self.cui_draft_changed() {
                    return self.update_cui_editor(Msg::Dialog(Some(Dialog::ConfirmClose)));
                }
                self.close_cui_editor()
            }
            Msg::CloseAnswer(answer) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.dialog = None;
                }
                match answer {
                    Some(apply) => {
                        let shown = if apply {
                            self.apply_cui_draft()
                        } else {
                            Some(Task::none())
                        };
                        let Some(shown) = shown else {
                            return Task::none();
                        };
                        Task::batch([shown, self.close_cui_editor()])
                    }
                    None => Task::none(),
                }
            }
            // Manage's OK: the unchecked changes go back, in the working
            // copy, loaded files too (Apply unloads them).
            Msg::ManageOk => {
                let Some(state) = self.cui_editor.as_mut() else {
                    return Task::none();
                };
                let unchecked = std::mem::take(&mut state.manage.unchecked);
                state.dialog = None;
                self.with_cui_draft(|app| {
                    use crate::ui::cui::changes::{revert, Part};
                    let below = app.cui.below_user().clone();
                    // The elements first, then an entry of one that stays,
                    // the last and deepest first.
                    let (mut entries, elements): (Vec<&Part>, Vec<&Part>) =
                        unchecked.iter().partition(|p| matches!(p, Part::Child(..)));
                    crate::ui::cui::changes::revert_order(&mut entries);
                    app.edit_cui(|user, _| {
                        for part in &elements {
                            revert(user, &below, part);
                        }
                        for part in &entries {
                            if let Part::Child(parent, _) = part {
                                if !unchecked.contains(parent.as_ref()) {
                                    revert(user, &below, part);
                                }
                            }
                        }
                        Ok(())
                    })
                });
                let groups = unchecked.into_iter().filter_map(|part| match part {
                    crate::ui::cui::changes::Part::Partial(group) => Some(group),
                    _ => None,
                });
                self.unload_partials(groups.collect());
                Task::none()
            }
            // Unloaded in the working copy: Apply puts it in effect, Cancel
            // takes it back.
            Msg::UnloadPartial(group) => {
                self.unload_partials(vec![group]);
                Task::none()
            }
            Msg::SavePartial(group) => self.save_partial_file(&group, Then::Stay),
            Msg::SavePartialAs(group) => self.save_partial_as(&group, Then::Stay),
            Msg::RevertPartial(group) => self.revert_partial_file(&group),
            Msg::PartialReread(group, path, read) => {
                self.finish_partial_revert(&group, &path, read);
                Task::none()
            }
            Msg::SavePartialTo(group, path, then) => self.save_partial_to(&group, &path, then),
            Msg::ShowHelp => {
                let topic = self
                    .cui_editor
                    .as_ref()
                    .map(|s| crate::ui::window::cui_editor::help_of(s));
                self.open_help(topic)
            }
            Msg::PartialAnswer(answer) => self.answer_partial(answer),
            Msg::ToPartial(what, group) => {
                self.with_cui_draft(|app| app.start_partial_move(&what, &group));
                Task::none()
            }
            Msg::ToNewPartial(what) => new_partial(Some(what)),
            Msg::PartialUnwritten(group, path, error) => {
                self.partial_unwritten(&group, &path, error);
                Task::none()
            }
            Msg::ToMadePartial(what, file) => {
                let group = file.file.group.clone();
                // One of that group with unsaved changes asks first: then
                // the element stays where it is.
                if self.take_in_partial(*file) {
                    self.with_cui_draft(|app| app.start_partial_move(&what, &group));
                }
                Task::none()
            }
            msg => self.with_cui_draft(|app| app.update_cui_draft(msg)),
        }
    }

    /// A message that edits the window's working copy (swapped in).
    fn update_cui_draft(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Duplicate => {
                self.cui_duplicate();
                return Task::none();
            }
            Msg::Lisp(edit) => return self.update_cui_lisp(edit),
            Msg::DuplicateTool(id) => return self.cui_duplicate_tool(&id),
            Msg::DuplicateListed(of, id) => {
                self.cui_duplicate_listed(of, &id);
                return self.reveal_item();
            }
            _ => {}
        }
        let msg = match self.update_cui_tools(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        let msg = match self.update_cui_commands(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        let msg = match self.update_cui_window(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        // A press on an item's row picks it, and may drag it elsewhere.
        let row = match &msg {
            Msg::SelectItem(alias, index) => Some(TreeTarget::ToolbarItem(alias.clone(), *index)),
            Msg::SelectMenu(path) if !path.1.is_empty() => Some(TreeTarget::Menu(path.clone())),
            Msg::SelectQat(index) => Some(TreeTarget::QatItem(*index)),
            // On the Ribbon tab: tabs, panels, a tab's panels and panel items.
            Msg::Ribbon(crate::ui::window::cui_editor::ribbon::RibbonEdit::Select(target))
                if matches!(
                    target,
                    TreeTarget::RibbonTab(_)
                        | TreeTarget::RibbonPanel(_)
                        | TreeTarget::RibbonTabPanel(..)
                        | TreeTarget::PanelPart(_, crate::ui::cui::ribbon::Part::Item(..))
                        | TreeTarget::PanelPart(_, crate::ui::cui::ribbon::Part::Row(..))
                        | TreeTarget::PanelPart(_, crate::ui::cui::ribbon::Part::Entry(..))
                ) =>
            {
                Some(target.clone())
            }
            Msg::Ws(WsEdit::Select(target @ (TreeTarget::WsEntry(_) | TreeTarget::WsItem(..)))) => {
                Some(target.clone())
            }
            _ => None,
        };
        let picked_row = row.is_some();
        let task = self.update_cui_node(msg);
        if let (Some(row), Some(state)) = (row, self.cui_editor.as_mut()) {
            // While a search hides rows none is moved: what is between them
            // does not show.
            if !state.tree_searching() {
                state.drag = Some(Drag::Row(row));
                state.drag_at = None;
            }
        }
        if picked_row {
            return Task::batch([task, self.reveal_tool()]);
        }
        task
    }

    /// Give the tool just added (it is the picked one) `draft`'s title,
    /// help and image. It is written out whole, so it is taken into the
    /// command list as it is stored: the command with its macro when
    /// nothing differs but the title (then its own label), else a command
    /// of its own.
    fn dress_new_tool(&mut self, draft: &ToolDraft) {
        let draft = draft.clone();
        if draft.title.trim().is_empty()
            && draft.help.trim().is_empty()
            && draft.small.trim().is_empty()
            && draft.large.trim().is_empty()
        {
            return;
        }
        self.edit_picked_place(move |tool| {
            tool.cmd.clear();
            tool.label.clear();
            if !draft.title.trim().is_empty() {
                tool.title = draft.title.clone();
            }
            if !draft.help.trim().is_empty() {
                tool.help = draft.help.clone();
            }
            // One picture: a large button shows the small one, so the tool
            // still matches the command it came from; a large one of its
            // own is kept.
            if !draft.small.trim().is_empty() {
                tool.small = Image::from_attr(&draft.small);
            }
            if draft.two_pictures() {
                tool.large = Image::from_attr(&draft.large);
            }
        });
    }

    /// Add `draft` after the picked row, as a tool with its title, help and
    /// image.
    pub(super) fn add_tool_draft(&mut self, draft: ToolDraft) -> Task<Message> {
        // On the Workspaces page: an On Switch tool.
        if let Some(state) = self
            .cui_editor
            .as_ref()
            .filter(|s| s.node == Node::Workspaces)
        {
            let target = if state.ws_tool_at.is_some() {
                None
            } else {
                self.ws_tool_target()
            };
            return self.ws_add_tool(draft, target);
        }
        // On the Mouse page: the picked row runs it.
        if let Some(state) = self.cui_editor.as_ref() {
            if matches!(state.node, Node::MouseButtons | Node::DoubleClick) {
                if let Some(target) = state.mouse_pick.clone() {
                    self.give_mouse_command(target, &draft, None);
                }
                return Task::none();
            }
        }
        // On the Ribbon page, from "Add … button…".
        if let Some(kind) = self
            .cui_editor
            .as_mut()
            .filter(|s| matches!(s.node, Node::RibbonPanels | Node::RibbonTabs))
            .and_then(|s| s.ribbon_add.take())
        {
            return self.ribbon_add_tool(draft, kind);
        }
        if let Some(state) = self.cui_editor.as_mut() {
            state.command_draft = draft.command.trim().to_string();
        }
        let task = self.update_cui_node(Msg::AppendTool);
        self.dress_new_tool(&draft);
        task
    }

    /// A tool dragged from the Command List, let go over `target`: it
    /// goes after that item (into a submenu, at a toolbar's end), with its
    /// title, help and image.
    pub(super) fn drop_tool(&mut self, tool: ToolDraft, target: TreeTarget) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        match target {
            TreeTarget::Toolbar(alias) => {
                state.toolbar = Some(alias);
                state.item = None;
            }
            TreeTarget::ToolbarItem(alias, index) => {
                state.toolbar = Some(alias);
                state.item = Some(index);
            }
            TreeTarget::Menu(path) => state.menu = Some(path),
            TreeTarget::QatItem(index) => state.qat_item = Some(index),
            TreeTarget::Group | TreeTarget::Partial(_) | TreeTarget::FileGroup(_) => {
                return Task::none()
            }
            target @ (TreeTarget::Toolbox(_) | TreeTarget::Tool(_)) => {
                self.cui_drop_tool(&tool, target);
                return Task::none();
            }
            TreeTarget::WsRoot | TreeTarget::WsEntry(_) => return Task::none(),
            target @ (TreeTarget::WsNode(..) | TreeTarget::WsItem(..)) => {
                return self.ws_add_tool(tool, Some(target))
            }
            target @ (TreeTarget::DoubleClick(_) | TreeTarget::MouseButton(..)) => {
                self.give_mouse_command(target, &tool, None);
                return Task::none();
            }
            target => return self.ribbon_drop_tool(tool, target),
        }
        self.add_tool_draft(tool)
    }

    /// A control dragged from the Command List, let go over `target`:
    /// it goes after that item of a toolbar or the Quick Access Toolbar,
    /// or into the ribbon panel part.
    pub(super) fn drop_control(&mut self, kind: ControlKind, target: TreeTarget) {
        match target {
            TreeTarget::Toolbar(_) | TreeTarget::ToolbarItem(..) => {
                let (alias, item) = match target {
                    TreeTarget::ToolbarItem(alias, index) => (alias, Some(index)),
                    TreeTarget::Toolbar(alias) => (alias, None),
                    _ => return,
                };
                if let Some(state) = self.cui_editor.as_mut() {
                    state.toolbar = Some(alias);
                    state.item = item;
                }
                self.append_item(edit::new_control(kind));
            }
            TreeTarget::QatItem(index) => {
                if let Some(at) = self.edit_cui(|user, resolved| {
                    Ok(edit::insert_qat(
                        user,
                        resolved,
                        Some(index),
                        ToolbarItem::Control(kind, None),
                    ))
                }) {
                    if let Some(state) = self.cui_state() {
                        state.qat_item = Some(at);
                    }
                }
            }
            target => self.ribbon_drop_control(kind, target),
        }
    }

    /// A tree row dragged onto another of its kind takes its place (see
    /// `edit::move_item_to` and its siblings), and stays picked.
    pub(super) fn move_row(&mut self, from: TreeTarget, to: TreeTarget) {
        if from == to {
            return;
        }
        if matches!(from, TreeTarget::WsEntry(_) | TreeTarget::WsItem(..)) {
            self.ws_move_row(from, to);
            return;
        }
        if super::cui_ribbon::is_ribbon_target(&from) {
            self.ribbon_move_row(from, to);
            return;
        }
        match (from, to) {
            (TreeTarget::ToolbarItem(from_alias, index), to) => {
                let (to_alias, at) = match to {
                    TreeTarget::ToolbarItem(alias, at) => (alias, Some(at)),
                    TreeTarget::Toolbar(alias) => (alias, None),
                    _ => return,
                };
                if let Some(at) = self.edit_cui(|user, resolved| {
                    edit::move_item_to(user, resolved, &from_alias, index, &to_alias, at)
                }) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.open.insert(to_alias.clone());
                        state.toolbar = Some(to_alias);
                        state.item = Some(at);
                    }
                }
            }
            (TreeTarget::Menu(from), TreeTarget::Menu(to)) => {
                if let Some(path) = self
                    .edit_cui(|user, resolved| edit::move_menu_entry_to(user, resolved, &from, &to))
                {
                    if let Some(state) = self.cui_editor.as_mut() {
                        // Its menu or submenu folded open, to show it.
                        let parent = &path.1[..path.1.len().saturating_sub(1)];
                        state.open_menus.insert(menu_key(&path.0, parent));
                        state.menu = Some(path);
                    }
                }
            }
            (TreeTarget::QatItem(from), TreeTarget::QatItem(to)) => {
                if let Some(at) =
                    self.edit_cui(|user, resolved| edit::move_qat_to(user, resolved, from, to))
                {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.qat_item = Some(at);
                    }
                }
            }
            _ => {}
        }
    }

    /// The window's own messages (tabs, the tree's menus, the dialogs, OK
    /// and Cancel): `Err` gives back one for the picked node.
    fn update_cui_window(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Ok(Task::none());
        };
        match msg {
            Msg::Tab(tab) => {
                let node = tab.nodes()[0];
                if node.tab() != state.node.tab() {
                    let task = self.update_cui_node(Msg::Node(node));
                    self.pick_first_ribbon_tab();
                    return Ok(task);
                }
            }
            Msg::TreeSearch(text) => {
                let emptied = text.is_empty();
                state.set_tree_search(state.node.tab(), text);
                if emptied {
                    return Ok(self.with_cui_draft(Self::show_picked_row));
                }
                state.tree_view.0 = 0.0;
                return Ok(iced::widget::operation::snap_to(
                    iced::widget::Id::new(crate::ui::window::cui_editor::tree::TREE_ID),
                    iced::widget::scrollable::RelativeOffset::START,
                ));
            }
            Msg::PressAt(at, area) => {
                state.menu_at = Some(at);
                state.menu_below = false;
                state.area = area;
                state.tree_menu = None;
                state.add_menu = false;
            }
            Msg::FilesAt(inside) => {
                state.files_at = state
                    .menu_at
                    .map(|at| at - iced::Vector::new(inside.x, inside.y));
            }
            Msg::AddMenu => {
                state.tree_menu = None;
                state.add_menu = true;
                // Its right edge on the pointer, as under a row's ⋯.
                state.menu_below = true;
            }
            Msg::PartialMenu => state.partial_menu = true,
            Msg::TreeMenu(target) => return Ok(self.cui_tree_menu(target)),
            Msg::MoreMenu(target, to_corner) => {
                state.menu_at = state.menu_at.map(|at| at + to_corner);
                state.menu_below = true;
                return Ok(self.cui_tree_menu(target));
            }
            Msg::FoldTree(key) => {
                toggle(&mut state.folded, key);
            }
            Msg::Reveal(target) => return Ok(self.cui_reveal(target)),
            Msg::MenuClose => {
                state.tree_menu = None;
                state.add_menu = false;
            }
            Msg::ManageCheck(part, keep) => {
                if keep {
                    state.manage.unchecked.remove(&part);
                } else {
                    state.manage.unchecked.insert(part);
                }
            }
            Msg::ManagePick(part) => state.manage.picked = Some(part),
            Msg::ManagePositional(on) => state.manage.positional = on,
            Msg::ManageFold(key) => {
                toggle(&mut state.manage.closed, key);
            }
            Msg::ManageAll(keep) => {
                state.manage.unchecked = if keep {
                    Default::default()
                } else {
                    crate::ui::cui::changes::changes(&self.cui)
                        .into_iter()
                        .map(|change| change.part)
                        .collect()
                };
            }
            Msg::Dialog(_)
            | Msg::DialogGrab
            | Msg::DialogMove(_)
            | Msg::DialogDrop
            | Msg::DialogTitle(_)
            | Msg::DialogCreate(_)
            | Msg::DialogPick(..)
            | Msg::DialogPicked(_)
            | Msg::DialogScroll(_)
            | Msg::DialogField(..) => {
                let opened = matches!(msg, Msg::Dialog(Some(Dialog::Picture(_))));
                dialog_edit(state, msg);
                if opened {
                    return Ok(reveal_picked_icon());
                }
            }
            Msg::ToolImage => pick_tool_image(state),
            Msg::DialogOk => return Ok(self.cui_dialog_ok()),
            Msg::FoldToolbox(name) => {
                toggle(&mut state.open_toolboxes, name);
            }
            Msg::DragTool(tool) => {
                state.drag = Some(Drag::Tool(tool));
                state.drag_at = None;
            }
            Msg::DragControl(kind) => {
                state.drag = Some(Drag::Control(kind));
                state.drag_at = None;
            }
            Msg::DragMove(at) => {
                if state.drag.is_some() {
                    let from = state.drag_at.map_or(at, |(from, _)| from);
                    state.drag_at = Some((from, at));
                }
            }
            Msg::DragEnd => {
                state.drag = None;
                state.drag_at = None;
            }
            Msg::NewPartial => {
                state.list = None;
                state.tree_menu = None;
                return Ok(new_partial(None));
            }
            Msg::ShowFile => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(folder) = crate::ui::cui::store::user_file()
                    .and_then(|file| file.parent().map(std::path::Path::to_path_buf))
                {
                    let _ = std::fs::create_dir_all(&folder);
                    return Ok(crate::sys::open_local_path(
                        &folder,
                        self.windows.main_window,
                    ));
                }
            }
            other => return self.update_cui_list(other),
        }
        Ok(Task::none())
    }

    /// A right-click on a tree row: the row is picked and its menu opens.
    /// Its command shows in the Command List, as with a click on the row.
    fn cui_tree_menu(&mut self, target: TreeTarget) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let select = match &target {
            TreeTarget::Group
            | TreeTarget::Partial(_)
            | TreeTarget::RibbonNode(..)
            | TreeTarget::ShortcutKind(..) => None,
            TreeTarget::Toolbar(alias) => Some(Msg::SelectToolbar(alias.clone())),
            TreeTarget::ToolbarItem(alias, index) => Some(Msg::SelectItem(alias.clone(), *index)),
            TreeTarget::Menu(path) => Some(Msg::SelectMenu(path.clone())),
            TreeTarget::QatItem(index) => Some(Msg::SelectQat(*index)),
            TreeTarget::ObjectKind(kind) => Some(Msg::ObjectProps(
                crate::ui::window::cui_editor::object_props::PropsEdit::Select(kind.clone()),
            )),
            TreeTarget::WsRoot => {
                state.ws_pick = None;
                state.node = Node::Workspaces;
                None
            }
            TreeTarget::WsEntry(_)
            | TreeTarget::WsNode(..)
            | TreeTarget::WsSide(..)
            | TreeTarget::WsItem(..) => Some(Msg::Ws(WsEdit::Select(target.clone()))),
            TreeTarget::DoubleClick(_) | TreeTarget::MouseButton(..) => {
                Some(Msg::Mouse(MouseEdit::Select(target.clone())))
            }
            TreeTarget::PluginTool(_) | TreeTarget::BuiltInKeys | TreeTarget::KeyNamed(_) => None,
            TreeTarget::Key(at) => Some(Msg::SelectKey(*at)),
            TreeTarget::LispFile(_) | TreeTarget::LispCommand(..) => Some(Msg::Lisp(
                crate::ui::window::cui_editor::lisp::LispEdit::Select(target.clone()),
            )),
            TreeTarget::Listed(of, id) => {
                if *of != crate::ui::window::cui_editor::pick::Of::Controls {
                    state.item_pick = Some(id.clone());
                }
                state.tools_pick = None;
                None
            }
            // The Command List's rows: picked there, not dragged.
            TreeTarget::FileGroup(_) | TreeTarget::Toolbox(_) => {
                state.tools_pick = Some(target.clone());
                state.toolbox_draft = None;
                state.command_pick = None;
                None
            }
            TreeTarget::Tool(id) => {
                state.command_pick = Some(id.clone());
                state.tools_pick = None;
                None
            }
            target => Some(Msg::Ribbon(
                crate::ui::window::cui_editor::ribbon::RibbonEdit::Select(target.clone()),
            )),
        };
        state.list = None;
        // A new key that goes as another row is picked moves that row.
        let target = match target {
            TreeTarget::Key(at) => TreeTarget::Key(self.shortcut_editor.select(at)),
            target => target,
        };
        let select = match (&target, select) {
            (TreeTarget::Key(at), Some(_)) => Some(Msg::SelectKey(*at)),
            (_, select) => select,
        };
        state.tree_menu = Some(target);
        state.partial_menu = false;
        let Some(select) = select else {
            return Task::none();
        };
        state.command_pick = None;
        state.tools_pick = None;
        let _ = self.update_cui_node(select);
        self.reveal_tool()
    }

    /// Open `target` on its page, picked and scrolled into view (a
    /// double-click on a row that stands for it elsewhere).
    pub(in crate::app) fn cui_reveal(&mut self, target: TreeTarget) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        use crate::ui::window::cui_editor::mouse;
        use crate::ui::window::cui_editor::ribbon::RibbonEdit;
        // What a partial file filled in shows under that file.
        let target = mouse::row_of(&self.cui, target);
        if let TreeTarget::KeyNamed(key) = &target {
            return self.reveal_key(key);
        }
        let (node, select) = match &target {
            TreeTarget::Toolbar(alias) => (Node::Toolbars, Msg::SelectToolbar(alias.clone())),
            TreeTarget::ToolbarItem(alias, index) => {
                state.open.insert(alias.clone());
                (Node::Toolbars, Msg::SelectItem(alias.clone(), *index))
            }
            TreeTarget::QatItem(index) => (Node::Qat, Msg::SelectQat(*index)),
            TreeTarget::Menu((top, path)) => {
                // Its menu and the submenus it is in open.
                for depth in 0..path.len() {
                    state.open_menus.insert(menu_key(top, &path[..depth]));
                }
                let node = if self.cui.resolved().menu(top).is_some() {
                    Node::Menus
                } else {
                    Node::ShortcutMenus
                };
                (node, Msg::SelectMenu((top.clone(), path.clone())))
            }
            TreeTarget::DoubleClick(_) | TreeTarget::MouseButton(..) => (
                mouse::node_of(&target),
                Msg::Mouse(MouseEdit::Select(target.clone())),
            ),
            TreeTarget::WsNode(..) | TreeTarget::WsItem(..) => (
                Node::Workspaces,
                Msg::Ws(WsEdit::Select(target.clone())),
            ),
            TreeTarget::RibbonTab(_)
            | TreeTarget::RibbonTabPanel(..)
            | TreeTarget::TabRuleTab(..) => (
                Node::RibbonTabs,
                Msg::Ribbon(RibbonEdit::Select(target.clone())),
            ),
            TreeTarget::RibbonPanel(_) => (
                Node::RibbonPanels,
                Msg::Ribbon(RibbonEdit::Select(target.clone())),
            ),
            TreeTarget::PanelPart(alias, part) => {
                // Its panel opens, and the rows it is in (open until
                // folded shut).
                use crate::ui::cui::ribbon::Part;
                use crate::ui::window::cui_editor::ribbon::row_key;
                let path = match part {
                    Part::Row(path) | Part::Item(path, _) | Part::Entry(path, ..) => {
                        path.as_slice()
                    }
                    Part::Launcher | Part::Slideout => &[],
                };
                for depth in 1..=path.len() {
                    state.open_ribbon.remove(&row_key(alias, &path[..depth]));
                }
                (
                    Node::RibbonPanels,
                    Msg::Ribbon(RibbonEdit::Select(target.clone())),
                )
            }
            _ => return Task::none(),
        };
        state.tree_menu = None;
        let _ = self.update_cui_node(Msg::Node(node));
        let _ = self.update_cui_node(select);
        // Revealed, a tab or panel opens too (a click only picks it).
        use crate::ui::window::cui_editor::ribbon::{panel_key, tab_key};
        let own = match &target {
            TreeTarget::RibbonTab(alias) | TreeTarget::RibbonTabPanel(alias, _) => {
                Some(tab_key(alias))
            }
            TreeTarget::RibbonPanel(alias) | TreeTarget::PanelPart(alias, _) => {
                Some(panel_key(alias))
            }
            _ => None,
        };
        if let (Some(key), Some(state)) = (own, self.cui_editor.as_mut()) {
            state.open_ribbon.insert(key);
        }
        // The opened row may be below the tree's view.
        let tree = crate::ui::kit::reveal_picked(crate::ui::window::cui_editor::tree::TREE_ID);
        // An item's tool shows in the Command List, as a click on its row
        // shows it.
        match target {
            TreeTarget::DoubleClick(_) | TreeTarget::MouseButton(..) => {
                self.unfold_mouse_row();
                Task::batch([tree, self.reveal_tool()])
            }
            TreeTarget::ToolbarItem(..) | TreeTarget::QatItem(_) | TreeTarget::PanelPart(..) => {
                Task::batch([tree, self.reveal_tool()])
            }
            _ => tree,
        }
    }

    /// OK in the dialog that asks for a title: what it was for gets it; an
    /// empty one keeps the dialog open.
    fn cui_title_ok(&mut self, kind: TitleFor, title: String) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        if title.trim().is_empty() {
            state.dialog = Some(Dialog::Title(kind, title));
            return Task::none();
        }
        let append = match kind {
            TitleFor::Workspace(at) => {
                self.ws_add_workspace(&title, at);
                return Task::none();
            }
            TitleFor::InWorkspace {
                workspace,
                which,
                at,
            } => return self.ws_new_item(&title, &workspace, which, at),
            TitleFor::Toolbox(group) => {
                self.cui_add_toolbox(group, &title);
                return Task::none();
            }
            TitleFor::WorkspaceCopy { from, group, along } => {
                let what = What::Workspace {
                    name: from.clone(),
                    title: title.clone(),
                };
                // A name that cannot be used: the dialog stays.
                if !self.put_in_partial(&what, &group) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        let kind = TitleFor::WorkspaceCopy { from, group, along };
                        state.dialog = Some(Dialog::Title(kind, title));
                    }
                }
                return Task::none();
            }
            TitleFor::Toolbar(Some(group)) => {
                self.cui_append_in_partial(&group, &title, true);
                return Task::none();
            }
            TitleFor::Menu(Some(group)) => {
                self.cui_append_in_partial(&group, &title, false);
                return Task::none();
            }
            TitleFor::Toolbar(None) => {
                state.toolbar_draft = title;
                Msg::AppendToolbar
            }
            TitleFor::Menu(None) => {
                state.menu_draft = title;
                Msg::AppendMenu
            }
            TitleFor::Submenu => {
                state.menu_draft = title;
                Msg::AppendSubmenu
            }
        };
        self.update_cui_node(append)
    }

    /// OK in a tree dialog: the title or tool it asked for is added; an
    /// empty answer keeps the dialog open.
    fn cui_dialog_ok(&mut self) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let Some(dialog) = state.dialog.take() else {
            return Task::none();
        };
        match dialog {
            Dialog::Title(kind, title) => return self.cui_title_ok(kind, title),
            Dialog::Tool {
                create,
                picked,
                draft,
                replace,
                ..
            } => {
                let tool = if create { Some(draft) } else { picked };
                match tool.filter(|t| !t.command.trim().is_empty()) {
                    Some(tool) if replace => return self.cui_replace_command(&tool),
                    Some(tool) => return self.add_tool_draft(tool),
                    None => {
                        state.dialog = Some(Dialog::Tool {
                            create,
                            picked: None,
                            toolbox: String::new(),
                            draft: ToolDraft::default(),
                            replace,
                        })
                    }
                }
            }
            Dialog::Mouse {
                place,
                create,
                picked,
                draft,
            } => {
                let tool = if create {
                    Some(&draft)
                } else {
                    picked.as_ref()
                };
                if let (Place::Key(at), Some(tool)) = (&place, tool) {
                    if !tool.command.trim().is_empty() {
                        return self.give_key_command(tool, *at);
                    }
                }
                if !self.mouse_dialog_ok(&place, tool) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.dialog = Some(Dialog::Mouse {
                            place,
                            create,
                            picked,
                            draft,
                        });
                    }
                }
            }
            Dialog::NewTool {
                into,
                at,
                create,
                picked,
                draft,
            } => {
                // A picked tool is copied into the toolbox.
                let tool = match (create, &picked) {
                    (false, Some(picked)) => picked.clone(),
                    _ => draft.clone(),
                };
                if !self.cui_add_new_tool(&into, at, &tool) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.dialog = Some(Dialog::NewTool {
                            into,
                            at,
                            create,
                            picked,
                            draft,
                        });
                    }
                }
            }
            dialog @ (Dialog::ConfirmToolbox(_)
            | Dialog::ConfirmTool(_)
            | Dialog::ConfirmToolbar(..)) => {
                state.dialog = Some(dialog);
                return self.update_cui_editor(Msg::DeleteAnswer(true));
            }
            Dialog::Notice(..) => {}
            Dialog::Pick(into, Some(id)) => return self.cui_put(into, &id),
            Dialog::Pick(into, None) => state.dialog = Some(Dialog::Pick(into, None)),
            Dialog::Import(import) => {
                if import.ticked.is_empty() {
                    state.dialog = Some(Dialog::Import(import));
                } else {
                    self.run_cui_import(&import);
                }
            }
            Dialog::ConfirmWorkspace(index) => {
                state.dialog = Some(Dialog::ConfirmWorkspace(index));
                return self.update_cui_editor(Msg::Ws(WsEdit::DeleteAnswer(true)));
            }
            // Enter saves what would be lost; writing over what somebody
            // else changed is for a click.
            dialog @ Dialog::UnsavedPartial(..) => {
                // As a message of its own: saving is not an edit of the
                // working copy, as this is.
                state.dialog = Some(dialog);
                let save = Msg::PartialAnswer(Some(true));
                return Task::done(Message::Cui(crate::ui::cui::Msg::Editor(save)));
            }
            dialog @ (Dialog::PartialChanged(..) | Dialog::CopyLisp(..)) => {
                state.dialog = Some(dialog);
            }
            // What LISP files do is for a click.
            Dialog::LispConsent => state.dialog = Some(Dialog::LispConsent),
            Dialog::Manage | Dialog::ConfirmClose | Dialog::ContextMenu(_) | Dialog::Picture(_) => {
            }
        }
        Task::none()
    }

    /// A message for the picked node.
    pub(super) fn update_cui_node(&mut self, msg: Msg) -> Task<Message> {
        let Some(node) = self.cui_editor.as_ref().map(|s| s.node) else {
            return Task::none();
        };
        // The keys and the aliases: pages of rows of their own.
        match msg {
            Msg::Node(Node::Keyboard) => {
                self.show_cui_keys();
                return Task::none();
            }
            Msg::Node(Node::Aliases) => {
                self.show_cui_aliases();
                return Task::none();
            }
            Msg::SelectKey(n) => {
                self.shortcut_editor.select(n);
                return Task::none();
            }
            Msg::Key(msg) => return self.update_cui_key(msg),
            _ => {}
        }
        let msg = match node {
            Node::Menus => match self.update_cui_menus(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::Qat => match self.update_cui_qat(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::ShortcutMenus => match self.update_cui_menus(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::Workspaces => match self.update_cui_workspaces(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::RibbonTabs | Node::RibbonPanels => match self.update_cui_ribbon(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::MouseButtons | Node::DoubleClick => match self.update_cui_mouse(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::ObjectProps => match self.update_cui_object_props(msg) {
                Ok(task) => return task,
                Err(msg) => msg,
            },
            Node::Toolbars | Node::Keyboard | Node::Aliases | Node::Lisp => msg,
        };
        let task = match self
            .update_cui_toolbar_edits(msg)
            .or_else(|msg| self.update_cui_toolbar_props(msg))
        {
            Ok(task) => task,
            Err(msg) => self.update_cui_toolbar_rest(msg),
        };
        // Off the Toolbars node, no toolbar stays picked.
        if let Some(state) = self.cui_editor.as_mut() {
            if state.node != Node::Toolbars {
                state.toolbar = None;
            }
        }
        task
    }

    /// The Toolbars node's edits that add, remove, move or revert.
    fn update_cui_toolbar_edits(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Ok(Task::none());
        };
        match msg {
            Msg::AppendToolbar => {
                let title = state.toolbar_draft.clone();
                if let Some(alias) =
                    self.edit_cui(|user, resolved| edit::append_toolbar(user, resolved, &title))
                {
                    self.show_toolbar(&alias, None);
                    self.save_config();
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.toolbar_draft.clear();
                        state.open.insert(alias.clone());
                        state.toolbar = Some(alias);
                        state.item = None;
                    }
                }
            }
            Msg::AppendTool => {
                let command = state.command_draft.trim().to_string();
                let (Some(alias), _) = self.cui_pick() else {
                    return Ok(Task::none());
                };
                if command.is_empty() {
                    return Ok(Task::none());
                }
                // The tool is titled like its menu item, else by its command.
                let title = self.title_for(&command);
                let tool = edit::new_tool(self.cui.resolved(), &alias, &title, &command);
                self.append_item(tool);
                if let Some(state) = self.cui_editor.as_mut() {
                    state.command_draft.clear();
                }
            }
            Msg::AppendFlyout(target) => {
                let (Some(alias), _) = self.cui_pick() else {
                    return Ok(Task::none());
                };
                let flyout = edit::new_flyout(self.cui.resolved(), &alias, &target);
                self.append_item(flyout);
            }
            Msg::AppendControl(kind) => self.append_item(edit::new_control(kind)),
            Msg::AppendSeparator => self.append_item(ToolbarItem::Separator),
            Msg::Delete => {
                let (Some(alias), picked) = self.cui_pick() else {
                    return Ok(Task::none());
                };
                match picked {
                    Some(index) => {
                        if self
                            .edit_cui(|user, resolved| {
                                edit::delete_item(user, resolved, &alias, index)
                            })
                            .is_some()
                        {
                            if let Some(state) = self.cui_editor.as_mut() {
                                state.item = None;
                            }
                        }
                    }
                    // The buttons that open it go with it: ask first.
                    None => match edit::flyouts_to(self.cui.resolved(), &alias) {
                        places if places.is_empty() => self.cui_delete_toolbar(&alias),
                        places => self.open_cui_dialog(Dialog::ConfirmToolbar(alias, places)),
                    },
                }
            }
            Msg::Move(up) => {
                let (Some(alias), Some(index)) = self.cui_pick() else {
                    return Ok(Task::none());
                };
                if let Some(to) = self
                    .edit_cui(|user, resolved| edit::move_item(user, resolved, &alias, index, up))
                {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.item = Some(to);
                    }
                }
            }
            Msg::Revert => {
                let (Some(alias), _) = self.cui_pick() else {
                    return Ok(Task::none());
                };
                let below = self.cui.below_user().clone();
                self.edit_cui(|user, _| {
                    edit::revert_toolbar(user, &below, &alias)
                        .then_some(())
                        .ok_or(EditError::Missing)
                });
                if let Some(state) = self.cui_editor.as_mut() {
                    state.item = None;
                }
            }
            other => return Err(other),
        }
        Ok(Task::none())
    }

    /// Delete toolbar `alias` from the file it is in; one that comes with
    /// OCS keeps its place on screen, should it be put back.
    pub(super) fn cui_delete_toolbar(&mut self, alias: &str) {
        let shipped = self.cui.main().toolbar(alias).is_some();
        let done = if self.cui.from_partial(alias) {
            self.edit_toolboxes(|files, _| partial::delete_toolbar(files, alias))
        } else {
            let below = self.cui.below_user().clone();
            self.edit_cui(|user, _| edit::delete_toolbar(user, &below, alias))
        };
        if done.is_none() {
            return;
        }
        if !shipped {
            self.hide_toolbar(alias);
            self.save_config();
        }
        if let Some(state) = self.cui_editor.as_mut() {
            state.toolbar = None;
        }
    }

    /// The Toolbars node's property fields: the picked toolbar's and item's.
    fn update_cui_toolbar_props(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Ok(Task::none());
        };
        match msg {
            Msg::Title(title) => self.edit_picked_toolbar(|t| t.title = title),
            Msg::AliasDraft(text) => state.alias_draft = Some(text),
            Msg::AliasCommit => {
                if let Some(alias) = state.alias_draft.clone() {
                    self.edit_picked_toolbar(|t| t.alias = alias.trim().to_string());
                }
            }
            Msg::Position(pos) => {
                state.list = None;
                self.edit_picked_toolbar(|t| t.pos = pos);
            }
            Msg::Display(on) => self.edit_picked_toolbar(|t| t.display = on),
            Msg::Rows(text) => {
                if let Ok(rows) = text.trim().parse::<u8>() {
                    self.edit_picked_toolbar(|t| t.rows = rows.max(1));
                }
            }
            Msg::X(text) => {
                if let Ok(x) = text.trim().parse::<f32>() {
                    self.edit_picked_toolbar(|t| t.x = x);
                }
            }
            Msg::Y(text) => {
                if let Ok(y) = text.trim().parse::<f32>() {
                    self.edit_picked_toolbar(|t| t.y = y);
                }
            }
            Msg::ToolTitle(text) => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    tool.title = text;
                }
            }),
            Msg::Help(text) => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    tool.help = text;
                }
            }),
            Msg::Command(text) => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    tool.command = text;
                }
            }),
            Msg::SmallImage(text) => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    tool.small = Image::from_attr(&text);
                }
            }),
            Msg::LargeImage(text) => self.edit_picked_item(|item| {
                if let ToolbarItem::Tool(tool) = item {
                    tool.large = Image::from_attr(&text);
                }
            }),
            Msg::FlyoutTarget(target) => {
                state.list = None;
                let title = self
                    .cui
                    .resolved()
                    .toolbar(&target)
                    .map(|t| t.title.clone())
                    .unwrap_or_default();
                self.edit_picked_item(|item| {
                    if let ToolbarItem::Flyout(flyout) = item {
                        flyout.target = target;
                        flyout.title = title;
                    }
                });
            }
            Msg::OwnIcon(on) => self.edit_picked_item(|item| {
                if let ToolbarItem::Flyout(flyout) = item {
                    // Its own picture starts as a generic one; the Small
                    // image of a tool sets another.
                    flyout.own_icon = on.then(|| Image::Builtin("ui/more".to_string()));
                }
            }),
            Msg::Control(kind) => {
                state.list = None;
                self.edit_picked_item(|item| match item {
                    ToolbarItem::Control(held, _) => *held = kind,
                    _ => *item = ToolbarItem::Control(kind, None),
                });
            }
            // Empty or not a number: its own width.
            Msg::ControlWidth(text) => {
                let value = text.trim().parse::<u16>().ok().filter(|w| *w > 0);
                self.edit_picked_item(|item| {
                    if let ToolbarItem::Control(_, width) = item {
                        *width = value;
                    }
                });
            }
            other => return Err(other),
        }
        Ok(Task::none())
    }

    /// The Toolbars node's other messages: picking, drafts, the search and
    /// dragging commands in.
    fn update_cui_toolbar_rest(&mut self, msg: Msg) -> Task<Message> {
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        match msg {
            Msg::Node(node) => {
                state.node = node;
                state.toolbar = None;
                state.item = None;
                state.list = None;
            }
            Msg::SelectToolbar(alias) => {
                state.toolbar = Some(alias);
                state.item = None;
                state.alias_draft = None;
            }
            Msg::SelectItem(alias, index) => {
                state.toolbar = Some(alias);
                state.item = Some(index);
            }
            Msg::Fold(alias) => {
                toggle(&mut state.open, alias);
            }
            Msg::List(list) => state.list = list,
            Msg::LoadPartial => {
                state.list = None;
                return self.update(Message::MenuCommand("CUILOAD".to_string()));
            }
            Msg::Export => {
                state.list = None;
                return self.export_customizations();
            }
            Msg::PickImport => {
                state.list = None;
                return crate::app::commands::pick_import();
            }
            Msg::Import(edit) => {
                if let Some(Dialog::Import(import)) = state.dialog.as_mut() {
                    import.edit(edit);
                }
            }

            Msg::DialogSearch(text) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.dialog_search = text;
                }
            }
            Msg::Search(text) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.search = text;
                }
                return self.command_list_to_top();
            }
            // Handled before this, or another node's.
            _ => {}
        }
        Task::none()
    }
}

impl OpenCADStudio {
    fn cui_state(&mut self) -> Option<&mut crate::ui::window::cui_editor::State> {
        self.cui_editor.as_deref_mut()
    }

    /// The title of a tool running `command`: its menu item's, else the
    /// command.
    fn title_for(&self, command: &str) -> String {
        crate::ui::menu_bar::entry_for_line(self.ribbon.menu_set.menus(), command)
            .map(|(label, _)| label)
            .unwrap_or_else(|| command.to_string())
    }

    /// The tool a typed command makes, titled by [`Self::title_for`].
    fn tool_for(&self, prefix: &str, command: &str) -> crate::ui::cui::Tool {
        let title = self.title_for(command);
        crate::ui::cui::Tool {
            id: edit::fresh_id(self.cui.resolved(), prefix, &title),
            title,
            command: command.to_string(),
            ..Default::default()
        }
    }

    /// The Menus node: `Err` gives back a message it does not handle.
    fn update_cui_menus(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        use crate::ui::cui::MenuItem;
        let picked = self.cui_editor.as_ref().and_then(|s| s.menu.clone());
        match msg {
            Msg::SelectMenu(path) => {
                if let Some(state) = self.cui_state() {
                    state.menu = Some(path);
                }
            }
            Msg::FoldMenu(key) => {
                if let Some(state) = self.cui_state() {
                    toggle(&mut state.open_menus, key);
                }
            }
            Msg::AppendMenu => {
                let title = self
                    .cui_editor
                    .as_ref()
                    .map(|s| s.menu_draft.clone())
                    .unwrap_or_default();
                if let Some(alias) =
                    self.edit_cui(|user, resolved| edit::append_menu(user, resolved, &title))
                {
                    if let Some(state) = self.cui_state() {
                        state.menu_draft.clear();
                        state.menu = Some((alias, Vec::new()));
                    }
                }
            }
            Msg::AppendSubmenu | Msg::AppendMenuSeparator | Msg::AppendTool => {
                if let Some(path) = picked {
                    self.insert_menu_item(path, &msg);
                }
            }
            Msg::Delete => {
                let Some(path) = picked else {
                    return Ok(Task::none());
                };
                let done = if path.1.is_empty() && self.cui.from_partial(&path.0) {
                    self.edit_toolboxes(|files, _| partial::delete_menu(files, &path.0))
                } else {
                    self.edit_cui(|user, resolved| edit::delete_menu_entry(user, resolved, &path))
                };
                if done.is_some() {
                    if let Some(state) = self.cui_state() {
                        state.menu = None;
                    }
                }
            }
            Msg::Move(up) => {
                let Some(path) = picked else {
                    return Ok(Task::none());
                };
                if let Some(to) =
                    self.edit_cui(|user, resolved| edit::move_menu_entry(user, resolved, &path, up))
                {
                    if let Some(state) = self.cui_state() {
                        state.menu = Some(to);
                    }
                }
            }
            Msg::Revert => {
                let Some((top, _)) = picked else {
                    return Ok(Task::none());
                };
                self.edit_cui(|user, _| {
                    edit::revert_menu(user, &top)
                        .then_some(())
                        .ok_or(EditError::Missing)
                });
                if let Some(state) = self.cui_state() {
                    state.menu = Some((top, Vec::new()));
                }
            }
            Msg::MenuTitle(title) => {
                let Some(path) = picked else {
                    return Ok(Task::none());
                };
                if path.1.is_empty() {
                    self.edit_cui(|user, resolved| {
                        edit::set_menu_title(user, resolved, &path.0, &title)
                    });
                } else {
                    self.edit_menu_entry(&path, |entry| {
                        if let MenuItem::Sub(sub) = entry {
                            sub.title = title;
                        }
                    });
                }
            }
            Msg::ToolTitle(text) => self.edit_menu_tool(picked, |tool| tool.title = text),
            Msg::Command(text) => self.edit_menu_tool(picked, |tool| tool.command = text),
            Msg::Help(text) => self.edit_menu_tool(picked, |tool| tool.help = text),
            Msg::SmallImage(text) => {
                self.edit_menu_tool(picked, |tool| tool.small = Image::from_attr(&text))
            }
            other => return Err(other),
        }
        Ok(Task::none())
    }

    /// Adds the submenu, separator or command `msg` asks for after the
    /// picked menu entry `path`, and picks it.
    fn insert_menu_item(&mut self, path: edit::MenuPath, msg: &Msg) {
        use crate::ui::cui::MenuItem;
        let draft = |pick: fn(&crate::ui::window::cui_editor::State) -> &String| {
            self.cui_editor
                .as_ref()
                .map(|s| pick(s).trim().to_string())
                .unwrap_or_default()
        };
        let entry = match msg {
            Msg::AppendSubmenu => {
                let title = draft(|s| &s.menu_draft);
                if title.is_empty() {
                    return;
                }
                let alias =
                    crate::ui::cui::ids::new_id(crate::ui::cui::ids::IdKind::Menu, &title, |a| {
                        self.cui
                            .resolved()
                            .menus
                            .iter()
                            .any(|m| edit::has_menu(m, a))
                    });
                MenuItem::Sub(crate::ui::cui::Menu {
                    alias,
                    title,
                    ..Default::default()
                })
            }
            Msg::AppendMenuSeparator => MenuItem::Separator,
            _ => {
                let command = draft(|s| &s.command_draft);
                if command.is_empty() {
                    return;
                }
                MenuItem::Item(self.tool_for(&path.0, &command))
            }
        };
        let Some(new_path) =
            self.edit_cui(|user, resolved| edit::insert_menu_entry(user, resolved, &path, entry))
        else {
            return;
        };
        if let Some(state) = self.cui_state() {
            state.menu = Some(new_path);
            state.command_draft.clear();
            state.menu_draft.clear();
            state.drag = None;
            state.open_menus.insert(menu_key(&path.0, &path.1));
        }
    }

    fn edit_menu_entry(
        &mut self,
        path: &edit::MenuPath,
        change: impl FnOnce(&mut crate::ui::cui::MenuItem),
    ) {
        let Some(mut entry) = edit::menu_entry(self.cui.resolved(), path).cloned() else {
            return;
        };
        change(&mut entry);
        self.edit_cui(|user, resolved| edit::set_menu_entry(user, resolved, path, entry));
    }

    pub(super) fn edit_menu_tool(
        &mut self,
        path: Option<edit::MenuPath>,
        change: impl FnOnce(&mut crate::ui::cui::Tool),
    ) {
        let Some(path) = path else {
            return;
        };
        self.edit_menu_entry(&path, |entry| {
            if let crate::ui::cui::MenuItem::Item(tool) = entry {
                change(tool);
            }
        });
    }

    /// The Quick Access Toolbar node.
    fn update_cui_qat(&mut self, msg: Msg) -> Result<Task<Message>, Msg> {
        let picked = self.cui_editor.as_ref().and_then(|s| s.qat_item);
        let insert = |app: &mut Self, item: ToolbarItem| {
            if let Some(at) =
                app.edit_cui(|user, resolved| Ok(edit::insert_qat(user, resolved, picked, item)))
            {
                if let Some(state) = app.cui_state() {
                    state.qat_item = Some(at);
                    state.command_draft.clear();
                    state.drag = None;
                }
            }
        };
        match msg {
            Msg::SelectQat(index) => {
                if let Some(state) = self.cui_state() {
                    state.qat_item = Some(index);
                }
            }
            Msg::AppendTool => {
                let command = self
                    .cui_editor
                    .as_ref()
                    .map(|s| s.command_draft.trim().to_string())
                    .unwrap_or_default();
                if !command.is_empty() {
                    let tool = ToolbarItem::Tool(self.tool_for("qat", &command));
                    insert(self, tool);
                }
            }
            Msg::AppendControl(kind) => insert(self, edit::new_control(kind)),
            Msg::AppendSeparator => insert(self, ToolbarItem::Separator),
            Msg::Delete => {
                if let Some(index) = picked {
                    if self
                        .edit_cui(|user, resolved| edit::delete_qat(user, resolved, index))
                        .is_some()
                    {
                        if let Some(state) = self.cui_state() {
                            state.qat_item = None;
                        }
                    }
                }
            }
            Msg::Move(up) => {
                if let Some(index) = picked {
                    if let Some(to) =
                        self.edit_cui(|user, resolved| edit::move_qat(user, resolved, index, up))
                    {
                        if let Some(state) = self.cui_state() {
                            state.qat_item = Some(to);
                        }
                    }
                }
            }
            Msg::Revert => {
                self.edit_cui(|user, _| {
                    edit::revert_qat(user)
                        .then_some(())
                        .ok_or(EditError::Missing)
                });
                if let Some(state) = self.cui_state() {
                    state.qat_item = None;
                }
            }
            Msg::Control(kind) => {
                if let Some(index) = picked {
                    if let Some(state) = self.cui_state() {
                        state.list = None;
                    }
                    self.edit_cui(|user, resolved| {
                        // Its width stays, as on a toolbar.
                        let items = resolved.qat.as_ref().map(|qat| &qat.items);
                        let width = match items.and_then(|items| items.get(index)) {
                            Some(ToolbarItem::Control(_, width)) => *width,
                            _ => None,
                        };
                        edit::replace_qat(user, resolved, index, ToolbarItem::Control(kind, width))
                    });
                }
            }
            Msg::ControlWidth(text) => {
                let width = text.trim().parse::<u16>().ok().filter(|w| *w > 0);
                let held = picked.and_then(|index| {
                    let qat = self.cui.resolved().qat.as_ref()?;
                    match qat.items.get(index)? {
                        ToolbarItem::Control(kind, _) => Some((index, *kind)),
                        _ => None,
                    }
                });
                if let Some((index, kind)) = held {
                    self.edit_cui(|user, resolved| {
                        edit::replace_qat(user, resolved, index, ToolbarItem::Control(kind, width))
                    });
                }
            }
            Msg::ToolTitle(_)
            | Msg::Command(_)
            | Msg::Help(_)
            | Msg::SmallImage(_)
            | Msg::LargeImage(_) => {
                // A QAT tool's command and look: edited as a whole item.
                if let (Some(index), Some(mut item)) = (
                    picked,
                    picked.and_then(|i| self.cui.resolved().qat.as_ref()?.items.get(i).cloned()),
                ) {
                    if let ToolbarItem::Tool(tool) = &mut item {
                        match msg {
                            Msg::ToolTitle(t) => tool.title = t,
                            Msg::Command(t) => tool.command = t,
                            Msg::Help(t) => tool.help = t,
                            Msg::SmallImage(t) => tool.small = Image::from_attr(&t),
                            Msg::LargeImage(t) => tool.large = Image::from_attr(&t),
                            _ => {}
                        }
                    }
                    self.edit_cui(|user, resolved| edit::replace_qat(user, resolved, index, item));
                }
            }
            other => return Err(other),
        }
        Ok(Task::none())
    }
}

/// File ▸ Create new partial customization file…: an empty file, its group
/// named after it, saved where the user picks and loaded; `what` then goes
/// in it.
fn new_partial(what: Option<What>) -> Task<Message> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = what;
        Task::none()
    }
    #[cfg(not(target_arch = "wasm32"))]
    let filter = crate::ui::cui::save_filter();
    #[cfg(not(target_arch = "wasm32"))]
    Task::perform(
        async move {
            let handle = crate::sys::file_dialog()
                .set_file_name("custom.cui")
                .add_filter(filter.as_str(), &["cui"])
                .save_file()
                .await?;
            let path = crate::sys::handle_path(&handle);
            let group = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .filter(|stem| !stem.trim().is_empty())
                .unwrap_or_else(|| "custom".to_string());
            let file = CuiFile {
                group,
                ..CuiFile::default()
            };
            let text = crate::ui::cui::xml::write(&file);
            let written = crate::io::write_file_atomic(&path, text.as_bytes());
            let path = path.display().to_string();
            Some(match written {
                Ok(()) => {
                    let print = crate::ui::cui::merge::print_of(text.as_bytes());
                    Ok(LoadedFile { path, file, print })
                }
                Err(e) => Err(Msg::PartialUnwritten(file.group, path, e.to_string())),
            })
        },
        move |made| match (made, what) {
            (Some(Ok(file)), Some(what)) => Message::Cui(crate::ui::cui::Msg::Editor(
                Msg::ToMadePartial(what, Box::new(file)),
            )),
            (Some(Ok(LoadedFile { path, file, print })), None) => {
                Message::Cui(crate::ui::cui::Msg::Loaded(path, Ok((file, print))))
            }
            (Some(Err(unwritten)), _) => Message::Cui(crate::ui::cui::Msg::Editor(unwritten)),
            (None, _) => Message::Noop,
        },
    )
}

/// Put `key` in `set`, or take it out when it is there: a fold.
pub(super) fn toggle(set: &mut std::collections::BTreeSet<String>, key: String) {
    if !set.remove(&key) {
        set.insert(key);
    }
}

/// Whether `msg` leaves the arrow keys with the list that has them: a
/// fold, a scroll, a drag over the window, a menu closing.
fn keeps_list_keys(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::Fold(_)
            | Msg::FoldTree(_)
            | Msg::FoldToolbox(_)
            | Msg::FoldMenu(_)
            | Msg::ListScroll(..)
            | Msg::TreeScroll(_)
            | Msg::TreeHeight(_)
            | Msg::PressAt(..)
            | Msg::FilesAt(_)
            | Msg::TreeMenu(_)
            | Msg::MoreMenu(..)
            | Msg::AddMenu
            | Msg::DragMove(_)
            | Msg::DragEnd
            | Msg::MenuClose
    )
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::cui::ToolbarItem;
    use crate::ui::window::cui_editor::{Dialog, Msg, TitleFor, ToolDraft, ToolField, TreeTarget};

    /// A message to the window: its edit stays in the working copy.
    fn send(app: &mut OpenCADStudio, msg: Msg) {
        let _ = app.update_cui_editor(msg);
    }

    /// A message to the window, then Apply: its edit is in effect.
    fn editor(app: &mut OpenCADStudio, msg: Msg) {
        send(app, msg);
        send(app, Msg::Apply);
    }

    /// The tool dialog's OK: `command` goes in after the picked row.
    fn add_command(app: &mut OpenCADStudio, command: &str) {
        app.cui_editor.as_mut().unwrap().command_draft = command.into();
        editor(app, Msg::AppendTool);
    }

    /// The title dialog's OK for a new toolbar.
    fn add_toolbar(app: &mut OpenCADStudio, title: &str) {
        app.cui_editor.as_mut().unwrap().toolbar_draft = title.into();
        editor(app, Msg::AppendToolbar);
    }

    /// The window's working copy.
    fn draft(app: &OpenCADStudio) -> &crate::ui::cui::merge::Cui {
        &app.cui_editor.as_ref().unwrap().draft.as_ref().unwrap().cui
    }

    /// An edit shows in the window only; Apply puts it in effect and
    /// writes it. Closed with edits not applied, the window asks: back to
    /// it, or closed without them.
    #[test]
    fn an_edit_waits_for_apply_and_closing_asks_first() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
        let on_disk = || {
            crate::ui::cui::store::user_file()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .unwrap_or_default()
        };
        let title = |cui: &crate::ui::cui::merge::Cui| {
            cui.resolved().toolbar("TB_Draw").unwrap().title.clone()
        };
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let shipped = title(&app.cui);
        let _ = app.open_customize(Some("TB_Draw".into()));
        send(&mut app, Msg::Title("Kept Back".into()));
        assert_eq!(title(draft(&app)), "Kept Back");
        assert_eq!(title(&app.cui), shipped);
        assert!(app.cui_draft_changed());
        assert!(!on_disk().contains("Kept Back"));
        send(&mut app, Msg::Apply);
        assert_eq!(title(&app.cui), "Kept Back");
        assert!(!app.cui_draft_changed());
        assert!(on_disk().contains("Kept Back"));

        // Closed with an edit not applied: asked first.
        send(&mut app, Msg::Title("Dropped".into()));
        let _ = app.update(crate::ui::message::Message::CloseModal);
        assert_eq!(
            app.cui_editor.as_ref().unwrap().dialog,
            Some(Dialog::ConfirmClose)
        );
        let _ = app.view_main();
        send(&mut app, Msg::CloseAnswer(None));
        assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());
        send(&mut app, Msg::Close);
        send(&mut app, Msg::CloseAnswer(Some(false)));
        assert!(app.cui_editor.is_none());
        assert_eq!(title(&app.cui), "Kept Back");

        // Answered "Apply": in effect.
        let _ = app.open_customize(Some("TB_Draw".into()));
        send(&mut app, Msg::Title("Applied".into()));
        send(&mut app, Msg::Close);
        send(&mut app, Msg::CloseAnswer(Some(true)));
        assert!(app.cui_editor.is_none());
        assert_eq!(title(&app.cui), "Applied");

        // Nothing changed: it closes without asking.
        let _ = app.open_customize(Some("TB_Draw".into()));
        send(&mut app, Msg::Close);
        assert!(app.cui_editor.is_none());

        // A partial file loaded in the window shows there; Cancel drops
        // it, Apply puts it in effect, and an unload waits for Apply too.
        let partial = || {
            let mut file = crate::ui::cui::CuiFile {
                group: "PTEST".into(),
                ..Default::default()
            };
            file.toolbars.push(crate::ui::cui::Toolbar {
                alias: "Mine".into(),
                title: "Mine".into(),
                ..Default::default()
            });
            file
        };
        let loaded =
            |cui: &crate::ui::cui::merge::Cui| cui.partials().iter().any(|p| p.group == "PTEST");
        let load = |app: &mut OpenCADStudio| {
            let _ = app.update_cui(crate::ui::cui::Msg::Loaded(
                "p.cui".into(),
                Ok((partial(), String::new())),
            ));
        };
        let _ = app.open_customize(None);
        load(&mut app);
        assert!(loaded(draft(&app)) && !loaded(&app.cui));
        send(&mut app, Msg::Close);
        send(&mut app, Msg::CloseAnswer(Some(false)));
        assert!(!loaded(&app.cui));
        let _ = app.open_customize(None);
        load(&mut app);
        send(&mut app, Msg::Ok);
        assert!(loaded(&app.cui));
        let _ = app.open_customize(None);
        send(&mut app, Msg::UnloadPartial("PTEST".into()));
        assert!(!loaded(draft(&app)) && loaded(&app.cui));
        send(&mut app, Msg::Apply);
        assert!(!loaded(&app.cui));
        send(&mut app, Msg::Close);
        let _ = crate::ui::cui::store::save_partials(&[]);
        let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    }

    /// A renamed toolbar stays shown under its old name until applied; Cancel
    /// drops the rename, Apply shows it under the new one.
    #[test]
    fn a_renamed_toolbar_moves_in_the_layout_once_applied() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.set_workspace("Classic");
        assert!(app.toolbar_layout().is_shown("TB_Draw"));
        let _ = app.open_customize(Some("TB_Draw".into()));
        send(&mut app, Msg::AliasDraft("draw-renamed".into()));
        send(&mut app, Msg::AliasCommit);
        assert!(app.toolbar_layout().is_shown("TB_Draw"));
        send(&mut app, Msg::Cancel);
        send(&mut app, Msg::CloseAnswer(Some(false)));
        assert!(app.toolbar_layout().is_shown("TB_Draw"));
        assert!(!app.toolbar_layout().is_shown("draw-renamed"));
        assert!(app.cui.resolved().toolbar("TB_Draw").is_some());

        let _ = app.open_customize(Some("TB_Draw".into()));
        send(&mut app, Msg::AliasDraft("draw-renamed".into()));
        send(&mut app, Msg::AliasCommit);
        send(&mut app, Msg::Ok);
        assert!(app.toolbar_layout().is_shown("draw-renamed"));
        assert!(!app.toolbar_layout().is_shown("TB_Draw"));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Customize… on a toolbar opens the window on it; a new toolbar with a
    /// tool, a flyout, a separator and a control shows at once.
    #[test]
    fn the_window_makes_a_toolbar_that_shows_at_once() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(Some("TB_Draw".into()));
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::Cui));
        assert_eq!(
            app.cui_editor.as_ref().unwrap().toolbar.as_deref(),
            Some("TB_Draw")
        );

        // Its list, folded shut, unfolds to show the new one.
        let fold = crate::ui::window::cui_editor::tree::node_fold(
            "",
            crate::ui::window::cui_editor::Node::Toolbars,
        );
        app.cui_editor.as_mut().unwrap().folded.insert(fold.clone());
        add_toolbar(&mut app, "My Toolbar");
        assert!(app.toolbar_layout().is_shown("TB_MyToolbar"));
        assert!(!app.cui_editor.as_ref().unwrap().folded.contains(&fold));
        add_command(&mut app, "LINE");
        editor(&mut app, Msg::AppendFlyout("TB_FlyZoom".into()));
        editor(&mut app, Msg::AppendSeparator);
        editor(
            &mut app,
            Msg::AppendControl(crate::ui::cui::ControlKind::Layer),
        );
        let toolbar = app.cui.resolved().toolbar("TB_MyToolbar").cloned().unwrap();
        assert!(
            matches!(&toolbar.items[0], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "LINE"))
        );
        assert!(matches!(&toolbar.items[1], ToolbarItem::Flyout(f) if f.target == "TB_FlyZoom"));
        assert!(matches!(toolbar.items[2], ToolbarItem::Separator));
        assert!(matches!(toolbar.items[3], ToolbarItem::Control(..)));
        // A control dragged from the Command List goes after the row it
        // is let go on.
        editor(
            &mut app,
            Msg::DragControl(crate::ui::cui::ControlKind::Color),
        );
        editor(
            &mut app,
            Msg::DropOn(TreeTarget::ToolbarItem("TB_MyToolbar".into(), 0)),
        );
        let toolbar = app.cui.resolved().toolbar("TB_MyToolbar").cloned().unwrap();
        assert_eq!(
            toolbar.items[1],
            ToolbarItem::Control(crate::ui::cui::ControlKind::Color, None)
        );

        // A bad name is refused with a reason.
        add_toolbar(&mut app, "Bad/Name");
        assert!(app.cui_editor.as_ref().unwrap().error.is_some());

        // A shipped toolbar: edited, then reverted.
        editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
        editor(&mut app, Msg::Delete);
        assert!(app.cui.user().toolbar("TB_Draw").is_some());
        editor(&mut app, Msg::SelectToolbar("TB_Draw".into()));
        editor(&mut app, Msg::Revert);
        assert!(app.cui.user().toolbar("TB_Draw").is_none());

        // The toolbar of one's own goes again.
        editor(&mut app, Msg::SelectToolbar("TB_MyToolbar".into()));
        editor(&mut app, Msg::Delete);
        assert!(app.cui.resolved().toolbar("TB_MyToolbar").is_none());
        assert!(!app.toolbar_layout().is_shown("TB_MyToolbar"));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Add puts the new item after the picked row; Move up takes it to the
    /// first place.
    #[test]
    fn add_goes_after_the_picked_row() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(Some("TB_Draw".into()));
        add_toolbar(&mut app, "Mine");
        editor(
            &mut app,
            Msg::AppendControl(crate::ui::cui::ControlKind::Layer),
        );
        editor(&mut app, Msg::AppendFlyout("TB_FlyZoom".into()));
        editor(&mut app, Msg::SelectItem("TB_Mine".into(), 0));
        editor(&mut app, Msg::AppendSeparator);
        let items =
            |app: &OpenCADStudio| app.cui.resolved().toolbar("TB_Mine").unwrap().items.clone();
        assert!(matches!(items(&app)[0], ToolbarItem::Control(..)));
        assert!(matches!(items(&app)[1], ToolbarItem::Separator));
        assert_eq!(app.cui_editor.as_ref().unwrap().item, Some(1));
        editor(&mut app, Msg::Move(true));
        assert!(matches!(items(&app)[0], ToolbarItem::Separator));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// The window draws without panicking for every node.
    #[test]
    fn every_node_draws() {
        use crate::ui::window::cui_editor::Node;
        // Each `editor` applies, which writes the file the other tests read.
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.open_customize(Some("TB_Draw".into()));
        editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
        let _ = app.view_main();
        for node in Node::ALL {
            editor(&mut app, Msg::Node(node));
            let _ = app.view_main();
        }
    }

    /// Each page keeps its search; it hides no toolbar that is just made.
    #[test]
    fn a_page_keeps_its_search_until_something_is_made() {
        let _file = crate::app::update::customization_file_lock();
        use crate::ui::window::cui_editor::Tab;
        let mut app = OpenCADStudio::new_for_test();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        app.cui.set_user(Default::default());
        let _ = app.open_customize(None);
        let searched = |app: &OpenCADStudio, tab| {
            let state = app.cui_editor.as_ref().unwrap();
            state.tree_search(tab).to_string()
        };
        send(&mut app, Msg::Tab(Tab::Toolbars));
        send(&mut app, Msg::TreeSearch("draw".into()));
        let _ = app.view_main();
        for tab in [Tab::Menus, Tab::Toolbars] {
            send(&mut app, Msg::Tab(tab));
        }
        assert_eq!(searched(&app, Tab::Toolbars), "draw");
        assert_eq!(searched(&app, Tab::Menus), "");
        send(
            &mut app,
            Msg::Dialog(Some(Dialog::Title(TitleFor::Toolbar(None), String::new()))),
        );
        send(&mut app, Msg::DialogTitle("Mine".into()));
        send(&mut app, Msg::DialogOk);
        assert_eq!(searched(&app, Tab::Toolbars), "");
    }

    /// The window's tabs, the tree's right-click menu, its dialogs, a tool
    /// dragged from the Command List, and Cancel, which takes it all
    /// back.
    #[test]
    fn the_tree_menu_and_dialogs_add_and_cancel_takes_them_back() {
        let _file = crate::app::update::customization_file_lock();
        use crate::ui::window::cui_editor::{Node, Tab};
        let mut app = OpenCADStudio::new_for_test();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        app.cui.set_user(Default::default());
        let _ = app.open_customize(None);
        // WSAUTOSAVE keeps the workspace in use as it is on screen.
        let opened = app.cui.user().clone();
        let _ = app.view_main();

        // Tabs pick their first node.
        send(&mut app, Msg::Tab(Tab::Menus));
        assert_eq!(app.cui_editor.as_ref().unwrap().node, Node::Menus);
        send(&mut app, Msg::Tab(Tab::Toolbars));
        assert_eq!(app.cui_editor.as_ref().unwrap().node, Node::Toolbars);

        // A right-click on a toolbar picks it and opens its menu where the
        // pointer is.
        send(
            &mut app,
            Msg::PressAt(iced::Point::new(40.0, 120.0), iced::Size::new(700.0, 600.0)),
        );
        send(
            &mut app,
            Msg::TreeMenu(TreeTarget::Toolbar("TB_Draw".into())),
        );
        let state = app.cui_editor.as_ref().unwrap();
        assert_eq!(state.toolbar.as_deref(), Some("TB_Draw"));
        assert_eq!(state.tree_menu, Some(TreeTarget::Toolbar("TB_Draw".into())));
        assert_eq!(state.menu_at, Some(iced::Point::new(40.0, 120.0)));
        let _ = app.view_main();

        // "Add tool…": a new tool, with its title and help.
        send(
            &mut app,
            Msg::Dialog(Some(Dialog::Tool {
                create: false,
                picked: None,
                toolbox: String::new(),
                draft: ToolDraft::default(),
                replace: false,
            })),
        );
        assert!(app.cui_editor.as_ref().unwrap().tree_menu.is_none());
        let _ = app.view_main();
        send(&mut app, Msg::DialogCreate(true));
        send(
            &mut app,
            Msg::DialogField(ToolField::Command, "DONUT".into()),
        );
        send(&mut app, Msg::DialogField(ToolField::Title, "Ring".into()));
        send(
            &mut app,
            Msg::DialogField(ToolField::Help, "A filled ring".into()),
        );
        // "…": a small and a large picture file, back in Add tool.
        send(&mut app, Msg::ToolImage);
        {
            use crate::ui::window::cui_editor::picture::{PicEdit, PicKind};
            send(&mut app, Msg::Pic(PicEdit::Kind(PicKind::File)));
            send(&mut app, Msg::Pic(PicEdit::Two(true)));
            let Some(Dialog::Picture(pic)) =
                app.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
            else {
                panic!("Tool image is open");
            };
            pic.take_file(false, "ring16.png".into());
            pic.take_file(true, "ring32.png".into());
            let _ = app.view_main();
            send(&mut app, Msg::Pic(PicEdit::Ok));
        }
        let Some(Dialog::Tool { draft: tool, .. }) =
            app.cui_editor.as_ref().and_then(|s| s.dialog.as_ref())
        else {
            panic!("back in Add tool");
        };
        assert_eq!(
            (tool.small.as_str(), tool.large.as_str()),
            ("file:ring16.png", "file:ring32.png")
        );
        let _ = app.view_main();
        send(&mut app, Msg::DialogOk);
        let draw = draft(&app).resolved().toolbar("TB_Draw").cloned().unwrap();
        let ToolbarItem::Tool(ring) = draw.items.last().unwrap() else {
            panic!("a tool at the end of Draw");
        };
        assert_eq!(
            (
                ring.title.as_str(),
                ring.help.as_str(),
                crate::ui::cui::xml::macro_as_line(&ring.command).unwrap_or_default()
            ),
            ("Ring", "A filled ring", "DONUT".to_string())
        );
        assert_eq!(
            (ring.small.clone(), ring.large.clone()),
            (
                Some(crate::ui::cui::Image::File("ring16.png".into())),
                Some(crate::ui::cui::Image::File("ring32.png".into()))
            )
        );
        assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());

        // "Add toolbar…": a title.
        send(
            &mut app,
            Msg::Dialog(Some(Dialog::Title(TitleFor::Toolbar(None), String::new()))),
        );
        let _ = app.view_main();
        send(&mut app, Msg::DialogTitle("Mine".into()));
        send(&mut app, Msg::DialogOk);
        assert!(draft(&app)
            .resolved()
            .toolbars
            .iter()
            .any(|t| t.title == "Mine"));
        // Not in effect before Apply.
        assert!(!app
            .cui
            .resolved()
            .toolbars
            .iter()
            .any(|t| t.title == "Mine"));

        // A tool dragged from the Command List keeps its title.
        let line = ToolDraft {
            title: "My Line".into(),
            command: "LINE".into(),
            ..ToolDraft::default()
        };
        send(&mut app, Msg::SelectToolbar("TB_Draw".into()));
        send(&mut app, Msg::DragTool(line));
        send(
            &mut app,
            Msg::DropOn(TreeTarget::ToolbarItem("TB_Draw".into(), 0)),
        );
        let draw = draft(&app).resolved().toolbar("TB_Draw").cloned().unwrap();
        assert!(matches!(&draw.items[1], ToolbarItem::Tool(t) if t.title == "My Line"));
        assert!(app.cui_editor.as_ref().unwrap().drag.is_none());

        // Cancel asks first; not applied, the user's file is as it was
        // when the window opened.
        send(&mut app, Msg::Cancel);
        assert_eq!(
            app.cui_editor.as_ref().unwrap().dialog,
            Some(Dialog::ConfirmClose)
        );
        send(&mut app, Msg::CloseAnswer(Some(false)));
        assert!(app.cui_editor.is_none());
        assert_eq!(*app.cui.user(), opened);
        assert!(!app
            .cui
            .resolved()
            .toolbars
            .iter()
            .any(|t| t.title == "Mine"));
        let _ = crate::ui::cui::store::save_user(&Default::default());
        // Was `a_command_is_dragged_in_or_clicked_in`.
        {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.open_customize(None);
            let tool = |command: &str| ToolDraft {
                title: command.into(),
                command: command.into(),
                ..ToolDraft::default()
            };
            editor(
                &mut app,
                Msg::Node(crate::ui::window::cui_editor::Node::Toolbars),
            );
            editor(&mut app, Msg::DragTool(tool("CIRCLE")));
            // Moved, a preview of the tool follows the pointer.
            send(&mut app, Msg::DragMove(iced::Point::new(500.0, 100.0)));
            send(&mut app, Msg::DragMove(iced::Point::new(200.0, 120.0)));
            assert_eq!(
                app.cui_editor.as_ref().unwrap().drag_at,
                Some((
                    iced::Point::new(500.0, 100.0),
                    iced::Point::new(200.0, 120.0)
                ))
            );
            let _ = app.view_main();
            editor(
                &mut app,
                Msg::DropOn(TreeTarget::ToolbarItem("TB_Draw".into(), 0)),
            );
            editor(&mut app, Msg::DragEnd);
            let draw = app.cui.resolved().toolbar("TB_Draw").cloned().unwrap();
            assert!(
                matches!(&draw.items[1], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
            );
            let state = app.cui_editor.as_ref().unwrap();
            assert!(state.drag.is_none() && state.drag_at.is_none());

            // A double-click adds after the picked item: the one just dropped.
            editor(&mut app, Msg::DragTool(tool("ARC")));
            editor(&mut app, Msg::AddTool(tool("ARC")));
            let draw = app.cui.resolved().toolbar("TB_Draw").cloned().unwrap();
            assert!(
                matches!(&draw.items[2], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "ARC"))
            );
            let _ = crate::ui::cui::store::save_user(&Default::default());
        }
    }

    /// Manage lists a toolbar of the user's as added; unchecked, OK puts
    /// it back (gone), and Apply makes that so. Revert to defaults unchecks
    /// everything, Retain customizations checks it again.
    #[test]
    fn manage_puts_an_unchecked_change_back() {
        use crate::ui::cui::changes::{Kind, Part};
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(Some("TB_Draw".into()));
        add_toolbar(&mut app, "Mine");
        let list = crate::ui::cui::changes::changes(&app.cui);
        let mine = list
            .iter()
            .find(|c| c.part == Part::Toolbar("TB_Mine".into()))
            .expect("the new toolbar is listed");
        assert_eq!(mine.kind, Kind::Added);

        send(&mut app, Msg::Dialog(Some(Dialog::Manage)));
        send(&mut app, Msg::ManageAll(false));
        assert!(!app.cui_editor.as_ref().unwrap().manage.unchecked.is_empty());
        send(&mut app, Msg::ManageAll(true));
        assert!(app.cui_editor.as_ref().unwrap().manage.unchecked.is_empty());
        send(
            &mut app,
            Msg::ManageCheck(Part::Toolbar("TB_Mine".into()), false),
        );
        send(&mut app, Msg::ManageOk);
        assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());
        assert!(draft(&app).resolved().toolbar("TB_Mine").is_none());
        send(&mut app, Msg::Apply);
        assert!(app.cui.resolved().toolbar("TB_Mine").is_none());
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Menus, the Quick Access Toolbar, the right-click menu and workspaces
    /// are edited in the same window, and take effect at once.
    #[test]
    fn the_other_nodes_edit_menus_qat_context_and_workspaces() {
        let _file = crate::app::update::customization_file_lock();
        use crate::ui::cui::MenuItem;
        use crate::ui::window::cui_editor::Node;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);

        // Menus: an item at the end of File, renamed, moved up, reverted.
        editor(&mut app, Msg::Node(Node::Menus));
        editor(&mut app, Msg::SelectMenu(("mnFile".into(), Vec::new())));
        add_command(&mut app, "CIRCLE");
        let path = app.cui_editor.as_ref().unwrap().menu.clone().unwrap();
        let last = app.cui.resolved().menu("mnFile").unwrap().items.len() - 1;
        assert_eq!(path, ("mnFile".to_string(), vec![last]));
        editor(&mut app, Msg::Label("&Round".into()));
        editor(&mut app, Msg::Move(true));
        let file = app.cui.resolved().menu("mnFile").cloned().unwrap();
        assert!(
            matches!(&file.items[last - 1], MenuItem::Item(t) if t.title == "&Round" && crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
        );
        editor(&mut app, Msg::Revert);
        assert!(app.cui.user().menu("mnFile").is_none());

        // A menu of one's own.
        app.cui_editor.as_mut().unwrap().menu_draft = "Mine".into();
        editor(&mut app, Msg::AppendMenu);
        assert!(app.cui.resolved().menus.iter().any(|m| m.title == "Mine"));
        editor(&mut app, Msg::Delete);
        assert!(!app.cui.resolved().menus.iter().any(|m| m.title == "Mine"));

        // The QAT: a tool added after the picked item, then taken out.
        editor(&mut app, Msg::Node(Node::Qat));
        let before = app.cui.resolved().qat.as_ref().map_or(0, |q| q.items.len());
        editor(&mut app, Msg::SelectQat(0));
        add_command(&mut app, "CIRCLE");
        let qat = app.cui.resolved().qat.clone().unwrap();
        assert_eq!(qat.items.len(), before + 1);
        assert!(
            matches!(&qat.items[1], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
        );
        editor(&mut app, Msg::Delete);
        assert_eq!(app.cui.resolved().qat.as_ref().unwrap().items.len(), before);
        editor(&mut app, Msg::Revert);
        assert!(app.cui.user().qat.is_none());

        // A right-click menu, edited as a menu: a submenu deleted is gone
        // from the menu shown with nothing selected, a command added after
        // the picked row shows, a row dragged onto another takes its place,
        // and Revert brings back the shipped menu.
        use crate::ui::cui::shortcut::DEFAULT;
        use crate::ui::popup::context_menu::MenuAction;
        editor(&mut app, Msg::Node(Node::ShortcutMenus));
        let shown = |app: &OpenCADStudio| -> Vec<MenuAction> {
            app.current_context_menu()
                .selectable()
                .into_iter()
                .map(|s| s.action)
                .collect()
        };
        let clipboard =
            MenuAction::ToggleSubmenu(crate::ui::popup::context_menu::SubmenuId::Clipboard);
        assert!(shown(&app).contains(&clipboard));
        let default = app.cui.resolved().shortcut_menu(DEFAULT).unwrap().clone();
        let at = default
            .items
            .iter()
            .position(|i| matches!(i, MenuItem::Sub(s) if s.alias == "mnClipboard"))
            .unwrap();
        editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![at])));
        editor(&mut app, Msg::Delete);
        assert!(!shown(&app).contains(&clipboard));
        assert!(app.cui.user().shortcut_menu(DEFAULT).is_some());
        editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![0])));
        add_command(&mut app, "CIRCLE");
        let circle = MenuAction::Command("CIRCLE".into());
        assert!(shown(&app).contains(&circle));
        let menu = |app: &OpenCADStudio| {
            app.cui
                .resolved()
                .shortcut_menu(DEFAULT)
                .unwrap()
                .items
                .clone()
        };
        assert!(
            matches!(&menu(&app)[1], MenuItem::Item(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
        );
        editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![1])));
        editor(
            &mut app,
            Msg::DropOn(TreeTarget::Menu((DEFAULT.into(), vec![0]))),
        );
        assert!(
            matches!(&menu(&app)[0], MenuItem::Item(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
        );
        editor(&mut app, Msg::SelectMenu((DEFAULT.into(), Vec::new())));
        editor(&mut app, Msg::Revert);
        assert!(app.cui.user().shortcut_menu(DEFAULT).is_none());
        assert!(shown(&app).contains(&clipboard));
        assert!(!shown(&app).contains(&circle));

        // Workspaces: the one in use follows a toolbar taken out, once
        // applied.
        editor(&mut app, Msg::Node(Node::Workspaces));
        let _ = app.set_workspace("Classic");
        let alias = app.cui.resolved().workspace("Classic").unwrap().toolbars[0]
            .alias
            .clone();
        assert!(app.toolbar_layout().is_shown(&alias));
        use crate::ui::window::cui_editor::workspaces::WsEdit;
        let ws = |e: WsEdit| Msg::Ws(e);
        use crate::ui::cui::edit_workspace::WsList;
        editor(
            &mut app,
            ws(WsEdit::Remove("Classic".into(), WsList::Toolbars, 0)),
        );
        editor(&mut app, Msg::Apply);
        assert!(!app.toolbar_layout().is_shown(&alias));
        assert!(!app
            .cui
            .resolved()
            .workspace("Classic")
            .unwrap()
            .toolbars
            .iter()
            .any(|t| t.alias == alias));
        editor(
            &mut app,
            ws(WsEdit::Add("Classic".into(), WsList::Toolbars, Some(0))),
        );
        editor(&mut app, Msg::DialogPicked(alias.clone()));
        editor(&mut app, Msg::DialogOk);
        editor(&mut app, Msg::Apply);
        assert!(app.toolbar_layout().is_shown(&alias));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}
