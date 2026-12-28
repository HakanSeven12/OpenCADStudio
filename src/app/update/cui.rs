//! The customization files: a partial file read by CUILOAD.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::{Msg, Tristate, WsQat};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::LoadedFile;

impl OpenCADStudio {
    pub(in crate::app) fn update_cui(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            // With the Customize window open it goes in its working copy:
            // Apply puts it in effect, Cancel drops it.
            Msg::Loaded(path, Ok((file, print))) if self.cui_editor.is_some() => {
                let _ = self.take_in_partial(LoadedFile { path, file, print });
            }
            Msg::Loaded(path, file) => self.finish_partial_load(&path, file),
            Msg::ExportTo(path) => self.export_customizations_to(&path),
            Msg::ImportRead(path, read) => self.show_cui_import(path, read),
            Msg::Editor(msg) => return self.update_cui_editor(msg),
        }
        Task::none()
    }

    /// Put `user` in place of the user's customization file: in effect,
    /// in the Customize window's working copy, and written.
    pub(in crate::app) fn set_user_cui(&mut self, user: crate::ui::cui::CuiFile) {
        if let Some(draft) = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.as_mut())
        {
            draft.cui.set_user(user.clone());
        }
        self.cui.set_user(user);
        self.cui_changed();
        let saved = crate::ui::cui::store::save_user(self.cui.user());
        self.note_cui_save(saved);
    }

    /// Read the user's customization file and the partial files, reporting
    /// once any that cannot be read (the shipped file stands in).
    pub(in crate::app) fn load_customization(&mut self) {
        let loaded = crate::ui::cui::store::load();
        // Older settings had every tab in their one ribbon workspace.
        let from_older = !self.prefs.layout_in_cui && !self.prefs.ribbon_closed;
        self.cui = loaded.cui;
        self.publish_shipped_tabs();
        self.migrate_qat();
        self.migrate_qat_layer_width();
        let ribbon_gone = self.leave_the_ribbon_workspace(from_older);
        self.move_layout_into_workspace();
        self.migrate_context_menu();
        self.migrate_user_commands();
        self.migrate_ribbon_panels();
        self.migrate_shortcut_keys();
        self.migrate_saved_workspaces();
        self.cui_changed();
        // The workspace in use shows as the customization keeps it (its
        // ribbon, menu bar, toolbars and panels); one that is gone, the one
        // in its place. Its On Switch commands do not run.
        let _ = self.set_workspace(&self.workspace_name());
        if ribbon_gone {
            let info = crate::tr!("cui", "ribbon-workspace-gone");
            self.command_line.push_info(&info);
        }
        for problem in loaded.problems {
            self.command_line
                .push_error(&crate::tr!("cui", "read-failed", problem = problem));
        }
    }

    /// OCS had a workspace "Ribbon" with every tab: who used it (or, with
    /// settings `from_older` versions, none by name) goes on in Drafting &
    /// Annotation. Whether that is so; a copy of the user's own stays.
    fn leave_the_ribbon_workspace(&mut self, from_older: bool) -> bool {
        let in_use = self.prefs.workspace.trim();
        let named = in_use.eq_ignore_ascii_case("Ribbon");
        let resolved = self.cui.resolved();
        if !(named || from_older && in_use.is_empty()) || resolved.workspace("Ribbon").is_some() {
            return false;
        }
        let Some(next) = resolved.workspace_by_id(crate::ui::cui::RIBBON_WORKSPACE) else {
            return false;
        };
        self.prefs.workspace = next.name.clone();
        true
    }

    /// At start: the workspace the customization marks as default, over
    /// the one in use last; without one marked, the one in use last.
    pub(in crate::app) fn start_in_default_workspace(&mut self) {
        let marked = self
            .cui
            .resolved()
            .workspaces
            .iter()
            .find(|w| w.default)
            .map(|w| w.name.clone());
        if let Some(name) = marked.filter(|name| !name.eq_ignore_ascii_case(&self.prefs.workspace))
        {
            let _ = self.set_workspace(&name);
        }
    }

    /// The customization in effect changed: the menu bar follows it (not
    /// while the Customize window edits its working copy).
    pub(in crate::app) fn cui_changed(&mut self) {
        if self.cui_drafting() {
            return;
        }
        // The user's pictures first: the menus and the search look them up.
        let resolved = self.cui.resolved();
        crate::ui::user_commands::publish_help(crate::ui::cui::command::own_help(resolved));
        self.ribbon
            .set_user_commands(crate::ui::cui::command::user_commands(resolved));
        crate::ui::user_commands::publish_faces(crate::ui::cui::command::own_faces(&self.cui));
        let workspace = self.workspace_name();
        self.ribbon.menu_set = self.ribbon.menu_set.next_for(&self.cui, &workspace);
        self.apply_cui_qat();
        self.show_user_ribbon();
        self.refresh_cui_bindings();
    }

    /// The customization learns the ribbon tabs that come with OCS and those
    /// of the plugins, so a workspace listing its tabs gets one added since.
    pub(in crate::app) fn publish_shipped_tabs(&mut self) {
        let tabs = self
            .ribbon
            .shipped_tabs()
            .into_iter()
            .filter(|(id, _)| !matches!(*id, "table_cell" | "text_editor"))
            .map(|(id, _)| id.to_string())
            .collect::<Vec<_>>();
        // The Customize window's working copy too: Apply puts it in effect.
        let state = self.cui_editor.as_mut();
        if let Some(draft) = state.and_then(|state| state.draft.as_mut()) {
            draft.cui.set_shipped_tabs(tabs.clone());
        }
        self.cui.set_shipped_tabs(tabs);
    }

    /// The ribbon shows the user's own tabs and panels the customization
    /// holds, those the current workspace lets through.
    pub(in crate::app) fn show_user_ribbon(&mut self) {
        // The workspace lists (the Quick Access Toolbar's, the status
        // bar's gear) follow too.
        self.ribbon.workspaces = self.cui.resolved().switch_items();
        self.ribbon.current_workspace = self.workspace_name();
        let resolved = self.cui.resolved();
        let workspace = resolved.workspace(&self.workspace_name()).cloned();
        // A workspace that lists ribbon tabs shows only those of the tabs
        // that come with OCS; one that lists none shows them all. The tabs
        // the user hid stay hidden either way. At start too, not only on a
        // switch: a partial file's workspace shows its own tabs alone.
        self.ribbon.set_workspace_tabs(
            workspace
                .as_ref()
                .and_then(|w| w.ribbon_tabs.as_ref())
                .map(|tabs| tabs.iter().map(|t| t.id.clone()).collect()),
        );
        // The tabs and panels it hides, hidden (a right-click shows them).
        self.show_workspace_ribbon_hidden(workspace.as_ref());
        let resolved = self.cui.resolved();
        let tabs = resolved.ribbon_tabs.clone();
        let panels = resolved.ribbon_panels.clone();
        self.ribbon.set_context_rules(&resolved.tab_rules);
        // A workspace that lists no tabs shows them all, but one of OCS or
        // the user's own leaves out a partial file's.
        let cui = &self.cui;
        let partial_workspace = workspace.as_ref().is_some_and(|w| {
            cui.partials().iter().any(|p| {
                p.workspaces
                    .iter()
                    .any(|pw| pw.uid().eq_ignore_ascii_case(w.uid()))
            })
        });
        self.ribbon
            .set_user_ribbon(&tabs, &panels, |alias| match &workspace {
                Some(w) if w.ribbon_tabs.is_some() => w.lists_ribbon_tab(alias),
                _ => partial_workspace || !cui.from_partial(alias),
            });
    }

    /// The commands an older settings file kept move into the user's
    /// customization file, once: each a command of its own, typed by its
    /// name. One whose name a command of the file is typed by already
    /// stays out.
    fn migrate_user_commands(&mut self) {
        use crate::ui::cui::command::CommandDef;
        let resolved = self.cui.resolved();
        let typed: std::collections::HashSet<String> = resolved
            .commands
            .iter()
            .filter_map(CommandDef::typed_name)
            .collect();
        let old: Vec<_> = self
            .ribbon
            .user_commands()
            .iter()
            .filter(|c| {
                let name = c.name.trim().to_ascii_uppercase();
                !name.is_empty() && !typed.contains(&name)
            })
            .cloned()
            .collect();
        if old.is_empty() {
            return;
        }
        let mut user = self.cui.user().clone();
        crate::ui::cui::legacy_panels::add_commands(&mut user, resolved, &old);
        // They work this session even when the file cannot be written.
        let saved = crate::ui::cui::store::save_user(&user);
        self.note_cui_save(saved);
        self.cui.set_user(user);
        self.save_config();
    }

    /// The ribbon panels an older settings file kept move into the user's
    /// customization file, on the My Tools tab, once.
    fn migrate_ribbon_panels(&mut self) {
        let old = self.ribbon.take_legacy_panels();
        if old.is_empty() {
            return;
        }
        let mut user = self.cui.user().clone();
        let moved =
            crate::ui::cui::legacy_panels::add_to_my_tools(&mut user, self.cui.resolved(), &old);
        if moved > 0 && crate::ui::cui::store::save_user(&user).is_err() {
            // Kept for this session.
            let mut layout = self.ribbon.layout().clone();
            layout.custom_panels = old;
            self.ribbon.set_layout(layout);
            return;
        }
        self.cui.set_user(user);
        self.save_config();
    }

    /// The QAT the customization file holds, as the ribbon draws it.
    fn cui_qat(&self) -> Vec<crate::ui::ribbon::QatItem> {
        let resolved = self.cui.resolved();
        match &resolved.qat {
            Some(def) => crate::ui::cui::qat::to_ribbon(def, resolved),
            None => crate::ui::ribbon::default_qat(),
        }
    }

    /// The widths the customization file gives the lists of the QAT.
    fn cui_qat_widths(&self) -> Vec<(crate::ui::ribbon::QatBuiltin, Option<u16>)> {
        let qat = self.cui.resolved().qat.as_ref();
        qat.map(crate::ui::cui::qat::widths).unwrap_or_default()
    }

    /// The width of the QAT's layer list; `None` when the QAT has none.
    pub(in crate::app) fn qat_layer_width(&self) -> Option<u16> {
        self.cui_qat_widths()
            .iter()
            .find(|(control, _)| *control == crate::ui::ribbon::QatBuiltin::LayerCombo)
            .map(|(_, width)| width.unwrap_or(crate::ui::prefs::QAT_LAYER_WIDTH_MIN))
    }

    /// The QAT shows its layer list `width` wide, without keeping it.
    pub(in crate::app) fn show_qat_layer_width(&mut self, width: u16) {
        let mut widths = self.cui_qat_widths();
        let list = widths
            .iter_mut()
            .find(|(control, _)| *control == crate::ui::ribbon::QatBuiltin::LayerCombo);
        if let Some((_, set)) = list {
            *set = Some(width);
        }
        self.ribbon.set_qat_widths(widths);
    }

    /// The width of the QAT's layer list goes into the user's customization
    /// file, as the Customize window puts it.
    pub(in crate::app) fn set_qat_layer_width(&mut self, width: u16) {
        use crate::ui::cui::{ControlKind, ToolbarItem};
        if self.qat_layer_width().is_none_or(|now| now == width) {
            return;
        }
        let Some(mut qat) = self.cui.resolved().qat.clone() else {
            return;
        };
        for item in &mut qat.items {
            if let ToolbarItem::Control(ControlKind::Layer, set) = item {
                *set = Some(width);
                break;
            }
        }
        let mut user = self.cui.user().clone();
        user.qat = Some(qat);
        self.set_user_cui(user);
    }

    /// Settings from before the customization file kept the width of the
    /// QAT's layer list: it moves there, once, unless the file has one.
    fn migrate_qat_layer_width(&mut self) {
        use crate::ui::prefs::QAT_LAYER_WIDTH_MIN;
        let saved = std::mem::replace(&mut self.prefs.qat_layer_width, QAT_LAYER_WIDTH_MIN);
        if saved != QAT_LAYER_WIDTH_MIN && self.qat_layer_width() == Some(QAT_LAYER_WIDTH_MIN) {
            self.set_qat_layer_width(saved);
        }
    }

    /// The ribbon draws the customization file's QAT.
    pub(in crate::app) fn apply_cui_qat(&mut self) {
        self.ribbon.set_qat_widths(self.cui_qat_widths());
        let qat = self.cui_qat();
        if self.ribbon.layout().qat != qat {
            let mut layout = self.ribbon.layout().clone();
            layout.qat = qat;
            self.ribbon.set_layout(layout);
        }
    }

    /// The QAT was changed on the ribbon (its ▾ Customize menu, a right-
    /// click): the change goes into the user's customization file.
    pub(in crate::app) fn sync_qat_into_cui(&mut self) {
        let shown = self.ribbon.layout().qat.clone();
        if shown == self.cui_qat() {
            return;
        }
        let mut user = self.cui.user().clone();
        user.qat = Some(crate::ui::cui::qat::from_ribbon(
            &shown,
            &self.cui_qat_widths(),
        ));
        let saved = crate::ui::cui::store::save_user(&user);
        self.note_cui_save(saved);
        self.cui.set_user(user);
        self.ribbon.set_qat_widths(self.cui_qat_widths());
        let workspace = self.workspace_name();
        self.ribbon.menu_set = self.ribbon.menu_set.next_for(&self.cui, &workspace);
    }

    /// Settings from before the QAT moved into the customization file: a
    /// QAT changed there moves into the user's file, once.
    fn migrate_qat(&mut self) {
        let saved = self.ribbon.layout().qat.clone();
        if self.cui.user().qat.is_some() || saved == crate::ui::ribbon::default_qat() {
            return;
        }
        let mut user = self.cui.user().clone();
        user.qat = Some(crate::ui::cui::qat::from_ribbon(&saved, &[]));
        if crate::ui::cui::store::save_user(&user).is_ok() {
            self.cui.set_user(user);
        }
    }

    /// Settings from before the workspace layout moved into the
    /// customization file: the layout they kept goes into the current
    /// workspace of the user's file, once, so nothing changes on screen.
    /// Not written, they stay for the next start.
    pub(in crate::app) fn move_layout_into_workspace(&mut self) {
        if self.prefs.layout_in_cui {
            return;
        }
        let current = self.workspace_name();
        let resolved = self.cui.resolved();
        let mut user = self.cui.user().clone();
        // Each workspace once, with all it takes (an edit starts from the
        // workspace as in effect).
        let layout = self.ribbon.layout();
        let ribbon_hidden = !layout.hidden_tabs.is_empty() || !layout.hidden_panels.is_empty();
        let panels = self.workspace_panels_now();
        let mut names = vec![current.clone()];
        // Hidden tabs and panels were hidden in every workspace, and so
        // was the Quick Access Toolbar.
        let qat_hidden = layout.qat_hidden;
        if ribbon_hidden || qat_hidden {
            names.extend(resolved.workspaces.iter().map(|w| w.name.clone()));
        }
        names.sort_by_key(|n| n.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        for name in names.iter().filter(|n| resolved.workspace(n).is_some()) {
            let moved = crate::ui::cui::edit::edit_workspace(&mut user, resolved, name, |w| {
                if name.eq_ignore_ascii_case(&current) {
                    w.menubar = Tristate::of(self.prefs.show_menu_bar);
                    w.ribbon = Tristate::of(!self.prefs.ribbon_closed);
                    w.qat = WsQat::of(layout);
                    // The pallets, all of them, where they are.
                    w.panels = super::workspace_switch::with_kept(panels.clone(), &w.panels);
                    w.stacks = self.workspace_stacks_now(&w.stacks);
                }
                if qat_hidden {
                    w.qat = WsQat::Hidden;
                }
                if ribbon_hidden {
                    self.move_ribbon_hidden(w);
                }
            });
            if moved.is_err() {
                return;
            }
        }
        // Panel orders go into the tabs.
        self.move_panel_orders(&mut user);
        if crate::ui::cui::store::save_user(&user).is_err() {
            return;
        }
        self.cui.set_user(user);
        let mut layout = self.ribbon.layout().clone();
        layout.panel_order.clear();
        self.ribbon.set_layout(layout);
        self.prefs.layout_in_cui = true;
        self.save_config();
    }

    /// The workspaces WSSAVE kept in the settings move into the user's
    /// customization file, once: each like Classic or, with the ribbon,
    /// like Drafting & Annotation but with every tab, with the
    /// ribbon tabs and panels it hid. One whose name is taken stays out.
    /// Not written, they stay for the next start.
    fn migrate_saved_workspaces(&mut self) {
        use crate::ui::cui::workspace::new_workspace_id;
        if self.prefs.saved_workspaces.is_empty() {
            return;
        }
        // The names were compared without case and punctuation.
        let plain = |name: &str| -> String {
            name.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        let resolved = self.cui.resolved();
        let mut user = self.cui.user().clone();
        let mut names: Vec<String> = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        for workspace in &resolved.workspaces {
            names.push(plain(&workspace.name));
            ids.push(workspace.uid().to_ascii_lowercase());
        }
        for old in &self.prefs.saved_workspaces {
            let name = old.name.trim();
            if name.is_empty() || names.contains(&plain(name)) {
                continue;
            }
            let like = if old.toolbar {
                crate::ui::cui::CLASSIC_WORKSPACE
            } else {
                crate::ui::cui::RIBBON_WORKSPACE
            };
            let like = resolved.workspace_by_id(like);
            let mut workspace = like.cloned().unwrap_or_default();
            // It had every tab and menu; those it hid are hidden below.
            workspace.ribbon_tabs = None;
            workspace.menus = None;
            workspace.id = new_workspace_id(name, |id| ids.contains(&id.to_ascii_lowercase()));
            workspace.name = name.to_string();
            workspace.description.clear();
            workspace.default = false;
            workspace.ribbon = Tristate::of(!old.toolbar);
            self.set_ribbon_hidden(&mut workspace, &old.hidden_tabs, &old.hidden_panels);
            crate::ui::cui::edit::stamp_known(&mut workspace, resolved);
            names.push(plain(name));
            ids.push(workspace.uid().to_ascii_lowercase());
            user.workspaces.push(workspace);
        }
        if crate::ui::cui::store::save_user(&user).is_err() {
            return;
        }
        self.cui.set_user(user);
        self.prefs.saved_workspaces.clear();
        self.save_config();
    }

    /// Settings from before the right-click menu's edits moved into the
    /// customization file: they move into the user's file, once.
    fn migrate_context_menu(&mut self) {
        let saved = self.menus.context_menu_custom.clone();
        if saved == Default::default() {
            return;
        }
        // Carried over into the user's Default and Edit menus, then dropped
        // from the settings.
        self.cui.take_in_context_menu(&saved);
        if crate::ui::cui::store::save_user(self.cui.user()).is_ok() {
            self.menus.context_menu_custom = Default::default();
        }
    }
}

/// Tests that write the user's customization file and read it back take
/// this first: they share one test folder.
#[cfg(test)]
pub(crate) fn customization_file_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::ribbon::{default_qat, QatBuiltin, QatItem};

    /// Older settings: the menu bar, ribbon and QAT place move into the
    /// current workspace once, and the settings no longer write them.
    #[test]
    fn the_layout_moves_from_the_settings_into_the_workspace() {
        let _file = super::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        let name = "Drafting & Annotation".to_string();
        app.prefs.workspace = name.clone();
        app.prefs.layout_in_cui = false;
        app.prefs.show_menu_bar = false;
        app.prefs.ribbon_closed = true;
        app.move_layout_into_workspace();
        let workspace = app.cui.resolved().workspace(&name).unwrap();
        assert_eq!(workspace.menubar, crate::ui::cui::Tristate::Off);
        assert_eq!(workspace.ribbon, crate::ui::cui::Tristate::Off);
        // The pallets moved with it.
        assert!(workspace.panels.iter().any(|p| p.id == "PROPERTIES"));
        assert!(workspace.stacks.iter().any(|s| s.id == "LDOCK"));
        assert!(app.prefs.layout_in_cui);
        let text = serde_json::to_string(&app.current_config()).unwrap();
        assert!(!text.contains("show_menu_bar") && !text.contains("ribbon_closed"));
        assert!(!text.contains("\"folded\"") && !text.contains("show_layers"));
        assert!(!text.contains("qat_position") && !text.contains("toolbar_layouts"));
        // Once moved, it is not moved again.
        app.prefs.show_menu_bar = true;
        app.move_layout_into_workspace();
        assert_eq!(
            app.cui.resolved().workspace(&name).unwrap().menubar,
            crate::ui::cui::Tristate::Off
        );
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Workspaces WSSAVE kept in older settings move into the file once,
    /// with what they hid; one whose name is taken changes nothing.
    #[test]
    fn workspaces_saved_in_older_settings_move_into_the_file() {
        use crate::ui::cui::Tristate;
        let _file = super::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        app.prefs = serde_json::from_str(
            r#"{"layout_in_cui":true,"saved_workspaces":[
                {"name":"Plan work","toolbar":false,
                 "hidden_tabs":["insert"],"hidden_panels":["draw/Modify"]},
                {"name":"Old look","toolbar":true},
                {"name":"classic","toolbar":false}]}"#,
        )
        .expect("older settings");
        app.load_customization();
        let resolved = app.cui.resolved();
        let plan = resolved.workspace("Plan work").expect("moved");
        assert_eq!(plan.ribbon, Tristate::On);
        let (tabs, panels) = app.ribbon_hidden_of(plan);
        assert!(tabs.contains("insert"), "{tabs:?}");
        assert!(panels.contains("draw/Modify"), "{panels:?}");
        let classic = resolved.workspace("Classic").unwrap();
        let old = resolved.workspace("Old look").expect("moved");
        assert_eq!(old.ribbon, Tristate::Off);
        assert_eq!(old.menubar, classic.menubar);
        assert_eq!(old.toolbars, classic.toolbars);
        assert_ne!(old.uid(), classic.uid());
        assert_eq!(classic.ribbon, Tristate::Off);
        assert_eq!(app.cui.user().workspaces.len(), 2);
        let config = serde_json::to_string(&app.current_config()).unwrap();
        assert!(!config.contains("saved_workspaces"));
        // The next start finds them in the file and adds nothing.
        app.load_customization();
        assert_eq!(app.cui.user().workspaces.len(), 2);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// At start the workspace marked default wins over the one in use
    /// last; without one marked, the one in use last stays.
    #[test]
    fn the_default_workspace_wins_at_start() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.set_workspace("Drafting & Annotation");
        app.start_in_default_workspace();
        assert_eq!(app.workspace_name(), "Drafting & Annotation");
        let mut mine = app.cui.resolved().workspace("Classic").cloned().unwrap();
        mine.name = "Mine".into();
        mine.id = "WS_Mine".into();
        mine.default = true;
        let mut user = app.cui.user().clone();
        user.workspaces.push(mine);
        app.cui.set_user(user);
        app.start_in_default_workspace();
        assert_eq!(app.workspace_name(), "Mine");
    }

    /// A QAT edit on the ribbon lands in the user's customization file and
    /// comes back from it after a restart; an older settings file's QAT
    /// moves there.
    #[test]
    fn a_qat_edit_is_kept_in_the_customization_file() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let mut layout = app.ribbon.layout().clone();
        layout.qat.push(QatItem::Command("HATCH".into()));
        layout.qat.push(QatItem::Builtin(QatBuiltin::Color));
        app.ribbon.set_layout(layout);
        app.save_config();
        let user = crate::ui::cui::store::load();
        let saved = user.cui.user().qat.clone().expect("the user's QAT");
        assert_eq!(saved.items.len(), default_qat().len() + 2);

        // Next start: the shipped QAT on the ribbon, then the file's.
        let mut again = OpenCADStudio::new_for_test();
        again.load_customization();
        assert_eq!(
            again.ribbon.layout().qat.last(),
            Some(&QatItem::Builtin(QatBuiltin::Color))
        );

        // A QAT changed in older settings moves into the file, once. (One
        // test: both use the same test folder.)
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        let mut layout = app.ribbon.layout().clone();
        layout.qat = vec![QatItem::Command("QSAVE".into())];
        app.ribbon.set_layout(layout);
        app.load_customization();
        assert_eq!(app.ribbon.layout().qat, [QatItem::Command("QSAVE".into())]);
        assert!(app.cui.user().qat.is_some());

        // The right-click menu's edits in older settings: carried over
        // into the user's Default and Edit menus, once, and dropped from
        // the settings.
        let edits = crate::ui::popup::context_menu::MenuCustomization {
            hidden: vec!["Options".into()],
            custom: vec![("Hatch".into(), "HATCH".into())],
        };
        let _ = crate::ui::cui::store::save_user(&Default::default());
        app.menus.context_menu_custom = edits;
        app.load_customization();
        assert!(app.menus.context_menu_custom == Default::default());
        let stored = crate::ui::cui::store::load();
        for alias in [
            crate::ui::cui::shortcut::DEFAULT,
            crate::ui::cui::shortcut::EDIT,
        ] {
            let menu = stored.cui.resolved().shortcut_menu(alias).expect(alias);
            let commands: Vec<String> = menu
                .items
                .iter()
                .filter_map(|i| match i {
                    crate::ui::cui::MenuItem::Item(t) => {
                        crate::ui::cui::xml::macro_as_line(&t.command)
                    }
                    _ => None,
                })
                .collect();
            assert!(
                commands.iter().any(|c| c == "HATCH"),
                "{alias}: {commands:?}"
            );
            assert!(
                !commands.iter().any(|c| c == "OPTIONS"),
                "{alias}: {commands:?}"
            );
        }
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// Import… adds a file's workspaces to the user's.
    #[test]
    fn a_files_workspaces_go_into_the_users() {
        use crate::ui::cui::{CuiFile, Msg};
        use crate::ui::window::cui_editor::Msg as EditorMsg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let text = "<CustSection><Header><WorkspaceRoot><Workspace UID=\"w\">\
                    <Name>Other place</Name></Workspace></WorkspaceRoot></Header>\
                    <MenuGroup Name=\"OTHER\"><MenuRoot><ToolbarRoot>\
                    <Toolbar UID=\"Mine\"><Alias>Mine</Alias><Name>Mine</Name>\
                    <ToolbarButton><MenuItem><MacroRef MenuMacroID=\"line\"/></MenuItem></ToolbarButton>\
                    </Toolbar></ToolbarRoot></MenuRoot></MenuGroup></CustSection>";
        let other: CuiFile = crate::ui::cui::xml::read(text).expect("the file reads");
        let mut third = OpenCADStudio::new_for_test();
        let incoming = Box::new(crate::ui::cui::import::Incoming::new(other));
        let _ = third.update_cui(Msg::ImportRead("other.cui".into(), Ok(incoming)));
        let _ = third.update_cui(Msg::Editor(EditorMsg::DialogOk));
        let _ = third.update_cui(Msg::Editor(EditorMsg::Apply));
        assert!(third
            .cui
            .user()
            .workspaces
            .iter()
            .any(|w| w.name == "Other place"));
        let _ = crate::ui::cui::store::save_user(&Default::default());
        // Was `old_user_commands_move_into_the_customization_file`.
        {
            let _ = crate::ui::cui::store::save_user(&Default::default());
            let mut app = OpenCADStudio::new_for_test();
            app.ribbon
                .set_user_commands(vec![crate::ui::user_commands::UserCommand {
                    name: "mark".into(),
                    label: "Mark it".into(),
                    tooltip: "Draws a mark.".into(),
                    sequence: "CIRCLE\n5,5\n2\n".into(),
                    icon: None,
                }]);
            app.load_customization();
            let made: Vec<_> = app
                .cui
                .user()
                .commands
                .iter()
                .filter(|c| c.cli == "MARK")
                .cloned()
                .collect();
            assert_eq!(made.len(), 1);
            assert_eq!(made[0].macro_, "CIRCLE;5,5;2;");
            assert_eq!(made[0].name, "Mark it");
            assert_eq!(made[0].help, "Draws a mark.");
            let mirrored = app.ribbon.user_commands();
            assert!(mirrored.iter().any(|c| c.name == "MARK"), "{mirrored:?}");

            // Once: the next start finds it in the file.
            app.load_customization();
            let count = app
                .cui
                .user()
                .commands
                .iter()
                .filter(|c| c.cli == "MARK")
                .count();
            assert_eq!(count, 1);
            let stored = crate::ui::cui::store::load();
            assert!(stored.cui.user().commands.iter().any(|c| c.cli == "MARK"));
            let _ = crate::ui::cui::store::save_user(&Default::default());
        }
    }
}
