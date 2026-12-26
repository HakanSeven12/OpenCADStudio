//! Per-drawing, transient inquiry UI; never serialized into document entities.
use super::OpenCADStudio;
use iced::Point;
#[cfg(test)]
use crate::ui::ribbon::RibbonMsg;

#[derive(Clone, Debug)]
pub(super) struct MeasurementReadout {
    pub text: String,
    pub anchor: Point,
}

#[derive(Default)]
pub(super) struct MeasurementDisplay {
    pub result: Option<MeasurementReadout>,
    pub live_visible: bool,
}

impl MeasurementDisplay {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Called on press before ordinary input processing. It cannot capture
    /// the event, so this same press can also pick/select/pan/finish a command.
    pub fn dismiss_result(&mut self) {
        self.result = None;
    }
}

/// How far, in pixels, the cursor may move from a click that measured an area
/// before the area goes.
const AREA_STAYS: f32 = 6.0;

impl OpenCADStudio {
    /// The cursor is at `p`: the areas picked with a click it has left go, and
    /// their box with them. Shift keeps them, to pick more.
    pub(super) fn drop_left_areas(&mut self, index: usize, p: Point) {
        if self.keys.shift_down {
            return;
        }
        let tab = &mut self.tabs[index];
        let Some(result) = &tab.measurement.result else {
            return;
        };
        let dropped = result.anchor.distance(p) > AREA_STAYS
            && tab
                .active_cmd
                .as_ref()
                .and_then(|command| command.live_readout())
                .is_some_and(|readout| readout.drop_shown_areas());
        if dropped {
            tab.measurement.dismiss_result();
            self.refresh_area_preview(index);
        }
    }

    pub(super) fn remember_measurement(&mut self, text: &str) {
        let tab = &mut self.tabs[self.active_tab];
        if tab
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.live_readout().is_some_and(|c| c.has_measurement_readout()))
        {
            tab.measurement.result = Some(MeasurementReadout {
                text: text.to_owned(),
                anchor: tab.last_cursor_screen,
            });
        }
    }

    pub(super) fn measurement_readout(&self, index: usize) -> Option<MeasurementReadout> {
        let tab = &self.tabs[index];
        if let Some(result) = &tab.measurement.result {
            return Some(result.clone());
        }
        if !tab.measurement.live_visible {
            return None;
        }
        let text = tab
            .active_cmd
            .as_ref()?
            .live_readout().and_then(|c| c.measurement_readout(tab.last_cursor_world))?;
        Some(MeasurementReadout {
            text,
            anchor: tab.last_cursor_screen,
        })
    }
}

#[cfg(test)]
mod measurement_tests {
    use super::*;
    use crate::app::Message;
    use crate::command::{all_registered_command_names, StepInput};
    use crate::modules::{CadModule, ModuleEvent, RibbonItem};
    use crate::ui::messages::{TabMsg, ViewportMsg};
    use glam::DVec3;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        app.snapper.snap_enabled = false;
        app.snapper.grid_snap_on = false;
        app.snapper.otrack_enabled = false;
        app.drafting_settings.ortho_mode = false;
        app.prefs.polar = false;
        app.prefs.dyn_input = false;
        app
    }
    fn finish_distance(app: &mut OpenCADStudio) {
        let _ = app.dispatch_command("DIST");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(3.0, 4.0, 0.0)));
    }

    #[test]
    fn measurement_menu_registry_and_dispatch() {
        let names = all_registered_command_names();
        let module = crate::modules::draw::DrawModule;
        let menu = module
            .ribbon_groups()
            .iter()
            .flat_map(|g| &g.tools)
            .find(|item| {
                matches!(
                    item,
                    RibbonItem::LargeDropdown {
                        id: "MEASURE_MENU",
                        ..
                    }
                )
            })
            .unwrap();
        let RibbonItem::LargeDropdown { items, default, .. } = menu else {
            unreachable!()
        };
        assert_eq!(*default, "DIST");
        assert_eq!(
            items.iter().map(|item| item.0).collect::<Vec<_>>(),
            [
                "MEASUREGEOM;Q",
                "DIST",
                "MEASURERADIUS",
                "MEASUREANGLE",
                "AREA",
                "MEASUREGEOM;V"
            ]
        );
        let mut app = app();
        for name in [
            "DIST",
            "MEASURERADIUS",
            "MEASUREANGLE",
            "AREA",
            "MEASUREGEOM",
        ] {
            assert!(names.contains(&name));
            let _ = app.dispatch_command(name);
            assert_eq!(
                app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
                name
            );
            let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: name.into(),
                event: ModuleEvent::Command(name.into()),
            }));
            assert_eq!(
                app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
                name
            );
        }
    }

    #[test]
    fn measurement_result_persists_without_document_changes() {
        let mut app = app();
        let i = app.active_tab;
        let count = app.tabs[i].scene.session.document.entity_count();
        let dirty = app.tabs[i].dirty;
        let revision = app.tabs[i].edit_revision;
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(350.0, 250.0))));
        finish_distance(&mut app);
        assert!(app.tabs[i].active_cmd.is_none());
        let result = app.measurement_readout(i).unwrap();
        assert!(app.command_line.history_plain_text().contains(&result.text));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(450.0, 300.0))));
        let retained = app.measurement_readout(i).unwrap();
        assert_eq!(result.text, retained.text);
        assert_eq!(result.anchor, retained.anchor);
        assert_eq!(app.tabs[i].scene.session.document.entity_count(), count);
        assert_eq!(app.tabs[i].dirty, dirty);
        assert_eq!(app.tabs[i].edit_revision, revision);
    }

    #[test]
    fn measurement_dismiss_click_also_starts_selection() {
        let mut app = app();
        let i = app.active_tab;
        finish_distance(&mut app);
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(350.0, 250.0))));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        assert!(app.measurement_readout(i).is_none());
        assert!(app.tabs[i].scene.selection.borrow().input.left_down);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        assert!(app.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .box_anchor
            .is_some());
    }

    #[test]
    fn measurement_final_pick_survives_its_own_release() {
        let mut app = app();
        let i = app.active_tab;
        let _ = app.dispatch_command("DIST");
        for point in [Point::new(350.0, 250.0), Point::new(430.0, 280.0)] {
            let _ = app.update(Message::Viewport(ViewportMsg::Move(point)));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        }
        assert!(app.tabs[i].active_cmd.is_none());
        assert!(app.measurement_readout(i).is_some());
    }

    #[test]
    fn measurement_live_without_dyn_and_escape() {
        let mut app = app();
        let i = app.active_tab;
        let _ = app.dispatch_command("DIST");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(410.0, 310.0))));
        let first = app.measurement_readout(i).unwrap().text;
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(510.0, 310.0))));
        assert_ne!(first, app.measurement_readout(i).unwrap().text);
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert!(app.measurement_readout(i).is_none());
    }

    #[test]
    fn measurement_escape_new_command_and_mouse_buttons_clear_result() {
        let mut app = app();
        let i = app.active_tab;
        for event in [
            Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape),
            Message::Viewport(ViewportMsg::RightPress),
            Message::Viewport(ViewportMsg::MiddlePress),
        ] {
            finish_distance(&mut app);
            assert!(app.measurement_readout(i).is_some());
            let _ = app.update(event);
            assert!(app.measurement_readout(i).is_none());
        }
        finish_distance(&mut app);
        let _ = app.dispatch_command("MEASURERADIUS");
        assert!(app.measurement_readout(i).is_none());
    }

    #[test]
    fn measurement_area_add_dismiss_click_is_also_next_corner() {
        let mut app = app();
        let i = app.active_tab;
        let _ = app.dispatch_command("AREA");
        let _ = app.feed_command(StepInput::Text("ADD".into()));
        for p in [DVec3::ZERO, DVec3::X * 4.0, DVec3::Y * 3.0] {
            let _ = app.feed_command(StepInput::Point(p));
        }
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(app.tabs[i].active_cmd.as_ref().unwrap().name(), "AREA");
        assert!(app.measurement_readout(i).is_some());
        for p in [Point::new(350.0, 250.0), Point::new(410.0, 250.0)] {
            let _ = app.update(Message::Viewport(ViewportMsg::Move(p)));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        }
        assert!(app.tabs[i].measurement.result.is_none());
        assert!(
            app.measurement_readout(i).is_some(),
            "both corners must reach AREA"
        );
    }

    #[test]
    fn measurement_radius_and_lines_real_entity_injection() {
        use document::{
            entities::{Circle, Line},
            types::Vector3,
            EntityType,
        };
        let mut app = app();
        let i = app.active_tab;
        let circle = app.tabs[i]
            .scene
            .add_entity(EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 2.0)));
        let first = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_X,
            )));
        let second = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::UNIT_Y,
            )));
        let _ = app.dispatch_command("MEASURERADIUS");
        let _ = app.feed_command(StepInput::EntityPick(circle, DVec3::X * 2.0));
        assert!(app.tabs[i].active_cmd.is_none());
        assert!(app.measurement_readout(i).unwrap().text.contains("Radius"));
        let _ = app.dispatch_command("MEASUREANGLE");
        let _ = app.feed_command(StepInput::EntityPick(first, DVec3::X));
        let _ = app.feed_command(StepInput::EntityPick(second, DVec3::Y));
        assert!(app.tabs[i].active_cmd.is_none());
        assert!(app.measurement_readout(i).unwrap().text.contains("90"));
    }

    /// Moves the cursor. The app skips a move that comes right after a slow
    /// one, which a busy computer makes of any move.
    fn move_to(app: &mut OpenCADStudio, at: Point) {
        app.pointer_pulses.move_pass_due = None;
        let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
    }

    /// Quick with the cursor in a 200 x 150 px rectangle whose top left corner
    /// is at `corner` on the screen.
    fn quick_in_rectangle(app: &mut OpenCADStudio, corner: Point) {
        use document::entities::{LwPolyline, LwVertex};
        use document::types::Vector2;
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let mut rectangle = LwPolyline::new();
        rectangle.is_closed = true;
        {
            let scene = &app.tabs[i].scene;
            let bounds = scene.active_model_tile_bounds(800.0, 600.0);
            let camera = scene.view_state.camera.borrow();
            for (x, y) in [(0.0, 0.0), (200.0, 0.0), (200.0, 150.0), (0.0, 150.0)] {
                let at = Point::new(corner.x + x - bounds.x, corner.y + y - bounds.y);
                let world = camera.pick_on_target_plane(at, bounds);
                rectangle
                    .vertices
                    .push(LwVertex::new(Vector2::new(world.x, world.y)));
            }
        }
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::LwPolyline(rectangle));
        let _ = app.dispatch_command("MEASUREGEOM");
        let _ = app.feed_command(StepInput::Text("Q".into()));
        move_to(app, Point::new(corner.x + 70.0, corner.y + 100.0));
    }

    fn label_count(app: &OpenCADStudio) -> usize {
        app.measurement_screen_labels(app.active_tab, 0.0).0.len()
    }

    #[test]
    fn quick_shows_labels_on_their_lines_and_no_box() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        let i = app.active_tab;
        assert!(app.measurement_readout(i).is_none());
        let (labels, area) = app.measurement_screen_labels(i, 90.0);
        assert_eq!(
            area,
            iced::Rectangle::new(Point::ORIGIN, iced::Size::new(800.0, 510.0))
        );
        assert_eq!(labels.len(), 4, "{labels:?}");
        let near = |p: Point, x: f32, y: f32| p.distance(Point::new(x, y)) < 1.0;
        // From the cursor to the right side, and to the top.
        let [from, to] = labels[0].line;
        assert!(
            near(from, 370.0, 300.0) && near(to, 500.0, 300.0),
            "{labels:?}"
        );
        let [from, to] = labels[1].line;
        assert!(
            near(from, 370.0, 300.0) && near(to, 370.0, 200.0),
            "{labels:?}"
        );
    }

    #[test]
    fn quick_marks_the_corners_of_a_rectangle_on_the_screen() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        let i = app.active_tab;
        let angles = app.measurement_screen_angles(i, 0.0);
        // Its corners, and where the two measuring lines meet its sides.
        assert_eq!(angles.len(), 8, "{angles:?}");
        for (x, y) in [
            (300.0, 200.0),
            (500.0, 200.0),
            (500.0, 350.0),
            (300.0, 350.0),
        ] {
            assert!(
                angles
                    .iter()
                    .any(|angle| angle.corner.distance(Point::new(x, y)) < 1.0),
                "{x},{y}: {angles:?}"
            );
        }
        // Only the top side is above a tall command line.
        assert_eq!(app.measurement_screen_angles(i, 310.0).len(), 3);
        let _ = app.update(Message::Viewport(ViewportMsg::Exit));
        assert_eq!(app.measurement_screen_angles(i, 0.0), []);
    }

    #[test]
    fn quick_area_click_shows_its_box_and_a_move_brings_the_labels_back() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        let i = app.active_tab;
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let area = app.measurement_readout(i).expect("the area box");
        assert!(area.text.contains("Area"), "{}", area.text);
        assert_eq!(label_count(&app), 0);
        move_to(&mut app, Point::new(420.0, 260.0));
        assert_eq!(label_count(&app), 4);
    }

    /// Clicks at `at`, with or without Shift held.
    fn click(app: &mut OpenCADStudio, at: Point, shift: bool) {
        app.keys.shift_down = shift;
        move_to(app, at);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    }

    /// How many areas are green, and the text of the box.
    fn shown_areas(app: &OpenCADStudio) -> (usize, Option<String>) {
        let i = app.active_tab;
        let fills = &app.tabs[i].scene.previews.preview_hatches;
        assert!(fills.iter().all(|fill| fill.color[1] > 0.7), "green");
        (
            fills.len(),
            app.measurement_readout(i).map(|box_| box_.text),
        )
    }

    #[test]
    fn a_clicked_area_is_green_until_the_cursor_moves_away() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        click(&mut app, Point::new(400.0, 300.0), false);
        let (green, text) = shown_areas(&app);
        assert!(green == 1 && text.is_some());
        move_to(&mut app, Point::new(403.0, 302.0));
        assert_eq!(shown_areas(&app), (1, text), "a hand is not that still");
        assert_eq!(label_count(&app), 0);
        move_to(&mut app, Point::new(410.0, 300.0));
        assert_eq!(shown_areas(&app), (0, None));
        assert_eq!(label_count(&app), 4);
    }

    #[test]
    fn shift_keeps_the_areas_and_adds_the_one_under_the_cursor() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(100.0, 100.0));
        quick_in_rectangle(&mut app, Point::new(500.0, 400.0));
        // Shift must not hold the cursor on an axis from a point picked before.
        let _ = app.feed_command(StepInput::Text("D".into()));
        click(&mut app, Point::new(20.0, 20.0), false);
        click(&mut app, Point::new(30.0, 20.0), false);
        assert!(app.point_input.last_point.is_some());
        let _ = app.feed_command(StepInput::Text("Q".into()));
        click(&mut app, Point::new(150.0, 150.0), false);
        let (_, one) = shown_areas(&app);
        click(&mut app, Point::new(640.0, 500.0), true);
        let (green, two) = shown_areas(&app);
        assert!(green == 2 && two.is_some() && one != two, "{two:?}");
        move_to(&mut app, Point::new(400.0, 300.0));
        assert_eq!(shown_areas(&app), (2, two));
        click(&mut app, Point::new(640.0, 500.0), true);
        assert_eq!(shown_areas(&app), (1, one));
        click(&mut app, Point::new(150.0, 150.0), true);
        assert_eq!(shown_areas(&app), (0, None), "the last one");
        click(&mut app, Point::new(150.0, 150.0), true);
        app.keys.shift_down = false;
        move_to(&mut app, Point::new(400.0, 300.0));
        assert_eq!(shown_areas(&app), (0, None), "Shift released");
        click(&mut app, Point::new(150.0, 150.0), false);
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Escape,
        ));
        assert_eq!(shown_areas(&app), (0, None), "the command ended");
    }

    #[test]
    fn labels_go_when_the_cursor_leaves_and_when_the_command_ends() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        assert_eq!(label_count(&app), 4);
        let _ = app.update(Message::Viewport(ViewportMsg::Exit));
        assert_eq!(label_count(&app), 0);
        move_to(&mut app, Point::new(420.0, 260.0));
        assert_eq!(label_count(&app), 4);
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Escape,
        ));
        assert_eq!(label_count(&app), 0);
    }

    #[test]
    fn labels_do_not_stay_when_their_lines_are_cleared() {
        let mut app = app();
        quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
        assert_eq!(label_count(&app), 4);
        let i = app.active_tab;
        app.tabs[i].scene.clear_preview_wire();
        assert_eq!(label_count(&app), 0);
    }

    #[test]
    fn labels_stay_in_the_active_view() {
        for right in [false, true] {
            let mut app = app();
            let i = app.active_tab;
            app.tabs[i].scene.split_active_pane(false);
            app.tabs[i].scene.sync_tiles_from_panes(800.0, 600.0);
            app.focus_model_pane(usize::from(right));
            let x = if right { 450.0 } else { 50.0 };
            quick_in_rectangle(&mut app, Point::new(x, 200.0));
            let (labels, area) = app.measurement_screen_labels(i, 0.0);
            // Less the divider between the two views.
            let left = if right { 400.0 } else { 0.0 };
            assert!(
                (area.x - left).abs() < 2.0 && (area.width - 400.0).abs() < 2.0,
                "{area:?}"
            );
            assert_eq!(labels.len(), 4, "{labels:?}");
            let [from, _] = labels[0].line;
            assert!(
                from.distance(Point::new(x + 70.0, 300.0)) < 1.0,
                "{labels:?}"
            );
        }
    }

    #[test]
    fn labels_use_the_units_of_the_active_drawing() {
        let mut app = app();
        let first = app.active_tab;
        let _ = app.run_command_line("LUNITS 2");
        let _ = app.update(Message::Tab(TabMsg::New));
        let second = app.active_tab;
        assert_ne!(first, second);
        let _ = app.run_command_line("LUNITS 4");
        for (tab, with_marks) in [(first, 0), (second, 4), (first, 0)] {
            let _ = app.update(Message::Tab(TabMsg::Switch(tab)));
            quick_in_rectangle(&mut app, Point::new(300.0, 200.0));
            let (labels, _) = app.measurement_screen_labels(tab, 0.0);
            assert_eq!(labels.len(), 4);
            let marks = labels.iter().filter(|label| label.text.ends_with('"'));
            assert_eq!(marks.count(), with_marks, "{labels:?}");
            let _ = app.update(Message::CommandLine(
                crate::ui::command_line::CommandLineMsg::Escape,
            ));
        }
    }

    #[test]
    fn dist_keeps_its_box() {
        let mut app = app();
        let _ = app.dispatch_command("DIST");
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(
            410.0, 310.0,
        ))));
        assert!(app.measurement_readout(app.active_tab).is_some());
        assert_eq!(label_count(&app), 0);
    }
}
