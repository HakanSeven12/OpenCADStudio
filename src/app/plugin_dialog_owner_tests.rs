//! A plugin dialog can outlive a tab switch. Its response and the step
//! returned by the command must both go to the original drawing (#5441).

use super::{plugin_host::HostSession, Message, OpenCADStudio};
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use document::{entities::Point, types::Vector3, EntityType};
use ocs_plugin_api::dialog::{DialogDef, DialogResponse};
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
