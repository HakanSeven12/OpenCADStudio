//! EXTRUDE, PRESSPULL, REVOLVE, SWEEP and LOFT driven from the selection to
//! the edit they hand to the drawing.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use document::entities::{Circle, Line, Point, Ray, XLine};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;

use super::solid3d_cmds::{
    ExtrudeCommand, LoftCommand, PresspullCommand, RevolveCommand, SweepCommand, ThickenCommand,
};
use crate::command::result::{DocumentEdit, HostRequest};
use crate::command::{
    CadCommand, CmdResult, CursorConstraint, DynamicInput, ExtrudeExtent, ExtrudeMode, HoverEntity,
    LoftOptions, LoftSectionSelection, ModifierKeys, PickInjection, Presspull, SelectionEntities,
    SelectionEntity, SelectionGathering, SweepOptions, WorkingPlane,
};
use crate::scene::model::presspull_model::{PresspullTarget, PresspullTargetKind};
use crate::scene::model::wire_model::WireModel;

const COLOR: [f32; 4] = [0.2, 0.4, 0.6, 1.0];
const PROFILE: Handle = Handle::new(1);
const PATH: Handle = Handle::new(2);

fn at(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn circle(x: f64, y: f64, z: f64, radius: f64) -> EntityType {
    EntityType::Circle(Circle::from_coords(x, y, z, radius))
}

fn line(from: [f64; 3], to: [f64; 3]) -> EntityType {
    EntityType::Line(Line::from_coords(from[0], from[1], from[2], to[0], to[1], to[2]))
}

/// Select `entity` as object 1 and go on to the next step.
fn select<C: CadCommand + SelectionEntities + SelectionGathering>(command: &mut C, entity: EntityType) {
    command.inject_selection_entities(vec![SelectionEntity {
        handle: PROFILE,
        entity,
        surface_area: None,
    }]);
    assert!(matches!(command.on_selection_complete(vec![PROFILE]), CmdResult::NeedPoint));
    assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
}

/// Type answers that each lead to another prompt.
fn answer<C: CadCommand>(command: &mut C, texts: &[&str]) {
    for text in texts {
        assert!(matches!(command.on_text_input(text), Some(CmdResult::NeedPoint)), "{text}");
    }
}

/// The box `(min, max)` of preview wires.
fn extent(wires: &[WireModel]) -> (DVec3, DVec3) {
    let points = wires.iter().flat_map(|wire| wire.points.iter()).filter(|p| !p[0].is_nan());
    points.map(|p| glam::Vec3::from(*p).as_dvec3()).fold(
        (DVec3::INFINITY, DVec3::NEG_INFINITY),
        |(min, max), p| (min.min(p), max.max(p)),
    )
}

fn spans(wires: &[WireModel], min: DVec3, max: DVec3) {
    let (low, high) = extent(wires);
    assert!(low.abs_diff_eq(min, 0.05) && high.abs_diff_eq(max, 0.05), "{low} to {high}");
}

// ── EXTRUDE ────────────────────────────────────────────────────────────────

/// EXTRUDE at its height prompt with a circle. The creation mode is typed:
/// the last one used is shared by the whole process.
fn extrude(mode: &str) -> ExtrudeCommand {
    let mut command = ExtrudeCommand::new_named("EXTRUDE", COLOR);
    answer(&mut command, &["MODE", mode]);
    select(&mut command, circle(0.0, 0.0, 0.0, 1.0));
    command
}

fn extruded(result: CmdResult) -> (ExtrudeExtent, ExtrudeMode, f64) {
    let CmdResult::Edit(DocumentEdit::ExtrudeEntities { handles, extent, mode, taper_angle, color }) =
        result
    else {
        panic!("no extrusion");
    };
    assert_eq!((handles.as_slice(), color), ([PROFILE].as_slice(), COLOR));
    (extent, mode, taper_angle)
}

#[test]
fn extrude_takes_a_height_a_direction_or_a_path() {
    // A point gives its height over the profile, not its distance.
    let result = extrude("SOLID").on_point(at(30.0, 40.0, -7.0));
    assert_eq!(extruded(result), (ExtrudeExtent::Height(-7.0), ExtrudeMode::Solid, 0.0));

    let mut command = extrude("SURFACE");
    answer(&mut command, &["D"]);
    let _ = command.on_point(at(1.0, 1.0, 1.0));
    assert!(matches!(command.on_point(at(1.0, 1.0, 1.0)), CmdResult::NeedPoint));
    let result = command.on_point(at(4.0, 1.0, 5.0));
    let direction = ExtrudeExtent::Direction(at(3.0, 0.0, 4.0));
    assert_eq!(extruded(result), (direction, ExtrudeMode::Surface, 0.0));

    let mut command = extrude("SOLID");
    answer(&mut command, &["PATH"]);
    assert!(command.needs_entity_pick());
    // The profile is not its own path.
    assert!(matches!(command.on_entity_pick(PROFILE, DVec3::ZERO), CmdResult::NeedPoint));
    let result = command.on_entity_pick(PATH, DVec3::ZERO);
    assert_eq!(extruded(result), (ExtrudeExtent::Path(PATH), ExtrudeMode::Solid, 0.0));
}

#[test]
fn extrude_tapers_by_less_than_a_right_angle() {
    let mut command = extrude("SOLID");
    answer(&mut command, &["TAPER", "90"]);
    let asked = command.prompt();
    // 90 degrees was refused, so the angle is still asked.
    answer(&mut command, &["30"]);
    assert_ne!(command.prompt(), asked);
    let (extent, _, taper) = extruded(command.on_text_input("5").expect("a height"));
    assert_eq!(extent, ExtrudeExtent::Height(5.0));
    assert!((taper - PI / 6.0).abs() < 1e-12);

    // The taper typed at the path prompt goes back to the path prompt.
    let mut command = extrude("SOLID");
    answer(&mut command, &["P", "T", "E", "2*5"]);
    assert!(command.needs_entity_pick());
    let (_, _, taper) = extruded(command.on_entity_pick(PATH, DVec3::ZERO));
    assert!((taper - 10.0_f64.to_radians()).abs() < 1e-12);
}

#[test]
fn extrude_previews_the_body_up_to_the_cursor() {
    for mode in ["SOLID", "SURFACE"] {
        let mut command = extrude(mode);
        let wires = command.on_preview_wires(at(50.0, 0.0, 5.0));
        spans(&wires, at(-1.0, -1.0, 0.0), at(1.0, 1.0, 5.0));
        assert!(command.on_preview_wires(at(50.0, 0.0, 0.0)).is_empty());
        assert_eq!(command.cursor_axis(), Some((DVec3::ZERO, DVec3::Z)));
        assert_eq!(command.dyn_live_value(at(50.0, 0.0, 5.0)), Some(5.0));
    }
}

#[test]
fn thicken_repeats_the_thickness_it_was_given() {
    let surface = document::entities::Surface::new(document::entities::SurfaceKind::Plane);
    let mut command = ThickenCommand::new(Vec::new());
    command.inject_selection_entities(
        [(PROFILE, EntityType::Surface(Box::new(surface))), (PATH, circle(0.0, 0.0, 0.0, 1.0))]
            .into_iter()
            .map(|(handle, entity)| SelectionEntity { handle, entity, surface_area: None })
            .collect(),
    );
    let _ = command.on_enter();
    for result in [command.on_text_input("2.5").expect("a thickness"), command.on_enter()] {
        let CmdResult::Edit(DocumentEdit::ThickenEntities { handles, distance }) = result else {
            panic!("no thickening");
        };
        assert_eq!((handles.as_slice(), distance), ([PROFILE].as_slice(), 2.5));
    }
}

// ── PRESSPULL ──────────────────────────────────────────────────────────────

fn target(source: u64, x: f64) -> PresspullTarget {
    PresspullTarget {
        kind: PresspullTargetKind::Profile {
            entity: circle(x, 0.0, 0.0, 1.0),
            source: Some(Handle::new(source)),
            owner: None,
        },
        anchor: at(x, 0.0, 0.0),
        direction: at(0.0, 0.0, 2.0),
    }
}

fn pressed(result: CmdResult) -> (usize, f64) {
    match result {
        CmdResult::Edit(DocumentEdit::PresspullApply { targets, distance, .. }) => {
            (targets.len(), distance)
        }
        _ => panic!("nothing was pressed"),
    }
}

#[test]
fn presspull_asks_the_host_for_what_was_picked() {
    let mut command = PresspullCommand::new(COLOR);
    let point = at(1.0, 2.0, 0.0);
    let mut requests = vec![command.on_entity_pick(PATH, point), command.on_point(point)];
    command.set_ctrl(true);
    command.set_shift(true);
    requests.push(command.on_entity_pick(Handle::NULL, point));
    let asked: Vec<_> = requests
        .into_iter()
        .map(|request| match request {
            CmdResult::Request(HostRequest::PresspullPick { handle, point: p, offset, multiple }) => {
                assert_eq!(p, point);
                (handle, offset, multiple)
            }
            _ => panic!("no pick"),
        })
        .collect();
    assert_eq!(asked, [(Some(PATH), false, false), (None, false, false), (None, true, true)]);
    assert!(matches!(command.on_point(DVec3::NAN), CmdResult::NeedPoint));
}

#[test]
fn presspull_pulls_every_target_by_the_height_over_the_last_one() {
    let mut command = PresspullCommand::new(COLOR);
    command.set_preselection(vec![target(1, 0.0)]);
    answer(&mut command, &["MULTIPLE"]);
    command.on_presspull_target(target(1, 0.0));
    command.on_presspull_target(target(2, 10.0));
    let _ = command.on_enter();
    // The target picked twice counts once.
    let height = at(3.0, 4.0, 6.0);
    assert_eq!(pressed(command.on_point(height)), (2, 6.0));
    assert_eq!(pressed(command.on_text_input("-1.5").expect("a height")), (2, -1.5));
    assert_eq!(command.cursor_axis(), Some((at(10.0, 0.0, 0.0), DVec3::Z)));
    spans(&command.on_preview_wires(height), at(-1.0, -1.0, 0.0), at(11.0, 1.0, 6.0));

    // A failed pull keeps the targets; Undo drops the last one.
    command.on_presspull_applied(false);
    answer(&mut command, &["UNDO"]);
    assert_eq!(pressed(command.on_point(height)), (1, 6.0));
    // After a pull the next object is asked for.
    command.on_presspull_applied(true);
    assert!(command.needs_entity_pick() && command.on_undo_step().is_none());
    assert!(matches!(command.on_enter(), CmdResult::Cancel));
}

#[test]
fn presspull_rings_the_profile_under_the_cursor() {
    let mut scene = crate::scene::Scene::new();
    let handle = scene.add_entity(circle(5.0, 0.0, 0.0, 2.0));
    let mut command = PresspullCommand::new(COLOR);
    let wires = command.on_deferred_entity_hover(&scene, Some(handle), at(5.0, 0.0, 0.0));
    assert!(!wires.is_empty() && wires.iter().all(WireModel::is_halo));
    spans(&wires, at(3.0, -2.0, 0.0), at(7.0, 2.0, 0.0));
    assert!(command.on_deferred_entity_hover(&scene, None, at(90.0, 0.0, 0.0)).is_empty());
}

// ── REVOLVE ────────────────────────────────────────────────────────────────

fn revolve_at_angle() -> RevolveCommand {
    let mut command = revolve("SOLID");
    answer(&mut command, &["Y"]);
    command
}

struct Revolved {
    axis: (DVec3, DVec3),
    object: Option<Handle>,
    angle: f64,
    start: f64,
    mode: ExtrudeMode,
}

fn revolved(result: CmdResult) -> Revolved {
    let CmdResult::Edit(DocumentEdit::RevolveEntities {
        handles,
        axis_start,
        axis_end,
        axis_object,
        angle,
        start_angle,
        mode,
        ..
    }) = result
    else {
        panic!("no revolution");
    };
    assert_eq!(handles, [PROFILE]);
    Revolved { axis: (axis_start, axis_end), object: axis_object, angle, start: start_angle, mode }
}

/// REVOLVE at its axis prompt with a circle beside the Y axis.
fn revolve(mode: &str) -> RevolveCommand {
    let mut command = RevolveCommand::new(COLOR, 4);
    answer(&mut command, &["MODE", mode]);
    select(&mut command, circle(5.0, 0.0, 0.0, 1.0));
    command
}

#[test]
fn revolve_turns_about_two_points_by_the_typed_angles() {
    let mut command = revolve("SOLID");
    let _ = command.on_point(at(0.0, 1.0, 0.0));
    // An axis needs a length.
    assert!(matches!(command.on_point(at(0.0, 1.0, 0.0)), CmdResult::NeedPoint));
    let _ = command.on_point(at(0.0, 9.0, 0.0));
    answer(&mut command, &["START", "30"]);
    let turn = revolved(command.on_text_input("90").expect("an angle"));
    assert_eq!(turn.axis, (at(0.0, 1.0, 0.0), at(0.0, 9.0, 0.0)));
    assert!(turn.object.is_none() && turn.mode == ExtrudeMode::Solid);
    assert!((turn.angle - FRAC_PI_2).abs() < 1e-12 && (turn.start - PI / 6.0).abs() < 1e-12);

    // Reverse turns the other way, whatever way the angle is given.
    answer(&mut command, &["REVERSE"]);
    assert!((revolved(command.on_text_input("90").unwrap()).angle + FRAC_PI_2).abs() < 1e-12);
    answer(&mut command, &["REVERSE", "E"]);
    let turn = revolved(command.on_text_input("90/2").expect("an expression"));
    assert!((turn.angle - FRAC_PI_4).abs() < 1e-12);
    // More than a full turn is not an angle of revolution.
    assert!(revolve_at_angle().on_text_input("400").is_none());
}

#[test]
fn revolve_takes_an_axis_of_the_working_plane() {
    let mut command = revolve("SURFACE");
    let origin = at(1.0, 2.0, 3.0);
    command.set_working_plane(WorkingPlane::new(origin, DVec3::Y, DVec3::Z));
    // The local Y axis is the world's Z axis.
    answer(&mut command, &["Y"]);
    let turn = revolved(command.on_text_input("360").expect("an angle"));
    assert_eq!(turn.axis, (origin, origin + DVec3::Z));
    assert!((turn.angle - TAU).abs() < 1e-12 && turn.mode == ExtrudeMode::Surface);
}

#[test]
fn revolve_takes_a_line_a_ray_or_a_construction_line_as_axis() {
    let base = Vector3::new(0.0, 1.0, 0.0);
    let up = Vector3::new(0.0, 2.0, 0.0);
    let axes = [
        (line([0.0, 1.0, 0.0], [0.0, 5.0, 0.0]), Some(PATH)),
        (EntityType::Ray(Ray::new(base, up)), None),
        (EntityType::XLine(XLine::new(base, up)), None),
    ];
    for (axis, object) in axes {
        let mut command = revolve("SOLID");
        answer(&mut command, &["OBJECT"]);
        command.inject_picked_entity(circle(0.0, 0.0, 0.0, 1.0));
        assert!(matches!(command.on_entity_pick(PATH, DVec3::ZERO), CmdResult::ReportError(_)));
        command.inject_picked_entity(axis);
        assert!(matches!(command.on_entity_pick(PATH, DVec3::ZERO), CmdResult::NeedPoint));
        let turn = revolved(command.on_text_input("180").expect("an angle"));
        assert_eq!(turn.axis, (at(0.0, 1.0, 0.0), at(0.0, 2.0, 0.0)));
        assert_eq!(turn.object, object);
    }
}

#[test]
fn revolve_measures_the_angle_at_the_cursor_and_previews_it() {
    let mut command = revolve_at_angle();
    // Turned a quarter about +Y, the circle at +X lies at -Z.
    let quarter = at(0.0, 0.0, -8.0);
    assert!((command.dyn_live_value(quarter).expect("an angle") - 90.0).abs() < 1e-3);
    spans(&command.on_preview_wires(quarter), at(0.0, -1.0, -6.0), at(6.0, 1.0, 0.0));
    // The start angle set at the cursor turns the body with it.
    answer(&mut command, &["START"]);
    let _ = command.on_point(quarter);
    let turn = revolved(command.on_point(quarter));
    assert!((turn.start - FRAC_PI_2).abs() < 1e-9 && (turn.angle - FRAC_PI_2).abs() < 1e-9);
    spans(&command.on_preview_wires(quarter), at(-6.0, -1.0, -6.0), at(0.0, 1.0, 0.0));
}

// ── SWEEP ──────────────────────────────────────────────────────────────────

struct Swept {
    path: Handle,
    mode: ExtrudeMode,
    options: SweepOptions,
    expressions: [Option<String>; 2],
}

fn swept(result: CmdResult) -> Swept {
    let CmdResult::Edit(DocumentEdit::SweepEntities {
        handles, path_handle, mode, options, expressions, ..
    }) = result
    else {
        panic!("no sweep");
    };
    assert_eq!(handles, [PROFILE]);
    Swept { path: path_handle, mode, options, expressions }
}

/// SWEEP at its path prompt with a unit circle.
fn sweep(mode: &str) -> SweepCommand {
    let mut command = SweepCommand::new(COLOR, 4);
    answer(&mut command, &["MODE", mode]);
    select(&mut command, circle(0.0, 0.0, 0.0, 1.0));
    command
}

fn upright() -> EntityType {
    line([0.0, 0.0, 0.0], [0.0, 0.0, 10.0])
}

fn along(command: &mut SweepCommand, path: EntityType) -> CmdResult {
    command.inject_picked_entity(path);
    command.on_entity_pick(PATH, at(0.0, 0.0, 9.0))
}

#[test]
fn sweep_carries_its_options_to_the_path() {
    let mut command = sweep("SURFACE");
    let mut table = crate::scene::named_parameters::ParameterTable::new();
    table.set("w", "4").expect("a parameter");
    command.set_parameters(table);
    answer(&mut command, &["ALIGNMENT", "NO", "BASE"]);
    let _ = command.on_point(at(0.5, 0.0, 0.0));
    // The reference scale is the start length over the end length.
    answer(&mut command, &["SCALE", "REFERENCE", "3"]);
    let _ = command.on_point(at(0.0, 0.0, 0.0));
    let _ = command.on_point(at(0.0, 1.5, 0.0));
    answer(&mut command, &["TWIST", "EXPRESSION"]);
    assert!(matches!(command.on_text_input("w*nothing"), Some(CmdResult::ReportMeasurement(_))));
    answer(&mut command, &["w*10"]);

    let sweep = swept(along(&mut command, upright()));
    assert!(sweep.path == PATH && sweep.mode == ExtrudeMode::Surface);
    let options = sweep.options;
    assert!(!options.align && !options.bank);
    assert_eq!(options.base_point, Some(at(0.5, 0.0, 0.0)));
    assert_eq!(options.path_pick, Some(at(0.0, 0.0, 9.0)));
    assert!((options.scale - 2.0).abs() < 1e-12);
    assert!((options.twist_angle - 40.0_f64.to_radians()).abs() < 1e-12);
    assert_eq!(sweep.expressions, [None, Some("w*10".to_string())]);
}

#[test]
fn sweep_refuses_a_path_it_cannot_follow() {
    let mut command = sweep("SOLID");
    assert!(matches!(command.on_point(DVec3::ZERO), CmdResult::ReportError(_)));
    assert!(matches!(command.on_entity_pick(Handle::NULL, DVec3::ZERO), CmdResult::ReportError(_)));
    assert!(matches!(command.on_entity_pick(PROFILE, DVec3::ZERO), CmdResult::ReportError(_)));
    let point = EntityType::Point(Point::default());
    assert!(matches!(along(&mut command, point), CmdResult::ReportError(_)));
    // A closed path has no far end for another scale.
    answer(&mut command, &["SCALE", "2"]);
    let ring = circle(0.0, 0.0, 0.0, 20.0);
    assert!(matches!(along(&mut command, ring.clone()), CmdResult::ReportMeasurement(_)));
    answer(&mut command, &["SCALE", "0", "1"]);
    assert_eq!(swept(along(&mut command, ring)).options.scale, 1.0);
}

#[test]
fn sweep_banks_until_a_twist_angle_is_typed() {
    let mut command = sweep("SOLID");
    answer(&mut command, &["TWIST", "BANK"]);
    assert!(swept(along(&mut command, upright())).options.bank);
    // The next sweep starts with it.
    let mut command = sweep("SOLID");
    assert!(swept(along(&mut command, upright())).options.bank);
    answer(&mut command, &["TWIST", "45"]);
    let options = swept(along(&mut command, upright())).options;
    assert!(!options.bank && (options.twist_angle - FRAC_PI_4).abs() < 1e-12);
}

#[test]
fn sweep_previews_the_body_along_the_hovered_path() {
    let mut command = sweep("SOLID");
    assert!(command.wants_hover_entity(PATH) && !command.wants_hover_entity(PROFILE));
    command.inject_hover_entity(PATH, upright());
    spans(&command.on_hover_entity(PATH, DVec3::ZERO), at(-1.0, -1.0, 0.0), at(1.0, 1.0, 10.0));
    assert!(command.on_hover_entity(PROFILE, DVec3::ZERO).is_empty());
    // The hovered path is the one that a click takes.
    assert_eq!(swept(command.on_entity_pick(PATH, DVec3::ZERO)).path, PATH);
}

// ── LOFT ───────────────────────────────────────────────────────────────────

type Lofted = (Vec<LoftSectionSelection>, Option<Handle>, ExtrudeMode, LoftOptions);

fn lofted(result: CmdResult) -> Lofted {
    match result {
        CmdResult::Edit(DocumentEdit::LoftEntities { sections, path, mode, options, .. }) => {
            (sections, path, mode, options)
        }
        _ => panic!("no loft"),
    }
}

fn section(index: u64) -> LoftSectionSelection {
    LoftSectionSelection::Entity(Handle::new(index))
}

/// LOFT with circles 1, 2 and 3 of radius 2 at heights 0, 5 and 10.
fn loft(sections: usize) -> LoftCommand {
    let circles: Vec<_> = (0..3)
        .map(|index| (Handle::new(index + 1), circle(0.0, 0.0, 5.0 * index as f64, 2.0)))
        .collect();
    let mut command = LoftCommand::new(COLOR, 4, ExtrudeMode::Solid, Vec::new(), circles);
    for index in 0..sections {
        let _ = command.on_entity_pick(Handle::new(index as u64 + 1), DVec3::ZERO);
    }
    command
}

/// Type an answer that is refused with a line above the prompt.
fn refused(command: &mut LoftCommand, text: &str) {
    let lines = command.prompt().lines().count();
    answer(command, &[text]);
    assert_eq!(command.prompt().lines().count(), lines + 1, "{text}");
}

#[test]
fn loft_joins_the_sections_in_the_order_picked() {
    let mut command = loft(0);
    let _ = command.on_enter();
    assert!(command.prompt().lines().count() == 2, "two sections are needed");
    for index in [3, 1, 1] {
        let _ = command.on_entity_pick(Handle::new(index), DVec3::ZERO);
    }
    let _ = command.on_enter();
    let (sections, _, mode, options) = lofted(command.on_enter());
    assert_eq!(sections, [section(3), section(1)]);
    assert!(mode == ExtrudeMode::Solid && options == LoftOptions::default());
}

#[test]
fn loft_ends_at_a_point_with_its_continuity_and_bulge() {
    let mut command = loft(1);
    answer(&mut command, &["POINT"]);
    let _ = command.on_point(at(0.0, 0.0, 8.0));
    answer(&mut command, &["CONTINUITY", "G0", "BULGE"]);
    refused(&mut command, "-1");
    answer(&mut command, &["1.5", "MODE", "SURFACE"]);
    let (sections, _, mode, options) = lofted(command.on_enter());
    assert_eq!(sections, [section(1), LoftSectionSelection::Point(at(0.0, 0.0, 8.0))]);
    assert!(mode == ExtrudeMode::Surface);
    assert_eq!(options, LoftOptions { end_continuity: 0, end_bulge: 1.5, ..LoftOptions::default() });
    // Two circles have no point end to shape.
    let mut command = loft(2);
    let _ = command.on_enter();
    refused(&mut command, "CONTINUITY");
}

#[test]
fn loft_settings_reach_the_loft() {
    let mut command = loft(2);
    let _ = command.on_enter();
    answer(&mut command, &["SETTINGS"]);
    // Two sections do not make a closed loft, and Smooth takes no draft.
    refused(&mut command, "CLOSED");
    let _ = command.on_undo_step();
    let mut command = loft(3);
    let _ = command.on_enter();
    answer(&mut command, &["SETTINGS", "NORMALS", "USEDRAFTANGLES", "DRAFTANGLES", "80"]);
    refused(&mut command, "200");
    answer(&mut command, &["100", "MAGNITUDES", "1", "2", "ALIGN", "NO", "DONE"]);
    let (sections, _, _, options) = lofted(command.on_enter());
    assert_eq!(sections, [section(1), section(2), section(3)]);
    assert_eq!((options.normals, options.align_direction, options.closed), (6, false, false));
    assert!((options.start_draft_angle - 80.0_f64.to_radians()).abs() < 1e-12);
    assert!((options.end_draft_angle - 100.0_f64.to_radians()).abs() < 1e-12);
    assert_eq!((options.start_magnitude, options.end_magnitude), (1.0, 2.0));
}

#[test]
fn loft_follows_a_path_and_undo_takes_steps_back() {
    let mut command = loft(2);
    let _ = command.on_enter();
    answer(&mut command, &["PATH"]);
    command.inject_picked_entity(line([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]));
    let (_, path, ..) = lofted(command.on_entity_pick(Handle::new(9), DVec3::ZERO));
    assert_eq!(path, Some(Handle::new(9)));

    let mut command = loft(3);
    let _ = command.on_undo_step();
    let _ = command.on_enter();
    let (sections, ..) = lofted(command.on_enter());
    assert_eq!(sections, [section(1), section(2)]);
}

#[test]
fn loft_previews_the_section_under_the_cursor() {
    let mut command = loft(1);
    let wires = command.on_hover_entity(Handle::new(3), DVec3::ZERO);
    spans(&wires, at(-2.0, -2.0, 0.0), at(2.0, 2.0, 10.0));
    // One section alone has nothing to show.
    assert!(command.on_hover_entity(PROFILE, DVec3::ZERO).is_empty());
    // The apex of a cone follows the cursor.
    answer(&mut command, &["POINT"]);
    let wires = command.on_preview_wires(at(0.0, 0.0, 6.0));
    let (low, high) = extent(&wires);
    assert!(low.z.abs() < 0.05 && (high.z - 6.0).abs() < 0.05);
}
