//! The prompt shown at the crosshairs.

use super::*;

impl OpenCADStudio {
    /// The running command's prompt without its "[A/B/…]" listing: the command
    /// line has the options as buttons, and a long listing covers the drawing.
    /// With the command line hidden the listing stays, as nothing else shows
    /// the options. Empty for a command that shows only labels in the drawing
    /// (MEASUREGEOM Quick), as the command line has its prompt too.
    pub(super) fn prompt_at_cursor(
        &self,
        tab: &crate::app::tab_document::DocumentTab,
        prompt: String,
    ) -> String {
        let hidden = tab
            .active_cmd
            .as_ref()
            .and_then(|command| command.live_readout())
            .is_some_and(|readout| readout.hides_cursor_prompt());
        if hidden && !self.prefs.command_line_hidden {
            return String::new();
        }
        let options = tab
            .active_cmd
            .as_ref()
            .map(|command| command.options())
            .unwrap_or_default();
        if self.prefs.command_line_hidden || options.is_empty() {
            return prompt;
        }
        crate::ui::command_line::strip_option_listing(&prompt, &options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_option_listing_stays_off_the_crosshairs() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("HATCH");
        let long = "EDIT  Scale:1  [Style/Origin/Properties] <Properties>:".to_string();
        let tab = &app.tabs[app.active_tab];
        assert!(tab.active_cmd.as_ref().is_some_and(|c| !c.options().is_empty()));
        assert_eq!(
            app.prompt_at_cursor(tab, long.clone()),
            "EDIT Scale:1 <Properties>:"
        );
        app.prefs.command_line_hidden = true;
        let tab = &app.tabs[app.active_tab];
        assert_eq!(app.prompt_at_cursor(tab, long.clone()), long);
    }

    #[test]
    fn quick_measure_keeps_its_prompt_off_the_crosshairs() {
        use crate::command::StepInput;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let at_cursor = |app: &OpenCADStudio| {
            let tab = &app.tabs[app.active_tab];
            app.prompt_at_cursor(tab, tab.active_cmd.as_ref().unwrap().prompt())
        };
        let _ = app.dispatch_command("MEASUREGEOM");
        let _ = app.feed_command(StepInput::Text("D".into()));
        assert_ne!(at_cursor(&app), "", "Distance asks at the crosshairs");
        let _ = app.dispatch_command("MEASUREGEOM");
        let _ = app.feed_command(StepInput::Text("Q".into()));
        assert_eq!(at_cursor(&app), "");
        // Nothing else shows the prompt then.
        app.prefs.command_line_hidden = true;
        assert_ne!(at_cursor(&app), "");
    }
}
