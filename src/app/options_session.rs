//! The Options window's OK / Apply / Close. Settings still change the moment
//! a control is touched, so a theme, a cursor size or a language is seen at
//! once — but nothing is committed until Apply or OK. Close (and the window's
//! × or Esc) puts everything back the way it was when the window opened, or
//! when Apply was last pressed, asking first when something would be lost.
//!
//! The commit point is a snapshot of the persisted configuration plus the
//! few drawing variables the window edits (the 3D Modeling page writes into
//! the active drawing's header); "dirty" is simply "the current snapshot
//! differs from the saved one", so every control the window gains later is
//! covered without registering it here.

use super::OpenCADStudio;

/// The drawing-header variables the Options window edits, for the active
/// tab, with the tab's modified flag so a revert leaves it as it found it.
#[derive(Clone, PartialEq)]
struct HeaderVars {
    isolines: i16,
    display_silhouette: bool,
    surface_u_density: i16,
    surface_v_density: i16,
    surface_type: i16,
    record_solid_history: bool,
    show_solid_history: i16,
    tab_dirty: bool,
}

/// What the Options window can change, as it stood at the last commit.
#[derive(Clone, PartialEq)]
pub(super) struct OptionsSnapshot {
    config: super::config::AppConfig,
    header: Option<HeaderVars>,
    textfill: bool,
}

impl OpenCADStudio {
    fn options_snapshot(&self) -> OptionsSnapshot {
        let header = self.tabs.get(self.active_tab).map(|tab| {
            let h = &tab.scene.session.document.header;
            HeaderVars {
                isolines: h.isolines,
                display_silhouette: h.display_silhouette,
                surface_u_density: h.surface_u_density,
                surface_v_density: h.surface_v_density,
                surface_type: h.surface_type,
                record_solid_history: h.record_solid_history,
                show_solid_history: h.show_solid_history,
                tab_dirty: tab.dirty,
            }
        });
        // Where windows sit is not an option: the Options window records its
        // own placement once it is open, which made the window dirty at once.
        let mut config = self.current_config();
        config.dock.tool_windows.clear();
        config.dock.detached.clear();
        OptionsSnapshot {
            config,
            header,
            textfill: self.prefs.textfill,
        }
    }

    /// The format a new drawing is first saved in, and the plugin that asked
    /// for it: the user's own choice, else what an active plugin asks for,
    /// else the standard one.
    pub(super) fn new_drawing_format(&self) -> (&'static str, Option<&str>) {
        let standard = crate::io::canonical_save_format(&self.prefs.default_save_format);
        if self.prefs.default_save_format_chosen {
            return (standard, None);
        }
        let formats = crate::io::drawing_save_formats();
        self.plugin_ui
            .external_plugins
            .iter()
            .filter(|plugin| {
                self.plugin_ui.loaded_plugin_ids.contains(&plugin.id)
                    && !self.plugin_ui.disabled_plugins.contains(&plugin.id)
            })
            .filter_map(|plugin| {
                let asked = plugin.default_save_format.as_deref()?;
                let format = crate::io::known_save_format(asked)?;
                formats.contains(&format).then_some((plugin, format))
            })
            .min_by_key(|(plugin, _)| (plugin.ribbon_order, &plugin.id))
            .map_or((standard, None), |(plugin, format)| (format, Some(if plugin.name.is_empty() { plugin.id.as_str() } else { plugin.name.as_str() })))
    }

    /// The window opens: remember the state to come back to.
    pub(super) fn options_open(&mut self) {
        self.active_modal = Some(super::ModalKind::Options);
        self.options_dialog.options_saved = Some(self.options_snapshot());
        self.options_dialog.options_restore_confirm = false;
        self.options_dialog.server_input.clear();
    }

    /// Whether anything changed since the window opened or Apply was pressed.
    pub(super) fn options_dirty(&self) -> bool {
        match &self.options_dialog.options_saved {
            Some(saved) => *saved != self.options_snapshot(),
            None => false,
        }
    }

    /// Apply: the current state becomes the state to come back to, and is
    /// written to disk.
    pub(super) fn options_apply(&mut self) {
        self.options_dialog.options_saved = Some(self.options_snapshot());
        self.options_dialog.options_restore_confirm = false;
        self.save_config();
    }

    /// Restore Defaults: every preference as a fresh configuration has it,
    /// the recent files kept. Like any change it waits for Apply or OK.
    /// What the customization file keeps is no preference: the workspace in
    /// use, its ribbon, toolbars and palettes and the Quick Access Toolbar
    /// stay as they are.
    pub(super) fn options_restore_defaults(&mut self) -> iced::Task<super::Message> {
        // The workspace is shown again below, as it is on screen now.
        if self.prefs.ws_autosave {
            self.keep_workspace_state();
        }
        let now = self.current_config();
        let mut config = super::config::AppConfig {
            recent: now.recent,
            ..Default::default()
        };
        config.dock.tool_windows = now.dock.tool_windows;
        config.dock.detached = now.dock.detached;
        let (old, new) = (now.ribbon.layout, &mut config.ribbon.layout);
        new.hidden_tabs = old.hidden_tabs;
        new.hidden_panels = old.hidden_panels;
        new.panel_order = old.panel_order;
        new.qat = old.qat;
        new.qat_position = old.qat_position;
        new.qat_hidden = old.qat_hidden;
        new.custom_panels = old.custom_panels;
        new.user_commands = old.user_commands;
        let (old, new) = (now.settings, &mut config.settings);
        new.workspace = old.workspace;
        new.workspace_switched = old.workspace_switched;
        new.saved_workspaces = old.saved_workspaces;
        new.layout_in_cui = old.layout_in_cui;
        new.show_menu_bar = old.show_menu_bar;
        new.ribbon_closed = old.ribbon_closed;
        new.toolbar_layouts = old.toolbar_layouts;
        new.toolbar_button_sizes = old.toolbar_button_sizes;
        self.apply_config(config);
        self.set_workspace(&self.workspace_name())
    }

    /// Close: put everything back to the last commit. The caller closes the
    /// window afterwards.
    pub(super) fn options_discard(&mut self) {
        self.options_dialog.options_restore_confirm = false;
        if let Some(saved) = self.options_dialog.options_saved.take() {
            self.options_revert_to(saved);
        }
    }

    /// Forget the commit point without reverting (OK, or a close that had
    /// nothing to lose).
    pub(super) fn options_forget(&mut self) {
        self.options_dialog.options_saved = None;
        self.options_dialog.options_restore_confirm = false;
    }

    fn options_revert_to(&mut self, saved: OptionsSnapshot) {
        let current = self.options_snapshot();
        if current == saved {
            return;
        }
        if current.config != saved.config {
            // `apply_config` distributes every persisted preference, the
            // theme and the language the way start-up does.
            let mut config = saved.config.clone();
            let placed = self.current_config().dock;
            config.dock.tool_windows = placed.tool_windows;
            config.dock.detached = placed.detached;
            self.apply_config(config);
        }
        if current.textfill != saved.textfill {
            // The glyph atlas was re-baked for the other setting.
            self.invalidate_text_everywhere();
        }
        if let (Some(now), Some(then)) = (&current.header, &saved.header) {
            if now != then {
                let i = self.active_tab;
                if let Some(tab) = self.tabs.get_mut(i) {
                    let h = &mut tab.scene.session.document.header;
                    h.isolines = then.isolines;
                    h.display_silhouette = then.display_silhouette;
                    h.surface_u_density = then.surface_u_density;
                    h.surface_v_density = then.surface_v_density;
                    h.surface_type = then.surface_type;
                    h.record_solid_history = then.record_solid_history;
                    h.show_solid_history = then.show_solid_history;
                    tab.dirty = then.tab_dirty;
                    if now.show_solid_history != then.show_solid_history
                        || now.display_silhouette != then.display_silhouette
                    {
                        tab.scene.bump_geometry();
                    }
                }
                if now.isolines != then.isolines {
                    self.pending.isolines_awaiting_regen = false;
                    self.regenerate_meshes();
                }
            }
        }
        self.save_config();
        self.keep_qat_place();
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::window::options::OptionsMsg;
    use crate::app::{settings, Message, OpenCADStudio};

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    #[test]
    fn a_plugin_asks_for_the_default_save_format_and_the_users_own_choice_comes_first() {
        let mut app = app();
        let standard = crate::io::DEFAULT_SAVE_FORMAT;
        let mut plugin = crate::plugin::external::parse_plugin_toml(
            "[plugin]\nid = \"owner.pipes\"\nname = \"Pipes\"\n[opencad]\ndefault_save_format = \"dxf 2013\"\n",
        )
        .unwrap();
        app.plugin_ui.external_plugins = vec![plugin.clone()];
        assert_eq!(app.new_drawing_format(), (standard, None), "the plugin is not loaded");
        app.plugin_ui.loaded_plugin_ids.insert(plugin.id.clone());
        assert_eq!(app.new_drawing_format(), ("DXF 2013", Some("Pipes")));

        for unusable in ["DWT 2018", "Pipes 3000"] {
            plugin.default_save_format = Some(unusable.into());
            app.plugin_ui.external_plugins = vec![plugin.clone()];
            assert_eq!(app.new_drawing_format(), (standard, None), "{unusable}");
        }
        plugin.default_save_format = Some("DXF 2013".into());
        app.plugin_ui.external_plugins = vec![plugin.clone()];

        let _ = app.update(Message::Options(OptionsMsg::DefaultSaveFormatChanged(standard.into())));
        assert_eq!(app.new_drawing_format(), (standard, None), "the user picked the standard format");
        let config = app.current_config();
        let _ = app.options_restore_defaults();
        assert_eq!(app.new_drawing_format(), ("DXF 2013", Some("Pipes")));
        app.apply_config(config);
        assert_eq!(app.new_drawing_format(), (standard, None), "the choice is kept in the profile");

        let _ = app.options_restore_defaults();
        app.plugin_ui.disabled_plugins.insert(plugin.id);
        assert_eq!(app.new_drawing_format(), (standard, None), "the plugin is turned off");
    }

    #[test]
    fn changes_show_at_once_but_close_puts_them_back() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        assert!(!app.options_dirty());
        let before = app.prefs.zoom_factor;
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(before + 7)));
        assert_eq!(app.prefs.zoom_factor, before + 7, "the change is live");
        assert!(app.options_dirty());
        // Close puts the value back without asking.
        let _ = app.update(Message::Options(OptionsMsg::Close));
        assert_eq!(app.prefs.zoom_factor, before);
        assert_eq!(app.active_modal, None);
        assert!(!app.options_dirty());
    }

    /// Restore Defaults leaves what the customization file keeps alone.
    #[test]
    fn restore_defaults_leaves_the_customization_alone() {
        use crate::ui::cui::{ControlKind, QatDef, ToolbarItem, WsQat};
        use crate::ui::ribbon::QatPosition;
        let _lock = crate::app::update::customization_file_lock();
        let mut app = app();
        let before = app.cui.user().clone();
        let mut user = before.clone();
        user.qat = Some(QatDef {
            items: vec![ToolbarItem::Control(ControlKind::Layer, Some(300))],
            ..Default::default()
        });
        app.set_user_cui(user);
        // The place of the toolbar goes straight into the workspace.
        let _ = app.update(Message::Options(OptionsMsg::QatPositionChanged(
            QatPosition::BelowRibbon,
        )));
        let place = |app: &OpenCADStudio| {
            let name = app.workspace_name();
            app.cui.resolved().workspace(&name).map(|w| w.qat)
        };
        assert_eq!(place(&app), Some(WsQat::At(QatPosition::BelowRibbon)));
        let mut layout = app.ribbon.layout().clone();
        layout.hidden_panels.insert("draw/Modify".into());
        app.ribbon.set_layout(layout);
        app.save_config();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let zoom = app.prefs.zoom_factor;
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(zoom + 7)));
        let kept = app.cui.user().clone();
        let _ = app.update(Message::Options(OptionsMsg::RestoreDefaults));
        assert_eq!(app.prefs.zoom_factor, zoom);
        assert!(app.ribbon.layout().hidden_panels.contains("draw/Modify"));
        assert_eq!(app.ribbon.layout().qat_position, QatPosition::BelowRibbon);
        let _ = app.update(Message::Options(OptionsMsg::Ok));
        assert_eq!(app.cui.user().qat, kept.qat);
        assert_eq!(place(&app), Some(WsQat::At(QatPosition::BelowRibbon)));
        app.set_user_cui(before);
    }

    #[test]
    fn the_window_placing_itself_is_not_a_change() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        // The window opening records where it sits, as the real one does.
        let placed = crate::ui::dock::WindowPlacement {
            x: 40.0,
            y: 30.0,
            w: 1100.0,
            h: 760.0,
        };
        app.dock_ui
            .dock
            .tool_windows
            .insert("Options".into(), placed);
        assert!(!app.options_dirty(), "a placement is not an option");
        let _ = app.update(Message::Options(OptionsMsg::Close));
        assert_eq!(
            app.dock_ui.dock.tool_windows.get("Options"),
            Some(&placed),
            "Close keeps where the window sat"
        );
    }

    #[test]
    fn apply_makes_the_change_the_new_baseline() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let before = app.prefs.zoom_factor;
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(before + 7)));
        let _ = app.update(Message::Options(OptionsMsg::Apply));
        assert!(!app.options_dirty(), "Apply commits");
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(before + 9)));
        let _ = app.update(Message::Options(OptionsMsg::Close));
        assert_eq!(
            app.prefs.zoom_factor,
            before + 7,
            "back to the applied value, not the original"
        );
    }

    #[test]
    fn ok_commits_and_closes_and_close_never_asks() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let before = app.prefs.zoom_factor;
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(before + 7)));
        let _ = app.update(Message::Options(OptionsMsg::Ok));
        assert_eq!(app.active_modal, None);
        assert_eq!(app.prefs.zoom_factor, before + 7);
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let _ = app.update(Message::Options(OptionsMsg::Close));
        assert_eq!(app.active_modal, None, "nothing to lose, nothing to ask");
        assert!(!app.options_dialog.options_restore_confirm);
        // The window's × discards like Cancel, without asking.
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(before + 11)));
        let _ = app.update(Message::CloseModal);
        assert_eq!(app.active_modal, None);
        assert_eq!(app.prefs.zoom_factor, before + 7);
    }

    #[test]
    fn drawing_variables_of_the_modeling_page_are_reverted_too() {
        let mut app = app();
        let i = app.active_tab;
        let isolines = app.tabs[i].scene.session.document.header.isolines;
        let silhouette = app.tabs[i].scene.session.document.header.display_silhouette;
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let _ = app.update(Message::Options(OptionsMsg::IsolinesChanged(isolines + 4)));
        let _ = app.update(Message::Options(OptionsMsg::DispSilhChanged(!silhouette)));
        assert!(app.options_dirty());
        assert!(app.tabs[i].dirty);
        let _ = app.update(Message::Options(OptionsMsg::Close));
        let h = &app.tabs[i].scene.session.document.header;
        assert_eq!(h.isolines, isolines);
        assert_eq!(h.display_silhouette, silhouette);
        assert!(!app.tabs[i].dirty, "the drawing is as unmodified as it was");
    }

    /// The Options window is the surface that reaches past the range the
    /// ZOOMFACTOR system variable has, and its field is what reaches: a
    /// number above the variable's own ceiling is kept, one above what the
    /// application can store is held there, and text that is not yet a
    /// number leaves the setting alone so the field can be cleared and
    /// retyped.
    #[test]
    fn the_zoom_factor_field_reaches_past_the_system_variable() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("150".into())));
        assert_eq!(app.prefs.zoom_factor, 150);

        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("600".into())));
        assert_eq!(app.prefs.zoom_factor, settings::ZOOM_FACTOR_MAX);

        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged(String::new())));
        assert_eq!(
            app.prefs.zoom_factor,
            settings::ZOOM_FACTOR_MAX,
            "a cleared field keeps the value it set"
        );
        assert_eq!(app.options_dialog.zoom_factor_input, "", "while the field stays as typed");

        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("nonsense".into())));
        assert_eq!(app.prefs.zoom_factor, settings::ZOOM_FACTOR_MAX);

        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("1".into())));
        assert_eq!(
            app.prefs.zoom_factor,
            settings::ZOOM_FACTOR_MIN,
            "the floor holds"
        );
    }

    /// The slider and the field are two views of one setting: dragging the
    /// slider has to leave the number beside it reading what it just set, or
    /// the window shows two different answers for what the wheel does.
    #[test]
    fn the_zoom_factor_slider_and_field_stay_in_step() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("250".into())));
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorChanged(40)));
        assert_eq!(app.prefs.zoom_factor, 40);
        assert_eq!(app.options_dialog.zoom_factor_input, "40");
    }

    /// Close puts a zoom factor back like every other preference — the
    /// field's text included, since it is edited in front of the value.
    #[test]
    fn closing_puts_the_zoom_factor_and_its_field_back() {
        let mut app = app();
        let _ = app.update(Message::Options(OptionsMsg::Open));
        let before = app.prefs.zoom_factor;
        let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged("250".into())));
        assert!(app.options_dirty());
        let _ = app.update(Message::Options(OptionsMsg::Close));
        assert_eq!(app.prefs.zoom_factor, before);
        assert_eq!(app.options_dialog.zoom_factor_input, before.to_string());
    }
}
