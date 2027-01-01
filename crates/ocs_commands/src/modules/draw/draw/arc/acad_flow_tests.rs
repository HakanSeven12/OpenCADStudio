use super::*;

fn keywords(cmd: &ArcCommand) -> Vec<String> {
    cmd.options().into_iter().map(|o| o.keyword).collect()
}

fn p(x: f64, y: f64) -> DVec3 {
    DVec3::new(x, y, 0.0)
}

fn committed_arc(res: CmdResult) -> CadArc {
    match res {
        CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Arc(a))) => a,
        _ => panic!("expected a committed arc"),
    }
}

#[test]
fn prompts_follow_compatible_keywords() {
    let mut cmd = ArcCommand::new();
    assert_eq!(keywords(&cmd), ["C"]);
    cmd.on_point(p(0.0, 0.0));
    assert_eq!(keywords(&cmd), ["C", "E"]);
    assert!(matches!(cmd.on_text_input("C"), Some(CmdResult::NeedPoint)));
    assert!(keywords(&cmd).is_empty(), "centre pick has no keywords");
    cmd.on_point(p(5.0, 0.0));
    assert_eq!(keywords(&cmd), ["A", "L"]);

    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_text_input("E");
    cmd.on_point(p(10.0, 0.0));
    assert_eq!(keywords(&cmd), ["A", "D", "R"]);
}

#[test]
fn three_points_make_an_arc() {
    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_point(p(5.0, 5.0));
    let arc = committed_arc(cmd.on_point(p(10.0, 0.0)));
    assert!((arc.radius - 5.0).abs() < 1e-9);
    assert!((arc.center.x - 5.0).abs() < 1e-9 && arc.center.y.abs() < 1e-9);
}

#[test]
fn center_first_then_start_and_end() {
    let mut cmd = ArcCommand::new();
    cmd.on_text_input("C");
    cmd.on_point(p(5.0, 0.0));
    cmd.on_point(p(10.0, 0.0));
    assert_eq!(keywords(&cmd), ["A", "L"]);
    let arc = committed_arc(cmd.on_point(p(5.0, 10.0)));
    assert!((arc.radius - 5.0).abs() < 1e-9);
    assert!(arc.start_angle.abs() < 1e-9);
    assert!((arc.end_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
}

#[test]
fn start_center_angle_and_chord_length_typed() {
    let mut cmd = ArcCommand::new();
    cmd.on_point(p(10.0, 0.0));
    cmd.on_text_input("C");
    cmd.on_point(p(5.0, 0.0));
    cmd.on_text_input("A");
    let arc = committed_arc(cmd.on_text_input("90").expect("angle consumed"));
    assert!((arc.end_angle - arc.start_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

    let mut cmd = ArcCommand::new();
    cmd.on_point(p(10.0, 0.0));
    cmd.on_text_input("C");
    cmd.on_point(p(5.0, 0.0));
    cmd.on_text_input("L");
    // Chord 10 on radius 5: a semicircle.
    let arc = committed_arc(cmd.on_text_input("10").expect("length consumed"));
    assert!((arc.end_angle - arc.start_angle - std::f64::consts::PI).abs() < 1e-9);
}

#[test]
fn start_end_then_radius_direction_and_angle() {
    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_text_input("E");
    cmd.on_point(p(10.0, 0.0));
    cmd.on_text_input("R");
    let arc = committed_arc(cmd.on_text_input("5").expect("radius consumed"));
    assert!((arc.radius - 5.0).abs() < 1e-9);

    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_text_input("E");
    cmd.on_point(p(10.0, 0.0));
    cmd.on_text_input("D");
    // Tangent straight up at the start: a semicircle over the chord.
    let arc = committed_arc(cmd.on_text_input("90").expect("direction consumed"));
    assert!((arc.radius - 5.0).abs() < 1e-6);

    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_text_input("E");
    cmd.on_point(p(10.0, 0.0));
    cmd.on_text_input("A");
    let arc = committed_arc(cmd.on_text_input("180").expect("angle consumed"));
    assert!((arc.radius - 5.0).abs() < 1e-6);

    // Centre pick after start / end.
    let mut cmd = ArcCommand::new();
    cmd.on_point(p(0.0, 0.0));
    cmd.on_text_input("E");
    cmd.on_point(p(10.0, 0.0));
    let arc = committed_arc(cmd.on_point(p(5.0, 0.0)));
    assert!((arc.radius - 5.0).abs() < 1e-9);
}

#[test]
fn enter_at_start_continues_from_last_entity() {
    let mut cmd = ArcCommand::new();
    assert!(matches!(cmd.on_enter(), CmdResult::Dispatch(c) if c == "ARC_CONT"));
}

#[test]
fn arc_3p_fluid_tangent_between_two_circles() {
    let mut cmd = Arc3PCommand::new();
    let c1 = TangentObject::Circle {
        center: DVec3::new(-20.0, 0.0, 0.0),
        radius: 10.0,
    };
    let c2 = TangentObject::Circle {
        center: DVec3::new(20.0, 0.0, 0.0),
        radius: 10.0,
    };
    // Pick 1: Tangent on circle 1
    let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-20.0, 10.0, 0.0), Some(c1)));
    assert!(matches!(r1, Some(CmdResult::NeedPoint)));

    // Pick 2: Middle pass-through point
    let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 10.0, 0.0), None));
    assert!(matches!(r2, Some(CmdResult::NeedPoint)));

    // Live preview with tangent on circle 2
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(20.0, 10.0, 0.0), Some(c2));
    assert!(!preview.is_empty(), "Live preview should generate arc wire");

    // Pick 3: Tangent on circle 2
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(20.0, 10.0, 0.0), Some(c2)));
    let arc = committed_arc(r3.expect("command completed"));
    // The arc must pass through (0, 10)
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    let dist_to_mid = (center - DVec3::new(0.0, 10.0, 0.0)).length();
    assert!((dist_to_mid - arc.radius).abs() < 1e-3);
    // The arc must be tangent to c1: |center - c1.center| = |arc.radius +- 10|
    let dist_to_c1 = (center - DVec3::new(-20.0, 0.0, 0.0)).length();
    assert!(
        (dist_to_c1 - (arc.radius + 10.0)).abs() < 1e-3
            || (dist_to_c1 - (arc.radius - 10.0).abs()).abs() < 1e-3
    );
}

#[test]
fn arc_3p_fluid_tangent_to_one_circle_and_two_points() {
    let mut cmd = Arc3PCommand::new();
    let c1 = TangentObject::Circle {
        center: DVec3::new(0.0, 0.0, 0.0),
        radius: 10.0,
    };
    // Pick 1: Point 1
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 20.0, 0.0), None));
    // Pick 2: Point 2
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(20.0, 20.0, 0.0), None));
    // Pick 3: Tangent on circle 1
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 10.0, 0.0), Some(c1)));
    let arc = committed_arc(r3.expect("command completed"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    // Passes through p1 and p2
    assert!(((center - DVec3::new(0.0, 20.0, 0.0)).length() - arc.radius).abs() < 1e-3);
    assert!(((center - DVec3::new(20.0, 20.0, 0.0)).length() - arc.radius).abs() < 1e-3);
}

#[test]
fn arc_3p_fluid_tangent_ellipse_and_circle() {
    let mut cmd = Arc3PCommand::new();
    let e1 = TangentObject::Ellipse {
        center: DVec3::new(-30.0, 0.0, 0.0),
        major_axis: DVec3::new(20.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    let c2 = TangentObject::Circle {
        center: DVec3::new(30.0, 0.0, 0.0),
        radius: 10.0,
    };

    // Pick 1: Tangent on Ellipse 1
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
    // Pick 2: Middle point
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
    // Live preview with tangent on circle 2
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2));
    assert!(!preview.is_empty());
    // Pick 3: Tangent on circle 2
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
    let arc = committed_arc(r3.expect("command completed"));

    // Verify the arc's start point lies exactly on the ellipse!
    let arc_start = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );

    // One of the endpoints must lie on the ellipse (x/20)^2 + (y/10)^2 = 1 (relative to center -30,0)
    let check_on_ellipse = |pt: DVec3| {
        let dx = pt.x - (-30.0);
        let dy = pt.y - 0.0;
        ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
    };
    let d_start = check_on_ellipse(arc_start);
    let d_end = check_on_ellipse(arc_end);
    assert!(
        d_start < 1e-3 || d_end < 1e-3,
        "One arc endpoint must lie on the ellipse: d_start={d_start}, d_end={d_end}"
    );
}

#[test]
fn arc_3p_fluid_tangent_ellipse_two_points_wrong_click_point() {
    let mut cmd = Arc3PCommand::new();
    let e1 = TangentObject::Ellipse {
        center: DVec3::new(0.0, 0.0, 0.0),
        major_axis: DVec3::new(20.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    // Point 1 and Point 2
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 30.0, 0.0), None));
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 30.0, 0.0), None));

    // Pick 3: Tangent on Ellipse 1 at the "wrong" place (e.g. bottom vertex (0, -10))
    // The real tangent solution closest to the points is near the top (0, 10).
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, -10.0, 0.0), Some(e1)));
    let arc = committed_arc(r3.expect("command should find valid tangent arc"));

    // Verify the arc endpoints or contact point is tangent to the ellipse
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    // Must pass through p1 and p2
    assert!(((center - DVec3::new(-30.0, 30.0, 0.0)).length() - arc.radius).abs() < 1e-3);
    assert!(((center - DVec3::new(30.0, 30.0, 0.0)).length() - arc.radius).abs() < 1e-3);

    // One of the arc endpoints must touch the ellipse (x/20)^2 + (y/10)^2 = 1
    let arc_start = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );
    let check_on_ellipse =
        |pt: DVec3| ((pt.x / 20.0).powi(2) + (pt.y / 10.0).powi(2) - 1.0).abs();
    let d_start = check_on_ellipse(arc_start);
    let d_end = check_on_ellipse(arc_end);
    assert!(
        d_start < 1e-3 || d_end < 1e-3,
        "Arc must terminate exactly on ellipse: d_start={d_start}, d_end={d_end}"
    );
}

#[test]
fn arc_3p_fluid_tangent_ellipse_and_circle_arbitrary_click() {
    let mut cmd = Arc3PCommand::new();
    let e1 = TangentObject::Ellipse {
        center: DVec3::new(-30.0, 0.0, 0.0),
        major_axis: DVec3::new(20.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    let c2 = TangentObject::Circle {
        center: DVec3::new(30.0, 0.0, 0.0),
        radius: 10.0,
    };

    // Pick 1: User clicks on the FAR side of the ellipse (-50, 0)
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-50.0, 0.0, 0.0), Some(e1)));
    // Pick 2: Middle point (0, 15)
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
    // Pick 3: Circle (30, 10)
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
    let arc = committed_arc(r3.expect("must find closest valid tangent arc"));

    let arc_start = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );
    let check_on_ellipse = |pt: DVec3| {
        let dx = pt.x - (-30.0);
        let dy = pt.y - 0.0;
        ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
    };
    let d_start = check_on_ellipse(arc_start);
    let d_end = check_on_ellipse(arc_end);
    assert!(
        d_start < 1e-3 || d_end < 1e-3,
        "Arc must terminate exactly on ellipse: d_start={d_start}, d_end={d_end}"
    );
}

#[test]
fn arc_3p_fluid_tangent_two_tangents_then_point_all_endpoints_tangent() {
    let mut cmd = Arc3PCommand::new();
    let e1 = TangentObject::Ellipse {
        center: DVec3::new(-30.0, 0.0, 0.0),
        major_axis: DVec3::new(20.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    let c2 = TangentObject::Circle {
        center: DVec3::new(30.0, 0.0, 0.0),
        radius: 10.0,
    };

    // Pick 1: Tangent on Ellipse 1
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
    // Pick 2: Tangent on Circle 2
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
    // Pick 3: Point in between (0, 15)
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
    let arc = committed_arc(r3.expect("command completed"));

    let arc_start = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );

    let check_on_ellipse = |pt: DVec3| {
        let dx = pt.x - (-30.0);
        let dy = pt.y - 0.0;
        ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
    };
    let check_on_circle = |pt: DVec3| ((pt - DVec3::new(30.0, 0.0, 0.0)).length() - 10.0).abs();

    // BOTH endpoints must be tangent: one on ellipse 1, one on circle 2!
    let start_on_e1 = check_on_ellipse(arc_start) < 1e-3;
    let end_on_e1 = check_on_ellipse(arc_end) < 1e-3;
    let start_on_c2 = check_on_circle(arc_start) < 1e-3;
    let end_on_c2 = check_on_circle(arc_end) < 1e-3;

    assert!(
        (start_on_e1 && end_on_c2) || (start_on_c2 && end_on_e1),
        "Both arc endpoints must terminate tangentially on the respective curves! start: {arc_start:?}, end: {arc_end:?}"
    );
}

#[test]
fn arc_3p_fluid_tangent_two_ellipses() {
    let mut cmd = Arc3PCommand::new();
    let e1 = TangentObject::Ellipse {
        center: DVec3::new(-30.0, 0.0, 0.0),
        major_axis: DVec3::new(20.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    let e2 = TangentObject::Ellipse {
        center: DVec3::new(30.0, 0.0, 0.0),
        major_axis: DVec3::new(15.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.6,
    };

    // Pick 1: Tangent on Ellipse 1
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
    // Pick 2: Tangent on Ellipse 2
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 9.0, 0.0), Some(e2)));
    // Pick 3: Point in between (0, 15)
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
    let arc = committed_arc(r3.expect("command completed for two ellipses"));

    let arc_start = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let arc_end = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );

    let check_on_e1 = |pt: DVec3| {
        let dx = pt.x - (-30.0);
        let dy = pt.y - 0.0;
        ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
    };
    let check_on_e2 = |pt: DVec3| {
        let dx = pt.x - 30.0;
        let dy = pt.y - 0.0;
        ((dx / 15.0).powi(2) + (dy / 9.0).powi(2) - 1.0).abs()
    };

    let start_on_e1 = check_on_e1(arc_start) < 1e-3;
    let end_on_e1 = check_on_e1(arc_end) < 1e-3;
    let start_on_e2 = check_on_e2(arc_start) < 1e-3;
    let end_on_e2 = check_on_e2(arc_end) < 1e-3;

    assert!(
        (start_on_e1 && end_on_e2) || (start_on_e2 && end_on_e1),
        "Both endpoints must terminate tangentially on the respective ellipses! start: {arc_start:?}, end: {arc_end:?}"
    );
}

#[test]
fn arc_cont_tangent_to_circle() {
    let s = DVec3::new(0.0, 0.0, 0.0);
    let tangent = DVec3::new(1.0, 0.0, 0.0);
    let mut cmd = ArcContCommand::new(s, tangent);

    let circle = TangentObject::Circle {
        center: DVec3::new(10.0, 10.0, 0.0),
        radius: 4.0,
    };

    let hit = DVec3::new(10.0, 6.0, 0.0);
    let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(circle)));
    let arc = committed_arc(result.expect("arc cont command completed with tangent circle"));

    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    let start_pt = DVec3::new(
        arc.center.x + arc.radius * arc.start_angle.cos(),
        arc.center.y + arc.radius * arc.start_angle.sin(),
        0.0,
    );
    let end_pt = DVec3::new(
        arc.center.x + arc.radius * arc.end_angle.cos(),
        arc.center.y + arc.radius * arc.end_angle.sin(),
        0.0,
    );
    assert!(start_pt.distance(s) < 1e-3 || end_pt.distance(s) < 1e-3);

    let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
    let circle_center = DVec3::new(10.0, 10.0, 0.0);
    assert!(
        (resolved.distance(circle_center) - 4.0).abs() < 1e-3,
        "resolved point must be on circle circumference"
    );

    let center_dist = center.distance(circle_center);
    let is_ext_tangent = (center_dist - (arc.radius + 4.0)).abs() < 1e-3;
    let is_int_tangent = (center_dist - (arc.radius - 4.0).abs()).abs() < 1e-3;
    assert!(
        is_ext_tangent || is_int_tangent,
        "Arc must be tangent to circle: center_dist={center_dist}, arc.radius={}",
        arc.radius
    );
}

#[test]
fn arc_cont_tangent_to_line() {
    let s = DVec3::new(0.0, 0.0, 0.0);
    let tangent = DVec3::new(1.0, 0.0, 0.0);
    let mut cmd = ArcContCommand::new(s, tangent);

    let line = TangentObject::Line {
        p1: DVec3::new(-5.0, 10.0, 0.0),
        p2: DVec3::new(15.0, 10.0, 0.0),
    };

    let hit = DVec3::new(10.0, 10.0, 0.0);
    let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(line)));
    let arc = committed_arc(result.expect("arc cont completed with tangent line"));

    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    assert!(((center.y - 10.0).abs() - arc.radius).abs() < 1e-3);

    let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
    assert!(
        (resolved.y - 10.0).abs() < 1e-3,
        "resolved point must lie on the line"
    );
}

#[test]
fn arc_cont_tangent_to_ellipse() {
    let s = DVec3::new(0.0, 0.0, 0.0);
    let tangent = DVec3::new(1.0, 0.0, 0.0);
    let mut cmd = ArcContCommand::new(s, tangent);

    let ell = TangentObject::Ellipse {
        center: DVec3::new(20.0, 10.0, 0.0),
        major_axis: DVec3::new(10.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };

    let hit = DVec3::new(15.0, 10.0, 0.0);
    let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(ell)));
    let _arc = committed_arc(result.expect("arc cont completed with tangent ellipse"));

    let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
    let dx = (resolved.x - 20.0) / 10.0;
    let dy = (resolved.y - 10.0) / 5.0;
    assert!(
        (dx * dx + dy * dy - 1.0).abs() < 1e-3,
        "resolved point must lie on ellipse"
    );
}

#[test]
fn arc_3p_fluid_tangent_start_from_line() {
    let mut cmd = Arc3PCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };

    // Pick 1: Tangent on line y = 0
    let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
    assert!(matches!(r1, Some(CmdResult::NeedPoint)));

    // Pick 2: Pass-through point
    let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
    assert!(matches!(r2, Some(CmdResult::NeedPoint)));

    // Live preview at (2, 2, 0)
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(2.0, 2.0, 0.0), None);
    assert!(!preview.is_empty(), "Live preview must generate arc wire");
    assert!(
        preview[0]
            .tangent_geoms
            .iter()
            .any(|g| matches!(g, TangentGeom::Arc { .. })),
        "Preview must produce an analytical arc geometry"
    );

    // Pick 3: Second pass-through point
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));
    let arc = committed_arc(r3.expect("command completed"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

    // Expected center: (1.0, 1.25, 0.0), radius: 1.25
    assert!((center.x - 1.0).abs() < 1e-3);
    assert!((center.y - 1.25).abs() < 1e-3);
    assert!((arc.radius - 1.25).abs() < 1e-3);

    // Tangent to y = 0 line
    assert!((center.y.abs() - arc.radius).abs() < 1e-3);
    // Passes through (0, 2) and (2, 2)
    assert!(((center - DVec3::new(0.0, 2.0, 0.0)).length() - arc.radius).abs() < 1e-3);
    assert!(((center - DVec3::new(2.0, 2.0, 0.0)).length() - arc.radius).abs() < 1e-3);
}

#[test]
fn arc_3p_fluid_tangent_end_at_line() {
    let mut cmd = Arc3PCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };

    // Pick 1: Point 1
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
    // Pick 2: Point 2
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));

    // Preview with tangent snap on line
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line));
    assert!(!preview.is_empty(), "Live preview must generate arc wire");
    assert!(
        preview[0]
            .tangent_geoms
            .iter()
            .any(|g| matches!(g, TangentGeom::Arc { .. })),
        "Preview must produce an analytical arc geometry"
    );

    // Pick 3: Tangent on line
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
    let arc = committed_arc(r3.expect("command completed"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

    assert!((center.x - 1.0).abs() < 1e-3);
    assert!((center.y - 1.25).abs() < 1e-3);
    assert!((arc.radius - 1.25).abs() < 1e-3);
}

#[test]
fn arc_command_start_from_tangent_line() {
    let mut cmd = ArcCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };

    // Pick 1: Tangent snap to line
    let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
    assert!(matches!(r1, Some(CmdResult::NeedPoint)));

    // Pick 2: Point
    let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
    assert!(matches!(r2, Some(CmdResult::NeedPoint)));

    // Move to Pick 3: Live preview should show curved arc wire, NOT fallback straight line
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(2.0, 2.0, 0.0), None);
    assert!(!preview.is_empty(), "Live preview must exist");
    assert!(
        preview[0]
            .tangent_geoms
            .iter()
            .any(|g| matches!(g, TangentGeom::Arc { .. })),
        "Preview must produce an arc, not a straight fallback line"
    );

    // Pick 3: Point -> Must commit CadArc!
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));
    let arc = committed_arc(r3.expect("arc command must commit"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    assert!((center.y.abs() - arc.radius).abs() < 1e-3);
}

#[test]
fn arc_command_end_at_tangent_line() {
    let mut cmd = ArcCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };

    // Pick 1: Point
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
    // Pick 2: Point
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));

    // Preview with tangent on line
    let preview = cmd.on_preview_wires_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line));
    assert!(!preview.is_empty());
    assert!(
        preview[0]
            .tangent_geoms
            .iter()
            .any(|g| matches!(g, TangentGeom::Arc { .. })),
        "Preview must produce an arc, not a straight fallback line"
    );

    // Pick 3: Tangent on line -> commits CadArc!
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
    let arc = committed_arc(r3.expect("arc command must commit"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    assert!((center.y.abs() - arc.radius).abs() < 1e-3);
}

#[test]
fn arc_3p_fluid_tangent_two_lines_and_point() {
    let mut cmd = Arc3PCommand::new();
    let line1 = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };
    let line2 = TangentObject::Line {
        p1: DVec3::new(0.0, -10.0, 0.0),
        p2: DVec3::new(0.0, 10.0, 0.0),
    };

    // Pick 1: Tangent on Line 1 (y = 0)
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 0.0, 0.0), Some(line1)));
    // Pick 2: Point in first quadrant
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(
        DVec3::new(1.0 - (0.5_f64).sqrt(), 1.0 - (0.5_f64).sqrt(), 0.0),
        None,
    ));
    // Pick 3: Tangent on Line 2 (x = 0)
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), Some(line2)));
    let arc = committed_arc(r3.expect("two-line arc command must commit"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

    // Center should be equidistant to both lines (x = y = radius)
    assert!((center.x.abs() - arc.radius).abs() < 1e-3);
    assert!((center.y.abs() - arc.radius).abs() < 1e-3);
}

#[test]
fn arc_3p_fluid_tangent_line_and_circle() {
    let mut cmd = Arc3PCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-20.0, 0.0, 0.0),
        p2: DVec3::new(20.0, 0.0, 0.0),
    };
    let circle = TangentObject::Circle {
        center: DVec3::new(0.0, 10.0, 0.0),
        radius: 2.0,
    };

    // Pick 1: Tangent on line
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 0.0, 0.0), Some(line)));
    // Pick 2: Middle point
    cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(3.0, 4.0, 0.0), None));
    // Pick 3: Tangent on circle
    let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 8.0, 0.0), Some(circle)));
    let arc = committed_arc(r3.expect("line and circle arc must commit"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

    // Distance from center to line must equal radius
    assert!((center.y.abs() - arc.radius).abs() < 1e-3);
    // Distance from center to circle must equal radius +- circle.radius
    let dist_to_circle = center.distance(DVec3::new(0.0, 10.0, 0.0));
    assert!(
        (dist_to_circle - (arc.radius + 2.0)).abs() < 1e-3
            || (dist_to_circle - (arc.radius - 2.0).abs()).abs() < 1e-3
    );
}

#[test]
fn arc_commands_enable_tangent_to_lines() {
    let mut arc = ArcCommand::new();
    assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));
    let line = TangentObject::Line {
        p1: DVec3::new(-10.0, 0.0, 0.0),
        p2: DVec3::new(10.0, 0.0, 0.0),
    };
    assert!(matches!(
        arc.on_point_with_deferred(DVec3::new(0.0, 0.0, 0.0), Some(line), None),
        Some(CmdResult::NeedPoint)
    ));
    assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));
    assert!(matches!(
        arc.on_point_with_deferred(DVec3::new(2.0, 2.0, 0.0), None, None),
        Some(CmdResult::NeedPoint)
    ));
    assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));

    let mut arc_center = ArcCommand::new();
    let _ = arc_center.on_text_input("C");
    assert!(!arc_center.tangent_input().is_some_and(|t| t.tangent_to_lines()));

    let arc_3p = Arc3PCommand::new();
    assert!(arc_3p.tangent_input().is_some_and(|t| t.tangent_to_lines()));

    let arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
    assert!(arc_cont.tangent_input().is_some_and(|t| t.tangent_to_lines()));
}

#[test]
fn arc_command_deferred_dispatch_line_and_ellipse_tangency() {
    let mut cmd = ArcCommand::new();
    let line = TangentObject::Line {
        p1: DVec3::new(-20.0, 0.0, 0.0),
        p2: DVec3::new(20.0, 0.0, 0.0),
    };
    let ellipse = TangentObject::Ellipse {
        center: DVec3::new(0.0, 12.0, 0.0),
        major_axis: DVec3::new(4.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5, // semi-minor = 2.0 -> bottom point at (0, 10, 0)
    };

    // Pick 1: regular Tangent snap on line (deferred: None, matching Snapper::snap)
    let r1 = cmd.on_point_with_deferred(DVec3::new(0.0, 0.0, 0.0), Some(line), None);
    assert!(matches!(r1, Some(CmdResult::NeedPoint)));

    // Pick 2: plain point (no tangent, no deferred)
    let r2 = cmd.on_point_with_deferred(DVec3::new(4.0, 5.0, 0.0), None, None);
    assert!(matches!(r2, Some(CmdResult::NeedPoint)));

    // Live preview on Pick 3 with direct Tangent snap on ellipse (deferred: None)
    let preview =
        cmd.on_preview_wires_with_deferred(DVec3::new(0.0, 10.0, 0.0), Some(ellipse), None);
    assert!(
        preview
            .iter()
            .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
        "Live preview via on_preview_wires_with_deferred must emit an arc wire"
    );

    // Pick 3: commit via on_point_with_deferred (deferred: None)
    let r3 = cmd.on_point_with_deferred(DVec3::new(0.0, 10.0, 0.0), Some(ellipse), None);
    let arc = committed_arc(r3.expect("arc command must commit via on_point_with_deferred"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    assert!(
        (center.y.abs() - arc.radius).abs() < 1e-3,
        "arc must be tangent to y=0 line: center={center:?}, r={}",
        arc.radius
    );
}

#[test]
fn arc_3p_deferred_dispatch_with_deferred_pick_and_direct_tangent() {
    let mut cmd = Arc3PCommand::new();
    let deferred_circle = crate::snap::DeferredPick {
        mode: crate::snap::DeferredMode::Tangent,
        curve: crate::snap::DeferredCurve::Circle {
            center: DVec3::new(-10.0, 0.0, 0.0),
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            radius: 4.0,
        },
        at: DVec3::new(-6.0, 0.0, 0.0),
    };
    let circle2 = TangentObject::Circle {
        center: DVec3::new(10.0, 0.0, 0.0),
        radius: 4.0,
    };

    // Pick 1: DeferredPick with tangent=None should convert curve to TangentObject
    let r1 = cmd.on_point_with_deferred(deferred_circle.at, None, Some(deferred_circle));
    assert!(matches!(r1, Some(CmdResult::NeedPoint)));
    // Pick 2: plain point
    let r2 = cmd.on_point_with_deferred(DVec3::new(0.0, 6.0, 0.0), None, None);
    assert!(matches!(r2, Some(CmdResult::NeedPoint)));
    // Preview + Pick 3: direct TangentObject with deferred=None
    let preview =
        cmd.on_preview_wires_with_deferred(DVec3::new(6.0, 0.0, 0.0), Some(circle2), None);
    assert!(
        preview
            .iter()
            .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
        "Arc3P live preview via on_preview_wires_with_deferred must emit an arc wire"
    );
    let r3 = cmd.on_point_with_deferred(DVec3::new(6.0, 0.0, 0.0), Some(circle2), None);
    let arc = committed_arc(r3.expect("Arc3P must commit via on_point_with_deferred"));
    let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
    let d1 = center.distance(DVec3::new(-10.0, 0.0, 0.0));
    let d2 = center.distance(DVec3::new(10.0, 0.0, 0.0));
    assert!(
        (d1 - (arc.radius + 4.0)).abs() < 1e-2 || (d1 - (arc.radius - 4.0).abs()).abs() < 1e-2
    );
    assert!(
        (d2 - (arc.radius + 4.0)).abs() < 1e-2 || (d2 - (arc.radius - 4.0).abs()).abs() < 1e-2
    );
}

#[test]
fn arc_cont_deferred_dispatch_tangent_to_line_and_circle() {
    // Tangent to line y = 10 from origin with horizontal start tangent (+X)
    let mut cmd = ArcContCommand::new(DVec3::ZERO, DVec3::X);
    let line = TangentObject::Line {
        p1: DVec3::new(-20.0, 10.0, 0.0),
        p2: DVec3::new(20.0, 10.0, 0.0),
    };
    let preview =
        cmd.on_preview_wires_with_deferred(DVec3::new(4.0, 10.0, 0.0), Some(line), None);
    assert!(
        preview
            .iter()
            .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
        "ArcCont live preview via on_preview_wires_with_deferred must emit an arc wire"
    );
    let res = cmd.on_point_with_deferred(DVec3::new(4.0, 10.0, 0.0), Some(line), None);
    let arc = committed_arc(res.expect("ArcCont must commit via on_point_with_deferred"));
    assert!((arc.radius - 5.0).abs() < 1e-3, "expected R=5, got {}", arc.radius);
    assert!(
        (arc.center.y - 5.0).abs() < 1e-3,
        "expected center y=5, got {}",
        arc.center.y
    );
    let resolved = cmd
        .point_step_details()
        .and_then(|d| d.resolved_anchor())
        .expect("ArcCont must report resolved tangent endpoint");
    assert!((resolved.y - 10.0).abs() < 1e-3);
}

#[test]
fn solve_ellipse_ppc_finds_symmetric_top_and_bottom_solutions() {
    let ell = Ellipse2D::new(DVec2::ZERO, DVec2::new(10.0, 0.0), 1.0, 0.5);
    // Exact symmetric chord: perpendicular bisector is vertical (x = 0),
    // parallel to the ellipse normal at top (0, 5) and bottom (0, -5).
    for (p1, p2) in [
        (DVec2::new(-15.0, 0.0), DVec2::new(15.0, 0.0)),
        (DVec2::new(-14.8, 0.0), DVec2::new(15.0, 0.0)),
    ] {
        let top = solve_ellipse_ppc(&ell, p1, p2, DVec2::new(0.0, 5.0))
            .expect("top tangent solution must exist");
        assert!(
            top.y > 4.8,
            "hint on top must pick top solution, got {top:?} for chord {p1:?}..{p2:?}"
        );
        let bottom = solve_ellipse_ppc(&ell, p1, p2, DVec2::new(0.0, -5.0))
            .expect("bottom tangent solution must exist");
        assert!(
            bottom.y < -4.8,
            "hint on bottom must pick bottom solution, got {bottom:?} for chord {p1:?}..{p2:?}"
        );
    }
}

#[test]
fn solve_tangent_continue_ellipse_finds_symmetric_top_and_bottom_solutions() {
    let plane = WorkingPlane::default();
    for cx in [0.0, 0.2] {
        let ell = TangentObject::Ellipse {
            center: DVec3::new(cx, 10.0, 0.0),
            major_axis: DVec3::new(6.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5, // semi-minor = 3 -> bottom y=7, top y=13
        };
        let (_, r_top, _, _, tgt_top) = solve_tangent_continue(
            DVec3::ZERO,
            DVec3::X,
            ell,
            DVec3::new(cx, 13.0, 0.0),
            false,
            plane,
        )
        .expect("top tangent continue solution must exist");
        assert!(
            tgt_top.y > 12.5,
            "top hint must stay on top of ellipse (cx={cx}), got {tgt_top:?} (r={r_top})"
        );

        let (_, r_bot, _, _, tgt_bot) = solve_tangent_continue(
            DVec3::ZERO,
            DVec3::X,
            ell,
            DVec3::new(cx, 7.0, 0.0),
            false,
            plane,
        )
        .expect("bottom tangent continue solution must exist");
        assert!(
            tgt_bot.y < 7.5,
            "bottom hint must stay on bottom of ellipse (cx={cx}), got {tgt_bot:?} (r={r_bot})"
        );
    }
}

#[test]
fn preview_tangent_state_reports_proposed_arc_endpoint() {
    // ArcCommand: P1=(-15, 0), P2=(15, 0), Pick 3 hovering near top-right
    // of horizontal ellipse (a=10, b=5) -> exact tangent endpoint is (0, 5).
    let ellipse = TangentObject::Ellipse {
        center: DVec3::ZERO,
        major_axis: DVec3::new(10.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
    };
    let mut arc = ArcCommand::new();
    arc.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
    arc.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
    let _ = arc.on_preview_wires_with_deferred(
        DVec3::new(4.0, 4.5, 0.0),
        Some(ellipse),
        None,
    );
    match arc.tangent_input().map(|t| t.preview_tangent_state()) {
        Some(PreviewTangentState::Contact(pt)) => {
            assert!(
                (pt - DVec3::new(0.0, 5.0, 0.0)).length() < 1e-3,
                "expected solved endpoint (0, 5, 0), got {pt:?}"
            );
        }
        other => panic!("expected Contact, got {other:?}"),
    }
    // Hovering a non-tangent point resets to Unresolved.
    let _ = arc.on_preview_wires_with_deferred(DVec3::new(0.0, 8.0, 0.0), None, None);
    assert_eq!(
        arc.tangent_input().map(|t| t.preview_tangent_state()),
        Some(PreviewTangentState::Unresolved)
    );

    // Arc3PCommand: same geometry.
    let mut arc_3p = Arc3PCommand::new();
    arc_3p.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
    arc_3p.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
    let _ = arc_3p.on_preview_wires_with_deferred(
        DVec3::new(-3.0, -4.7, 0.0),
        Some(ellipse),
        None,
    );
    match arc_3p.tangent_input().map(|t| t.preview_tangent_state()) {
        Some(PreviewTangentState::Contact(pt_3p)) => {
            assert!(
                (pt_3p - DVec3::new(0.0, -5.0, 0.0)).length() < 1e-3,
                "expected solved endpoint (0, -5, 0), got {pt_3p:?}"
            );
        }
        other => panic!("expected Contact, got {other:?}"),
    }

    // ArcContCommand: continuing from origin (+X) tangent to line y = 10 -> endpoint (0, 10).
    let line = TangentObject::Line {
        p1: DVec3::new(-20.0, 10.0, 0.0),
        p2: DVec3::new(20.0, 10.0, 0.0),
    };
    let mut arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
    let _ = arc_cont.on_preview_wires_with_deferred(
        DVec3::new(6.0, 10.0, 0.0),
        Some(line),
        None,
    );
    match arc_cont.tangent_input().map(|t| t.preview_tangent_state()) {
        Some(PreviewTangentState::Contact(pt_cont)) => {
            assert!(
                (pt_cont - DVec3::new(0.0, 10.0, 0.0)).length() < 1e-3,
                "expected solved endpoint (0, 10, 0), got {pt_cont:?}"
            );
        }
        other => panic!("expected Contact, got {other:?}"),
    }
}

#[test]
fn tangent_rejects_invisible_extensions_and_trimmed_arcs() {
    // 1. Finite line segment [10, 0]..[20, 0]: tangent for P1=(-1, 2), P2=(1, 2)
    // lies at (0, 0) on the invisible extension -> must be Rejected.
    let short_line = TangentObject::Line {
        p1: DVec3::new(10.0, 0.0, 0.0),
        p2: DVec3::new(20.0, 0.0, 0.0),
    };
    let mut arc = ArcCommand::new();
    arc.on_point_with_deferred(DVec3::new(-1.0, 2.0, 0.0), None, None);
    arc.on_point_with_deferred(DVec3::new(1.0, 2.0, 0.0), None, None);
    let _ = arc.on_preview_wires_with_deferred(
        DVec3::new(12.0, 0.0, 0.0),
        Some(short_line),
        None,
    );
    assert_eq!(
        arc.tangent_input().map(|t| t.preview_tangent_state()),
        Some(PreviewTangentState::Rejected)
    );
    // Click with rejected tangent returns None so the viewport falls back
    // to the unsnapped cursor instead of snapping to nearest on the line.
    assert!(arc
        .on_point_with_deferred(DVec3::new(12.0, 0.0, 0.0), Some(short_line), None)
        .is_none());

    // ArcContCommand against short line [5, 10]..[20, 10] (contact (0, 10) is off segment)
    let short_top_line = TangentObject::Line {
        p1: DVec3::new(5.0, 10.0, 0.0),
        p2: DVec3::new(20.0, 10.0, 0.0),
    };
    let mut arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
    let _ = arc_cont.on_preview_wires_with_deferred(
        DVec3::new(8.0, 10.0, 0.0),
        Some(short_top_line),
        None,
    );
    assert_eq!(
        arc_cont.tangent_input().map(|t| t.preview_tangent_state()),
        Some(PreviewTangentState::Rejected)
    );
    assert!(arc_cont
        .on_point_with_deferred(DVec3::new(8.0, 10.0, 0.0), Some(short_top_line), None)
        .is_none());

    // 2. Trimmed circular arc spanning only [0.1, 0.8] (neither (0, 5) nor (0, -5) visible)
    let trimmed_arc = TangentObject::Arc {
        center: DVec3::ZERO,
        axis_x: DVec3::X,
        axis_y: DVec3::Y,
        radius: 5.0,
        start_angle: 0.1,
        end_angle: 0.8,
    };
    let mut arc2 = ArcCommand::new();
    arc2.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
    arc2.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
    let _ = arc2.on_preview_wires_with_deferred(
        DVec3::new(4.0, 3.0, 0.0),
        Some(trimmed_arc),
        None,
    );
    assert_eq!(
        arc2.tangent_input().map(|t| t.preview_tangent_state()),
        Some(PreviewTangentState::Rejected)
    );

    // When the bottom half [PI, TAU] IS visible, even a hint near the missing top
    // selects the visible bottom tangent (0, -5) rather than the trimmed gap.
    let bottom_arc = TangentObject::Arc {
        center: DVec3::ZERO,
        axis_x: DVec3::X,
        axis_y: DVec3::Y,
        radius: 5.0,
        start_angle: std::f64::consts::PI,
        end_angle: TAU,
    };
    let _ = arc2.on_preview_wires_with_deferred(
        DVec3::new(4.0, 3.0, 0.0),
        Some(bottom_arc),
        None,
    );
    match arc2.tangent_input().map(|t| t.preview_tangent_state()) {
        Some(PreviewTangentState::Contact(pt)) => {
            assert!(
                (pt - DVec3::new(0.0, -5.0, 0.0)).length() < 1e-3,
                "must pick visible bottom arc contact (0, -5), got {pt:?}"
            );
        }
        other => panic!("expected visible Contact on bottom arc, got {other:?}"),
    }

    // 3. Trimmed elliptical arc spanning only [0.1, 0.8] -> neither top nor bottom visible.
    let trimmed_ellipse = TangentObject::EllipseArc {
        center: DVec3::ZERO,
        major_axis: DVec3::new(10.0, 0.0, 0.0),
        normal: DVec3::Z,
        minor_axis_ratio: 0.5,
        start_param: 0.1,
        end_param: 0.8,
    };
    let _ = arc2.on_preview_wires_with_deferred(
        DVec3::new(8.0, 3.0, 0.0),
        Some(trimmed_ellipse),
        None,
    );
    assert_eq!(
        arc2.tangent_input().map(|t| t.preview_tangent_state()),
        Some(PreviewTangentState::Rejected)
    );
}

#[test]
fn tangent_construction_uses_first_pick_for_both_entry_points() {
    use crate::command::{DynAnchor, DynGuide, DynRole};
    for ribbon in [true, false] {
        let mut cmd: Box<dyn CadCommand> = if ribbon {
            Box::new(ArcSEDCommand::new())
        } else {
            Box::new(ArcCommand::new())
        };
        let start = p(13.0, -4.0);
        cmd.on_point(start);
        assert!(cmd.cursor_constraint().is_none());
        if !ribbon { cmd.on_text_input("E"); }
        cmd.on_point(p(31.0, 7.0));
        if !ribbon { cmd.on_text_input("D"); }
        let spec = cmd.dynamic_input().unwrap().dyn_spec().unwrap();
        assert_eq!(spec.anchor, DynAnchor::Point(start));
        assert_eq!(spec.guide, DynGuide::ArcDirection);
        assert_eq!(spec.ref_point, Some(start + DVec3::X));
        assert_eq!(spec.fields.len(), 1);
        assert_eq!(spec.fields[0].role, DynRole::Angle);
        assert_eq!(cmd.cursor_constraint().unwrap().drafting_base(), Some(start));
    }
}

#[test]
fn arc_measurements_share_the_drafting_and_dimension_origins() {
    use crate::command::{DynAnchor, DynGuide};
    let (s, c) = (p(7.0, 9.0), p(3.0, 2.0));
    let variants: Vec<(Box<dyn CadCommand>, _, _, _, _)> = vec![
        (Box::new(ArcSCACommand::new()), s, c, c, DynGuide::ArcSweep),
        (Box::new(ArcCSACommand::new()), c, s, c, DynGuide::ArcSweep),
        (Box::new(ArcSCLCommand::new()), s, c, s, DynGuide::ArcMeasure),
        (Box::new(ArcCSLCommand::new()), c, s, s, DynGuide::ArcMeasure),
        (Box::new(ArcSERCommand::new()), s, c, s, DynGuide::ArcMeasure),
    ];
    for (mut cmd, a, b, origin, guide) in variants {
        cmd.on_point(a);
        cmd.on_point(b);
        let spec = cmd.dynamic_input().unwrap().dyn_spec().unwrap();
        assert_eq!(spec.anchor, DynAnchor::Point(origin));
        assert_eq!(spec.guide, guide);
        assert_eq!(cmd.cursor_constraint().unwrap().drafting_base(), Some(origin));
    }
}
