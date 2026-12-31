//! Interactive commands of plugins: points, picks, previews and undo steps.

use super::*;

/// A plugin command: second point commits a Point and ends.
struct PlacePoint {
    got_first: bool,
}

impl ocs_plugin_api::host::InteractiveCommand for PlacePoint {
    fn prompt(&self) -> String {
        crate::t!("Pick a point").into_owned()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        use ocs_plugin_api::host::CommandStep;
        if self.got_first {
            let p =
                document::entities::Point::at(document::types::Vector3::new(pt[0], pt[1], pt[2]));
            CommandStep::CommitAndEnd(document::EntityType::Point(p))
        } else {
            self.got_first = true;
            CommandStep::NeedPoint
        }
    }
}

#[test]
fn plugin_interactive_command_drives_host_flow() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlacePoint { got_first: false }));
    }
    assert!(app.tabs[0].active_cmd.is_some());
    for pt in [
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(5.0, 5.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert!(
        app.tabs[0].active_cmd.is_none(),
        "command should have ended"
    );
}

/// A plugin command that commits a LINE carrying xdata of an application the drawing does not list.
struct PlaceTaggedLine;

impl ocs_plugin_api::host::InteractiveCommand for PlaceTaggedLine {
    fn prompt(&self) -> String {
        crate::t!("Pick a point").into_owned()
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        let mut line = document::entities::Line::from_coords(pt[0], pt[1], 0.0, pt[0] + 5.0, pt[1], 0.0);
        let mut record = ocs_plugin_api::host::ExtendedDataRecord::new("PICKED_APP");
        record.add_value(ocs_plugin_api::host::XDataValue::String("tag".into()));
        line.common.extended_data.add_record(record);
        ocs_plugin_api::host::CommandStep::CommitAndEnd(document::EntityType::Line(line))
    }
}

/// A plugin command's entity keeps its xdata, and the application name is listed in the drawing.
#[test]
fn plugin_committed_entity_keeps_xdata_and_lists_its_application() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlaceTaggedLine));
    }
    let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(glam::DVec3::new(1.0, 2.0, 0.0));
    let _ = app.apply_cmd_result(r);
    let doc = &app.tabs[0].scene.session.document;
    let line = doc.entities().next().expect("the LINE was committed");
    assert!(line.common().extended_data.get_record("PICKED_APP").is_some());
    assert!(doc.app_ids.contains("PICKED_APP"));
}

/// A plugin command that collects points; with `steps_back` it takes
/// Ctrl+Z itself and drops its last point.
struct CollectPoints {
    points: std::sync::Arc<std::sync::Mutex<Vec<[f64; 3]>>>,
    steps_back: bool,
}

impl ocs_plugin_api::host::InteractiveCommand for CollectPoints {
    fn prompt(&self) -> String {
        format!("Point {}", self.points.lock().unwrap().len() + 1)
    }
    fn on_point(&mut self, pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        self.points.lock().unwrap().push(pt);
        ocs_plugin_api::host::CommandStep::NeedPoint
    }
    fn on_undo_step(&mut self) -> Option<ocs_plugin_api::host::CommandStep> {
        if !self.steps_back {
            return None;
        }
        self.points
            .lock()
            .unwrap()
            .pop()
            .map(|_| ocs_plugin_api::host::CommandStep::NeedPoint)
    }
}

/// A drawing with one committed point (one undo step), then a running
/// `CollectPoints` command that has taken two points.
fn app_collecting_two_points(
    steps_back: bool,
) -> (
    OpenCADStudio,
    std::sync::Arc<std::sync::Mutex<Vec<[f64; 3]>>>,
) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PlacePoint { got_first: false }));
    }
    for pt in [
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(5.0, 5.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    let points = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(CollectPoints {
            points: points.clone(),
            steps_back,
        }));
    }
    for pt in [
        glam::DVec3::new(1.0, 0.0, 0.0),
        glam::DVec3::new(2.0, 0.0, 0.0),
    ] {
        let r = app.tabs[0].active_cmd.as_mut().unwrap().on_point(pt);
        let _ = app.apply_cmd_result(r);
    }
    assert_eq!(points.lock().unwrap().len(), 2);
    (app, points)
}

/// Ctrl+Z inside a plugin command that collects points drops its last
/// point, the way PLINE pops a vertex, and leaves the drawing alone.
#[test]
fn ctrl_z_steps_a_plugin_command_back_without_undoing_the_drawing() {
    let (mut app, points) = app_collecting_two_points(true);
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(*points.lock().unwrap(), vec![[1.0, 0.0, 0.0]]);
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        1,
        "the committed point survives"
    );
    let cmd = app.tabs[0].active_cmd.as_ref().expect("still running");
    assert_eq!(cmd.prompt(), "Point 2");
}

/// A plugin command that does not take the step back keeps the document
/// undo it gets today.
#[test]
fn ctrl_z_runs_the_document_undo_when_the_plugin_command_declines() {
    let (mut app, points) = app_collecting_two_points(false);
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(points.lock().unwrap().len(), 2);
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
}

/// A plugin command that previews a rubber-band line to the cursor.
struct PreviewLine {
    start: [f64; 3],
    color: Option<[f32; 4]>,
}

impl ocs_plugin_api::host::InteractiveCommand for PreviewLine {
    fn prompt(&self) -> String {
        "Pick endpoint".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        vec![ocs_plugin_api::host::PreviewWire::line(
            self.start, pt, self.color,
        )]
    }
}

/// A plugin command that previews an analytical circle.
struct PreviewCircle {
    center: [f64; 3],
    color: Option<[f32; 4]>,
}

impl ocs_plugin_api::host::InteractiveCommand for PreviewCircle {
    fn prompt(&self) -> String {
        "Pick radius".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        let dx = pt[0] - self.center[0];
        let dy = pt[1] - self.center[1];
        let r = (dx * dx + dy * dy).sqrt();
        vec![ocs_plugin_api::host::PreviewWire::circle(
            self.center,
            r,
            self.color,
        )]
    }
}

/// A plugin command that previews an analytical arc.
struct PreviewArc {
    center: [f64; 3],
    color: Option<[f32; 4]>,
}

impl ocs_plugin_api::host::InteractiveCommand for PreviewArc {
    fn prompt(&self) -> String {
        "Pick endpoint".to_string()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Done
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<ocs_plugin_api::host::PreviewWire> {
        let dx = pt[0] - self.center[0];
        let dy = pt[1] - self.center[1];
        let r = (dx * dx + dy * dy).sqrt();
        vec![ocs_plugin_api::host::PreviewWire::arc(
            self.center,
            r,
            0.0,
            std::f64::consts::PI,
            self.color,
        )]
    }
}

#[test]
fn plugin_cursor_move_preview_wires() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;

    // 1. Polyline default color (None -> CYAN)
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewLine {
            start: [0.0, 0.0, 0.0],
            color: None,
        }));
    }
    assert!(app.tabs[0].active_cmd.is_some());
    let cmd = app.tabs[0].active_cmd.as_mut().unwrap();
    let wires = cmd.on_preview_wires(glam::DVec3::new(10.0, 20.0, 0.0));
    assert_eq!(wires.len(), 1);
    assert_eq!(wires[0].name, "rubber_band");
    assert_eq!(
        wires[0].color,
        crate::scene::model::wire_model::WireModel::CYAN
    );

    // 2. Polyline custom color ([1.0, 0.0, 0.0, 1.0])
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewLine {
            start: [0.0, 0.0, 0.0],
            color: Some([1.0, 0.0, 0.0, 1.0]),
        }));
    }
    let cmd2 = app.tabs[0].active_cmd.as_mut().unwrap();
    let wires2 = cmd2.on_preview_wires(glam::DVec3::new(10.0, 20.0, 0.0));
    assert_eq!(wires2.len(), 1);
    assert_eq!(wires2[0].color, [1.0, 0.0, 0.0, 1.0]);

    // 3. Analytical Circle with custom color
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewCircle {
            center: [5.0, 5.0, 0.0],
            color: Some([0.0, 1.0, 0.0, 1.0]),
        }));
    }
    let cmd3 = app.tabs[0].active_cmd.as_mut().unwrap();
    let circle_wires = cmd3.on_preview_wires(glam::DVec3::new(15.0, 5.0, 0.0));
    assert_eq!(circle_wires.len(), 1);
    assert_eq!(circle_wires[0].points.len(), 2);
    assert_eq!(circle_wires[0].color, [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(circle_wires[0].tangent_geoms.len(), 1);
    assert!(matches!(
        circle_wires[0].tangent_geoms[0],
        crate::scene::model::wire_model::TangentGeom::PlanarCircle { radius, .. } if (radius - 10.0).abs() < 1e-6
    ));
    let instances =
        crate::scene::pipeline::circle_gpu::extract_circle_instances(&circle_wires[0], 0.0);
    assert!(instances.is_some());
    assert_eq!(instances.unwrap().len(), 1);

    // 4. Analytical Arc
    {
        let mut host = HostSession::new(&mut app, 0);
        host.start_interactive(Box::new(PreviewArc {
            center: [0.0, 0.0, 0.0],
            color: None,
        }));
    }
    let cmd4 = app.tabs[0].active_cmd.as_mut().unwrap();
    let arc_wires = cmd4.on_preview_wires(glam::DVec3::new(10.0, 0.0, 0.0));
    assert_eq!(arc_wires.len(), 1);
    assert_eq!(arc_wires[0].points.len(), 2);
    assert_eq!(arc_wires[0].tangent_geoms.len(), 1);
    assert!(matches!(
        arc_wires[0].tangent_geoms[0],
        crate::scene::model::wire_model::TangentGeom::Arc { radius, .. } if (radius - 10.0).abs() < 1e-6
    ));
    let arc_instances =
        crate::scene::pipeline::circle_gpu::extract_circle_instances(&arc_wires[0], 0.0);
    assert!(arc_instances.is_some());
    assert_eq!(arc_instances.unwrap().len(), 1);
}

/// A plugin command that picks an existing object, then marks it.
struct PickThenMark;

impl ocs_plugin_api::host::InteractiveCommand for PickThenMark {
    fn prompt(&self) -> String {
        crate::t!("Pick an object").into_owned()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> ocs_plugin_api::host::CommandStep {
        ocs_plugin_api::host::CommandStep::Cancel
    }
    fn needs_object_pick(&self) -> bool {
        true
    }
    fn on_object_pick(
        &mut self,
        _handle: document::Handle,
        pt: [f64; 3],
    ) -> ocs_plugin_api::host::CommandStep {
        let p = document::entities::Point::at(document::types::Vector3::new(pt[0], pt[1], pt[2]));
        ocs_plugin_api::host::CommandStep::CommitAndEnd(document::EntityType::Point(p))
    }
}

#[test]
fn plugin_object_pick_routes_to_command() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let target = {
        let mut host = HostSession::new(&mut app, 0);
        let h = host.add_entity(document::EntityType::Point(document::entities::Point::at(
            document::types::Vector3::new(3.0, 4.0, 0.0),
        )));
        host.start_interactive(Box::new(PickThenMark));
        h
    };
    // The command requested an entity pick, not a free point.
    assert!(app.tabs[0].active_cmd.as_ref().unwrap().needs_entity_pick());
    let r = app.tabs[0]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_entity_pick(target, glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(r);
    // Original point + the mark the command committed.
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}
