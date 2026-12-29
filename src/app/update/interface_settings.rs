//! Interface Settings: what the popover's rows do, the Ribbon / Toolbar
//! layout switch (also WSCURRENT's) and the snapshot the popover shows.

use iced::Task;

use crate::app::settings::MenuBarPosition;
use crate::app::{Message, OpenCADStudio};
use crate::ui::interface_settings::{InterfaceMsg, Snapshot, INTERFACE_SETTINGS_ID};
use crate::ui::messages::PanelsMsg;
use crate::ui::ribbon::RibbonLayout;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::options::OptionsMsg;

/// The theme names the popover offers: every built-in theme, then Custom.
/// Built once; the list does not change while the app runs.
fn theme_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        crate::app::config::all_themes()
            .iter()
            .map(ToString::to_string)
            .chain(std::iter::once("Custom".to_string()))
            .collect()
    })
}

impl OpenCADStudio {
    pub(in crate::app) fn on_interface(&mut self, message: InterfaceMsg) -> Task<Message> {
        // A pick from one of its lists closes that list; the popover stays.
        self.interface_settings.open_list = None;
        match message {
            InterfaceMsg::Toggle => {
                let open = self.interface_settings_open();
                self.ribbon.close_dropdown();
                if !open {
                    self.ribbon.open_dropdown = Some(INTERFACE_SETTINGS_ID.to_string());
                }
            }
            InterfaceMsg::Open => {
                self.ribbon.close_dropdown();
                self.ribbon.open_dropdown = Some(INTERFACE_SETTINGS_ID.to_string());
            }
            InterfaceMsg::Close => {
                if self.interface_settings_open() {
                    self.ribbon.close_dropdown();
                }
            }
            InterfaceMsg::List(list) => self.interface_settings.open_list = list,
            InterfaceMsg::Layout(toolbar) => return self.set_interface_layout(toolbar),
            InterfaceMsg::Theme(name) => {
                return self.update(Message::Options(OptionsMsg::ThemeChanged(name)))
            }
            InterfaceMsg::QatShown(shown) => self.edit_ribbon_layout(|layout| {
                layout.qat_hidden = !shown;
            }),
            InterfaceMsg::QatPosition(position) => self.edit_ribbon_layout(|layout| {
                layout.qat_position = position;
            }),
            InterfaceMsg::MenuBarShown(shown) => {
                self.prefs.show_menu_bar = shown;
                self.persist_settings_if_changed();
            }
            InterfaceMsg::MenuBarPosition(position) => {
                self.prefs.menu_bar_position = position;
                self.persist_settings_if_changed();
            }
            InterfaceMsg::FileTabsShown(shown) => {
                if self.panels_shown.show_file_tabs != shown {
                    return self.update(Message::Panels(PanelsMsg::ToggleFileTabs));
                }
            }
            InterfaceMsg::FileTabsAbove(above) => {
                self.doc_tabs_ui.file_tabs_above_docks = above;
                self.doc_tabs_ui.file_tabs_above_ribbon = false;
                self.save_config();
            }
            InterfaceMsg::FileTabsAboveRibbon => {
                self.doc_tabs_ui.file_tabs_above_ribbon = true;
                self.save_config();
            }
            InterfaceMsg::CommandLineShown(shown) => {
                self.prefs.command_line_hidden = !shown;
                self.persist_settings_if_changed();
            }
            InterfaceMsg::StatusBarShown(shown) => {
                self.prefs.status_bar_hidden = !shown;
                self.persist_settings_if_changed();
            }
            InterfaceMsg::MinimizeTo(pref) => {
                self.ribbon.set_minimize_to(pref);
                self.save_config();
            }
            InterfaceMsg::PanelTitles(on) => self.edit_ribbon_layout(|layout| {
                layout.show_panel_titles = on;
            }),
            InterfaceMsg::Centered(on) => {
                return self.update(Message::Ribbon(RibbonMsg::CenteredChanged(on)))
            }
            InterfaceMsg::WheelTabs(on) => {
                return self.update(Message::Ribbon(RibbonMsg::WheelTabsChanged(on)));
            }
            // Customize…: the Customize window, on the ribbon's panels or
            // the toolbars, as the layout shows.
            InterfaceMsg::Customize => {
                self.ribbon.close_dropdown();
                let node = if self.prefs.ribbon_closed {
                    crate::ui::window::cui_editor::Node::Toolbars
                } else {
                    crate::ui::window::cui_editor::Node::RibbonPanels
                };
                return self.open_customize_at(node);
            }
        }
        Task::none()
    }

    /// Whether the Interface Settings popover is open.
    pub(in crate::app) fn interface_settings_open(&self) -> bool {
        self.ribbon.open_dropdown.as_deref() == Some(INTERFACE_SETTINGS_ID)
    }

    /// Change the ribbon's saved layout with `edit` and save it.
    fn edit_ribbon_layout(&mut self, edit: impl FnOnce(&mut RibbonLayout)) {
        let mut layout = self.ribbon.layout().clone();
        edit(&mut layout);
        if layout != *self.ribbon.layout() {
            self.ribbon.set_layout(layout);
            self.save_config();
            self.keep_qat_place();
        }
    }

    /// The Toolbar layout (`toolbar`) or the Ribbon layout: a switch to the
    /// partner of the current workspace. RIBBON and RIBBONCLOSE only open or
    /// close the ribbon.
    pub(in crate::app) fn set_interface_layout(&mut self, toolbar: bool) -> Task<Message> {
        let shown = match self.layout_partner(toolbar) {
            Some(partner) => {
                let from = self.workspace_name();
                let shown = self.switch_workspace(&partner);
                self.prefs.workspace_switched = Some((from, partner));
                shown
            }
            None => Task::none(),
        };
        self.prefs.ribbon_closed = toolbar;
        self.ribbon.closed = toolbar;
        if toolbar {
            self.prefs.show_menu_bar = true;
        }
        self.persist_settings_if_changed();
        shown
    }

    /// The workspace the layout switch goes to: the one it came from last,
    /// else the partner that comes with OCS, else Classic or Drafting &
    /// Annotation. `None` while the current one has that layout itself.
    fn layout_partner(&self, toolbar: bool) -> Option<String> {
        use crate::ui::cui::{Workspace, CLASSIC_WORKSPACE, RIBBON_WORKSPACE, WORKSPACE_PARTNERS};
        let resolved = self.cui.resolved();
        let name = self.workspace_name();
        let current = resolved.workspace(&name)?;
        let ribbon_shows = current.ribbon.value().unwrap_or(!self.prefs.ribbon_closed);
        if ribbon_shows != toolbar {
            return None;
        }
        // One that has the other layout, or leaves it as it is.
        let fits = |w: &&Workspace| {
            !w.name.eq_ignore_ascii_case(&name) && w.ribbon.value() != Some(toolbar)
        };
        let came_from = self
            .prefs
            .workspace_switched
            .as_ref()
            .filter(|(_, to)| to.eq_ignore_ascii_case(&name))
            .and_then(|(from, _)| resolved.workspace(from));
        let own = WORKSPACE_PARTNERS.iter().find_map(|(ribbon, classic)| {
            let (here, there) = if toolbar {
                (ribbon, classic)
            } else {
                (classic, ribbon)
            };
            current.uid().eq_ignore_ascii_case(here).then_some(*there)
        });
        let last = if toolbar {
            CLASSIC_WORKSPACE
        } else {
            RIBBON_WORKSPACE
        };
        came_from
            .filter(fits)
            .or_else(|| own.and_then(|id| resolved.workspace_by_id(id)).filter(fits))
            .or_else(|| resolved.workspace_by_id(last).filter(fits))
            .map(|w| w.name.clone())
    }

    /// What the popover shows.
    pub(in crate::app) fn interface_snapshot(&self) -> Snapshot {
        let layout = self.ribbon.layout();
        let toolbar_layout = self.prefs.ribbon_closed;
        let is_start = self.tabs[self.active_tab].is_start;
        let menus_fall_back = self.prefs.menu_bar_position == MenuBarPosition::TitleBar
            && self.draws_title_bar()
            && !self.ribbon.menus_fit_title_bar(
                self.prefs.ribbon_closed || self.clean_screen_saved.clean_screen,
                is_start,
            );
        Snapshot {
            toolbar_layout,
            themes: theme_names().to_vec(),
            theme: self.theme.ui_theme.name.clone(),
            qat_shown: !layout.qat_hidden,
            qat_position: layout.qat_position,
            menu_bar_shown: self.prefs.show_menu_bar,
            menu_bar_position: self.prefs.menu_bar_position,
            menus_fall_back,
            file_tabs_shown: self.panels_shown.show_file_tabs,
            file_tabs_above: self.doc_tabs_ui.file_tabs_above_docks,
            file_tabs_above_ribbon: self.doc_tabs_ui.file_tabs_above_ribbon,
            command_line_shown: !self.prefs.command_line_hidden,
            status_bar_shown: !self.prefs.status_bar_hidden,
            minimize_pref: layout.minimize_pref,
            panel_titles: layout.show_panel_titles,
            centered: layout.centered,
            wheel_tabs: layout.wheel_switches_tabs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::interface_settings::InterfaceMsg as M;
    use crate::ui::ribbon::QatPosition;

    fn app() -> OpenCADStudio {
        OpenCADStudio::new_for_test()
    }

    #[test]
    fn the_popover_opens_toggles_and_closes() {
        let mut app = app();
        let _ = app.update(Message::Interface(M::Toggle));
        assert!(app.interface_settings_open());
        let _ = app.update(Message::Interface(M::Toggle));
        assert!(!app.interface_settings_open());
        let _ = app.update(Message::Interface(M::Open));
        assert!(app.interface_settings_open());
        // A press outside it closes it as any ribbon dropdown.
        let _ = app.update(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        assert!(!app.interface_settings_open());
        // INTERFACESETTINGS opens it.
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("INTERFACESETTINGS");
        assert!(app.interface_settings_open());
        let _ = app.update(Message::Interface(M::Close));
        assert!(!app.interface_settings_open());
        // Esc closes an open list first, then the popover.
        let _ = app.update(Message::Interface(M::Open));
        let _ = app.update(Message::Interface(M::List(Some(
            crate::ui::interface_settings::List::Theme,
        ))));
        let _ = app.on_command_escape();
        assert!(app.interface_settings_open());
        assert!(app.interface_settings.open_list.is_none());
        let _ = app.on_command_escape();
        assert!(!app.interface_settings_open());
    }

    /// The Toolbar layout is the classic workspace with its toolbars.
    #[test]
    fn the_toolbar_layout_shows_the_classic_toolbars() {
        let mut app = app();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::Interface(M::Layout(true)));
        assert!(app.prefs.ribbon_closed);
        assert!(app.prefs.show_menu_bar);
        assert_eq!(app.workspace_name(), "Classic");
        assert!(app.toolbar_layout().is_shown("TB_Draw"));
        let _ = app.update(Message::Interface(M::Layout(false)));
        assert!(!app.prefs.ribbon_closed);
        assert_eq!(app.workspace_name(), "Drafting & Annotation");
    }

    /// The layout switch goes to the partner of the workspace in use and
    /// back to the one it came from.
    #[test]
    fn the_layout_switch_goes_to_the_partner_and_back() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = app();
        app.automation_op(r#"{"op":"new"}"#);
        for (ribbon, classic) in [
            ("3D Modeling", "3D Modeling Classic"),
            ("Civil", "Civil Classic"),
            ("3D Basics", "3D Modeling Classic"),
        ] {
            let _ = app.switch_workspace(ribbon);
            let _ = app.update(Message::Interface(M::Layout(true)));
            assert_eq!(app.workspace_name(), classic);
            assert!(app.prefs.ribbon_closed);
            let _ = app.update(Message::Interface(M::Layout(false)));
            assert_eq!(app.workspace_name(), ribbon);
            assert!(!app.prefs.ribbon_closed);
        }
        // One of the user's own: Classic, and back.
        let mut user = app.cui.user().clone();
        let mut mine = app.cui.resolved().workspace("Civil").unwrap().clone();
        mine.name = "Mine".into();
        mine.id = "wsMine".into();
        user.workspaces.push(mine);
        app.cui.set_user(user);
        let _ = app.switch_workspace("Mine");
        let _ = app.update(Message::Interface(M::Layout(true)));
        assert_eq!(app.workspace_name(), "Classic");
        let _ = app.update(Message::Interface(M::Layout(false)));
        assert_eq!(app.workspace_name(), "Mine");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    #[test]
    fn interfacesettings_opens_the_popover_on_the_start_tab_too() {
        let mut app = app();
        assert!(app.tabs[app.active_tab].is_start);
        let _ = app.update(Message::MenuCommand("INTERFACESETTINGS".into()));
        assert!(app.interface_settings_open());
    }

    #[test]
    fn the_toolbar_layout_keeps_the_quick_access_place_for_the_ribbon() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = app();
        // Each workspace has a place of its own, saved as it is left.
        app.prefs.ws_autosave = true;
        let _ = app.update(Message::Interface(M::QatPosition(QatPosition::BelowRibbon)));
        let _ = app.update(Message::Interface(M::Layout(true)));
        assert_eq!(
            app.ribbon.qat_placement(app.prefs.ribbon_closed),
            Some(QatPosition::TitleBar)
        );
        let _ = app.update(Message::Interface(M::Layout(false)));
        assert_eq!(
            app.ribbon.qat_placement(app.prefs.ribbon_closed),
            Some(QatPosition::BelowRibbon)
        );
        let _ = app.update(Message::Interface(M::QatShown(false)));
        assert_eq!(app.ribbon.qat_placement(false), None);
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    #[test]
    fn window_elements_switch_and_are_saved() {
        let mut app = app();
        let _ = app.update(Message::Interface(M::StatusBarShown(false)));
        let _ = app.update(Message::Interface(M::CommandLineShown(false)));
        let _ = app.update(Message::Interface(M::MenuBarShown(true)));
        let _ = app.update(Message::Interface(M::MenuBarPosition(
            MenuBarPosition::TitleBar,
        )));
        let _ = app.update(Message::Interface(M::FileTabsAbove(true)));
        let _ = app.update(Message::Interface(M::PanelTitles(false)));
        // Minimize to puts the ribbon in that state at once, with the
        // popover still open; Cycle through all leaves the state.
        use crate::ui::ribbon::{MinimizePref, RibbonMinimize};
        let _ = app.update(Message::Interface(M::Open));
        let _ = app.update(Message::Interface(M::MinimizeTo(MinimizePref::Tabs)));
        assert_eq!(app.ribbon.minimize(), RibbonMinimize::Tabs);
        assert!(app.interface_settings_open());
        let _ = app.update(Message::Interface(M::MinimizeTo(MinimizePref::Cycle)));
        assert_eq!(app.ribbon.minimize(), RibbonMinimize::Tabs);
        assert_eq!(app.ribbon.layout().minimize_pref, MinimizePref::Cycle);
        let _ = app.update(Message::Interface(M::MinimizeTo(MinimizePref::PanelTitles)));
        assert_eq!(app.ribbon.minimize(), RibbonMinimize::PanelTitles);
        let saved = app.current_config();
        assert!(saved.settings.status_bar_hidden);
        assert!(saved.settings.command_line_hidden);
        assert!(saved.settings.show_menu_bar);
        assert_eq!(saved.settings.menu_bar_position, MenuBarPosition::TitleBar);
        assert!(saved.file_tabs_above_docks);
        assert!(!saved.ribbon.layout.show_panel_titles);
        assert_eq!(
            saved.ribbon.layout.minimize_pref,
            crate::ui::ribbon::MinimizePref::PanelTitles
        );
        // STATUSBAR reads and writes the same switch.
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("STATUSBAR 1");
        assert!(!app.prefs.status_bar_hidden);
        let _ = app.run_command_line("STATUSBAR 0");
        assert!(app.prefs.status_bar_hidden);
        // The popover builds in both layouts, every list open.
        for toolbar in [false, true] {
            let _ = app.update(Message::Interface(M::Layout(toolbar)));
            let _ = app.update(Message::Interface(M::Open));
            for list in [
                None,
                Some(crate::ui::interface_settings::List::Theme),
                Some(crate::ui::interface_settings::List::QatPosition),
                Some(crate::ui::interface_settings::List::MinimizeTo),
            ] {
                app.interface_settings.open_list = list;
                std::hint::black_box(crate::ui::interface_settings::view(
                    &app.interface_settings,
                    &app.interface_snapshot(),
                ));
                std::hint::black_box(app.view_main());
            }
        }
    }
}
