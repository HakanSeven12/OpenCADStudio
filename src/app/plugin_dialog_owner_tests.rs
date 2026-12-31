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

/// Shows a dialog with `rows[0]` fields, then one with `rows[1]`, and so on:
/// at a tick, a button or OK.
struct Steps {
    rows: Vec<usize>,
    at: usize,
    fit_window: bool,
}

impl Steps {
    fn dialog(&self) -> DialogDef {
        let next = DialogControl::Button {
            id: "next".into(),
            label: "Next".into(),
            action: None,
            align_h: None,
            width: None,
        };
        let dialog = DialogDef::new("Steps").with_control(next).fit_window(self.fit_window);
        (0..self.rows[self.at]).fold(dialog, |dialog, row| {
            let (id, label) = (format!("row{row}"), "Row".to_string());
            dialog.with_control(DialogControl::Text { id, label, default: String::new() })
        })
    }
}

impl InteractiveCommand for Steps {
    fn prompt(&self) -> String {
        "Steps".into()
    }

    fn on_point(&mut self, _: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialog())
    }

    fn on_dialog_action(&mut self, _: DialogEvent) -> DialogActionResponse {
        self.at += 1;
        DialogActionResponse::ReplaceDialog(Box::new(self.dialog()))
    }

    fn on_dialog_response(&mut self, _: DialogResponse) -> CommandStep {
        self.at += 1;
        CommandStep::NeedPoint
    }
}

/// The heights of the dialog's window at each step of [`Steps`], as the main
/// window measures them.
#[cfg(not(target_arch = "wasm32"))]
fn step_heights(fit_window: bool, steps: Vec<(usize, PluginDialogMsg)>, first: usize) -> Vec<f32> {
    use crate::app::ModalKind::PluginDialog;
    use crate::ui::messages::{ModalMsg, ToolWindowFrameMsg};
    let height = |app: &mut OpenCADStudio| {
        let mut main = iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.win_size,
            app.with_tool_windows(iced::widget::Space::new().into()),
        );
        main.snapshot(&iced::Theme::Dark).unwrap();
        let sizes = main.into_messages().filter(|msg| match msg {
            Message::ToolWindow(PluginDialog, msg) => {
                matches!(**msg, Message::Modal(ModalMsg::ContentResized(_)))
            }
            Message::ToolWindowFrame(ToolWindowFrameMsg::Fitted(PluginDialog, _)) => true,
            _ => false,
        });
        for size in sizes.collect::<Vec<_>>() {
            let _ = app.update_root(size);
        }
        assert_eq!(app.windows.os_windows.len(), 1, "one window for every step");
        app.windows.os_windows[0].placement.h
    };
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.windows.main_window = Some(iced::window::Id::unique());
    app.win_size = (1200.0, 800.0);
    let rows = std::iter::once(first).chain(steps.iter().map(|(rows, _)| *rows)).collect();
    let command = Steps { rows, at: 0, fit_window };
    HostSession::new(&mut app, 0).start_interactive(Box::new(command));
    let _ = app.update_root(Message::Noop);
    let mut heights = vec![height(&mut app)];
    for (rows, answer) in steps {
        let answer = Box::new(Message::PluginDialog(answer));
        let _ = app.update_root(Message::ToolWindow(PluginDialog, answer));
        let state = app.plugins.plugin_dialog_state.as_ref().expect("the next dialog");
        assert_eq!(state.def.rows.len(), rows + 1);
        assert!(state.of_command, "it still goes with its command");
        heights.push(height(&mut app));
    }
    heights
}

/// A dialog that follows another one with `fit_window` gets a window of its
/// own size, larger or smaller; without it the window keeps its size (#6260).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_that_follows_another_fits_the_window_when_it_asks() {
    let steps = || {
        vec![
            (8, PluginDialogMsg::ButtonClick("next".into(), None)),
            (2, PluginDialogMsg::TextChange("row0".into(), "a".into())),
            (6, PluginDialogMsg::Submit),
        ]
    };
    let kept = step_heights(false, steps(), 1);
    assert!(kept.iter().all(|height| *height == kept[0]), "{kept:?}");
    let fitted = step_heights(true, steps(), 1);
    assert_eq!(fitted[0], kept[0], "the first dialog opens at its own size");
    let row = (fitted[1] - fitted[0]) / 7.0;
    assert!(row > 10.0, "{fitted:?}");
    let own = [1.0, 8.0, 2.0, 6.0].map(|rows| fitted[0] + (rows - 1.0) * row);
    assert!(fitted.iter().zip(own).all(|(height, own)| (height - own).abs() < 1.5), "{fitted:?}");
}

/// A step taller than the main window gets a window just inside it, which
/// scrolls, as when it opens by itself.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_fitted_dialog_stays_smaller_than_the_main_window() {
    let steps = vec![(60, PluginDialogMsg::Submit)];
    let fitted = step_heights(true, steps, 1);
    assert!(fitted[1] > 600.0 && fitted[1] < 800.0, "{fitted:?}");
}

/// Select Color opens over the plugin's dialog: the colour list it came from
/// closes, and the dialog's window grows to the panel, OK and all, for as long
/// as it is open (#6476).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn select_color_has_its_room_in_the_window_of_a_small_dialog() {
    use crate::app::ModalKind::PluginDialog as Kind;
    use crate::ui::messages::{ColorPickTarget, ColorWindowMsg, ModalMsg};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.windows.main_window = Some(iced::window::Id::unique());
    app.win_size = (1200.0, 900.0);
    app.open_plugin_dialog(DialogDef::new("Pipe"));
    let _ = app.update_root(Message::Noop);
    let own = iced::Size::new(260.0, 120.0);
    let send = |app: &mut OpenCADStudio, msg: Message| {
        let _ = app.update_root(Message::ToolWindow(Kind, Box::new(msg)));
        app.windows.os_windows.first().map(|window| (window.placement.w, window.placement.h))
    };
    let before = send(&mut app, Message::Modal(ModalMsg::ContentResized(own))).expect("its window");
    send(&mut app, Message::PluginDialog(PluginDialogMsg::CadColorToggle("color".into())));
    let open = |app: &OpenCADStudio| app.plugins.plugin_dialog_state.as_ref().unwrap().host_pickers.color_open("color");
    assert!(open(&app));
    let target = ColorPickTarget::PluginControl { panel: None, id: "color".into() };
    let color = document::types::Color::Index(1);
    let grown = send(&mut app, Message::ColorWindow(ColorWindowMsg::OpenColorWindow(target, color))).unwrap();
    assert!(!open(&app));
    let room = crate::ui::color_select::PICKER_SIZE;
    assert!(grown.0 >= room.width && grown.1 >= room.height && before.1 < room.height, "{before:?} {grown:?}");
    assert_eq!(send(&mut app, Message::ColorWindow(ColorWindowMsg::CloseColorPicker)), Some(before));
}
