//! Plugin record writes keep the answer "no associated centre objects in this
//! drawing". A centre line or centre mark that comes in afterwards still has to
//! follow its source.

use super::*;
use crate::app::Message;
use crate::ui::command_line::CommandLineMsg;
use document::entities::{
    CenterLineAssociation, CenterLineSource, CenterLineSourceKind, CenterMarkAssociation,
    CenterMarkSource, CenterMarkSourceKind, Circle, Line,
};
use document::types::Vector3;

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn horizontal(y: f64) -> Line {
    Line::from_points(at(0.0, y), at(100.0, y))
}

fn center_line(first: Handle, second: Handle) -> EntityType {
    let source = |handle, y| CenterLineSource {
        handle,
        kind: CenterLineSourceKind::Line,
        segment_index: -1,
        pick_point: at(50.0, y),
    };
    let mut line = horizontal(5.0);
    CenterLineAssociation {
        first: source(first, 0.0),
        second: source(second, 10.0),
        plane_origin: at(0.0, 0.0),
        plane_x: at(1.0, 0.0),
        plane_y: at(0.0, 1.0),
        start_extension: 0.0,
        end_extension: 0.0,
        start_length_adjustment: 0.0,
        end_length_adjustment: 0.0,
        associated: true,
    }
    .write(&mut line.common.extended_data);
    EntityType::Line(line)
}

fn center_mark(source: Handle) -> EntityType {
    let mut line = Line::from_points(at(49.5, 0.0), at(50.5, 0.0));
    CenterMarkAssociation {
        source: CenterMarkSource {
            handle: source,
            kind: CenterMarkSourceKind::Circle,
            segment_index: -1,
            pick_point: at(50.0, 0.0),
        },
        plane_origin: at(50.0, 0.0),
        plane_x: at(1.0, 0.0),
        plane_y: at(0.0, 1.0),
        center: at(50.0, 0.0),
        radius: 5.0,
        cross_size: 1.0,
        cross_gap: 0.5,
        cross_size_relative: false,
        cross_gap_relative: false,
        extension_length: 0.0,
        length_adjustments: [0.0; 4],
        overshoots: [0.0; 4],
        show_extensions: false,
        associated: true,
    }
    .write(&mut line.common.extended_data);
    EntityType::Line(line)
}

struct Drawing {
    app: OpenCADStudio,
    tab: usize,
    source: Handle,
    other: Handle,
    /// Where the centre object belongs when its source is at this height.
    place: fn(f64) -> f64,
}

impl Drawing {
    fn new(source: EntityType, place: fn(f64) -> f64) -> Self {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let scene = &mut app.tabs[tab].scene;
        let source = scene.add_entity(source);
        let other = scene.add_entity(EntityType::Line(horizontal(10.0)));
        Self {
            app,
            tab,
            source,
            other,
            place,
        }
    }

    fn write_records(&mut self) {
        let mut host = HostSession::new(&mut self.app, self.tab);
        for value in ["a", "b"] {
            let mut record = ExtendedDataRecord::new("SURVEY_CODES");
            record.add_value(XDataValue::String(value.into()));
            assert!(host.write_record(self.other, record));
        }
    }

    fn no_centers_known(&mut self) {
        self.app.tabs[self.tab].scene.bump_geometry();
        self.write_records();
        assert!(!self.app.tabs[self.tab]
            .scene
            .associative_centers_possible(&[]));
        self.write_records();
    }

    fn center(&self) -> (Handle, f64) {
        let mut centers = self.app.tabs[self.tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line)
                    if CenterLineAssociation::read(&line.common.extended_data).is_some()
                        || CenterMarkAssociation::read(&line.common.extended_data).is_some() =>
                {
                    Some((line.common.handle, line.start.y))
                }
                _ => None,
            });
        let center = centers.next().expect("a centre object");
        assert!(centers.next().is_none(), "one centre object");
        center
    }

    fn follows(&mut self, when: &str) {
        let (_, before) = self.center();
        let mut host = HostSession::new(&mut self.app, self.tab);
        let mut source = host.document().get_entity(self.source).unwrap().clone();
        source.translate(at(0.0, 4.0));
        let height = match &source {
            EntityType::Line(line) => line.start.y,
            EntityType::Circle(circle) => circle.center.y,
            _ => unreachable!(),
        };
        assert!(host.update_entity(source));
        let (_, after) = self.center();
        let place = (self.place)(height);
        assert!(
            (after - place).abs() < 1e-9 && (before - place).abs() > 1.0,
            "{when}: from {before} to {after}, belongs at {place}"
        );
    }

    fn command(&mut self, command: &str) {
        let _ = self.app.update(Message::CommandInput(command.to_string()));
        let _ = self
            .app
            .update(Message::CommandLine(CommandLineMsg::Submit));
    }

    fn select_center(&mut self) {
        let (center, _) = self.center();
        self.app.tabs[self.tab].scene.select_entity(center, true);
    }
}

fn a_center_object_follows(
    source: EntityType,
    place: fn(f64) -> f64,
    center: fn(Handle, Handle) -> EntityType,
) {
    let mut drawing = Drawing::new(source, place);
    drawing.no_centers_known();
    let object = center(drawing.source, drawing.other);
    HostSession::new(&mut drawing.app, drawing.tab).add_entity(object);
    drawing.follows("added");

    drawing.select_center();
    drawing.command("COPYCLIP");
    drawing.command("ERASE");
    drawing.no_centers_known();
    drawing.app.undo_steps(1);
    drawing.follows("erase undone");

    drawing.select_center();
    drawing.command("ERASE");
    drawing.no_centers_known();
    drawing.command("PASTEORIG");
    drawing.follows("pasted");

    drawing.app.undo_steps(1);
    drawing.no_centers_known();
    drawing.app.redo_steps(1);
    drawing.follows("paste redone");
}

#[test]
fn a_center_line_follows_after_plugin_record_writes() {
    a_center_object_follows(
        EntityType::Line(horizontal(0.0)),
        |y| (y + 10.0) / 2.0,
        center_line,
    );
}

#[test]
fn a_center_mark_follows_after_plugin_record_writes() {
    let circle = Circle::from_center_radius(at(50.0, 0.0), 5.0);
    a_center_object_follows(
        EntityType::Circle(circle),
        |y| y,
        |source, _| center_mark(source),
    );
}
