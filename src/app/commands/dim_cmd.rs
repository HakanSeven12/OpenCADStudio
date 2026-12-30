//! DIM and the steps it hands to the app (Layer, Baseline, Continue,
//! aliGn, Distribute, Undo).

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::annotate::dim_baseline::DimBaselineCommand;
use crate::modules::annotate::dim_cmd::DimCommand;
use crate::modules::annotate::dim_continue::DimContinueCommand;
use crate::modules::annotate::powerdim::{Power, PowerDimCommand, VERB};
use iced::Task;

impl OpenCADStudio {
    /// The layer DIM shows at its Layer prompt.
    fn dim_layer_label(&self, i: usize) -> String {
        crate::io::drawing_variable(&self.tabs[i].scene.session.document, "DIMLAYER")
            .map(|layer| layer.trim().to_string())
            .filter(|layer| !layer.is_empty() && layer != ".")
            .unwrap_or_else(|| crate::tr!("dim-cmd", "use-current"))
    }

    fn install_dim(&mut self, i: usize, command: DimCommand) {
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
    }

    pub(crate) fn start_dim(&mut self, i: usize) {
        let command = DimCommand::new(self.dim_layer_label(i));
        self.install_dim(i, command);
    }

    /// `command`, or with `power` the same as POWERDIM.
    fn powered(&self, i: usize, command: DimCommand, power: bool) -> DimCommand {
        if !power {
            return command;
        }
        let lines = crate::app::command_driver::dim_edit::dimension_lines(
            &self.tabs[i].scene,
            self.tabs[i].edited_space(),
        );
        command.with_power(Power::new(self.current_dimdli(i), lines))
    }

    /// POWERDIM: with dimensions selected it gives them a fit, else it makes
    /// new ones.
    fn start_power_dim(&mut self, i: usize) {
        let selected = self.tabs[i].scene.selected_entities();
        let dimensions: Vec<_> = selected
            .iter()
            .filter(|(_, entity)| matches!(entity, document::EntityType::Dimension(_)))
            .map(|(handle, _)| *handle)
            .collect();
        if !dimensions.is_empty() && dimensions.len() == selected.len() {
            let command = PowerDimCommand::for_dimensions(dimensions, "H7".to_string());
            self.command_line.push_info(&command.prompt());
            self.command_line.set_step_options(command.options());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return;
        }
        let command = self.powered(i, DimCommand::new(self.dim_layer_label(i)), true);
        self.install_dim(i, command);
    }

    /// Whether POWERDIM runs in the active drawing: its ribbon tab shows.
    pub(in crate::app) fn sync_power_dim_ribbon(&mut self) {
        let running = self.tabs.get(self.active_tab).is_some_and(|tab| {
            tab.active_cmd.as_ref().is_some_and(|command| command.name() == "POWERDIM")
        });
        self.ribbon.set_power_dim_context(running);
    }

    /// A tool of POWERDIM's ribbon tab (`_POWERDIMTAB <answer>`): the answer
    /// goes to the running command. None for any other command.
    pub(super) fn dispatch_power_dim_tool(&mut self, cmd: &str) -> Option<Task<Message>> {
        let answer = cmd.trim().strip_prefix(VERB)?.trim();
        let running = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "POWERDIM");
        Some(match answer {
            _ if !running => Task::none(),
            "OK" => self.feed_command(crate::command::StepInput::Escape),
            _ => self.feed_command(crate::command::StepInput::Text(answer.to_string())),
        })
    }

    /// The offset between baseline and distributed dimensions: the
    /// drawing's DIMDLI (the current style's unless DIM's Offset changed it).
    pub(crate) fn current_dimdli(&self, i: usize) -> f64 {
        let document = &self.tabs[i].scene.session.document;
        let dimdli = crate::scene::creation_style::drawing_dimdli(document);
        if dimdli > 0.0 {
            dimdli
        } else if document.header.measurement == 1 {
            3.75
        } else {
            0.38
        }
    }

    fn recent_dimension(&self, i: usize) -> Option<document::EntityType> {
        let scene = &self.tabs[i].scene;
        scene
            .annotation_edits.last_created_dimension
            .filter(|handle| scene.entity_belongs_to_active_space(*handle))
            .and_then(|handle| scene.session.document.get_entity(handle))
            .cloned()
    }

    /// DIMBASELINE; from DIM (`in_dim`) the base is picked rather than taken
    /// from the last dimension.
    pub(crate) fn dim_baseline_command(&self, i: usize, in_dim: bool) -> DimBaselineCommand {
        let recent = if in_dim {
            None
        } else {
            self.recent_dimension(i)
        };
        // Baseline dimensions are spaced by the drawing's DIMDLI, whatever
        // the base dimension's own value is (DIMCONTINUEMODE included).
        let mut command = DimBaselineCommand::new(
            recent,
            self.current_dimdli(i),
            self.prefs.dimension_continue_mode == 1,
        );
        if in_dim {
            command.run_from_dim(self.current_dimdli(i));
        }
        command
    }

    pub(crate) fn dim_continue_command(&self, i: usize, in_dim: bool) -> DimContinueCommand {
        let recent = if in_dim {
            None
        } else {
            self.recent_dimension(i)
        };
        let style_text_move = self.tabs[i]
            .scene
            .session.document
            .dim_styles
            .iter()
            .map(|style| (style.name.clone(), style.dimtmove))
            .collect();
        let mut command = DimContinueCommand::new(recent, self.prefs.dimension_continue_mode == 1)
            .with_style_text_move(style_text_move);
        if in_dim {
            command.run_from_dim();
        }
        command
    }

    /// The dimensions of the current space a typed extension line origin
    /// picks, within the distance a typed point picks an object by
    /// (0.002 of the space's extent).
    fn dimension_origin_picks(
        &self,
        i: usize,
    ) -> crate::modules::annotate::dim_baseline::OriginPicks {
        let document = &self.tabs[i].scene.session.document;
        let owner = self.tabs[i].edited_space();
        let mut extent = 0.0f64;
        let mut dimensions = Vec::new();
        for entity in document
            .entities()
            .filter(|entity| entity.common().owner_handle == owner)
        {
            let bounds = entity.as_entity().bounding_box();
            extent = extent
                .max((bounds.max.x - bounds.min.x).abs())
                .max((bounds.max.y - bounds.min.y).abs());
            if matches!(entity, document::EntityType::Dimension(_)) {
                dimensions.push(entity.clone());
            }
        }
        crate::modules::annotate::dim_baseline::OriginPicks::new(
            dimensions,
            (extent * 0.002).max(1.0e-9),
        )
    }

    fn dim_offset_settings(&mut self, i: usize) {
        let offset = self.current_dimdli(i);
        self.command_line.push_output(
            crate::tr!(
                "dim-cmd",
                "offset-settings",
                offset = format!("{offset:.6}")
            )
            .as_ref(),
        );
    }

    pub(super) fn dispatch_dim_cmd(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (name, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        let name = name.trim_start_matches(['_', '.']).to_ascii_uppercase();
        // `_POWERDIM_BASELINE` is DIM's step, going back to POWERDIM.
        let power = name.starts_with("POWERDIM");
        match name.strip_prefix("POWER").filter(|_| power).unwrap_or(&name) {
            "DIM" if power => self.start_power_dim(i),
            "DIM" => self.start_dim(i),
            "DIM_UPDATE" if power => {
                let command = PowerDimCommand::new("H7".to_string());
                self.command_line.push_info(&command.prompt());
                self.command_line.set_step_options(command.options());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            // Layer: DIMLAYER for the dimensions DIM makes next; the prompt
            // repeats until Enter or eXit.
            "DIM_LAYER" => {
                let task = self.dispatch_command(&format!("DIMLAYER {}", rest.trim()));
                let command = self.powered(i, DimCommand::at_layer(self.dim_layer_label(i)), power);
                self.install_dim(i, command);
                return Some(task);
            }
            "DIM_LAYER_LIST" => {
                let names: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .map(|layer| layer.name.clone())
                    .collect();
                for name in names {
                    self.command_line.push_output(&name);
                }
                let command = self.powered(i, DimCommand::at_layer(self.dim_layer_label(i)), power);
                self.install_dim(i, command);
            }
            "DIM_BASELINE" => {
                self.dim_offset_settings(i);
                let series = self
                    .dim_baseline_command(i, true)
                    .with_origin_picks(self.dimension_origin_picks(i));
                let mut command = self.powered(i, DimCommand::new(self.dim_layer_label(i)), power);
                command.adopt(Box::new(series), false);
                self.install_dim(i, command);
            }
            "DIM_CONTINUE" => {
                let series = self
                    .dim_continue_command(i, true)
                    .with_origin_picks(self.dimension_origin_picks(i));
                let mut command = self.powered(i, DimCommand::new(self.dim_layer_label(i)), power);
                command.adopt(Box::new(series), true);
                self.install_dim(i, command);
            }
            "DIM_ALIGN" => {
                use crate::modules::annotate::dimspace::DimSpaceCommand;
                let command = DimSpaceCommand::aligning();
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            "DIM_DISTRIBUTE" => {
                use crate::modules::annotate::dim_distribute::DimDistributeCommand;
                self.dim_offset_settings(i);
                let command = DimDistributeCommand::new(self.current_dimdli(i));
                self.command_line.push_info(&command.prompt());
                self.command_line.set_step_options(command.options());
                self.tabs[i].active_cmd = Some(Box::new(command));
            }
            // Undo: the last dimension goes, DIM goes on.
            "DIM_UNDO" => {
                let task = self.dispatch_command("U");
                let command = self.powered(i, DimCommand::new(self.dim_layer_label(i)), power);
                self.install_dim(i, command);
                return Some(task);
            }
            _ => return None,
        }
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 80,
    dispatch: |app, cmd, i| app.dispatch_dim_cmd(cmd, i),
});

#[cfg(test)]
mod baseline_spacing_tests {
    use crate::app::OpenCADStudio;
    use document::entities::Dimension;
    use document::EntityType;

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// How far DIMBASELINE puts the second dimension line from the first.
    fn spacing(app: &mut OpenCADStudio) -> f64 {
        let _ = app.run_command_line("DIMLINEAR 0,0 20,0 10,10");
        let _ = app.run_command_line("DIMBASELINE 40,0");
        app.tabs[app.active_tab].active_cmd = None;
        let lines: Vec<f64> = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Dimension(dimension) => match &**dimension {
                    Dimension::Linear(linear) => Some(linear.definition_point.y),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        lines[1] - lines[0]
    }

    #[test]
    fn a_typed_dimdli_spaces_baseline_dimensions() {
        let mut app = new_app();
        let _ = app.run_command_line("DIMDLI 0.04");
        assert!((spacing(&mut app) - 0.04).abs() < 1e-9);
    }

    #[test]
    fn the_current_styles_new_spacing_is_the_drawings_and_undo_takes_it_back() {
        let mut app = new_app();
        let i = app.active_tab;
        let header = |app: &OpenCADStudio| {
            app.tabs[i].scene.session.document.header.dim_line_increment
        };
        let before = header(&app);
        let style = app.tabs[i]
            .scene
            .session
            .document
            .header
            .current_dimstyle_name
            .clone();
        let _ = app.run_command_line(&format!("DIMSTYLE SET {style} DIMDLI 9"));
        assert_eq!(header(&app), 9.0);
        app.undo_active_tab();
        assert_eq!(header(&app), before);
        app.redo_active_tab();
        assert_eq!(header(&app), 9.0);
        assert!((spacing(&mut app) - 9.0).abs() < 1e-9);
    }
}
