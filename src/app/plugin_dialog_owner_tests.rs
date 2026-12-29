//! A plugin dialog can outlive a tab switch. Its response and the step
//! returned by the command must both go to the original drawing (#5441).

use super::{plugin_host::HostSession, Message, OpenCADStudio};
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use document::{entities::Point, types::Vector3, EntityType};
use ocs_plugin_api::dialog::{
    DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogResponse, DialogValue,
};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

enum TestCommand {
    Dispatch,
    Commit,
    OtherDrawing,
}

impl InteractiveCommand for TestCommand {
    fn prompt(&self) -> String {
        "Pick a point".into()
    }

    fn on_point(&mut self, _: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        (!matches!(self, Self::OtherDrawing)).then(|| DialogDef::new("Place geometry"))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match (self, response) {
            (_, DialogResponse::Cancelled) => CommandStep::Cancel,
            (Self::Dispatch, _) => CommandStep::Dispatch("CIRCLE 5,5 3".into()),
            (Self::Commit, _) => {
                CommandStep::CommitAndEnd(EntityType::Point(Point::at(Vector3::new(1.0, 2.0, 0.0))))
            }
            (Self::OtherDrawing, _) => CommandStep::Done,
        }
    }
}

fn answer_after_switch(command: TestCommand, answer: PluginDialogMsg) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.push_test_document();
    app.prefs.script_commands = true;
    // Both drawings start with the current drafting settings so switching
    // tabs does not first have to synchronise their drawing headers.
    app.stamp_header_sysvars(0);
    HostSession::new(&mut app, 1).start_interactive(Box::new(TestCommand::OtherDrawing));
    HostSession::new(&mut app, 0).start_interactive(Box::new(command));
    assert!(app.plugins.plugin_dialog_state.is_some());
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(1)));
    assert_eq!(app.active_tab, 1);
    app.stamp_header_sysvars(1);
    assert_eq!(app.dialog_target_tab_index(), Some(0));

    let _ = app.update(Message::PluginDialog(answer));

    assert!(app.plugins.plugin_dialog_state.is_none());
    assert!(
        app.tabs[0].active_cmd.is_none(),
        "owner command must finish"
    );
    assert!(
        app.tabs[1].active_cmd.is_some(),
        "unrelated command must survive"
    );
    assert_eq!(app.tabs[1].scene.session.document.entities().count(), 0);
    app
}

#[test]
fn submit_dispatches_on_the_dialog_owner() {
    let app = answer_after_switch(TestCommand::Dispatch, PluginDialogMsg::Submit);
    let mut entities = app.tabs[0].scene.session.document.entities();
    assert!(matches!(entities.next(), Some(EntityType::Circle(_))));
    assert!(entities.next().is_none());
}

#[test]
fn submit_commits_to_the_dialog_owner() {
    let app = answer_after_switch(TestCommand::Commit, PluginDialogMsg::Submit);
    let mut entities = app.tabs[0].scene.session.document.entities();
    assert!(matches!(entities.next(), Some(EntityType::Point(_))));
    assert!(entities.next().is_none());
}

#[test]
fn cancel_ends_only_the_dialog_owners_command() {
    let app = answer_after_switch(TestCommand::Commit, PluginDialogMsg::Cancel);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
}

#[test]
fn closing_the_owner_does_not_redirect_a_late_answer() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.push_test_document();
    HostSession::new(&mut app, 0).start_interactive(Box::new(TestCommand::OtherDrawing));
    HostSession::new(&mut app, 1).start_interactive(Box::new(TestCommand::Commit));
    app.tabs.pop();
    let _ = app.update(Message::PluginDialog(PluginDialogMsg::Submit));
    assert!(app.tabs[0].active_cmd.is_some());
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
    assert!(app.plugins.plugin_dialog_state.is_none());
}

struct Search(std::sync::mpsc::Sender<(String, Option<DialogValue>)>);

impl InteractiveCommand for Search {
    fn prompt(&self) -> String {
        "Search".into()
    }

    fn on_point(&mut self, _: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let text = |id: &str, default: &str| DialogControl::Text {
            id: id.into(),
            label: id.into(),
            default: default.into(),
        };
        let def = DialogDef::new("Place").with_control(text("place", "Delft"));
        Some(def.with_control(text("scale", "500")).submits("place"))
    }

    fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
        let _ = self.0.send((event.action, event.value));
        DialogActionResponse::None
    }
}

/// Escape empties a dialog's search field and tells the plugin; the next one
/// closes the dialog, whatever its other fields hold.
#[test]
fn escape_empties_a_search_field_before_it_closes_the_dialog() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let (tell, heard) = std::sync::mpsc::channel();
    HostSession::new(&mut app, 0).start_interactive(Box::new(Search(tell)));
    let escape = || Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape);
    let _ = app.update(escape());
    let state = app.plugins.plugin_dialog_state.as_ref().expect("the dialog stays");
    assert_eq!((&*state.text_values["place"], &*state.text_values["scale"]), ("", "500"));
    let empty = Some(DialogValue::Text(String::new()));
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), [("change".to_string(), empty)]);
    let _ = app.update(escape());
    assert!(app.plugins.plugin_dialog_state.is_none());
}

/// Holds a dialog open that blocks the main window, or not.
struct Ask {
    blocking: bool,
}

impl InteractiveCommand for Ask {
    fn prompt(&self) -> String {
        "Ask".into()
    }

    fn on_point(&mut self, _: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(DialogDef::new("Choose an area").blocking(self.blocking))
    }
}

fn asking(blocking: bool) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    HostSession::new(&mut app, 0).start_interactive(Box::new(Ask { blocking }));
    let _ = app.update_root(Message::Noop);
    assert!(app.dialog_open(super::ModalKind::PluginDialog));
    app
}

/// Another command that takes the place of the plugin's closes its dialog; a
/// transparent one, under which the plugin's command waits, does not (#6225).
#[test]
fn a_dialog_goes_with_the_command_that_another_one_replaces() {
    use crate::app::ModalKind::PluginDialog;
    let mut app = asking(false);
    app.tabs[0].suspended_cmd = app.tabs[0].active_cmd.take();
    let _ = app.update_root(Message::Noop);
    assert!(app.dialog_open(PluginDialog), "its command only waits");
    app.tabs[0].active_cmd = app.tabs[0].suspended_cmd.take();

    let _ = app.run_command_line("LINE");
    let _ = app.update_root(Message::Noop);
    assert!(app.tabs[0].active_cmd.is_some(), "LINE runs");
    assert!(!app.dialog_open(PluginDialog));
    assert!(app.plugins.plugin_dialog_state.is_none());
}

/// Under a blocking dialog the main window's keys do nothing, and the press
/// on its shade keeps the dialog in front; Esc closes it and frees the window.
#[test]
fn a_blocking_dialog_keeps_the_keys_from_the_main_window() {
    use crate::app::ModalKind::PluginDialog;
    use crate::ui::command_line::CommandLineMsg;
    use crate::ui::messages::ToolWindowFrameMsg;
    assert!(!asking(false).plugin_dialog_blocks());
    let mut app = asking(true);
    assert!(app.plugin_dialog_blocks());
    app.windows.keyboard_tool = None;
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::AppendChar("L".into())));
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Submit));
    assert_eq!(app.command_line.input, "");
    let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(PluginDialog)));
    assert_eq!(app.windows.keyboard_tool, Some(PluginDialog));
    assert!(app.dialog_open(PluginDialog));
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
    assert!(!app.plugin_dialog_blocks());
}

/// A press on the ribbon reaches it beside an ordinary dialog, and only the
/// shade under a blocking one.
#[test]
fn a_press_beside_a_blocking_dialog_only_brings_it_forward() {
    use crate::ui::messages::ToolWindowFrameMsg;
    let press = |app: &OpenCADStudio| {
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1200.0, 800.0),
            app.view_main(),
        );
        ui.point_at(iced::Point::new(600.0, 790.0));
        let _ = ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect::<Vec<_>>()
    };
    let raise = |msg: &Message| {
        matches!(
            msg,
            Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(super::ModalKind::PluginDialog))
        )
    };
    assert!(!press(&asking(false)).iter().any(raise));
    let messages = press(&asking(true));
    assert!(messages.iter().any(raise) && messages.iter().all(raise), "{messages:?}");
}
