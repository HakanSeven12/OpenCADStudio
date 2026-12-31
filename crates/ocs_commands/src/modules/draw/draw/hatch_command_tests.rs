//! HATCH, GRADIENT and BOUNDARY driven through their prompts to the hatch or
//! outline they add.

use std::f64::consts::PI;

use document::entities::{BoundaryEdge, CircularArcEdge, HatchStyleType, LwPolyline, LwVertex};
use document::types::{Color, Transparency, Vector2};
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::signed_area;
use rustc_hash::FxHashMap;

use super::hatch::*;
use crate::command::result::{DocumentEdit, HostRequest};
use crate::command::{
    CadCommand, CmdResult, HatchPanel, SelectionGathering, StepInput, TangentInput, TangentObject,
    WorkingPlane,
};
use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::BoundarySource;

type Sources = FxHashMap<Handle, BoundarySource>;

fn at(x: f64, y: f64) -> DVec3 {
    DVec3::new(x, y, 0.0)
}

/// The boundary sources of a drawing with these outlines, each a polyline,
/// and their handles.
fn outlines(outlines: &[(&[[f64; 2]], bool)]) -> (Sources, Vec<Handle>) {
    let mut scene = crate::scene::Scene::new();
    let handles = outlines
        .iter()
        .map(|&(points, closed)| {
            let mut outline = LwPolyline::new();
            outline.vertices =
                points.iter().map(|&[x, y]| LwVertex::new(Vector2::new(x, y))).collect();
            outline.is_closed = closed;
            scene.add_entity(EntityType::LwPolyline(outline))
        })
        .collect();
    (scene.boundary_sources_on_plane(WorkingPlane::default(), 1.0e-6), handles)
}

fn square(x: f64, y: f64, side: f64) -> [[f64; 2]; 4] {
    [[x, y], [x + side, y], [x + side, y + side], [x, y + side]]
}

/// A 10 x 10 room with a 2 x 2 island in it, and another room beside it.
fn rooms() -> (Sources, Vec<Handle>) {
    outlines(&[
        (&square(0.0, 0.0, 10.0), true),
        (&square(4.0, 4.0, 2.0), true),
        (&square(20.0, 0.0, 10.0), true),
    ])
}

fn hatch(sources: Sources) -> HatchCommand {
    HatchCommand::new(sources, Vec::new(), None, WorkingPlane::default())
}

/// Type answers that each lead to another prompt.
fn answer(command: &mut dyn CadCommand, texts: &[&str]) {
    for text in texts {
        assert!(matches!(command.on_text_input(text), Some(CmdResult::NeedPoint)), "{text}");
    }
}

fn pick(command: &mut dyn CadCommand, x: f64, y: f64) {
    let result = command.on_point(at(x, y));
    assert!(matches!(result, CmdResult::ReportMeasurement(_)), "no area at {x},{y}");
}

fn committed(result: CmdResult) -> HatchModel {
    match result {
        CmdResult::Edit(DocumentEdit::CommitHatch(hatch)) => hatch,
        _ => panic!("no hatch"),
    }
}

/// The areas of the loops of a hatch, in order.
fn areas(hatch: &HatchModel) -> Vec<f64> {
    let boundary = hatch.boundary_wcs.as_ref().expect("a boundary");
    boundary
        .split(|point| point[0].is_nan())
        .map(|ring| signed_area(ring).abs())
        .collect()
}

fn settings(command: &HatchCommand) -> HatchSettings {
    command.hatch_settings().expect("the settings")
}

// ── Picking and selecting ──────────────────────────────────────────────────

#[test]
fn a_pattern_typed_at_the_prompt_fills_the_picked_room_around_its_island() {
    let (sources, handles) = rooms();
    let mut command = hatch(sources);
    answer(&mut command, &["P"]);
    assert!(matches!(command.on_text_input("NOSUCHPATTERN"), Some(CmdResult::ReportError(_))));
    answer(&mut command, &["ansi31"]);
    for refused in ["-1", "0", "big"] {
        assert!(matches!(command.on_text_input(refused), Some(CmdResult::ReportError(_))));
    }
    answer(&mut command, &["2"]);
    assert!(matches!(command.on_text_input("steep"), Some(CmdResult::ReportError(_))));
    answer(&mut command, &["45"]);
    pick(&mut command, 8.0, 5.0);
    let hatch = committed(command.on_enter());

    assert_eq!((hatch.name.as_str(), hatch.scale), ("ANSI31", 2.0));
    assert!((f64::from(hatch.angle_offset) - PI / 4.0).abs() < 1e-6);
    assert_eq!(areas(&hatch), [100.0, 4.0]);
    assert_eq!(hatch.boundary_exterior.as_deref(), Some(&vec![true, false]));
    let paths = hatch.boundary_paths.expect("paths");
    assert_eq!(paths[0].boundary_handles, handles[..1]);
    assert_eq!(paths[1].boundary_handles, handles[1..2]);
    assert!(paths[0].flags.is_external() && paths[0].flags.is_derived());
    assert!(paths[1].flags.is_outermost() && !paths[1].flags.is_external());
    // The next hatch of the session starts with the same values.
    assert_eq!((hpname().as_str(), hpscale(), hpang()), ("ANSI31", 2.0, 45.0));
}

#[test]
fn user_defined_lines_have_their_own_spacing_and_crossing() {
    let mut command = hatch(rooms().0);
    answer(&mut command, &["P", "U", "30", "0.5"]);
    assert!(matches!(command.on_text_input("MAYBE"), Some(CmdResult::ReportError(_))));
    answer(&mut command, &["Y"]);
    pick(&mut command, 25.0, 5.0);
    let hatch = committed(command.on_enter());
    let HatchPattern::Pattern(families) = &hatch.pattern else {
        panic!("no lines");
    };
    let lines: Vec<_> = families.iter().map(|family| (family.angle_deg, family.dy)).collect();
    assert_eq!(lines, [(0.0, 0.5), (90.0, 0.5)]);
    assert!((hatch.angle_offset.to_degrees() - 30.0).abs() < 1e-4);
    // Enter keeps every value.
    answer(&mut command, &["P", "", "", "", ""]);
    let kept = settings(&command);
    assert_eq!(kept.fill, HatchFill::User { spacing: 0.5, double: true });
    // Solid needs no further answer.
    answer(&mut command, &["P", "S"]);
    assert_eq!(settings(&command).fill, HatchFill::Solid);
}

#[test]
fn a_turned_ucs_turns_the_pattern_with_it() {
    let ucs = WorkingPlane::new(DVec3::ZERO, DVec3::Y, DVec3::NEG_X);
    let mut command = hatch(rooms().0).with_ucs(ucs);
    answer(&mut command, &["P", "ANSI31", "1", "30"]);
    pick(&mut command, 25.0, 5.0);
    let hatch = committed(command.on_enter());
    assert!((hatch.angle_offset.to_degrees() - 120.0).abs() < 1e-4);
}

#[test]
fn undo_and_remove_take_areas_and_islands_back_out() {
    let mut command = hatch(rooms().0);
    pick(&mut command, 25.0, 5.0);
    pick(&mut command, 1.0, 1.0);
    // The boundary nearest the pick goes: the island, then the second room.
    answer(&mut command, &["B"]);
    let _ = command.on_point(at(4.2, 5.0));
    let _ = command.on_point(at(20.5, 5.0));
    let _ = command.on_enter();
    assert_eq!(areas(&committed(command.on_enter())), [100.0]);
    // The last area picked is the first one undone.
    pick(&mut command, 25.0, 5.0);
    answer(&mut command, &["U"]);
    assert_eq!(areas(&committed(command.on_enter())), [100.0]);
    answer(&mut command, &["U"]);
    assert!(matches!(command.on_enter(), CmdResult::Done));
}

#[test]
fn separate_and_retained_boundaries_follow_the_panel() {
    let mut command = hatch(rooms().0);
    let panel = HatchSettings { separate: true, associative: false, ..settings(&command) };
    command.set_hatch_settings(panel);
    pick(&mut command, 1.0, 1.0);
    pick(&mut command, 25.0, 5.0);
    let CmdResult::Edit(DocumentEdit::CommitHatches { hatches, .. }) = command.on_enter() else {
        panic!("one hatch for each area");
    };
    assert_eq!(hatches.iter().map(areas).collect::<Vec<_>>(), [vec![100.0, 4.0], vec![100.0]]);
    // A hatch that is not associative names no boundary object.
    let paths = hatches[0].boundary_paths.as_ref().expect("paths");
    assert!(paths.iter().all(|path| path.boundary_handles.is_empty()));

    let panel = HatchSettings { keep_boundaries: true, ..settings(&command) };
    command.set_hatch_settings(panel);
    let CmdResult::Edit(DocumentEdit::CommitHatchWithBoundaries { hatch, boundaries, .. }) =
        command.on_enter()
    else {
        panic!("the hatch and its outlines");
    };
    assert_eq!(areas(&hatch), [100.0, 4.0, 100.0]);
    let outlines: Vec<usize> = boundaries
        .iter()
        .map(|entity| match entity {
            EntityType::LwPolyline(outline) if outline.is_closed => outline.vertices.len(),
            _ => panic!("no closed polyline"),
        })
        .collect();
    assert_eq!(outlines, [4, 4, 4]);
}

#[test]
fn selected_objects_bound_the_hatch() {
    let (sources, handles) = rooms();
    let mut command = hatch(sources);
    answer(&mut command, &["S"]);
    assert!(command.is_selection_gathering());
    assert!(matches!(command.on_selection_complete(handles[..2].to_vec()), CmdResult::NeedPoint));
    let hatch = committed(command.on_enter());
    assert_eq!(areas(&hatch), [100.0, 4.0]);
    let paths = hatch.boundary_paths.expect("paths");
    // Selected loops are external or outermost, but not derived from a point.
    assert!(paths[0].flags.is_external() && !paths[0].flags.is_derived());
    assert!(paths[1].flags.is_outermost() && !paths[1].flags.is_derived());
    // The method is kept for the next hatch.
    assert_eq!(command.hatch_prefs().map(|prefs| prefs.method), Some(1));
}

#[test]
fn an_inherited_hatch_keeps_its_lines_running_into_the_next_room() {
    let (sources, _) = rooms();
    let mut first = hatch(sources.clone());
    answer(&mut first, &["P", "ANSI31", "2", "30"]);
    pick(&mut first, 1.0, 1.0);
    let source = committed(first.on_enter());

    let style = (source.clone(), Color::Index(3), Transparency::Explicit(80));
    let mut second = HatchCommand::new(sources, Vec::new(), Some(style), WorkingPlane::default());
    pick(&mut second, 25.0, 5.0);
    let CmdResult::Edit(DocumentEdit::CommitStyledHatch { hatch, color, transparency }) =
        second.on_enter()
    else {
        panic!("a hatch in the style of the first");
    };
    assert_eq!((color, transparency), (Color::Index(3), Transparency::Explicit(80)));
    assert_eq!((hatch.name.as_str(), hatch.scale), ("ANSI31", 2.0));
    // The first line of both starts at one place in the drawing.
    let start = |hatch: &HatchModel| {
        let HatchPattern::Pattern(families) = &hatch.pattern else {
            panic!("no lines");
        };
        let (sin, cos) = f64::from(hatch.angle_offset).sin_cos();
        let (x, y) = (f64::from(families[0].x0), f64::from(families[0].y0));
        let scale = f64::from(hatch.scale);
        [
            hatch.world_origin[0] + (x * cos - y * sin) * scale,
            hatch.world_origin[1] + (x * sin + y * cos) * scale,
        ]
    };
    let (a, b) = (start(&source), start(&hatch));
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4, "{a:?} {b:?}");
}

#[test]
fn a_gradient_leaves_solid_as_the_next_pattern() {
    let mut command = hatch(rooms().0).gradient();
    assert_eq!(command.name(), "GRADIENT");
    set_hpname("ANSI31");
    pick(&mut command, 25.0, 5.0);
    let hatch = committed(command.on_enter());
    assert!(matches!(hatch.pattern, HatchPattern::Gradient { .. }));
    // Colour 5 is blue.
    assert_eq!(hatch.color[..3], [0.0, 0.0, 1.0]);
    assert_eq!(hpname(), "SOLID");
}

#[test]
fn the_panel_inherits_from_a_picked_hatch() {
    let mut command = hatch(rooms().0);
    assert!(command.begin_hatch_inherit() && command.needs_entity_pick());
    assert!(matches!(command.on_entity_pick(Handle::NULL, DVec3::ZERO), CmdResult::NeedPoint));
    assert!(matches!(
        command.on_entity_pick(Handle::new(9), DVec3::ZERO),
        CmdResult::Request(HostRequest::HatchInherit(handle)) if handle == Handle::new(9)
    ));
    // Esc leaves the pick, not the command.
    command.begin_hatch_inherit();
    assert!(matches!(command.on_escape(), CmdResult::NeedPoint));
    assert!(!command.needs_entity_pick());
    assert!(matches!(command.on_escape(), CmdResult::Cancel));
}

// ── Gaps ───────────────────────────────────────────────────────────────────

/// A 10 x 10 room whose left side stops 1 short of the corner.
const OPEN_ROOM: [[f64; 2]; 5] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 1.0]];

#[test]
fn a_gap_is_shown_closed_and_opened_again() {
    let sides: Vec<[[f64; 2]; 2]> = OPEN_ROOM.windows(2).map(|side| [side[0], side[1]]).collect();
    let open: Vec<(&[[f64; 2]], bool)> = sides.iter().map(|side| (side.as_slice(), false)).collect();
    let (sources, handles) = outlines(&open);
    let mut command = hatch(sources.clone());
    let missed = command.on_point(at(5.0, 5.0));
    assert!(matches!(missed, CmdResult::Request(HostRequest::HatchBoundaryMissed(_))));
    assert_eq!(command.hatch_gaps().len(), 1);
    // A gap is closed only once it is on screen.
    assert!(command.on_text_input("CL").is_none() && command.hatch_gap_to_close().is_none());

    let Some(CmdResult::Request(HostRequest::Show { p1, p2 })) = command.on_text_input("Z") else {
        panic!("the view goes to the gap");
    };
    // Five gap lengths around the gap from (0,0) to (0,1).
    assert_eq!((p1.x, p1.y, p2.x, p2.y), (-5.0, -5.0, 5.0, 6.0));
    let gap = command.hatch_gap_to_close().expect("the gap on screen");
    let ends = [(gap.from, gap.object), (gap.to, gap.other)];
    assert!(ends.contains(&(at(0.0, 0.0), handles[0])) && ends.contains(&(at(0.0, 1.0), handles[3])));
    assert!(matches!(
        command.on_text_input("CL"),
        Some(CmdResult::Request(HostRequest::HatchCloseGap))
    ));

    // The application lengthens the left side; the search goes on by itself.
    let mut longer = sides.clone();
    longer[3][1] = [0.0, 0.0];
    let closed: Vec<(&[[f64; 2]], bool)> =
        longer.iter().map(|side| (side.as_slice(), false)).collect();
    let (repaired, _) = outlines(&closed);
    let changed = vec![handles[3]];
    let only = |sources: &Sources| {
        let source = sources.get(&handles[3]).cloned().expect("the left side");
        FxHashMap::from_iter([(handles[3], source)])
    };
    let CmdResult::Request(HostRequest::Show { p1, p2 }) =
        command.hatch_gap_repaired(changed.clone(), only(&repaired), true)
    else {
        panic!("the view goes to the area found");
    };
    // The room with a tenth of its diagonal around it.
    let margin = 200.0_f64.sqrt() * 0.1;
    assert!((p1.x + margin).abs() < 1e-9 && (p2.y - 10.0 - margin).abs() < 1e-9);
    assert_eq!(areas(&committed(command.on_enter())), [100.0]);

    // Undo takes back the area first, then the repair.
    answer(&mut command, &["U"]);
    assert!(matches!(
        command.on_text_input("U"),
        Some(CmdResult::Request(HostRequest::HatchReopenGap(objects))) if objects == changed
    ));
    let _ = command.hatch_gap_repaired(changed, only(&sources), false);
    assert_eq!((command.hatch_gaps().len(), command.hatch_gap_shown()), (1, Some(0)));
    assert!(matches!(command.on_enter(), CmdResult::Done));
}

#[test]
fn a_gap_within_the_tolerance_counts_as_closed() {
    let (sources, handles) = outlines(&[(&OPEN_ROOM, false)]);
    let mut command = hatch(sources.clone()).with_gap_tolerance(0.5);
    let missed = command.on_selection_complete(handles);
    assert!(matches!(missed, CmdResult::Request(HostRequest::HatchBoundaryMissed(_))));
    assert_eq!(command.hatch_gaps().len(), 1);
    let mut command = hatch(sources).with_gap_tolerance(1.5);
    pick(&mut command, 5.0, 5.0);
    assert_eq!(areas(&committed(command.on_enter())), [100.0]);
}

#[test]
fn a_pick_moves_the_hatch_to_the_plane_of_the_outline() {
    let raised = WorkingPlane::new(DVec3::new(0.0, 0.0, 5.0), DVec3::X, DVec3::Y);
    let mut command = hatch(Sources::default()).with_deferred_screen_sources();
    let input = StepInput::Point(at(25.0, 5.0));
    assert!(command.hatch_boundary_plane(&input).is_some());
    command.add_hatch_boundary_sources(Sources::default(), true);
    assert!(command.hatch_boundary_plane(&input).is_none(), "the screen was read once");

    assert!(command.hatch_missed_plane().is_some());
    let outside = StepInput::Point(at(50.0, 5.0));
    assert!(!command.move_hatch_plane(raised, rooms().0, &outside));
    assert!(command.move_hatch_plane(raised, rooms().0, &input));
    pick(&mut command, 25.0, 5.0);
    let plane = committed(command.on_enter()).fill_plane.expect("a plane");
    assert_eq!(plane.origin, [0.0, 0.0, 5.0]);
}

// ── Drawing the boundary ───────────────────────────────────────────────────

/// HATCH at the first point of a drawn boundary.
fn draw() -> HatchCommand {
    let mut command = hatch(Sources::default());
    assert!(matches!(command.on_text_input("D"), Some(CmdResult::ReportMeasurement(_))));
    command
}

fn points(command: &mut HatchCommand, points: &[[f64; 2]]) {
    for &[x, y] in points {
        assert!(matches!(command.on_point(at(x, y)), CmdResult::NeedPoint));
    }
}

fn drawn(result: Option<CmdResult>) -> HatchModel {
    match result {
        Some(CmdResult::Edit(DocumentEdit::CommitHatchContinue { hatch, .. })) => hatch,
        _ => panic!("nothing was drawn"),
    }
}

fn edges(hatch: &HatchModel, path: usize) -> Vec<BoundaryEdge> {
    hatch.boundary_paths.as_ref().expect("paths")[path].edges.clone()
}

fn arcs(edges: &[BoundaryEdge]) -> Vec<CircularArcEdge> {
    edges
        .iter()
        .filter_map(|edge| match edge {
            BoundaryEdge::CircularArc(arc) => Some(arc.clone()),
            _ => None,
        })
        .collect()
}

fn is_arc(arc: &CircularArcEdge, center: [f64; 2], radius: f64) {
    let off = (arc.center.x - center[0]).hypot(arc.center.y - center[1]);
    assert!(off < 1e-9 && (arc.radius - radius).abs() < 1e-9, "{arc:?}");
}

#[test]
fn a_drawn_area_is_hatched_and_the_next_one_asked_for() {
    let mut command = draw();
    points(&mut command, &[[0.0, 0.0], [4.0, 0.0]]);
    // Two points close no area.
    assert!(command.on_text_input("C").is_none());
    points(&mut command, &[[9.0, 9.0]]);
    answer(&mut command, &["U"]);
    points(&mut command, &[[4.0, 3.0]]);
    let hatch = drawn(command.on_text_input("C"));
    assert_eq!(areas(&hatch), [6.0]);
    assert!(edges(&hatch, 0).iter().all(|edge| matches!(edge, BoundaryEdge::Line(_))));
    assert_eq!(edges(&hatch, 0).len(), 3);
    // Back at the first point: Enter ends the command.
    assert!(matches!(command.on_enter(), CmdResult::Done));
}

#[test]
fn length_goes_on_along_the_last_segment() {
    let mut command = draw();
    points(&mut command, &[[0.0, 0.0], [3.0, 4.0]]);
    answer(&mut command, &["LENGTH"]);
    assert!(matches!(command.on_text_input("far"), Some(CmdResult::ReportError(_))));
    answer(&mut command, &["5"]);
    points(&mut command, &[[6.0, 0.0]]);
    // The triangle (0,0) (6,8) (6,0).
    assert_eq!(areas(&drawn(Some(command.on_enter()))), [24.0]);
    // Undo at the first point has nothing left to take back.
    points(&mut command, &[[0.0, 0.0]]);
    assert!(matches!(command.on_text_input("U"), Some(CmdResult::ReportMeasurement(_))));
}

#[test]
fn drawn_arcs_are_stored_as_arcs() {
    // A tangent arc: from +X at (10,0) up to (10,10) is a half circle.
    let mut command = draw();
    points(&mut command, &[[0.0, 0.0], [10.0, 0.0]]);
    answer(&mut command, &["A"]);
    points(&mut command, &[[10.0, 10.0]]);
    answer(&mut command, &["L"]);
    points(&mut command, &[[0.0, 10.0]]);
    let hatch = drawn(command.on_text_input("C"));
    let edges = edges(&hatch, 0);
    assert_eq!(edges.len(), 4);
    is_arc(&arcs(&edges)[0], [10.0, 5.0], 5.0);
    assert!((areas(&hatch)[0] - (100.0 + 12.5 * PI)).abs() < 0.1);
}

#[test]
fn closing_in_arc_mode_adds_a_tangent_arc() {
    let mut command = draw();
    points(&mut command, &[[0.0, 0.0]]);
    // Over (5,5) to (10,0), then on round to the start.
    answer(&mut command, &["A", "S"]);
    points(&mut command, &[[5.0, 5.0], [10.0, 0.0]]);
    let hatch = drawn(command.on_text_input("CL"));
    // The two half circles make one circle, which is stored as one edge.
    let edges = edges(&hatch, 0);
    assert_eq!(edges.len(), 1);
    is_arc(&arcs(&edges)[0], [5.0, 0.0], 5.0);
    assert!((areas(&hatch)[0] - 25.0 * PI).abs() < 0.2);
}

#[test]
fn every_arc_option_gives_its_arc() {
    let quarter = 50.0_f64.sqrt();
    // The answers from (0,0), keywords, values and points; the arc's centre and radius.
    type Case<'a> = (&'a [&'a str], &'a [[f64; 2]], [f64; 2], f64);
    let cases: [Case; 4] = [
        // A quarter turn to (10,0): its centre is 5 above the chord.
        (&["A", "90"], &[[10.0, 0.0]], [5.0, 5.0], quarter),
        // Around (0,5) to the point facing (9,5).
        (&["CE"], &[[0.0, 5.0], [9.0, 5.0]], [0.0, 5.0], 5.0),
        // A radius of half the chord leaves one centre.
        (&["R", "5"], &[[10.0, 0.0]], [5.0, 0.0], 5.0),
        // Leaving upwards for a point to the right.
        (&["D"], &[[0.0, 3.0], [10.0, 0.0]], [5.0, 0.0], 5.0),
    ];
    for (keywords, picks, center, radius) in cases {
        let mut command = draw();
        points(&mut command, &[[0.0, 0.0]]);
        answer(&mut command, &["ARC"]);
        answer(&mut command, keywords);
        points(&mut command, picks);
        answer(&mut command, &["LINE"]);
        points(&mut command, &[[3.0, -20.0]]);
        let hatch = drawn(command.on_text_input("C"));
        let arcs = arcs(&edges(&hatch, 0));
        assert_eq!(arcs.len(), 1, "{keywords:?}");
        is_arc(&arcs[0], center, radius);
    }
}

/// HATCH drawing a path of `width` on the side of `alignment`.
fn draw_path(width: &str, alignment: &str) -> HatchCommand {
    let mut command = draw();
    answer(&mut command, &["M"]);
    assert!(matches!(command.on_text_input("X"), Some(CmdResult::ReportError(_))));
    assert!(matches!(command.on_text_input("PATH"), Some(CmdResult::ReportMeasurement(_))));
    answer(&mut command, &["W"]);
    assert!(matches!(command.on_text_input("0"), Some(CmdResult::ReportError(_))));
    answer(&mut command, &[width, "AL", alignment]);
    command
}

#[test]
fn a_path_is_hatched_at_its_width_on_the_chosen_side() {
    for (alignment, low, high) in [("C", -1.0, 1.0), ("I", 0.0, 2.0), ("O", -2.0, 0.0)] {
        let mut command = draw_path("2", alignment);
        points(&mut command, &[[0.0, 0.0], [10.0, 0.0]]);
        let hatch = drawn(Some(command.on_enter()));
        let boundary = hatch.boundary_wcs.as_ref().expect("a boundary");
        let heights = boundary.iter().map(|point| point[1]);
        assert_eq!(heights.clone().fold(f64::MAX, f64::min), low, "{alignment}");
        assert_eq!(heights.fold(f64::MIN, f64::max), high, "{alignment}");
        assert_eq!(areas(&hatch), [20.0]);
    }
    let mut command = draw_path("2", "I");
    let _ = command.on_enter();
    let prefs = command.hatch_prefs().expect("changed");
    assert_eq!((prefs.path, prefs.width, prefs.alignment, prefs.method), (true, 2.0, 1, 2));
    assert!(command.start_message().is_some());
}

#[test]
fn a_closed_path_leaves_its_inside_open() {
    let mut command = draw_path("2", "C");
    points(&mut command, &square(0.0, 0.0, 10.0));
    let hatch = drawn(command.on_text_input("C"));
    let mut rings = areas(&hatch);
    rings.sort_by(f64::total_cmp);
    // Mitred corners: 8 x 8 inside, 12 x 12 outside.
    assert!((rings[0] - 64.0).abs() < 1e-9 && (rings[1] - 144.0).abs() < 1e-9, "{rings:?}");
    let exterior = hatch.boundary_exterior.expect("which loops are outside");
    assert_eq!(exterior.iter().filter(|outside| **outside).count(), 1);
}

#[test]
fn the_sides_of_a_path_follow_its_arcs() {
    let mut command = draw_path("2", "C");
    points(&mut command, &[[0.0, 0.0], [10.0, 0.0]]);
    answer(&mut command, &["A"]);
    points(&mut command, &[[10.0, 10.0]]);
    let _ = command.on_enter();
    let hatch = drawn(Some(command.on_enter()));
    let arcs = arcs(&edges(&hatch, 0));
    assert_eq!(arcs.len(), 2);
    let mut radii = [arcs[0].radius, arcs[1].radius];
    radii.sort_by(f64::total_cmp);
    assert!((radii[0] - 4.0).abs() < 1e-9 && (radii[1] - 6.0).abs() < 1e-9);
    assert!((areas(&hatch)[0] - 2.0 * (10.0 + 5.0 * PI)).abs() < 0.2);

    // An arc that leaves the line at a corner: about its length times 0.2.
    for alignment in ["C", "I"] {
        let mut command = draw_path("0.2", alignment);
        points(&mut command, &[[0.0, 0.0], [10.0, 0.0]]);
        answer(&mut command, &["A", "S"]);
        points(&mut command, &[[15.0, 5.0], [20.0, 0.0]]);
        let _ = command.on_enter();
        let area: f64 = areas(&drawn(Some(command.on_enter()))).iter().sum();
        assert!((area - 0.2 * (10.0 + 5.0 * PI)).abs() < 0.2, "{alignment} {area}");
    }
}

// ── Rectangles and circles ─────────────────────────────────────────────────

#[test]
fn a_rectangle_takes_its_corner_and_size_options() {
    let mut command = draw();
    // 50 square units, 10 long.
    answer(&mut command, &["R"]);
    points(&mut command, &[[1.0, 1.0]]);
    answer(&mut command, &["AREA", "50", "L"]);
    let hatch = drawn(command.on_text_input("10"));
    let boundary = hatch.boundary_wcs.as_ref().expect("a boundary");
    assert!((areas(&hatch)[0] - 50.0).abs() < 1e-9);
    assert!(boundary.contains(&[11.0, 6.0]), "{boundary:?}");

    // Chamfers cut half a unit off each corner.
    answer(&mut command, &["R", "CHAMFER", "1", "1"]);
    points(&mut command, &[[0.0, 0.0]]);
    let hatch = drawn(Some(command.on_point(at(10.0, 10.0))));
    assert!((areas(&hatch)[0] - 98.0).abs() < 1e-9);
    assert_eq!(edges(&hatch, 0).len(), 8);

    // Fillets replace the chamfers, with an elevation.
    let _ = command.on_text_input("R");
    answer(&mut command, &["FILLET", "1", "ELEVATION", "5"]);
    points(&mut command, &[[0.0, 0.0]]);
    let hatch = drawn(Some(command.on_point(at(10.0, 10.0))));
    let corners = arcs(&edges(&hatch, 0));
    assert_eq!(corners.len(), 4);
    assert!(corners.iter().all(|arc| (arc.radius - 1.0).abs() < 1e-9));
    assert_eq!(hatch.fill_plane.expect("a plane").origin, [0.0, 0.0, 5.0]);
}

#[test]
fn a_rectangle_is_drawn_along_its_rotation_and_asks_again_after_a_wrong_answer() {
    let mut command = draw();
    answer(&mut command, &["R"]);
    assert!(matches!(command.on_text_input("wide"), Some(CmdResult::ReportError(_))));
    assert!(matches!(command.on_enter(), CmdResult::ReportError(_)));
    points(&mut command, &[[0.0, 0.0]]);
    answer(&mut command, &["ROTATION", "45"]);
    let hatch = drawn(Some(command.on_point(at(0.0, 10.0))));
    // The diagonal is upright, so the corners lie 5 to each side.
    assert!((areas(&hatch)[0] - 50.0).abs() < 1e-9);
    let boundary = hatch.boundary_wcs.expect("a boundary");
    let right = boundary.iter().map(|point| point[0]).fold(f64::MIN, f64::max);
    assert!((right - 5.0).abs() < 1e-9);
}

#[test]
fn a_circle_boundary_is_one_arc_however_it_is_drawn() {
    let round = |hatch: &HatchModel, center: [f64; 2], radius: f64| {
        let edges = edges(hatch, 0);
        assert_eq!(edges.len(), 1);
        is_arc(&arcs(&edges)[0], center, radius);
    };
    let mut command = draw();
    answer(&mut command, &["C"]);
    // Three tangents are not offered here.
    assert!(matches!(command.on_text_input("TTT"), Some(CmdResult::ReportError(_))));
    points(&mut command, &[[1.0, 2.0]]);
    round(&drawn(command.on_text_input("3")), [1.0, 2.0], 3.0);

    answer(&mut command, &["C", "3P"]);
    points(&mut command, &[[5.0, 0.0], [0.0, 5.0]]);
    round(&drawn(Some(command.on_point(at(-5.0, 0.0)))), [0.0, 0.0], 5.0);

    answer(&mut command, &["C", "2P"]);
    points(&mut command, &[[0.0, 0.0]]);
    round(&drawn(Some(command.on_point(at(6.0, 8.0)))), [3.0, 4.0], 5.0);

    // Tangent to both axes: a plain point or Enter is no tangent.
    answer(&mut command, &["C", "TTR"]);
    assert!(command.needs_tangent_pick());
    for wrong in [command.on_point(at(1.0, 1.0)), command.on_enter()] {
        assert!(matches!(wrong, CmdResult::ReportMeasurement(_)));
    }
    let axis = |p2: DVec3| TangentObject::Line { p1: DVec3::ZERO, p2 };
    let _ = command.on_tangent_point(axis(at(50.0, 0.0)), at(5.0, 0.0));
    let _ = command.on_tangent_point(axis(at(0.0, 50.0)), at(0.0, 5.0));
    round(&drawn(command.on_text_input("2")), [2.0, 2.0], 2.0);
}

// ── BOUNDARY ───────────────────────────────────────────────────────────────

/// BOUNDARY over a room, an island and an island in the island.
fn boundary() -> (BoundaryCommand, Vec<Handle>) {
    let (sources, handles) = outlines(&[
        (&square(0.0, 0.0, 10.0), true),
        (&square(4.0, 4.0, 4.0), true),
        (&square(5.0, 5.0, 1.0), true),
    ]);
    (BoundaryCommand::new(sources, Vec::new(), WorkingPlane::default(), 0.0), handles)
}

fn added(result: CmdResult) -> Vec<EntityType> {
    match result {
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(entities)) => entities,
        _ => panic!("no boundary"),
    }
}

fn outline_areas(entities: &[EntityType]) -> Vec<f64> {
    entities
        .iter()
        .map(|entity| match entity {
            EntityType::LwPolyline(outline) if outline.is_closed => {
                let ring: Vec<[f64; 2]> =
                    outline.vertices.iter().map(|v| [v.location.x, v.location.y]).collect();
                signed_area(&ring).abs()
            }
            _ => panic!("no closed polyline"),
        })
        .collect()
}

#[test]
fn boundary_outlines_the_islands_of_its_style() {
    let styles: [(&str, &[f64]); 3] =
        [("NORMAL", &[100.0, 16.0, 1.0]), ("OUTER", &[100.0, 16.0]), ("IGNORE", &[100.0])];
    for (style, expected) in styles {
        let (mut command, _) = boundary();
        answer(&mut command, &[style]);
        let _ = command.on_point(at(1.0, 1.0));
        // The islands come in no particular order.
        let mut areas = outline_areas(&added(command.on_enter()));
        areas.sort_by(|a, b| b.total_cmp(a));
        assert_eq!(areas, expected, "{style}");
    }
}

#[test]
fn boundary_makes_a_region_with_its_hole() {
    let (mut command, _) = boundary();
    // S goes from Normal to Outer islands.
    answer(&mut command, &["S", "A", "O", "R"]);
    let _ = command.on_enter();
    let _ = command.on_point(at(1.0, 1.0));
    let entities = added(command.on_enter());
    let [EntityType::Region(region)] = entities.as_slice() else {
        panic!("one region");
    };
    assert_eq!(region.wires.len(), 2);
}

#[test]
fn boundary_searches_only_the_chosen_objects() {
    let (mut command, handles) = boundary();
    answer(&mut command, &["O"]);
    assert!(command.is_selection_gathering());
    let _ = command.on_selection_complete(vec![handles[2]]);
    let _ = command.on_enter();
    let _ = command.on_point(at(1.0, 1.0));
    assert!(command.prompt().contains("No closed boundary found"));
    assert!(matches!(command.on_enter(), CmdResult::Cancel));
    // The set keeps to its own plane.
    let point = StepInput::Point(at(5.5, 5.5));
    assert!(!command.move_hatch_plane(WorkingPlane::default(), rooms().0, &point));
    assert!(command.on_mouse_move(at(5.5, 5.5)).is_some(), "the outline under the cursor");
    let _ = command.on_point(at(5.5, 5.5));
    assert_eq!(outline_areas(&added(command.on_enter())), [1.0]);
    let _ = command.on_undo_step();
    assert!(matches!(command.on_enter(), CmdResult::Cancel));
}

#[test]
fn boundary_bridges_a_gap_up_to_its_tolerance() {
    let (sources, _) = outlines(&[(&OPEN_ROOM, false)]);
    let mut command = BoundaryCommand::new(sources, Vec::new(), WorkingPlane::default(), 0.0);
    let _ = command.on_point(at(5.0, 5.0));
    assert!(command.hatch_missed_plane().is_some());
    answer(&mut command, &["G", "1.5"]);
    assert_eq!(command.hatch_gap_tolerance(), Some(1.5));
    let _ = command.on_point(at(5.0, 5.0));
    assert_eq!(outline_areas(&added(command.on_enter())), [100.0]);
}

// ── Session values ─────────────────────────────────────────────────────────

#[test]
fn hatch_session_values_refuse_what_no_hatch_can_have() {
    assert_eq!(hpname_value("_ansi31").as_deref(), Some("_ANSI31"));
    assert!(hpname_value("NOSUCHPATTERN").is_none());
    assert!(matches!(hpname_value("."), Some(first) if !first.eq_ignore_ascii_case("SOLID")));
    assert!(set_hpscale(2.0) && !set_hpscale(0.0) && !set_hpscale(f64::NAN));
    assert!(set_hpang(-90.0) && !set_hpang(f64::INFINITY));
    assert_eq!((hpscale(), hpang()), (2.0, 270.0));
    // A solid fill leaves the pattern list at its fallback.
    assert_eq!(last_pattern_name("ANSI31"), "ANSI31");
    set_hpname("_EARTH");
    assert_eq!(last_pattern_name("ANSI31"), "EARTH");
}

#[test]
fn the_island_style_of_the_panel_reaches_the_hatch() {
    let mut command = hatch(rooms().0);
    let panel = HatchSettings { islands: HatchStyleType::Outer, ..settings(&command) };
    command.set_hatch_settings(panel);
    pick(&mut command, 1.0, 1.0);
    assert_eq!(committed(command.on_enter()).style, HatchStyleType::Outer);
}
