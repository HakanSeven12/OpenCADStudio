//! DIMLAYER, MLEADERLAYER, HATCHLAYER, XREFLAYER, REVCLOUDLAYER, TABLELAYER,
//! VIEWPORTLAYER and XLINELAYER: the layer new dimensions, multileaders,
//! hatches, external references, revision clouds, tables, viewports and
//! construction lines go on. Kept in the drawing's variable dictionary; "."
//! (or empty) means the current layer.

use crate::app::{Message, OpenCADStudio};
use iced::Task;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["DIMLAYER", "HATCHLAYER", "MLEADERLAYER", "REVCLOUDLAYER", "TABLELAYER", "VIEWPORTLAYER", "XLINELAYER", "XREFLAYER"]));

const NAMES: &[&str] = &[
    "DIMLAYER",
    "MLEADERLAYER",
    "HATCHLAYER",
    "XREFLAYER",
    "REVCLOUDLAYER",
    "TABLELAYER",
    "VIEWPORTLAYER",
    "XLINELAYER",
];

/// The layer variable for the new objects of the running command `command`:
/// REVCLOUD, TABLE, MVIEW (which also places the VPORTS arrangements of a
/// layout), XLINE and RAY.
pub(crate) fn command_layer_variable(command: &str) -> Option<&'static str> {
    match command {
        "REVCLOUD" => Some("REVCLOUDLAYER"),
        "TABLE" | "-TABLE" => Some("TABLELAYER"),
        "MVIEW" => Some("VIEWPORTLAYER"),
        "XLINE" | "RAY" => Some("XLINELAYER"),
        _ => None,
    }
}

impl OpenCADStudio {
    /// The layer variable `name` of drawing `i`, `None` for the current layer.
    pub(crate) fn layer_variable(&self, i: usize, name: &str) -> Option<String> {
        crate::io::drawing_variable(&self.tabs[i].scene.session.document, name)
            .map(|layer| layer.trim().to_string())
            .filter(|layer| !layer.is_empty() && layer != ".")
    }

    /// The layer a new object governed by `name` takes: that layer (created
    /// when it does not exist yet) or the current layer.
    pub(crate) fn new_variable_layer(&mut self, i: usize, name: &str) -> String {
        // A value that is no valid layer name (`bad/name`) would create a
        // layer no other program can name; it means the current layer.
        match self
            .layer_variable(i, name)
            .or_else(|| (name == "DIMLAYER").then(|| self.mechanical_dimension_layer(i)).flatten())
            .filter(|layer| crate::scene::valid_block_name(layer))
        {
            Some(layer) => {
                self.tabs[i].scene.ensure_layer(&layer);
                layer
            }
            None => self.tabs[i].active_layer.clone(),
        }
    }

    /// The layer mechanical drawings keep their dimensions on, for POWERDIM in
    /// a drawing that has it and names no DIMLAYER.
    fn mechanical_dimension_layer(&self, i: usize) -> Option<String> {
        let tab = &self.tabs[i];
        let powered = tab
            .active_cmd
            .as_ref()
            .and_then(|command| command.dimension_input())
            .is_some_and(|input| input.is_power_dimension());
        powered
            .then(|| tab.scene.session.document.layers.get("AM_5"))
            .flatten()
            .map(|layer| layer.name.clone())
    }

    /// The layer the next hatch goes on: HATCHLAYER, else HPLAYER, else the
    /// current layer. It may not exist yet.
    pub(crate) fn hatch_layer(&self, i: usize) -> String {
        ["HATCHLAYER", "HPLAYER"]
            .iter()
            .filter_map(|name| self.layer_variable(i, name))
            .find(|layer| crate::scene::valid_block_name(layer))
            .unwrap_or_else(|| self.tabs[i].active_layer.clone())
    }

    /// `HATCHLAYER [value]` and the other names of `NAMES`, and their
    /// `SETVAR` forms.
    pub(super) fn dispatch_layer_variable(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let rest = cmd.strip_prefix("SETVAR ").map(str::trim).unwrap_or(cmd);
        let (typed, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let name = *NAMES.iter().find(|name| {
            typed
                .trim_start_matches(['_', '.'])
                .eq_ignore_ascii_case(name)
        })?;
        let value = value.trim().trim_matches('"').trim();
        if value.is_empty() {
            let current = self
                .layer_variable(i, name)
                .unwrap_or_else(|| crate::tr!("layer-variable", "use-current"));
            self.command_line.push_output(&crate::tr!(
                "layer-variable",
                "prompt",
                name = name,
                current = current
            ));
            self.pending.pending_setvar = Some(name.to_string());
            return Some(Task::none());
        }
        let stored = if value == "." { "." } else { value };
        if crate::io::drawing_variable(&self.tabs[i].scene.session.document, name).as_deref()
            != Some(stored)
        {
            self.push_undo_snapshot(i, name);
            crate::io::set_drawing_variable(&mut self.tabs[i].scene.session.document, name, stored);
            self.tabs[i].dirty = true;
        }
        Some(Task::none())
    }
}

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 70,
    dispatch: |app, cmd, i| app.dispatch_layer_variable(cmd, i),
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    #[test]
    fn hatchlayer_with_an_illegal_name_uses_the_current_layer() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let _ = app.dispatch_layer_variable("HATCHLAYER bad/name", i);
        let current = app.tabs[i].active_layer.clone();
        assert_eq!(app.new_variable_layer(i, "HATCHLAYER"), current);
        assert!(!app.tabs[i].scene.session.document.layers.contains("bad/name"));

        let _ = app.dispatch_layer_variable("HATCHLAYER Hatches", i);
        assert_eq!(app.new_variable_layer(i, "HATCHLAYER"), "Hatches");
        assert!(app.tabs[i].scene.session.document.layers.contains("Hatches"));
    }

    #[test]
    fn dimlayer_and_mleaderlayer_follow_the_same_rules() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let current = app.tabs[i].active_layer.clone();
        for name in ["DIMLAYER", "MLEADERLAYER"] {
            let _ = app.dispatch_layer_variable(&format!("{name} bad/name"), i);
            assert_eq!(app.new_variable_layer(i, name), current);
            let _ = app.dispatch_layer_variable(&format!("SETVAR {name} Notes"), i);
            assert_eq!(app.new_variable_layer(i, name), "Notes");
            app.finish_all_pending_history();
            app.undo_active_tab();
            assert_eq!(app.layer_variable(i, name).as_deref(), Some("bad/name"));
        }
    }

    #[test]
    fn hatchlayer_change_is_undoable() {
        let mut app = OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let _ = app.dispatch_layer_variable("HATCHLAYER Walls", i);
        assert_eq!(
            crate::io::drawing_variable(&app.tabs[i].scene.session.document, "HATCHLAYER").as_deref(),
            Some("Walls")
        );
        app.finish_all_pending_history();
        app.undo_active_tab();
        assert_eq!(
            crate::io::drawing_variable(&app.tabs[i].scene.session.document, "HATCHLAYER"),
            None
        );
    }
}
