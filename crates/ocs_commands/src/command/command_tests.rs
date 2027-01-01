//! The helpers the host drives every command with.

use super::*;
use document::entities::{Circle, LwPolyline, LwVertex, Point};
use document::types::Vector2;

use crate::modules::draw::draw::circle::CircleCommand;
use crate::scene::parametric_constraints::ParametricRef;

/// The fence dragged, the two corners of its window and whether it was a crossing one.
type Dragged = (Vec<[f64; 2]>, ([f64; 2], [f64; 2]), bool);

/// A command with none of the optional capabilities but the ones under test.
#[derive(Default)]
struct Plain {
    points: Vec<DVec3>,
    replaced: Vec<(Handle, Vec<Handle>)>,
    dragged: Option<Dragged>,
}

impl CadCommand for Plain {
    fn name(&self) -> &'static str {
        "PLAIN"
    }
    fn prompt(&self) -> String {
        "Specify a point:".into()
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.points.push(pt);
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let points = vec![[0.0; 3], pt.to_array()];
        Some(WireModel::solid_f64("band".into(), points, WireModel::CYAN, false))
    }
}

impl DocumentFeedback for Plain {
    fn on_entity_replaced(&mut self, old: Handle, new_handles: &[Handle]) {
        self.replaced.push((old, new_handles.to_vec()));
    }
}

impl DragSelection for Plain {
    fn on_drag_selection(
        &mut self,
        fence: &[[f64; 2]],
        window: Option<([f64; 2], [f64; 2])>,
        crossing: bool,
    ) -> Option<CmdResult> {
        self.dragged = Some((fence.to_vec(), window?, crossing));
        Some(CmdResult::NeedPoint)
    }
}

fn corner_polyline() -> EntityType {
    let mut polyline = LwPolyline::new();
    polyline.vertices = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)]
        .into_iter()
        .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
        .collect();
    EntityType::LwPolyline(polyline)
}

/// The box `[min x, min y, max x, max y]` of a wire.
fn extent(wire: &WireModel) -> [f32; 4] {
    wire.points.iter().filter(|p| !p[0].is_nan()).fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[x0, y0, x1, y1], p| [x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1])],
    )
}

#[test]
fn a_pick_rings_the_segment_under_it_and_a_reference_its_own() {
    let entity = corner_polyline();
    let handle = entity.common().handle;
    let upright = pick_halo(&entity, DVec3::new(9.8, 3.0, 0.0)).expect("a halo");
    assert!(upright.is_halo());
    assert_eq!(upright.color, WireModel::SELECTED);
    assert_eq!(extent(&upright), [10.0, 0.0, 10.0, 5.0]);

    let first = reference_halo(&entity, ParametricRef::segment(handle, 0)).expect("a halo");
    assert_eq!(extent(&first), [0.0, 0.0, 10.0, 0.0]);
    let whole = reference_halo(&entity, ParametricRef::whole(handle)).expect("a halo");
    assert_eq!(extent(&whole), [0.0, 0.0, 10.0, 5.0]);
    assert!(reference_halo(&entity, ParametricRef::segment(handle, 7)).is_none());

    // A point of a circle names no segment: the whole circle is ringed.
    let circle = EntityType::Circle(Circle::from_coords(3.0, 4.0, 0.0, 2.0));
    let ringed = reference_halo(&circle, ParametricRef::center(circle.common().handle));
    let ringed = extent(&ringed.expect("a halo"));
    assert!(ringed.iter().zip([1.0, 2.0, 5.0, 6.0]).all(|(a, b)| (a - b).abs() < 1.0e-2));
    // A point object has no curve to ring.
    assert!(entity_halo(&EntityType::Point(Point::default()), WireModel::CYAN).is_none());
}

#[test]
fn a_refused_point_is_answered_in_the_words_of_the_step() {
    let mut circle = CircleCommand::new();
    // The first step offers 3P, 2P and Ttr.
    assert_eq!(point_rejection_line(&circle), "Point or option keyword required.");
    let before = step_signature(&circle);
    let _ = circle.on_point(DVec3::ZERO);
    assert_ne!(step_signature(&circle), before);
    assert!(point_rejection_line(&circle).starts_with("Requires numeric radius"));
    assert_eq!(point_rejection_line(&Plain::default()), "Invalid point.");
    let Some(CmdResult::ReportError(reason)) = refuse_count(3, 1024) else {
        panic!("a refused count is an error");
    };
    let reason = crate::modules::prompt_units_test_support::plain(&reason);
    assert_eq!(reason, "Requires an integer between 3 and 1024.");
}

#[test]
fn a_command_without_tangent_input_takes_a_tangent_as_a_point() {
    let line = TangentObject::Line { p1: DVec3::ZERO, p2: DVec3::X };
    let mut command = Plain::default();
    let hit = DVec3::new(2.0, 0.0, 0.0);
    assert!(matches!(tangent_point(&mut command, line, hit), CmdResult::NeedPoint));
    assert_eq!(command.points, [hit]);
    let preview = preview_with_tangent(&mut command, hit, Some(line));
    assert_eq!(preview.len(), 1);
    assert_eq!(extent(&preview[0]), [0.0, 0.0, 2.0, 0.0]);
}

#[test]
fn a_drag_window_reaches_the_command_in_the_working_plane() {
    // The XZ plane through (5, 0, 0): local x is world X, local y world Z.
    let plane = WorkingPlane::new(DVec3::new(5.0, 0.0, 0.0), DVec3::X, DVec3::Z);
    let (a, b) = (DVec3::new(6.0, 0.0, 1.0), DVec3::new(9.0, 0.0, 3.0));
    let mut command = Plain::default();
    assert!(command.on_drag_selection_3d(&[a, b], Some((a, b)), true, plane).is_some());
    let (fence, window, crossing) = command.dragged.expect("the gesture");
    assert_eq!(fence, [[1.0, 1.0], [4.0, 3.0]]);
    assert_eq!(window, ([1.0, 1.0], [4.0, 3.0]));
    assert!(crossing);
}

#[test]
fn a_batch_of_replacements_is_reported_one_by_one() {
    let pairs = [(Handle::new(1), vec![Handle::new(5), Handle::new(6)]), (Handle::new(2), vec![])];
    let mut command = Plain::default();
    command.on_entities_replaced(&pairs);
    assert_eq!(command.replaced, pairs);
}

#[test]
fn a_typed_angle_box_shows_the_smaller_turn_in_degrees() {
    for (radians, degrees) in [(0.5, 90.0), (1.5, 90.0), (-0.25, 45.0), (1.0, 180.0), (2.25, 45.0)] {
        let shown = dyn_display_angle_deg(radians * std::f32::consts::PI);
        assert!((shown - degrees).abs() < 1.0e-3, "{radians} pi reads {shown}");
    }
}

/// Two registrations of one name would leave the second command out of
/// reach: `command_start` finds the first.
#[test]
fn every_command_started_by_name_is_reached_by_that_name() {
    let mut seen = std::collections::HashSet::new();
    for name in command_start_names() {
        assert!(seen.insert(name), "{name} is registered twice");
        let start = command_start(name).expect(name);
        let command = (start.start)();
        assert!(!command.prompt().trim().is_empty(), "{name} asks nothing");
    }
    assert!(seen.contains("SWEPTPATH"));
    assert!(command_start("NOSUCHCOMMAND").is_none());
}

#[test]
fn a_command_summary_is_found_as_the_name_is_typed() {
    let line = command_summary("LINE").expect("LINE has a wiki page");
    assert!(line.contains("straight line segments"), "{line}");
    assert_eq!(command_summary("'_line"), Some(line));
    assert!(command_summary("NOSUCHCOMMAND").is_none());
}
