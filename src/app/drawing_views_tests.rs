//! Tests of the drawing views (VIEWBASE, VIEWPROJ, VIEWSECTION, VIEWDETAIL, VIEWUPDATE).

use super::*;
use crate::command::StepInput;

const EPS: f64 = 1e-9;

fn close(a: DVec3, b: DVec3) -> bool {
    a.distance(b) < 1e-9
}

/// The test part: a 600 x 400 x 300 block with a 200 mm hole down through its middle.
fn block_with_hole() -> Brep {
    let block = ocs_solid::model::make_box([0.0; 3], [600.0, 400.0, 300.0]).unwrap();
    let hole = ocs_solid::model::make_cylinder([300.0, 200.0, -10.0], 100.0, 320.0).unwrap();
    ocs_solid::model::boolean(&block, &hole, ocs_solid::model::BooleanOp::Subtract)
        .unwrap()
        .unwrap()
}

// ---- frames ------------------------------------------------------------------------------

#[test]
fn preset_frames_match_the_preset_viewpoints() {
    let front = Orientation::Front.frame();
    assert!(close(front.x, DVec3::X) && close(front.y, DVec3::Z) && close(front.d, DVec3::Y));
    let top = Orientation::Top.frame();
    assert!(close(top.x, DVec3::X) && close(top.y, DVec3::Y) && close(top.d, -DVec3::Z));
    let right = Orientation::Right.frame();
    assert!(close(right.x, DVec3::Y) && close(right.y, DVec3::Z) && close(right.d, -DVec3::X));
    let left = Orientation::Left.frame();
    assert!(close(left.x, -DVec3::Y) && close(left.y, DVec3::Z) && close(left.d, DVec3::X));
    let se = Orientation::SouthEast.frame();
    // Seen from (1,-1,1): the sight goes the other way, Z stays up the screen.
    assert!(close(se.d, DVec3::new(-1.0, 1.0, -1.0).normalize()));
    assert!(se.y.z > 0.0 && se.x.z.abs() < EPS);
    for o in Orientation::ALL {
        let f = o.frame();
        assert!((f.x.length() - 1.0).abs() < EPS && (f.y.length() - 1.0).abs() < EPS);
        assert!(f.x.dot(f.y).abs() < EPS && f.x.dot(f.d).abs() < EPS);
        // Right-handed the way the hidden-line kernel builds views: y = x × d.
        assert!(close(f.x.cross(f.d), f.y));
    }
}

#[test]
fn third_angle_projection_from_the_front() {
    let front = Orientation::Front.frame();
    // Above: the top view.
    let top = folded_frame(&front, DVec2::Y, false).unwrap();
    assert!(close(top.d, -DVec3::Z) && close(top.x, DVec3::X) && close(top.y, DVec3::Y));
    // Right: the right view.
    let right = folded_frame(&front, DVec2::X, false).unwrap();
    assert!(close(right.d, -DVec3::X) && close(right.x, DVec3::Y) && close(right.y, DVec3::Z));
    // Below: the bottom view.
    let bottom = folded_frame(&front, -DVec2::Y, false).unwrap();
    assert!(close(bottom.d, DVec3::Z) && close(bottom.x, DVec3::X) && close(bottom.y, -DVec3::Y));
    // Left: the left view.
    let left = folded_frame(&front, -DVec2::X, false).unwrap();
    assert!(close(left.d, DVec3::X) && close(left.x, -DVec3::Y) && close(left.y, DVec3::Z));
    // Each folded view is the preset view of the same name.
    assert_eq!(top, Orientation::Top.frame());
    assert_eq!(right, Orientation::Right.frame());
}

#[test]
fn first_angle_projection_from_the_front() {
    let front = Orientation::Front.frame();
    // In first-angle projection the top view goes below and the left view to the right.
    let below = folded_frame(&front, -DVec2::Y, true).unwrap();
    assert!(
        close(below.d, Orientation::Top.frame().d)
            && close(below.x, DVec3::X)
            && close(below.y, DVec3::Y)
    );
    let right = folded_frame(&front, DVec2::X, true).unwrap();
    assert!(
        close(right.d, Orientation::Left.frame().d)
            && close(right.x, -DVec3::Y)
            && close(right.y, DVec3::Z)
    );
    let above = folded_frame(&front, DVec2::Y, true).unwrap();
    assert!(close(above.d, Orientation::Bottom.frame().d));
}

#[test]
fn projected_views_stay_in_projection_with_their_parent() {
    // A point of the model lands at the same paper height in the front and the side view, and
    // at the same paper x in the front and the top view.
    let front = Orientation::Front.frame();
    let anchor = DVec3::new(300.0, 200.0, 150.0);
    let p = DVec3::new(37.0, 112.0, 251.0);
    for first in [true, false] {
        let side = folded_frame(&front, DVec2::X, first).unwrap();
        let plan = folded_frame(&front, DVec2::Y, first).unwrap();
        assert!((front.paper(p, anchor, 0.1).y - side.paper(p, anchor, 0.1).y).abs() < EPS);
        assert!((front.paper(p, anchor, 0.1).x - plan.paper(p, anchor, 0.1).x).abs() < EPS);
    }
}

#[test]
fn isometric_corner_view_from_the_front() {
    let front = Orientation::Front.frame();
    // Up and right of the front view, third angle: from the right, above and in front = SE.
    let corner = corner_frame(&front, 1.0, 1.0).unwrap();
    assert!(close(corner.d, Orientation::SouthEast.frame().d));
    assert!(close(corner.x, Orientation::SouthEast.frame().x));
}

#[test]
fn compass_snaps_to_eight_directions() {
    assert_eq!(compass(DVec2::new(10.0, 1.0)), Some((1, 0)));
    assert_eq!(compass(DVec2::new(1.0, 10.0)), Some((0, 1)));
    assert_eq!(compass(DVec2::new(-10.0, -9.0)), Some((-1, -1)));
    assert_eq!(compass(DVec2::new(3.0, -10.0)), Some((0, -1)));
    assert_eq!(compass(DVec2::ZERO), None);
}

// ---- scales and storage --------------------------------------------------------------------

#[test]
fn scales_read_and_write_like_a_drawing() {
    assert_eq!(scale_text(0.1), "1:10");
    assert_eq!(scale_text(2.0), "2:1");
    assert_eq!(scale_text(1.0), "1:1");
    assert_eq!(scale_text(0.04), "1:25");
    assert_eq!(parse_scale("1:10"), Some(0.1));
    assert_eq!(parse_scale("2:1"), Some(2.0));
    assert_eq!(parse_scale("1/20"), Some(0.05));
    assert_eq!(parse_scale("0.5"), Some(0.5));
    assert_eq!(parse_scale("1:0"), None);
    assert_eq!(parse_scale("-2"), None);
    assert_eq!(parse_scale("abc"), None);
}

#[test]
fn default_scale_is_the_largest_standard_scale_that_fits() {
    // A 600 x 300 front view in 100 x 70 of room: 1:10 (60 x 30) fits, 1:5 (120 x 60) does not.
    assert_eq!(
        default_scale(DVec2::new(600.0, 300.0), DVec2::new(100.0, 70.0)),
        0.1
    );
    assert_eq!(
        default_scale(DVec2::new(10.0, 10.0), DVec2::new(100.0, 70.0)),
        5.0
    );
}

#[test]
fn a_view_definition_survives_its_xdata() {
    let mut spec = ViewSpec::new(
        ViewKind::Section,
        Orientation::SouthEast.frame(),
        DVec3::new(1.5, -2.25, 1e-7),
        0.04,
    );
    spec.id = 7;
    spec.parent = 3;
    spec.hidden = false;
    spec.first_angle = false;
    spec.sources = (0..30).map(|k| Handle::new(0x1A0 + k)).collect();
    spec.cut_origin = DVec3::new(1.0 / 3.0, 2.0, -7.5);
    spec.cut_ends = [DVec3::new(1.0 / 3.0, 2.0, -7.5), DVec3::new(9.0, 2.0, -7.5)];
    spec.label = "B".into();
    spec.section = 0;
    spec.fingerprint = 0xDEAD_BEEF_0123_4567;
    let record = spec.to_xdata();
    for value in &record.values {
        if let XDataValue::String(text) = value {
            assert!(text.len() < 250, "{text}");
        }
    }
    assert_eq!(ViewSpec::from_xdata(&record), Some(spec));
}

// ---- geometry ------------------------------------------------------------------------------

fn lines_of(entities: &[EntityType]) -> Vec<(DVec2, DVec2)> {
    entities
        .iter()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some((
                DVec2::new(l.start.x, l.start.y),
                DVec2::new(l.end.x, l.end.y),
            )),
            _ => None,
        })
        .collect()
}

fn has_line(lines: &[(DVec2, DVec2)], a: DVec2, b: DVec2) -> bool {
    lines.iter().any(|(p, q)| {
        (p.distance(a) < 1e-6 && q.distance(b) < 1e-6)
            || (p.distance(b) < 1e-6 && q.distance(a) < 1e-6)
    })
}

#[test]
fn front_view_of_the_block_shows_its_outline_and_the_hole_hidden() {
    let body = block_with_hole();
    let mut spec = ViewSpec::new(
        ViewKind::Base,
        Orientation::Front.frame(),
        DVec3::new(300.0, 200.0, 150.0),
        0.1,
    );
    spec.hidden = true;
    let geometry = view_geometry(&[body], &spec, &|| false).unwrap();
    let visible = lines_of(&geometry.visible);
    // The outline: 60 x 30 around the insertion point at 1:10.
    assert!(
        has_line(&visible, DVec2::new(-30.0, -15.0), DVec2::new(30.0, -15.0)),
        "{visible:?}"
    );
    assert!(
        has_line(&visible, DVec2::new(-30.0, 15.0), DVec2::new(30.0, 15.0)),
        "{visible:?}"
    );
    assert!(
        has_line(&visible, DVec2::new(-30.0, -15.0), DVec2::new(-30.0, 15.0)),
        "{visible:?}"
    );
    assert!(
        has_line(&visible, DVec2::new(30.0, -15.0), DVec2::new(30.0, 15.0)),
        "{visible:?}"
    );
    // The hole's sides are behind the front face: two hidden lines 20 apart.
    let hidden = lines_of(&geometry.hidden);
    assert!(
        has_line(&hidden, DVec2::new(-10.0, -15.0), DVec2::new(-10.0, 15.0)),
        "{hidden:?}"
    );
    assert!(
        has_line(&hidden, DVec2::new(10.0, -15.0), DVec2::new(10.0, 15.0)),
        "{hidden:?}"
    );
    assert!(geometry
        .visible
        .iter()
        .all(|e| e.common().layer == LAYER_VISIBLE));
    assert!(geometry
        .hidden
        .iter()
        .all(|e| e.common().layer == LAYER_HIDDEN));
    let (lo, hi) = geometry.extents.unwrap();
    assert!(
        lo.distance(DVec2::new(-30.0, -15.0)) < 1e-6 && hi.distance(DVec2::new(30.0, 15.0)) < 1e-6
    );
}

#[test]
fn hidden_lines_are_left_out_when_the_view_shows_only_visible_lines() {
    let body = block_with_hole();
    let mut spec = ViewSpec::new(
        ViewKind::Base,
        Orientation::Front.frame(),
        DVec3::new(300.0, 200.0, 150.0),
        0.1,
    );
    spec.hidden = false;
    let geometry = view_geometry(&[body], &spec, &|| false).unwrap();
    assert!(geometry.hidden.is_empty());
    assert!(!geometry.visible.is_empty());
}

#[test]
fn top_view_shows_the_hole_as_a_circle() {
    let body = block_with_hole();
    let spec = ViewSpec::new(
        ViewKind::Projected,
        Orientation::Top.frame(),
        DVec3::new(300.0, 200.0, 150.0),
        0.1,
    );
    let geometry = view_geometry(&[body], &spec, &|| false).unwrap();
    // The hole's top edge: a circle (or arcs of one) of radius 10 round the insertion point.
    let round: Vec<_> = geometry
        .visible
        .iter()
        .filter_map(|e| match e {
            EntityType::Circle(c) => Some((
                DVec2::new(c.center.x, c.center.y),
                c.radius,
                std::f64::consts::TAU,
            )),
            EntityType::Arc(a) => Some((
                DVec2::new(a.center.x, a.center.y),
                a.radius,
                (a.end_angle - a.start_angle).rem_euclid(std::f64::consts::TAU),
            )),
            _ => None,
        })
        .filter(|(c, r, _)| c.length() < 1e-6 && (r - 10.0).abs() < 1e-6)
        .collect();
    let sweep: f64 = round.iter().map(|(_, _, s)| s).sum();
    assert!(
        (sweep - std::f64::consts::TAU).abs() < 1e-6,
        "{round:?} {:#?}",
        geometry
            .visible
            .iter()
            .map(|e| format!("{e:?}").chars().take(300).collect::<String>())
            .collect::<Vec<_>>()
    );
}

#[test]
fn full_section_through_the_hole_hatches_the_two_cut_faces() {
    let body = block_with_hole();
    let anchor = DVec3::new(300.0, 200.0, 150.0);
    // Cut along the X axis through the hole's centre (y = 200) on the top view, section placed
    // below it, third angle: the section looks along +Y like a front view.
    let top = PlacedView {
        handle: Handle::new(0x100),
        block: "_OCSVIEW1".into(),
        at: DVec2::new(100.0, 150.0),
        owner: Handle::new(0x1F),
        spec: {
            let mut s = ViewSpec::new(ViewKind::Base, Orientation::Top.frame(), anchor, 0.1);
            s.id = 1;
            s.first_angle = false;
            s
        },
    };
    let a = DVec2::new(100.0 - 40.0, 150.0);
    let b = DVec2::new(100.0 + 40.0, 150.0);
    let (spec, at) = section_spec(&top, a, b, DVec2::new(130.0, 60.0), "A".into()).unwrap();
    // Placed straight below the parent.
    assert!((at - DVec2::new(100.0, 60.0)).length() < 1e-9);
    assert!(close(spec.frame.d, DVec3::Y), "{:?}", spec.frame);
    assert!(close(spec.frame.x, DVec3::X) && close(spec.frame.y, DVec3::Z));
    assert!((spec.cut_origin.y - 200.0).abs() < 1e-9);
    let geometry = view_geometry(&[body], &spec, &|| false).unwrap();
    let Some(EntityType::Hatch(hatch)) = &geometry.hatch else {
        panic!("no hatch");
    };
    assert_eq!(hatch.paths.len(), 2);
    // Two cut faces of 200 x 300 (each side of the 200 hole) at 1:10: 20 x 30 each.
    let area = hatch.area().unwrap();
    assert!((area - 2.0 * 20.0 * 30.0).abs() < 1e-6, "{area}");
    assert_eq!(hatch.common.layer, LAYER_HATCH);
    assert!(!hatch.pattern.lines.is_empty());
    // The visible edges of the kept half: the outline and the hole's two cut sides.
    let visible = lines_of(&geometry.visible);
    assert!(
        has_line(&visible, DVec2::new(-10.0, -15.0), DVec2::new(-10.0, 15.0)),
        "{visible:?}"
    );
    assert!(
        has_line(&visible, DVec2::new(10.0, -15.0), DVec2::new(10.0, 15.0)),
        "{visible:?}"
    );
    assert!(geometry.hidden.is_empty());
}

#[test]
fn section_of_a_round_bar_hatches_a_disc() {
    let bar = ocs_solid::model::make_cylinder([0.0, 0.0, 0.0], 50.0, 200.0).unwrap();
    // A front view of the bar (axis up) cut across at mid height, looking down from above.
    let front = PlacedView {
        handle: Handle::new(0x100),
        block: "_OCSVIEW1".into(),
        at: DVec2::ZERO,
        owner: Handle::new(0x1F),
        spec: {
            let mut s = ViewSpec::new(
                ViewKind::Base,
                Orientation::Front.frame(),
                DVec3::new(0.0, 0.0, 100.0),
                1.0,
            );
            s.id = 1;
            s
        },
    };
    let (spec, _) = section_spec(
        &front,
        DVec2::new(-80.0, 0.0),
        DVec2::new(80.0, 0.0),
        DVec2::new(0.0, -200.0),
        "A".into(),
    )
    .unwrap();
    let geometry = view_geometry(&[bar], &spec, &|| false).unwrap();
    let Some(EntityType::Hatch(hatch)) = &geometry.hatch else {
        panic!("no hatch");
    };
    let area = hatch.area().unwrap();
    assert!(
        (area - std::f64::consts::PI * 2500.0).abs() < 1e-6,
        "{area}"
    );
}

#[test]
fn hatch_loops_chain_out_of_order_and_reversed_runs() {
    let run = |a: (f64, f64), b: (f64, f64)| Run {
        points: vec![DVec2::new(a.0, a.1), DVec2::new(b.0, b.1)],
        bulges: vec![0.0],
    };
    let runs = vec![
        run((0.0, 0.0), (1.0, 0.0)),
        run((1.0, 1.0), (1.0, 0.0)),
        run((0.0, 1.0), (0.0, 0.0)),
        run((1.0, 1.0), (0.0, 1.0)),
    ];
    let loops = chain_loops(runs, 1e-9);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].points.len(), 4);
    assert_eq!(loops[0].bulges.len(), 4);
}

#[test]
fn the_cut_line_arrows_point_the_way_the_section_looks() {
    let anchor = DVec3::new(300.0, 200.0, 150.0);
    let mut parent = ViewSpec::new(ViewKind::Base, Orientation::Top.frame(), anchor, 0.1);
    parent.id = 1;
    parent.first_angle = false;
    let placed = PlacedView {
        handle: Handle::new(1),
        block: String::new(),
        at: DVec2::ZERO,
        owner: Handle::NULL,
        spec: parent.clone(),
    };
    let (section, _) = section_spec(
        &placed,
        DVec2::new(-40.0, 0.0),
        DVec2::new(40.0, 0.0),
        DVec2::new(0.0, -90.0),
        "A".into(),
    )
    .unwrap();
    let entities = cut_line(&parent, &section);
    // The arrow heads (the tapered polylines) end above the line: the section looks along +Y,
    // which is up on the top view.
    let tips: Vec<DVec2> = entities
        .iter()
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) if p.vertices[0].start_width > p.vertices[0].end_width => {
                Some(DVec2::new(
                    p.vertices[1].location.x,
                    p.vertices[1].location.y,
                ))
            }
            _ => None,
        })
        .collect();
    assert_eq!(tips.len(), 2);
    assert!(tips.iter().all(|t| t.y > 8.0), "{tips:?}");
    let letters = entities
        .iter()
        .filter(|e| matches!(e, EntityType::Text(t) if t.value == "A"))
        .count();
    assert_eq!(letters, 2);
}

// ---- the commands on a drawing ---------------------------------------------------------------

fn app_with_block() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    // The views are drawn before a command returns, as for a script.
    app.lifecycle.headless = true;
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let body = block_with_hole();
    let entity = crate::app::model_ops::entity_with_boolean_body(
        EntityType::Solid3D(Box::new(document::entities::Solid3D::new())),
        &body,
    )
    .unwrap();
    let scene = &mut app.tabs[i].scene;
    let solid = scene.add_entity(entity);
    scene.models.solid_models.insert(solid, body);
    (app, solid)
}

fn views(app: &OpenCADStudio) -> Vec<PlacedView> {
    app.placed_views(app.active_tab)
}

#[test]
fn viewbase_places_a_base_view_and_its_projections_on_the_layout() {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    assert!(app.in_paper_space(i));
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let placed = views(&app);
    assert_eq!(placed.len(), 1);
    let base = placed[0].clone();
    assert_eq!(base.spec.kind, ViewKind::Base);
    assert_eq!(base.spec.scale, 0.1);
    assert!(base.at.distance(DVec2::new(80.0, 140.0)) < 1e-9);
    let layout_block = app.tabs[i].scene.current_layout_block_handle_pub();
    assert_eq!(base.owner, layout_block);
    // VIEWBASE goes on to projected views: one to the right (off the horizontal a little),
    // one below.
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|c| c.name() == "VIEWPROJ"));
    let _ = app.feed_command(StepInput::Point(DVec3::new(180.0, 143.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(82.0, 60.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let placed = views(&app);
    assert_eq!(placed.len(), 3);
    let side = placed.iter().find(|v| v.at.x > 150.0).unwrap();
    let below = placed.iter().find(|v| v.at.y < 100.0).unwrap();
    // Aligned with the base view.
    assert!((side.at.y - 140.0).abs() < 1e-9 && (below.at.x - 80.0).abs() < 1e-9);
    // First angle by default: the left view on the right, the top view below.
    assert!(close(side.spec.frame.d, Orientation::Left.frame().d));
    assert!(close(below.spec.frame.d, Orientation::Top.frame().d));
    // The blocks hold the geometry on the MD layers.
    let doc = &app.tabs[i].scene.session.document;
    for view in &placed {
        let members: Vec<_> = doc.entities_in_block(&view.block).collect();
        assert!(
            members.iter().any(|e| e.common().layer == LAYER_VISIBLE),
            "{}",
            view.block
        );
    }
    assert!(doc.layers.contains(LAYER_HIDDEN) && doc.line_types.contains(HIDDEN_LINETYPE));
}

#[test]
fn viewsection_cuts_the_top_view_and_draws_the_cut_line() {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Text("T".into()));
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app)[0].clone();
    let _ = app.dispatch_command("VIEWSECTION");
    let _ = app.feed_command(StepInput::EntityPick(
        base.handle,
        DVec3::new(100.0, 150.0, 0.0),
    ));
    let _ = app.feed_command(StepInput::Point(DVec3::new(60.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(140.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(104.0, 70.0, 0.0)));
    let placed = views(&app);
    let section = placed
        .iter()
        .find(|v| v.spec.kind == ViewKind::Section)
        .expect("section view");
    let cut = placed
        .iter()
        .find(|v| v.spec.kind == ViewKind::Cut)
        .expect("cutting line");
    assert_eq!(section.spec.label, "A");
    assert!(section.at.distance(DVec2::new(100.0, 70.0)) < 1e-9);
    assert!(cut.at.distance(base.at) < 1e-9 && cut.spec.section == section.spec.id);
    let doc = &app.tabs[i].scene.session.document;
    let members: Vec<_> = doc.entities_in_block(&section.block).collect();
    let hatch = members.iter().find_map(|e| match e {
        EntityType::Hatch(h) => Some(h.clone()),
        _ => None,
    });
    let area = hatch.expect("section hatch").area().unwrap();
    assert!((area - 1200.0).abs() < 1e-6, "{area}");
    assert!(members
        .iter()
        .any(|e| matches!(e, EntityType::Text(t) if t.value == "SECTION A-A")));
}

#[test]
fn viewupdate_follows_a_changed_model() {
    let (mut app, solid) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app)[0].clone();
    // Nothing changed: nothing to update.
    assert_eq!(app.update_drawing_views(i, false), Ok(0));
    // Make the block taller in model space, as an edit does (one undo step).
    let taller = ocs_solid::model::make_box([0.0; 3], [600.0, 400.0, 500.0]).unwrap();
    app.push_undo_snapshot(i, "EDIT");
    let entity = app.tabs[i]
        .scene
        .session
        .document
        .get_entity(solid)
        .cloned()
        .unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(entity, &taller).unwrap();
    app.tabs[i].scene.update_entity(entity);
    app.tabs[i].scene.models.solid_models.insert(solid, taller);
    app.finish_pending_history(i);
    assert_ne!(
        fingerprint(&app.model_solids(i, &[])),
        base.spec.fingerprint
    );
    let _ = app.on_layout_switch("Model".into());
    // Opening the layout again brings the view up to date on its own.
    let _ = app.on_layout_switch("Layout1".into());
    let doc = &app.tabs[i].scene.session.document;
    let members: Vec<EntityType> = doc.entities_in_block(&base.block).cloned().collect();
    let tops: Vec<f64> = lines_of(&members)
        .iter()
        .map(|(a, b)| a.y.max(b.y))
        .collect();
    let top = tops.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    // The anchor stayed at z = 150: the new top edge (z = 500) is 35 above it at 1:10.
    assert!((top - 35.0).abs() < 1e-6, "{top}");
    assert_eq!(app.update_drawing_views(i, false), Ok(0));
    // VIEWUPDATE draws everything again on request.
    assert_eq!(app.update_drawing_views(i, true), Ok(1));
}

/// Add `body` to model space as a solid, as an edit does (one undo step).
fn add_solid(app: &mut OpenCADStudio, body: Brep) -> Handle {
    let i = app.active_tab;
    app.push_undo_snapshot(i, "EDIT");
    let entity = crate::app::model_ops::entity_with_boolean_body(
        EntityType::Solid3D(Box::new(document::entities::Solid3D::new())),
        &body,
    )
    .unwrap();
    let scene = &mut app.tabs[i].scene;
    let solid = scene.add_entity(entity);
    scene.models.solid_models.insert(solid, body);
    app.finish_pending_history(i);
    solid
}

/// A cylinder standing clear of the test block, to its right.
fn cylinder_beside_the_block() -> Brep {
    ocs_solid::model::make_cylinder([900.0, 200.0, 0.0], 100.0, 450.0).unwrap()
}

/// A front view, a projected view on its right and a section looking right (towards the
/// cylinder's place), at 1:10, with `options` typed at VIEWBASE's prompt.
fn front_side_and_section(app: &mut OpenCADStudio, options: &[&str]) {
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.dispatch_command("VIEWBASE");
    for text in ["S", "1:10"].iter().chain(options) {
        let _ = app.feed_command(StepInput::Text((*text).into()));
    }
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(180.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(app)[0].clone();
    let _ = app.dispatch_command("VIEWSECTION");
    let _ = app.feed_command(StepInput::EntityPick(
        base.handle,
        DVec3::new(100.0, 140.0, 0.0),
    ));
    let _ = app.feed_command(StepInput::Point(DVec3::new(85.0, 110.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(85.0, 170.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(240.0, 140.0, 0.0)));
    assert_eq!(views(app).len(), 4);
}

/// The contents of every view that is not a marking, in the order the views were placed.
fn drawn(app: &OpenCADStudio) -> Vec<Vec<(DVec2, DVec2)>> {
    let doc = &app.tabs[app.active_tab].scene.session.document;
    views(app)
        .iter()
        .filter(|v| !v.spec.kind.is_marking())
        .map(|v| {
            let members: Vec<EntityType> = doc.entities_in_block(&v.block).cloned().collect();
            lines_of(&members)
        })
        .collect()
}

#[test]
fn a_solid_added_later_stays_out_of_the_views() {
    let (mut app, block) = app_with_block();
    front_side_and_section(&mut app, &[]);
    let i = app.active_tab;
    let before = drawn(&app);
    assert_eq!(before.len(), 3);
    assert!(views(&app).iter().all(|v| v.spec.sources == [block]));
    let _ = app.on_layout_switch("Model".into());
    add_solid(&mut app, cylinder_beside_the_block());
    // Neither opening the layout nor VIEWUPDATE brings the cylinder in.
    let _ = app.on_layout_switch("Layout1".into());
    assert_eq!(drawn(&app), before);
    assert_eq!(app.update_drawing_views(i, false), Ok(0));
    assert_eq!(app.update_drawing_views(i, true), Ok(4));
    assert_eq!(drawn(&app), before);
}

#[test]
fn views_of_the_entire_model_take_in_a_solid_added_later() {
    let (mut app, _) = app_with_block();
    front_side_and_section(&mut app, &["E"]);
    let before = drawn(&app);
    assert!(views(&app).iter().all(|v| v.spec.sources.is_empty()));
    let _ = app.on_layout_switch("Model".into());
    add_solid(&mut app, cylinder_beside_the_block());
    let _ = app.on_layout_switch("Layout1".into());
    for (new, old) in drawn(&app).iter().zip(&before) {
        assert_ne!(new, old);
    }
}

#[test]
fn viewbase_on_a_layout_asks_which_solids_to_show() {
    let (mut app, block) = app_with_block();
    let cylinder = add_solid(&mut app, cylinder_beside_the_block());
    let i = app.active_tab;
    for (picked, shown) in [(vec![block], vec![block]), (vec![], vec![block, cylinder])] {
        let _ = app.on_layout_switch("Layout1".into());
        let placed = views(&app).len();
        let _ = app.dispatch_command("VIEWBASE");
        // The solids are picked in model space.
        assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
        if !picked.is_empty() {
            let _ = app.feed_command(StepInput::SelectionComplete(picked));
        }
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.in_paper_space(i));
        assert_eq!(app.tabs[i].scene.session.current_layout, "Layout1");
        let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
        let _ = app.feed_command(StepInput::Text("X".into()));
        assert_eq!(views(&app).len(), placed + 1);
        assert_eq!(views(&app).last().unwrap().spec.sources, shown);
    }
}

#[test]
fn viewbase_shows_the_solids_selected_before_it() {
    let (mut app, _) = app_with_block();
    let cylinder = add_solid(&mut app, cylinder_beside_the_block());
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(cylinder, true);
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app)[0].clone();
    assert_eq!(base.spec.sources, [cylinder]);
    // Centred on the cylinder alone.
    assert!(base.spec.anchor.distance(DVec3::new(900.0, 200.0, 225.0)) < 1e-6);
}

#[test]
fn a_section_leaves_out_a_solid_on_the_removed_side() {
    let block = ocs_solid::model::make_box([0.0; 3], [600.0, 400.0, 300.0]).unwrap();
    let cylinder = cylinder_beside_the_block();
    // Cut at x = 400 and seen towards -X: the cylinder stands behind the viewer.
    let mut spec = ViewSpec::new(
        ViewKind::Section,
        Orientation::Right.frame(),
        DVec3::ZERO,
        1.0,
    );
    spec.hidden = false;
    spec.cut_origin = DVec3::new(400.0, 0.0, 0.0);
    let alone = view_geometry(std::slice::from_ref(&block), &spec, &|| false).unwrap();
    let both = view_geometry(&[block.clone(), cylinder.clone()], &spec, &|| false).unwrap();
    assert_eq!(
        lines_of(&both.visible).len(),
        lines_of(&alone.visible).len()
    );
    assert_eq!(both.extents, alone.extents);
    // Seen the other way it stands beyond the cut and shows above the block.
    spec.frame = Orientation::Left.frame();
    let beyond = view_geometry(&[block, cylinder], &spec, &|| false).unwrap();
    assert!((beyond.extents.unwrap().1.y - 450.0).abs() < 1e-6);
}

#[test]
fn viewbase_in_model_space_switches_to_the_first_layout() {
    let (mut app, _) = app_with_block();
    let i = app.active_tab;
    assert!(!app.in_paper_space(i));
    let _ = app.dispatch_command("VIEWBASE");
    assert!(app.in_paper_space(i));
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|c| c.name() == "VIEWBASE"));
}

#[test]
fn solids_inside_blocks_are_drawn_where_the_reference_puts_them() {
    let mut app = OpenCADStudio::new_for_test();
    // The views are drawn before a command returns, as for a script.
    app.lifecycle.headless = true;
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let cube = ocs_solid::model::make_box([0.0; 3], [100.0, 100.0, 100.0]).unwrap();
    let entity = crate::app::model_ops::entity_with_boolean_body(
        EntityType::Solid3D(Box::new(document::entities::Solid3D::new())),
        &cube,
    )
    .unwrap();
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw("CUBE", Vector3::ZERO, vec![entity]);
    let insert = document::entities::Insert::new("CUBE", Vector3::new(500.0, 0.0, 0.0))
        .with_scale(2.0, 2.0, 2.0);
    let handle = scene.add_entity(EntityType::Insert(Box::new(insert)));
    let solids = app.model_solids(i, &[]);
    assert_eq!(solids.len(), 1);
    assert_eq!(solids[0].0, handle);
    let (lo, hi) = ocs_solid::model::bounds(&solids[0].1).unwrap();
    assert!(
        DVec3::from_array(lo).distance(DVec3::new(500.0, 0.0, 0.0)) < 1e-6,
        "{lo:?}"
    );
    assert!(
        DVec3::from_array(hi).distance(DVec3::new(700.0, 200.0, 200.0)) < 1e-6,
        "{hi:?}"
    );
}

#[test]
fn a_seen_circle_is_one_circle_and_isometric_holes_are_ellipses() {
    let body = block_with_hole();
    let anchor = DVec3::new(300.0, 200.0, 150.0);
    let top = view_geometry(
        std::slice::from_ref(&body),
        &ViewSpec::new(ViewKind::Projected, Orientation::Top.frame(), anchor, 0.1),
        &|| false,
    )
    .unwrap();
    let circles = top
        .visible
        .iter()
        .filter(|e| matches!(e, EntityType::Circle(_)))
        .count();
    let splines = top
        .visible
        .iter()
        .filter(|e| matches!(e, EntityType::Spline(_)))
        .count();
    assert_eq!((circles, splines), (1, 0));
    let mut iso = ViewSpec::new(
        ViewKind::Projected,
        Orientation::SouthEast.frame(),
        anchor,
        0.1,
    );
    iso.hidden = false;
    let iso = view_geometry(&[body], &iso, &|| false).unwrap();
    let ellipses = iso
        .visible
        .iter()
        .filter(|e| matches!(e, EntityType::Ellipse(_)))
        .count();
    let splines = iso
        .visible
        .iter()
        .filter(|e| matches!(e, EntityType::Spline(_)))
        .count();
    assert!(
        ellipses >= 2 && splines == 0,
        "{ellipses} ellipses, {splines} splines"
    );
}

#[test]
fn views_survive_a_dwg_round_trip_and_still_update() {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 60.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let before = views(&app);
    assert_eq!(before.len(), 2);
    let path = std::env::temp_dir().join(format!("ocs_drawing_views_{}.dwg", std::process::id()));
    let p = path.to_string_lossy().replace('\\', "/");
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
    assert_eq!(saved["ok"], true, "{saved}");
    let mut reopened = OpenCADStudio::new_for_test();
    reopened.lifecycle.headless = true;
    let opened = reopened.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
    assert_eq!(opened["ok"], true, "{opened}");
    let i = reopened.active_tab;
    let after = reopened.placed_views(i);
    assert_eq!(after.len(), 2);
    for view in &before {
        let back = after
            .iter()
            .find(|v| v.spec.id == view.spec.id)
            .expect("view kept");
        assert_eq!(back.spec, view.spec);
        assert!(back.at.distance(view.at) < 1e-9);
    }
    // The solid read back from the file is the one the views were drawn from.
    assert_eq!(
        reopened.update_drawing_views(i, false),
        Ok(0),
        "fingerprint changed by the round trip"
    );
    assert_eq!(reopened.update_drawing_views(i, true), Ok(2));
    let doc = &reopened.tabs[i].scene.session.document;
    for view in &after {
        let lines = lines_of(
            &doc.entities_in_block(&view.block)
                .cloned()
                .collect::<Vec<_>>(),
        );
        assert!(
            has_line(&lines, DVec2::new(-30.0, -15.0), DVec2::new(30.0, -15.0))
                || has_line(&lines, DVec2::new(-30.0, -20.0), DVec2::new(30.0, -20.0)),
            "{}: {lines:?}",
            view.block
        );
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_section_below_a_plan_is_upright_in_first_angle_too() {
    let anchor = DVec3::new(300.0, 200.0, 150.0);
    for first in [true, false] {
        let mut s = ViewSpec::new(ViewKind::Base, Orientation::Top.frame(), anchor, 0.1);
        s.id = 1;
        s.first_angle = first;
        let top = PlacedView {
            handle: Handle::new(1),
            block: String::new(),
            at: DVec2::ZERO,
            owner: Handle::NULL,
            spec: s,
        };
        let (spec, at) = section_spec(
            &top,
            DVec2::new(-40.0, 0.0),
            DVec2::new(40.0, 0.0),
            DVec2::new(3.0, -80.0),
            "A".into(),
        )
        .unwrap();
        // Upright, not mirrored, in line with the plan, looking towards +Y.
        assert!(
            close(spec.frame.y, DVec3::Z)
                && close(spec.frame.x, DVec3::X)
                && close(spec.frame.d, DVec3::Y),
            "{first}: {:?}",
            spec.frame
        );
        assert!(at.distance(DVec2::new(0.0, -80.0)) < 1e-9);
    }
    // A section to the side of a front view keeps its projection type.
    let mut s = ViewSpec::new(ViewKind::Base, Orientation::Front.frame(), anchor, 0.1);
    s.id = 1;
    let front = PlacedView {
        handle: Handle::new(1),
        block: String::new(),
        at: DVec2::ZERO,
        owner: Handle::NULL,
        spec: s,
    };
    let (spec, _) = section_spec(
        &front,
        DVec2::new(0.0, -30.0),
        DVec2::new(0.0, 30.0),
        DVec2::new(80.0, 0.0),
        "B".into(),
    )
    .unwrap();
    assert!(close(spec.frame.y, DVec3::Z) && close(spec.frame.d, Orientation::Left.frame().d));
}

#[test]
fn opening_a_layout_skips_the_comparison_while_model_space_is_unchanged() {
    let (mut app, solid) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    app.finish_pending_history(i);
    let _ = app.on_layout_switch("Model".into());
    let _ = app.on_layout_switch("Layout1".into());
    let seen = app.tabs[i].drawing_views_seen.expect("compared once");
    // No edit since: the switches leave the record as it is.
    let _ = app.on_layout_switch("Model".into());
    let _ = app.on_layout_switch("Layout1".into());
    assert_eq!(app.tabs[i].drawing_views_seen.map(|s| s.1), Some(seen.1));
    // A line drawn on the layout is an edit on paper only: no model change is found.
    app.push_undo_snapshot(i, "LINE");
    let line = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    );
    let owner = app.tabs[i].scene.current_layout_block_handle_pub();
    let mut line = EntityType::Line(line);
    line.common_mut().owner_handle = owner;
    app.tabs[i].scene.add_entity(line);
    app.finish_pending_history(i);
    assert!(!app.model_changed_since(i, seen.2));
    // An edit of the solid is.
    app.push_undo_snapshot(i, "EDIT");
    let entity = app.tabs[i]
        .scene
        .session
        .document
        .get_entity(solid)
        .cloned()
        .unwrap();
    app.tabs[i].scene.update_entity(entity);
    app.finish_pending_history(i);
    assert!(app.model_changed_since(i, seen.2));
}

// ---------------------------------------------------------------------------------------------
// Dimensions on drawing views
// ---------------------------------------------------------------------------------------------

#[test]
fn only_axis_views_and_sections_show_true_lengths() {
    let spec =
        |kind, orientation: Orientation| ViewSpec::new(kind, orientation.frame(), DVec3::ZERO, 0.1);
    for o in [
        Orientation::Front,
        Orientation::Top,
        Orientation::Left,
        Orientation::Back,
    ] {
        assert!(shows_true_lengths(&spec(ViewKind::Base, o)), "{o:?}");
    }
    assert!(!shows_true_lengths(&spec(
        ViewKind::Projected,
        Orientation::SouthEast
    )));
    // A section's cut faces lie in its plane, whichever way the cut runs.
    let skew = Frame::looking(DVec3::new(1.0, 1.0, 0.0).normalize(), DVec3::Z).unwrap();
    assert!(shows_true_lengths(&ViewSpec::new(
        ViewKind::Section,
        skew,
        DVec3::ZERO,
        0.1
    )));
}

/// A front view at 1:10, the top view under it, an isometric view in the corner and a
/// second front view at 1:5.
fn sheet_with_views() -> (
    OpenCADStudio,
    PlacedView,
    PlacedView,
    PlacedView,
    PlacedView,
) {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(82.0, 60.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(180.0, 60.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:5".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(300.0, 140.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let placed = views(&app);
    assert_eq!(placed.len(), 4);
    let front = placed
        .iter()
        .find(|v| v.spec.kind == ViewKind::Base && v.spec.scale == 0.1)
        .unwrap()
        .clone();
    let top = placed
        .iter()
        .find(|v| v.at.y < 100.0 && v.at.x < 150.0)
        .unwrap()
        .clone();
    let iso = placed
        .iter()
        .find(|v| !shows_true_lengths(&v.spec))
        .unwrap()
        .clone();
    let big = placed.iter().find(|v| v.spec.scale == 0.2).unwrap().clone();
    (app, front, top, iso, big)
}

/// Snaps to the corner of `view` that shows the model point `model`, as an endpoint pick
/// on the view's geometry does.
fn snap_on(app: &mut OpenCADStudio, view: &PlacedView, model: DVec3) {
    let i = app.active_tab;
    let on_sheet = view.at
        + view
            .spec
            .frame
            .paper(model, view.spec.anchor, view.spec.scale);
    let paper = DVec3::new(on_sheet.x, on_sheet.y, 0.0);
    let hit = crate::snap::SnapResult {
        world: paper,
        model_point: Some(paper),
        screen: iced::Point::ORIGIN,
        snap_type: crate::snap::SnapType::Endpoint,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source: Some(crate::command::DimensionAssociationSource::inferred(
            view.handle,
        )),
        secondary_source: None,
    };
    assert!(app.record_accepted_snap(i, Some(hit), None, paper));
    let result = app.tabs[i].active_cmd.as_mut().unwrap().on_point(paper);
    app.sync_dimension_snaps(i);
    let _ = app.apply_cmd_result(result);
}

fn dimensions(app: &OpenCADStudio) -> Vec<document::entities::Dimension> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Dimension(d) => Some((**d).clone()),
            _ => None,
        })
        .collect()
}

/// The length a dimension shows: its measurement times its linear scale factor.
fn shown(app: &OpenCADStudio, dimension: &document::entities::Dimension) -> f64 {
    use crate::entities::dim_override;
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let factor = dim_override::real(
        &dimension.base().common.extended_data,
        dim_override::DIMLFAC,
    )
    .or_else(|| {
        doc.dim_styles
            .get(&dimension.base().style_name)
            .map(|s| s.dimlfac)
    })
    .unwrap_or(1.0);
    dimension.measurement()
        * crate::scene::viewport_ref::MeasurementScale::user_lfac_for_space(factor, true)
}

#[test]
fn a_dimension_on_a_drawing_view_shows_the_model_length() {
    let (mut app, front, top, _, big) = sheet_with_views();
    // The block's 600 mm length, on the 1:10 front view: 60 mm on the sheet.
    let _ = app.dispatch_command("DIMLINEAR");
    snap_on(&mut app, &front, DVec3::ZERO);
    snap_on(&mut app, &front, DVec3::new(600.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 110.0, 0.0)));
    let placed = dimensions(&app);
    assert_eq!(placed.len(), 1);
    assert!(
        (placed[0].measurement() - 60.0).abs() < 1e-6,
        "{}",
        placed[0].measurement()
    );
    assert!(
        (shown(&app, &placed[0]) - 600.0).abs() < 1e-6,
        "{}",
        shown(&app, &placed[0])
    );
    // Its 400 mm depth on the top view, also 1:10.
    let _ = app.dispatch_command("DIMLINEAR");
    snap_on(&mut app, &top, DVec3::ZERO);
    snap_on(&mut app, &top, DVec3::new(0.0, 400.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(40.0, 60.0, 0.0)));
    let placed = dimensions(&app);
    assert_eq!(placed.len(), 2);
    assert!(
        (shown(&app, &placed[1]) - 400.0).abs() < 1e-6,
        "{}",
        shown(&app, &placed[1])
    );
    // And its 300 mm height on the 1:5 view.
    let _ = app.dispatch_command("DIMLINEAR");
    snap_on(&mut app, &big, DVec3::ZERO);
    snap_on(&mut app, &big, DVec3::new(0.0, 0.0, 300.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(270.0, 140.0, 0.0)));
    let placed = dimensions(&app);
    assert_eq!(placed.len(), 3);
    assert!(
        (shown(&app, &placed[2]) - 300.0).abs() < 1e-6,
        "{}",
        shown(&app, &placed[2])
    );
}

#[test]
fn a_dimension_on_the_sheet_alone_still_measures_the_sheet() {
    let (mut app, ..) = sheet_with_views();
    let _ = app.dispatch_command("DIMLINEAR");
    let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 10.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(50.0, 10.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(30.0, 5.0, 0.0)));
    let placed = dimensions(&app);
    assert_eq!(placed.len(), 1);
    assert!(
        (shown(&app, &placed[0]) - 40.0).abs() < 1e-6,
        "{}",
        shown(&app, &placed[0])
    );
}

#[test]
fn isometric_views_and_mixed_scales_are_refused() {
    let (mut app, front, _, iso, big) = sheet_with_views();
    let i = app.active_tab;
    // Lengths on an isometric view are not true lengths.
    let _ = app.dispatch_command("DIMLINEAR");
    snap_on(&mut app, &iso, DVec3::ZERO);
    assert_eq!(app.drawing_view_measure(i), ViewMeasure::Isometric);
    snap_on(&mut app, &iso, DVec3::new(600.0, 0.0, 0.0));
    let _ = app.feed_command(StepInput::Point(DVec3::new(180.0, 30.0, 0.0)));
    assert!(dimensions(&app).is_empty());
    app.tabs[i].active_cmd = None;
    app.point_input.accepted_snaps.clear();
    // A dimension from a 1:10 view to a 1:5 view has no one scale.
    let _ = app.dispatch_command("DIMLINEAR");
    snap_on(&mut app, &front, DVec3::ZERO);
    snap_on(&mut app, &big, DVec3::new(600.0, 0.0, 0.0));
    assert_eq!(app.drawing_view_measure(i), ViewMeasure::Mixed);
    let _ = app.feed_command(StepInput::Point(DVec3::new(200.0, 110.0, 0.0)));
    assert!(dimensions(&app).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Detail views
// ---------------------------------------------------------------------------------------------

fn paper_line(a: DVec2, b: DVec2) -> r::Curve {
    r::Curve::Line {
        start: [a.x, a.y, 0.0],
        end: [b.x, b.y, 0.0],
    }
}

fn point_at(curve: &r::Curve, t: f64) -> DVec2 {
    let p = ocs_solid::geometry::point_on(curve, t).unwrap();
    DVec2::new(p[0], p[1])
}

#[test]
fn a_line_through_the_detail_circle_keeps_its_middle() {
    let end = DVec2::new(10.0, 0.0);
    let curve = paper_line(DVec2::new(-10.0, 0.0), end);
    // The line runs over [0, 1] or over its length, as the kernel parameterises lines.
    let last = if point_at(&curve, 1.0).distance(end) < 1e-9 {
        1.0
    } else {
        20.0
    };
    let span = [0.0, last];
    let pieces = inside_circle(&curve, span, DVec2::ZERO, 5.0);
    assert_eq!(pieces.len(), 1, "{pieces:?}");
    let a = point_at(&curve, pieces[0][0]);
    let b = point_at(&curve, pieces[0][1]);
    assert!(a.distance(DVec2::new(-5.0, 0.0)) < 1e-9, "{a:?}");
    assert!(b.distance(DVec2::new(5.0, 0.0)) < 1e-9, "{b:?}");
    // A line that passes by is dropped.
    let away = paper_line(DVec2::new(-10.0, 6.0), DVec2::new(10.0, 6.0));
    assert!(inside_circle(&away, span, DVec2::ZERO, 5.0).is_empty());
}

#[test]
fn a_circle_crossing_the_detail_circle_keeps_the_arc_inside() {
    let tau = std::f64::consts::TAU;
    // A circle of radius 10 round (10, 0) and the detail circle of radius 10 round the
    // origin: they cross at (5, ±8.66), the part inside runs through (0, 0).
    let curve = r::Curve::Circle {
        frame: r::Frame {
            origin: [10.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
        },
        radius: 10.0,
    };
    let pieces = inside_circle(&curve, [0.0, tau], DVec2::ZERO, 10.0);
    let sweep: f64 = pieces.iter().map(|s| s[1] - s[0]).sum();
    assert!((sweep - tau / 3.0).abs() < 1e-9, "{pieces:?}");
    for span in &pieces {
        let mid = point_at(&curve, 0.5 * (span[0] + span[1]));
        assert!(mid.length() <= 10.0 + 1e-9, "{mid:?}");
    }
    // A circle wholly inside stays whole.
    let small = r::Curve::Circle {
        frame: r::Frame {
            origin: [1.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
        },
        radius: 2.0,
    };
    assert_eq!(
        inside_circle(&small, [0.0, tau], DVec2::ZERO, 10.0),
        vec![[0.0, tau]]
    );
}

/// The detail of the corner of the block at (0, 0) in the top view: a circle of 50 mm drawn
/// at 1:2.
fn corner_detail() -> ViewSpec {
    let frame = Orientation::Top.frame();
    let mut spec = ViewSpec::new(ViewKind::Detail, frame, DVec3::new(0.0, 0.0, 150.0), 0.5);
    spec.id = 2;
    spec.parent = 1;
    spec.hidden = false;
    spec.cut_origin = spec.anchor;
    spec.cut_ends = [spec.anchor, spec.anchor + frame.x * 50.0];
    spec.label = "A".into();
    spec
}

#[test]
fn a_detail_shows_only_what_lies_inside_its_circle() {
    let spec = corner_detail();
    let geometry = view_geometry(&[block_with_hole()], &spec, &|| false).unwrap();
    assert!(!geometry.visible.is_empty());
    // The two edges at the corner, 25 long on paper (50 mm at 1:2) from the circle's centre.
    let lines = lines_of(&geometry.visible);
    assert!(
        has_line(&lines, DVec2::ZERO, DVec2::new(25.0, 0.0)),
        "{lines:?}"
    );
    assert!(
        has_line(&lines, DVec2::ZERO, DVec2::new(0.0, 25.0)),
        "{lines:?}"
    );
    // Nothing reaches out of the circle, and the hole (far away) is not drawn.
    let (lo, hi) = geometry.extents.unwrap();
    assert!(
        lo.min_element() >= -25.0 - 1e-6 && hi.max_element() <= 25.0 + 1e-6,
        "{lo:?} {hi:?}"
    );
    assert!(
        lines
            .iter()
            .all(|(a, b)| a.length() <= 25.0 + 1e-6 && b.length() <= 25.0 + 1e-6),
        "{lines:?}"
    );
    assert!(geometry
        .visible
        .iter()
        .all(|e| !matches!(e, EntityType::Circle(_) | EntityType::Arc(_))));
    // The definition survives its XDATA.
    let back = ViewSpec::from_xdata(&spec.to_xdata()).unwrap();
    assert_eq!(back.kind, ViewKind::Detail);
    assert!(close(back.cut_ends[1], spec.cut_ends[1]));
    let (centre, radius) = detail_circle(&back);
    assert!(centre.length() < 1e-9 && (radius - 25.0).abs() < 1e-9);
}

#[test]
fn a_detail_cannot_be_taken_of_a_section_or_a_marking() {
    let mut spec = corner_detail();
    assert!(detail_parent(&spec).is_ok());
    for kind in [ViewKind::Section, ViewKind::Cut, ViewKind::Mark] {
        spec.kind = kind;
        assert!(detail_parent(&spec).is_err(), "{kind:?}");
    }
}

#[test]
fn viewdetail_circles_the_corner_and_places_it_twice_as_large() {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Text("T".into()));
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app)[0].clone();
    // The block's corner at (600, 400) is at (130, 170) on paper; a circle of 5 (50 mm).
    let _ = app.dispatch_command("VIEWDETAIL");
    let _ = app.feed_command(StepInput::EntityPick(
        base.handle,
        DVec3::new(100.0, 150.0, 0.0),
    ));
    let _ = app.feed_command(StepInput::Point(DVec3::new(130.0, 170.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(135.0, 170.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(220.0, 100.0, 0.0)));
    let placed = views(&app);
    let detail = placed
        .iter()
        .find(|v| v.spec.kind == ViewKind::Detail)
        .expect("detail view");
    let mark = placed
        .iter()
        .find(|v| v.spec.kind == ViewKind::Mark)
        .expect("detail mark");
    // Twice the parent's scale, labelled A, its mark on the parent.
    assert!((detail.spec.scale - 0.2).abs() < EPS);
    assert_eq!(detail.spec.label, "A");
    assert!(close(detail.spec.anchor, DVec3::new(600.0, 400.0, 150.0)));
    assert!(mark.at.distance(base.at) < EPS && mark.spec.section == detail.spec.id);
    let doc = &app.tabs[i].scene.session.document;
    let members: Vec<EntityType> = doc.entities_in_block(&detail.block).cloned().collect();
    assert!(members
        .iter()
        .any(|e| matches!(e, EntityType::Text(t) if t.value == "DETAIL A")));
    assert!(members
        .iter()
        .any(|e| matches!(e, EntityType::Text(t) if t.value == "SCALE 1 : 5")));
    // The border: a circle of 10 (50 mm at 1:5) round the insertion point.
    assert!(members.iter().any(|e| matches!(e,
        EntityType::Circle(c) if (c.radius - 10.0).abs() < 1e-9 && c.center.x.abs() < 1e-9)));
    let lines = lines_of(&members);
    assert!(
        has_line(&lines, DVec2::ZERO, DVec2::new(-10.0, 0.0)),
        "{lines:?}"
    );
    // On the parent: the circle (5 on its paper) and the letter.
    let marks: Vec<EntityType> = doc.entities_in_block(&mark.block).cloned().collect();
    assert!(marks.iter().any(|e| matches!(e,
        EntityType::Circle(c) if (c.radius - 5.0).abs() < 1e-9
            && (c.center.x - 30.0).abs() < 1e-9 && (c.center.y - 20.0).abs() < 1e-9)));
    assert!(marks
        .iter()
        .any(|e| matches!(e, EntityType::Text(t) if t.value == "A")));
    // A section after it takes the next letter; VIEWUPDATE draws the detail and its mark.
    assert_eq!(app.next_label(i, &views(&app)), "B");
    assert_eq!(app.update_drawing_views(i, true), Ok(3));
    let again = views(&app);
    assert!(again
        .iter()
        .any(|v| v.spec.kind == ViewKind::Mark && v.at.distance(base.at) < EPS));
}

#[test]
fn viewdetail_takes_a_typed_radius_and_scale() {
    let (mut app, _) = app_with_block();
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Text("O".into()));
    let _ = app.feed_command(StepInput::Text("T".into()));
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:10".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("X".into()));
    let base = views(&app)[0].clone();
    let _ = app.dispatch_command("VIEWDETAIL");
    let _ = app.feed_command(StepInput::EntityPick(
        base.handle,
        DVec3::new(100.0, 150.0, 0.0),
    ));
    // Round the hole (at the view's centre), radius 12 on paper, drawn at 1:2.
    let _ = app.feed_command(StepInput::Point(DVec3::new(100.0, 150.0, 0.0)));
    let _ = app.feed_command(StepInput::Text("12".into()));
    let _ = app.feed_command(StepInput::Text("S".into()));
    let _ = app.feed_command(StepInput::Text("1:2".into()));
    let _ = app.feed_command(StepInput::Point(DVec3::new(250.0, 150.0, 0.0)));
    let detail = views(&app)
        .into_iter()
        .find(|v| v.spec.kind == ViewKind::Detail)
        .expect("detail view");
    assert!((detail.spec.scale - 0.5).abs() < EPS);
    let (centre, radius) = detail_circle(&detail.spec);
    assert!(
        centre.length() < 1e-9 && (radius - 60.0).abs() < 1e-9,
        "{radius}"
    );
    // The hole (radius 100 mm) is 50 on paper at 1:2, whole inside the circle of 60.
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let round: f64 = doc
        .entities_in_block(&detail.block)
        .filter(|e| e.common().layer == LAYER_VISIBLE)
        .filter_map(|e| match e {
            EntityType::Circle(c) if (c.radius - 50.0).abs() < 1e-6 => Some(std::f64::consts::TAU),
            EntityType::Arc(a) if (a.radius - 50.0).abs() < 1e-6 => {
                Some((a.end_angle - a.start_angle).rem_euclid(std::f64::consts::TAU))
            }
            _ => None,
        })
        .sum();
    assert!((round - std::f64::consts::TAU).abs() < 1e-6, "{round}");
}

// ---- views worked out in the background --------------------------------------------------------

/// [`app_with_block`] with someone at the window, on its layout.
fn app_at_the_window() -> (OpenCADStudio, usize, Handle) {
    let (mut app, solid) = app_with_block();
    app.lifecycle.headless = false;
    app.control.automation_seen = false;
    let _ = app.on_layout_switch("Layout1".into());
    let i = app.active_tab;
    assert!(app.in_paper_space(i));
    (app, i, solid)
}

/// Let the jobs run and the window take their views, as its wake-ups do.
fn let_the_jobs_end(app: &mut OpenCADStudio) {
    let start = std::time::Instant::now();
    while !app.file_jobs.drawing_views.is_empty() {
        assert!(start.elapsed().as_secs() < 120, "the job never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = app.update(Message::Background(
            crate::ui::messages::BackgroundMsg::JobsPulse,
        ));
    }
}

fn command_name(app: &OpenCADStudio) -> Option<&'static str> {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .map(|command| command.name())
}

fn block_len(app: &OpenCADStudio, view: &PlacedView) -> usize {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .block_records
        .get(&view.block)
        .unwrap()
        .entity_handles
        .len()
}

#[test]
fn a_view_is_worked_out_in_the_background_and_then_placed() {
    // What the same view holds when it is drawn at once.
    let (mut at_once, _) = app_with_block();
    let _ = at_once.on_layout_switch("Layout1".into());
    let _ = at_once.dispatch_command("VIEWBASE");
    let _ = at_once.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let expected = views(&at_once).remove(0);

    let (mut app, i, _) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    // The click returned with nothing in the drawing yet; the command waits.
    assert!(views(&app).is_empty());
    assert_eq!(app.file_jobs.drawing_views.len(), 1);
    assert_eq!(command_name(&app), Some("VIEWBASE"));
    // A click or Enter while it waits changes nothing.
    let _ = app.feed_command(StepInput::Point(DVec3::new(10.0, 10.0, 0.0)));
    let _ = app.feed_command(StepInput::Enter);
    assert_eq!(command_name(&app), Some("VIEWBASE"));

    let_the_jobs_end(&mut app);
    let placed = views(&app);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].spec.fingerprint, expected.spec.fingerprint);
    assert_eq!(placed[0].at, expected.at);
    assert_eq!(block_len(&app, &placed[0]), block_len(&at_once, &expected));
    // It goes on to projected views, each worked out the same way.
    assert_eq!(command_name(&app), Some("VIEWPROJ"));
    let _ = app.feed_command(StepInput::Point(DVec3::new(200.0, 140.0, 0.0)));
    assert_eq!(views(&app).len(), 1);
    let_the_jobs_end(&mut app);
    assert_eq!(views(&app).len(), 2);
    assert_eq!(command_name(&app), Some("VIEWPROJ"));
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    app.finish_pending_history(i);
    // One undo step for each view.
    let undo = || Message::History(crate::ui::messages::HistoryMsg::Undo);
    let _ = app.update(undo());
    assert_eq!(views(&app).len(), 1);
    let _ = app.update(undo());
    assert!(views(&app).is_empty());
}

#[test]
fn a_section_and_its_cutting_line_come_in_together() {
    let (mut app, _, _) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let parent = views(&app)[0].handle;
    let _ = app.apply_cmd_result(hand_over(Request::Section {
        parent,
        a: DVec2::new(80.0, 100.0),
        b: DVec2::new(80.0, 180.0),
        at: DVec2::new(200.0, 140.0),
    }));
    assert_eq!(command_name(&app), Some("VIEWSECTION"));
    assert_eq!(views(&app).len(), 1);
    let_the_jobs_end(&mut app);
    let kinds: Vec<ViewKind> = views(&app).iter().map(|v| v.spec.kind).collect();
    assert!(kinds.contains(&ViewKind::Section) && kinds.contains(&ViewKind::Cut));
    assert_eq!(kinds.len(), 3);
    assert_eq!(command_name(&app), None);
}

#[test]
fn a_view_is_cancelled_however_its_command_ends() {
    // Esc, another command, UNDO.
    for ending in ["ESC", "LINE", "U"] {
        let (mut app, i, _) = app_at_the_window();
        let _ = app.dispatch_command("VIEWBASE");
        let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
        let cancelled = app.file_jobs.drawing_views[0].cancel_flag();
        assert!(!cancelled.load(std::sync::atomic::Ordering::Relaxed));
        let _ = match ending {
            "ESC" => {
                let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
                app.apply_cmd_result(result)
            }
            command => app.dispatch_command(command),
        };
        assert!(
            cancelled.load(std::sync::atomic::Ordering::Relaxed),
            "{ending}"
        );
        let _ = app.pump_drawing_views();
        assert!(app.file_jobs.drawing_views.is_empty(), "{ending}");
        assert!(views(&app).is_empty(), "{ending}");
    }
}

#[test]
fn a_view_whose_drawing_was_replaced_is_cancelled() {
    let (mut app, i, _) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let cancelled = app.file_jobs.drawing_views[0].cancel_flag();
    app.tabs[i].document_generation += 1;
    let _ = app.pump_drawing_views();
    assert!(app.file_jobs.drawing_views.is_empty());
    assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
    assert!(views(&app).is_empty());
}

#[test]
fn a_line_that_answers_its_own_prompts_gets_its_view_at_once() {
    let (mut app, _, _) = app_at_the_window();
    let _ = app.run_command_line("VIEWBASE S 1:10 80,140");
    assert!(app.file_jobs.drawing_views.is_empty());
    assert_eq!(views(&app).len(), 1);
    assert_eq!(app.fed_lines, 0);
}

/// Makes the solid of `app` a box `height` high, in model space.
fn change_the_model(app: &mut OpenCADStudio, i: usize, solid: Handle, height: f64) {
    let body = ocs_solid::model::make_box([0.0; 3], [600.0, 400.0, height]).unwrap();
    let mut entity = crate::app::model_ops::entity_with_boolean_body(
        EntityType::Solid3D(Box::new(document::entities::Solid3D::new())),
        &body,
    )
    .unwrap();
    entity.common_mut().handle = solid;
    entity.common_mut().owner_handle = app.tabs[i].scene.model_space_block_handle();
    app.push_undo_snapshot(i, "EDIT");
    app.tabs[i].scene.update_entity(entity);
    app.tabs[i].scene.models.solid_models.insert(solid, body);
    app.finish_pending_history(i);
}

#[test]
fn opening_a_layout_brings_its_views_up_to_date_in_the_background() {
    let (mut app, i, solid) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let before = views(&app)[0].spec.fingerprint;
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 500.0);

    let _ = app.on_layout_switch("Layout1".into());
    assert_eq!(app.file_jobs.drawing_views.len(), 1);
    assert_eq!(views(&app)[0].spec.fingerprint, before);
    // Opened again with the model as it is, the same update goes on.
    let running = app.file_jobs.drawing_views[0].cancel_flag();
    let _ = app.on_layout_switch("Model".into());
    let _ = app.on_layout_switch("Layout1".into());
    assert_eq!(app.file_jobs.drawing_views.len(), 1);
    assert!(!running.load(std::sync::atomic::Ordering::Relaxed));
    // The drawing does not change under a command.
    let _ = app.dispatch_command("LINE");
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = app.pump_drawing_views();
    }
    assert_eq!(app.file_jobs.drawing_views.len(), 1);
    assert_eq!(views(&app)[0].spec.fingerprint, before);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let_the_jobs_end(&mut app);
    let after = views(&app)[0].spec.fingerprint;
    assert_ne!(after, before);
    assert_eq!(after, fingerprint(&app.model_solids(i, &[])));
    // Nothing is left to do when the layout opens next.
    let _ = app.on_layout_switch("Model".into());
    let _ = app.on_layout_switch("Layout1".into());
    assert!(app.file_jobs.drawing_views.is_empty());
}

#[test]
fn a_model_edited_during_an_update_is_compared_again() {
    let (mut app, i, solid) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 500.0);
    let _ = app.on_layout_switch("Layout1".into());
    // The model changes while the views of the old one are being drawn.
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 700.0);
    let_the_jobs_end(&mut app);
    let now = fingerprint(&app.model_solids(i, &[]));
    assert_ne!(views(&app)[0].spec.fingerprint, now);
    let _ = app.on_layout_switch("Layout1".into());
    let_the_jobs_end(&mut app);
    assert_eq!(views(&app)[0].spec.fingerprint, now);
}

#[test]
fn an_update_ends_when_its_views_are_undone() {
    let (mut app, i, solid) = app_at_the_window();
    // The model changes in a step of its own, before the view.
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 500.0);
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    app.finish_pending_history(i);
    app.tabs[i].drawing_views_seen = None;
    let _ = app.on_layout_switch("Layout1".into());
    let running = app.file_jobs.drawing_views[0].cancel_flag();
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(views(&app).is_empty());
    let _ = app.pump_drawing_views();
    assert!(running.load(std::sync::atomic::Ordering::Relaxed));
    assert!(app.file_jobs.drawing_views.is_empty());
    assert!(app.tabs[i].drawing_views_update.is_none());
}

#[test]
fn a_newer_update_replaces_the_one_that_runs() {
    let (mut app, i, solid) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 500.0);
    let _ = app.on_layout_switch("Layout1".into());
    let first = app.file_jobs.drawing_views[0].cancel_flag();
    // The model changes again: the first update would draw a model that is gone.
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 700.0);
    let _ = app.on_layout_switch("Layout1".into());
    assert!(first.load(std::sync::atomic::Ordering::Relaxed));
    // So does VIEWUPDATE, which draws every view.
    let second = app.file_jobs.drawing_views.last().unwrap().cancel_flag();
    let _ = app.dispatch_command("VIEWUPDATE");
    assert!(second.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(command_name(&app), Some("VIEWUPDATE"));
    let_the_jobs_end(&mut app);
    assert_eq!(command_name(&app), None);
    assert_eq!(
        views(&app)[0].spec.fingerprint,
        fingerprint(&app.model_solids(i, &[]))
    );
}

#[test]
fn a_plot_waits_for_the_views_being_brought_up_to_date() {
    let (mut app, i, solid) = app_at_the_window();
    let _ = app.dispatch_command("VIEWBASE");
    let _ = app.feed_command(StepInput::Point(DVec3::new(80.0, 140.0, 0.0)));
    let_the_jobs_end(&mut app);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    let _ = app.on_layout_switch("Model".into());
    change_the_model(&mut app, i, solid, 500.0);
    let _ = app.on_layout_switch("Layout1".into());
    app.finish_drawing_views_before("ZOOM E");
    assert!(app.tabs[i].drawing_views_update.is_some());
    app.finish_drawing_views_before("-PLOT");
    assert!(app.tabs[i].drawing_views_update.is_none());
    assert_eq!(
        views(&app)[0].spec.fingerprint,
        fingerprint(&app.model_solids(i, &[]))
    );
    let _ = app.pump_drawing_views();
    assert!(app.file_jobs.drawing_views.is_empty());
}
