//! The ribbon's Hatch tab: shown while a hatch is made or edited, its tools
//! (`_HATCHTAB <action>`) change the running command's settings as the
//! floating Hatch panel does.

use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
use crate::modules::hatch_editor::VERB;
use crate::ui::messages::PanelsMsg;
use crate::ui::ribbon::hatch_tab;
use crate::ui::window::hatch_panel::{Defaults, HatchPanelMsg};

impl OpenCADStudio {
    /// The settings of the hatch being made or edited.
    pub(in crate::app) fn running_hatch_settings(&self) -> Option<HatchSettings> {
        self.tabs
            .get(self.active_tab)?
            .active_cmd
            .as_ref()?
            .hatch_panel()?
            .hatch_settings()
    }

    /// The drawing's layers as the Hatch panel and tab list them.
    pub(in crate::app) fn hatch_layer_names(&self) -> Vec<String> {
        let mut layers: Vec<String> = self.tabs[self.active_tab]
            .scene
            .session
            .document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        layers.sort_by_cached_key(|name| name.to_lowercase());
        layers
    }

    /// What the hatch gets where `settings` name nothing: the drawing's
    /// current colour and transparency, on its layer.
    pub(in crate::app) fn hatch_defaults(&self, settings: &HatchSettings) -> Defaults {
        use document::types::{Color, Transparency};
        let tab = &self.tabs[self.active_tab];
        let doc = &tab.scene.session.document;
        let hatch_layer = self.hatch_layer(self.active_tab);
        let layer = doc
            .layers
            .get(settings.layer.as_deref().unwrap_or(&hatch_layer));
        let current = doc.header.current_entity_color;
        let shown = match settings.color.unwrap_or(current) {
            Color::ByLayer => layer.map(|layer| layer.color).unwrap_or(Color::WHITE),
            Color::ByBlock => Color::WHITE,
            color => color,
        };
        let transparency = match doc.current_entity_transparency() {
            Transparency::ByLayer => layer.map(|layer| layer.transparency),
            Transparency::ByBlock => None,
            own => Some(own),
        };
        Defaults {
            color: current,
            shown: shown.rgb(),
            transparency: transparency
                .map_or(0, |value| (value.as_percent() * 100.0).round() as u8),
        }
    }

    /// The one selected hatch, when no command runs and it can be edited.
    fn selected_hatch(&self) -> Option<document::Handle> {
        let tab = self.tabs.get(self.active_tab)?;
        let selected = &tab.scene.session.selection_set.selected;
        if tab.is_start || tab.active_cmd.is_some() || selected.len() != 1 {
            return None;
        }
        let handle = *selected.iter().next()?;
        let hatch = matches!(
            tab.scene.session.document.get_entity(handle),
            Some(document::EntityType::Hatch(_))
        );
        (hatch && !tab.scene.is_layer_locked(handle)).then_some(handle)
    }

    /// The settings of the selected hatch, as HATCHEDIT would show them.
    fn selected_hatch_settings(&self) -> Option<HatchSettings> {
        use crate::command::CadCommand;
        self.hatchedit_on(self.active_tab, self.selected_hatch()?)?
            .hatch_panel()?
            .hatch_settings()
    }

    /// The first change made on the tab to a hatch that is only selected
    /// starts HATCHEDIT on it. Returns whether an edit now runs.
    pub(in crate::app) fn edit_selected_hatch(&mut self) -> bool {
        if self.selected_hatch().is_none() {
            return false;
        }
        let _ = self.dispatch_command("HATCHEDIT");
        self.running_hatch_settings().is_some()
    }

    /// The Hatch tab follows the running command, or the hatch selected.
    /// `blocked`: an editor of its own holds the ribbon.
    pub(in crate::app) fn sync_hatch_ribbon(&mut self, blocked: bool) {
        let running = self.running_hatch_settings();
        // What was typed belongs to the command it was typed for: a hatch
        // that is only selected shows its own values (#6370).
        if running.is_none() {
            self.hatch_ui.hatch_drafts = Default::default();
        }
        let editing = running.is_none()
            || self.tabs[self.active_tab]
                .active_cmd
                .as_ref()
                .and_then(|command| command.hatch_panel()?.hatch_panel_edit())
                .is_some();
        let picking = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel())
            .is_some_and(|panel| panel.picks_hatch_boundaries());
        let settings = running.or_else(|| {
            (!blocked).then(|| self.selected_hatch_settings()).flatten()
        });
        let state = settings.map(|settings| hatch_tab::HatchTab {
            defaults: self.hatch_defaults(&settings),
            settings,
            drafts: self.hatch_ui.hatch_drafts.clone(),
            layers: self.hatch_layer_names(),
            panel: self.hatch_panel_visible(),
            editing,
            picking,
        });
        self.ribbon.set_hatch_context(state.is_some());
        hatch_tab::set(state);
    }

    /// Run a Hatch tab tool on the running command. None for any other
    /// command; with no hatch under way the tool does nothing.
    pub(super) fn dispatch_hatch_tool(&mut self, cmd: &str) -> Option<Task<Message>> {
        let mut words = cmd.split_whitespace();
        if words.next()? != VERB {
            return None;
        }
        let action = words.next().unwrap_or("");
        // Separate splits an existing hatch there and then; for a new one it is
        // a setting.
        if action == "SEPARATE" {
            let command = self.tabs.get(self.active_tab).and_then(|tab| tab.active_cmd.as_ref());
            let editing = command
                .and_then(|command| command.hatch_panel()?.hatch_panel_edit())
                .is_some();
            if editing && self.running_hatch_settings().is_some() {
                return Some(self.separate_hatch_now(true));
            }
            if self.running_hatch_settings().is_none() && self.selected_hatch().is_some() {
                return Some(self.separate_hatch_now(false));
            }
        }
        // A hatch that is only selected: OK and Cancel let go of it, the
        // panel's switch stands alone, and a change starts its edit.
        if self.running_hatch_settings().is_none() && self.selected_hatch().is_some() {
            match action {
                "OK" | "CANCEL" => {
                    let i = self.active_tab;
                    self.tabs[i].scene.session.deselect_all();
                    self.refresh_properties();
                    return Some(Task::none());
                }
                "PANEL" => {}
                _ => {
                    self.edit_selected_hatch();
                }
            }
        }
        let Some(settings) = self.running_hatch_settings().or_else(|| self.selected_hatch_settings())
        else {
            return Some(Task::none());
        };
        let code: u8 = words.next().and_then(|code| code.parse().ok()).unwrap_or(0);
        let msg = match action {
            "METHOD" => HatchPanelMsg::Method(code),
            "KIND" => HatchPanelMsg::Kind(code),
            // Only a user-defined fill has crossed lines.
            "DOUBLE" => match settings.fill {
                HatchFill::User { double, .. } => HatchPanelMsg::Double(!double),
                _ => return Some(Task::none()),
            },
            "ANNOTATIVE" => HatchPanelMsg::Annotative(!settings.annotative),
            "ASSOCIATIVE" => HatchPanelMsg::Associative(!settings.associative),
            "SEPARATE" => HatchPanelMsg::Separate(!settings.separate),
            "KEEP" => HatchPanelMsg::KeepBoundaries(!settings.keep_boundaries),
            "PANEL" => return Some(self.update(Message::Panels(PanelsMsg::ToggleHatchPanel))),
            "INHERIT" => HatchPanelMsg::Inherit,
            "REMOVE" => HatchPanelMsg::RemoveBoundaries,
            "OK" => HatchPanelMsg::Accept,
            "CANCEL" => HatchPanelMsg::Cancel,
            _ => return Some(Task::none()),
        };
        Some(self.on_hatch_panel(msg))
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["_HATCHTAB"] });
