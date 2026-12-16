//! A plugin command that names its drafting base (API v71): ortho measures
//! its first point from there, though the command has just started and the
//! host holds no last point of its own.

use std::sync::{Arc, Mutex};

use iced::Point;
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::ViewportMsg;

/// One pipe segment per click: the command keeps drawing from the last
/// point it took, the way a plugin restarted after each written segment
/// names the end of the run so far.
struct Segments {
    base: Option<[f64; 3]>,
    picked: Arc<Mutex<Vec<[f64; 3]>>>,
}

impl InteractiveCommand for Segments {
    fn prompt(&self) -> String {
        "Next point:".into()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        self.picked.lock().unwrap().push(pt);
        self.base = self.base.map(|_| pt);
        CommandStep::NeedPoint
    }
    fn drafting_base(&self) -> Option<[f64; 3]> {
        self.base
    }
}

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.snapper.snap_enabled = false;
    app.snapper.snap3d_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    app.prefs.polar = false;
    app.prefs.dynamic_ucs = false;
    app.drafting_settings.ortho_mode = true;
    app
}

fn screen(app: &OpenCADStudio, point: glam::DVec3) -> Point {
    let p = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .project(
            point,
            iced::Rectangle::with_size(iced::Size::new(800.0, 600.0)),
        )
        .unwrap();
    Point::new(p.x, p.y)
}

fn click(app: &mut OpenCADStudio, aim: glam::DVec3) {
    let at = screen(app, aim);
    app.pointer_pulses.move_pass_due = None;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

/// The restarted command names the origin, where the previous segment
/// ended. With ortho on, a click at (40, 10) lands on the X axis through the
/// origin, and the next one, at (45, 30), straight above that. A command
/// that names no base keeps the host's behaviour: its first point is free.
#[test]
fn ortho_measures_a_restarted_plugin_command_from_its_drafting_base() {
    for (base, expected) in [
        (Some([0.0, 0.0, 0.0]), [[40.0, 0.0], [40.0, 30.0]]),
        (None, [[40.0, 10.0], [40.0, 30.0]]),
    ] {
        let mut app = app();
        let i = app.active_tab;
        // The segment before ended its command: no last point is left.
        app.point_input.last_point = None;
        let picked = Arc::new(Mutex::new(Vec::new()));
        crate::app::plugin_host::HostSession::new(&mut app, i).start_interactive(Box::new(
            Segments {
                base,
                picked: Arc::clone(&picked),
            },
        ));
        assert_eq!(
            app.point_input.last_point,
            base.map(glam::DVec3::from_array),
            "the named base is the last point at once"
        );
        click(&mut app, glam::DVec3::new(40.0, 10.0, 0.0));
        click(&mut app, glam::DVec3::new(45.0, 30.0, 0.0));
        let picked = picked.lock().unwrap().clone();
        assert_eq!(picked.len(), 2, "base {base:?}: {picked:?}");
        for (got, want) in picked.iter().zip(expected) {
            assert!(
                (got[0] - want[0]).abs() < 0.5 && (got[1] - want[1]).abs() < 0.5,
                "base {base:?}: {picked:?}"
            );
        }
        // Ortho puts the drafted coordinate exactly on the line.
        if base.is_some() {
            assert!(picked[0][1].abs() < 1e-9, "{picked:?}");
            assert!((picked[1][0] - picked[0][0]).abs() < 1e-9, "{picked:?}");
        }
    }
}
