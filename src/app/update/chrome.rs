//! How the application handles `ChromeMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ChromeMsg;

impl OpenCADStudio {
    pub(super) fn update_chrome(&mut self, msg: ChromeMsg) -> Task<Message> {
        match msg {
            ChromeMsg::ScrollLayoutTabs(dx) => iced::widget::operation::scroll_by(
                iced::advanced::widget::Id::new(crate::ui::statusbar::LAYOUT_TABS_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset { x: dx, y: 0.0 },
            ),
            ChromeMsg::DocTabsAboveDocks(on) => {
                self.doc_tabs_ui.doc_tab_menu = false;
                self.doc_tabs_ui.file_tabs_above_docks = on;
                self.save_config();
                Task::none()
            }
            ChromeMsg::QuickPropertiesGrab => {
                if !self.prefs.quick_properties_float {
                    // Lift the panel from the cursor where it was drawn.
                    self.prefs.quick_properties_float = true;
                    self.quick_properties_pos =
                        self.quick_properties_anchor + iced::Vector::new(12.0, 12.0);
                }
                self.dock_ui.dock_drag = Some(crate::ui::dock::DockDrag::QuickProperties);
                self.dock_ui.dock_drag_last = None;
                Task::none()
            }
            ChromeMsg::SetTheme(theme) => {
                if self.theme.ui_theme.name == "Custom" {
                    self.theme.saved_custom_palette = Some(self.theme.ui_theme.palette);
                }
                self.theme.ui_theme.name = theme.to_string();
                self.theme.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(theme.seed());
                self.theme.theme_color_inputs = self.theme.ui_theme.palette.hex_values();
                self.theme.active_theme = theme;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            ChromeMsg::StatusMenuTooltipHidden(hidden) => {
                self.status_ui.status_menu_tooltip_hidden = hidden;
                if hidden {
                    self.status_ui.polar_custom_input.clear();
                }
                Task::none()
            }
        }
    }
}
