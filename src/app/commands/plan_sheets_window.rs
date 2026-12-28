//! The Plan Sheets window (PLANSHEETS): opens it, picks its area in the
//! drawing and makes its sheets.

use glam::DVec2;
use iced::Task;

use super::plan_sheets::{drawing, in_model_space};
use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::layout::plan_sheets::{PlanSheetsCommand, AREA_CANCELLED, AREA_PICKED, NAME};
use crate::ui::window::plan_sheets::{PlanSheetsMsg, State};

pub(crate) struct PlanSheetsDialog {
    pub(crate) state: State,
    /// The drawing the settings are for.
    pub(in crate::app) tab: u64,
}

impl OpenCADStudio {
    pub(in crate::app) fn on_plan_sheets(&mut self, message: PlanSheetsMsg) -> Task<Message> {
        let i = self.active_tab;
        let tab = self.tabs[i].id;
        let Some(dialog) = self
            .dialogs
            .plan_sheets
            .as_mut()
            .filter(|dialog| dialog.tab == tab)
        else {
            return Task::none();
        };
        match message {
            PlanSheetsMsg::PickArea => {
                self.active_modal = None;
                let twist = super::view::plan_twist(&self.tabs[i].scene);
                let command = PlanSheetsCommand::pick_area(twist);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            PlanSheetsMsg::Apply => {
                let Ok((request, _)) = dialog.state.request() else {
                    return Task::none();
                };
                match self.plan_sheets_write(i, &request) {
                    Ok(written) => {
                        self.close_active_modal();
                        self.plan_sheets_finish(i, &request, written);
                    }
                    Err(error) => {
                        if let Some(dialog) = self.dialogs.plan_sheets.as_mut() {
                            dialog.state.error = Some(error);
                        }
                    }
                }
            }
            field => {
                dialog.state.edit(field);
                return self.ask_for_title_blocks();
            }
        }
        Task::none()
    }

    /// Asks the plugins for their title blocks when the paper in the window
    /// is one they were not asked about.
    fn ask_for_title_blocks(&mut self) -> Task<Message> {
        let dialog = self.dialogs.plan_sheets.as_mut();
        match dialog.and_then(|dialog| Some((dialog.tab, dialog.state.paper_to_ask()?))) {
            #[cfg(not(target_arch = "wasm32"))]
            Some((tab, paper)) => self.ask_sheet_setups(tab, paper),
            // The web build runs no plugins.
            #[cfg(target_arch = "wasm32")]
            Some(_) => Task::none(),
            None => Task::none(),
        }
    }

    /// Shows the window again after the pick, with `area` as its middle, its
    /// size and its turn.
    fn plan_sheets_area(&mut self, i: usize, area: Option<[f64; 5]>) {
        self.tabs[i].active_cmd = None;
        let tab = self.tabs[i].id;
        let Some(dialog) = self
            .dialogs
            .plan_sheets
            .as_mut()
            .filter(|dialog| dialog.tab == tab)
        else {
            return;
        };
        if let Some([x, y, w, h, twist]) = area {
            dialog
                .state
                .set_area(DVec2::new(x, y), DVec2::new(w, h), twist);
        }
        self.active_modal = Some(ModalKind::PlanSheets);
    }
}

fn open(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if !in_model_space(app, i) {
        return Some(Task::none());
    }
    app.ribbon.close_dropdown();
    #[cfg(not(target_arch = "wasm32"))]
    let plugins = app.sheet_setup_plugins();
    #[cfg(target_arch = "wasm32")]
    let plugins = Vec::new();
    app.dialogs.plan_sheets = Some(PlanSheetsDialog {
        state: State::new(drawing(&app.tabs[i].scene)).offered_by(plugins),
        tab: app.tabs[i].id,
    });
    app.reset_modal_geometry();
    app.active_modal = Some(ModalKind::PlanSheets);
    let question = app.ask_for_title_blocks();
    Some(Task::batch([app.finish_dispatch(command_text), question]))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&[NAME], open));

fn area_cancelled(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.plan_sheets_area(i, None);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &[AREA_CANCELLED],
    area_cancelled
));

fn area_picked(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let values: Vec<f64> = command_text[AREA_PICKED.len()..]
        .split_whitespace()
        .filter_map(|value| value.parse().ok())
        .collect();
    app.plan_sheets_area(i, values.try_into().ok());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: AREA_PICKED,
    start: area_picked,
});

#[cfg(test)]
#[path = "plan_sheets_window_tests.rs"]
mod tests;
