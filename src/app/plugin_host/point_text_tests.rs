//! A plugin's point step that also takes typed text (API v105), driven by the
//! keys a user types, with the coordinate boxes at the cursor on and off.

use std::sync::{Arc, Mutex};

use ocs_plugin_api::host::{
    CommandStep, HostApi, InteractiveCommand, InteractiveInputKind, NumberKind,
};

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;

const POINT: InteractiveInputKind = InteractiveInputKind::PointOrText { number: None };
const NUMBER: InteractiveInputKind = InteractiveInputKind::PointOrText {
    number: Some(NumberKind::Real),
};

#[derive(Clone, Debug, PartialEq)]
enum Got {
    Point([f64; 3]),
    Text(String),
    Enter,
}

struct Step {
    kind: InteractiveInputKind,
    got: Arc<Mutex<Vec<Got>>>,
}

impl InteractiveCommand for Step {
    fn prompt(&self) -> String {
        "Answer:".into()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        let pt = pt.map(|v| (v * 1e6).round() / 1e6 + 0.0);
        self.got.lock().unwrap().push(Got::Point(pt));
        CommandStep::NeedPoint
    }
    fn on_enter(&mut self) -> CommandStep {
        self.got.lock().unwrap().push(Got::Enter);
        CommandStep::NeedPoint
    }
    fn on_text_input(&mut self, text: &str) -> CommandStep {
        self.got.lock().unwrap().push(Got::Text(text.into()));
        CommandStep::NeedPoint
    }
    fn input_kind(&self) -> InteractiveInputKind {
        self.kind
    }
}

/// What the plugin gets when `typed` and Enter are keyed in at its step, with
/// the last point at (10, 0) and the cursor straight above it.
fn keyed(kind: InteractiveInputKind, dynamic: bool, ray: bool, typed: &str) -> Vec<Got> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = dynamic;
    app.prefs.dynamic_ucs = false;
    let i = app.active_tab;
    let got = Arc::new(Mutex::new(Vec::new()));
    crate::app::plugin_host::HostSession::new(&mut app, i).start_interactive(Box::new(Step {
        kind,
        got: Arc::clone(&got),
    }));
    app.point_input.last_point = Some(glam::DVec3::new(10.0, 0.0, 0.0));
    app.tabs[i].last_cursor_world = glam::DVec3::new(10.0, 50.0, 0.0);
    if ray {
        app.otrack.otrack_active = Some((glam::DVec3::new(100.0, 0.0, 0.0), glam::DVec3::X));
    }
    app.sync_dyn_fields();
    assert_eq!(dynamic, !app.tabs[i].dyn_fields.is_empty(), "the boxes");
    for key in typed.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(key.into())));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    let got = got.lock().unwrap().clone();
    got
}

fn text(typed: &str) -> Vec<Got> {
    vec![Got::Text(typed.into())]
}

#[test]
fn a_keyword_reaches_the_plugin_and_a_coordinate_is_the_point() {
    for dynamic in [false, true] {
        for kind in [POINT, NUMBER] {
            let at = format!("{kind:?}, boxes {dynamic}");
            // The command line types capitals at every step but free text.
            assert_eq!(keyed(kind, dynamic, false, "Exit"), text("EXIT"), "{at}");
            assert_eq!(keyed(kind, dynamic, false, ""), [Got::Enter], "{at}");
            assert_eq!(
                keyed(kind, dynamic, false, "@3,4"),
                [Got::Point([13.0, 4.0, 0.0])],
                "{at}"
            );
            assert_eq!(
                keyed(kind, dynamic, false, "#3,4"),
                [Got::Point([3.0, 4.0, 0.0])],
                "{at}"
            );
        }
        // A plain point step is offered no text, as before.
        assert_eq!(
            keyed(InteractiveInputKind::Point, dynamic, false, "Exit"),
            [],
            "boxes {dynamic}"
        );
    }
}

#[test]
fn a_number_is_a_distance_or_the_answer_as_the_step_says() {
    for dynamic in [false, true] {
        assert_eq!(
            keyed(POINT, dynamic, false, "25"),
            [Got::Point([10.0, 25.0, 0.0])],
            "along the cursor direction, boxes {dynamic}"
        );
        assert_eq!(
            keyed(NUMBER, dynamic, false, "25"),
            text("25"),
            "boxes {dynamic}"
        );
        // A tracking ray in view does not turn the answer into a point.
        assert_eq!(
            keyed(POINT, dynamic, true, "25"),
            [Got::Point([125.0, 0.0, 0.0])],
            "along the ray, boxes {dynamic}"
        );
        assert_eq!(
            keyed(NUMBER, dynamic, true, "25"),
            text("25"),
            "a ray in view, boxes {dynamic}"
        );
    }
}

/// A driver of the control interface is told that the step takes a keyword.
#[test]
fn the_control_interface_offers_text_at_such_a_step() {
    for (kind, takes_text) in [
        (POINT, true),
        (NUMBER, true),
        (InteractiveInputKind::Point, false),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        crate::app::plugin_host::HostSession::new(&mut app, i).start_interactive(Box::new(Step {
            kind,
            got: Arc::default(),
        }));
        let command = app.tabs[i].active_cmd.as_deref().unwrap();
        let state = crate::app::control::active_command_metadata(command);
        let accepts = state["accepts"].as_array().unwrap();
        assert!(accepts.contains(&"point".into()), "{kind:?}: {accepts:?}");
        assert_eq!(
            accepts.contains(&"token".into()),
            takes_text,
            "{kind:?}: {accepts:?}"
        );
    }
}
