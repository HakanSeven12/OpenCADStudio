use super::*;

fn line(x1: f64, y1: f64, x2: f64, y2: f64, handle: u64) -> EntityType {
    let mut line = LineEnt::from_coords(x1, y1, 0.0, x2, y2, 0.0);
    line.common.handle = Handle::new(handle);
    EntityType::Line(line)
}

fn type_in(command: &mut ChamferCommand, words: &[&str]) {
    for word in words {
        command.on_text_input(word);
    }
}

/// The ends of the cut CHAMFER draws between X and a line leaving the
/// origin at `degrees`.
fn cut_line(command: &mut ChamferCommand, degrees: f64) -> Option<[[f64; 2]; 2]> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    command.all_entities = vec![
        line(0.0, 0.0, 10.0, 0.0, 1),
        line(0.0, 0.0, 10.0 * cos, 10.0 * sin, 2),
    ];
    command.entity_index = ModifyEntityIndex::build(&command.all_entities);
    command.on_entity_pick(Handle::new(1), DVec3::new(8.0, 0.0, 0.0));
    match command.on_entity_pick(Handle::new(2), DVec3::new(8.0 * cos, 8.0 * sin, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceMany(_, added)) => match &added[..] {
            [EntityType::Line(l)] => Some([[l.start.x, l.start.y], [l.end.x, l.end.y]]),
            _ => panic!("one cut line"),
        },
        CmdResult::ReportError(_) => None,
        _ => panic!("the second pick chamfers"),
    }
}

#[test]
fn chamfer_angle_is_measured_from_the_first_line() {
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
    let mut command = ChamferCommand::new(0.0, vec![]);
    type_in(&mut command, &["A", "3", "30"]);
    let [a, b] = cut_line(&mut command, 90.0).unwrap();
    assert!(near(a, [3.0, 0.0]) && near(b, [0.0, 3.0_f64 * 30f64.to_radians().tan()]), "{a:?} {b:?}");

    // On a corner of 60 degrees the cut still leaves the first line at 30.
    let mut command = ChamferCommand::new(0.0, vec![]);
    assert!(command.by_angle, "the next CHAMFER keeps the method");
    let [a, b] = cut_line(&mut command, 60.0).unwrap();
    let slope = (b[1] - a[1]).atan2(a[0] - b[0]).to_degrees();
    assert!(near(a, [3.0, 0.0]) && (slope - 30.0).abs() < 1e-9, "{a:?} {b:?}");

    // 60 + 130 degrees never meets the second line.
    type_in(&mut command, &["A", "3", "130"]);
    command.step = ChamferStep::First;
    assert!(cut_line(&mut command, 60.0).is_none());

    // Distances take the method back.
    type_in(&mut command, &["D", "2", ""]);
    assert!(!command.by_angle);
    defaults::set_chamfer_by_angle(false);
}

/// The angle belongs to the first pick, whichever way the polyline runs.
#[test]
fn chamfer_angle_on_a_polyline_follows_the_pick_order() {
    let mut poly = LwPolyline::from_points(vec![
        document::types::Vector2::new(10.0, 0.0),
        document::types::Vector2::new(0.0, 0.0),
        document::types::Vector2::new(0.0, 10.0),
    ]);
    poly.common.handle = Handle::new(1);
    let cut = ChamferCut::Angle(3.0, 60f64.to_radians());
    let corner = |first, second| match chamfer_lwpoly_corner(&poly, first, second, cut) {
        Some(EntityType::LwPolyline(p)) => {
            [p.vertices[1].location.x, p.vertices[2].location.y]
        }
        _ => panic!("a chamfered polyline"),
    };
    let far = 3.0 * 60f64.to_radians().tan();
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
    assert!(near(corner([8.0, 0.0], [0.0, 8.0]), [3.0, far]));
    assert!(near(corner([0.0, 8.0], [8.0, 0.0]), [far, 3.0]));
}

/// Enter at the second distance takes the first; the next CHAMFER came
/// back with the second distance of the one before.
#[test]
fn chamfer_keeps_the_second_distance_enter_accepted() {
    let mut command = ChamferCommand::new(0.0, vec![]);
    type_in(&mut command, &["D", "2", "7"]);
    type_in(&mut command, &["D", "5", ""]);
    let next = ChamferCommand::new(defaults::get_chamfer_dist1(), vec![]);
    assert_eq!((next.dist1, next.dist2), (5.0, 5.0));
}

#[test]
fn chamfer_refuses_a_word_where_a_value_belongs() {
    let mut command = ChamferCommand::new(0.0, vec![]);
    for (option, step_words) in [("D", &["x", "2", "x"][..]), ("A", &["x", "2", "x", "200"][..])] {
        command.on_text_input(option);
        for word in step_words {
            let refused = matches!(command.on_text_input(word), Some(CmdResult::ReportError(_)));
            assert_eq!(refused, *word != "2", "{option} {word}");
        }
        command.on_text_input("");
    }
    defaults::set_chamfer_by_angle(false);
}

/// A chamfer of a polyline with another object makes one polyline of them.
#[test]
fn chamfer_joins_a_polyline_with_a_line_or_another_polyline() {
    let polyline = |handle: u64, points: &[[f64; 2]]| {
        let mut p = LwPolyline::new();
        for &[x, y] in points {
            p.add_point(document::types::Vector2::new(x, y));
        }
        p.common.handle = Handle::new(handle);
        EntityType::LwPolyline(p)
    };
    let line = |handle: u64, points: &[[f64; 2]]| {
        let [a, b] = [points[0], points[1]];
        let mut l = LineEnt::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0);
        l.common.handle = Handle::new(handle);
        EntityType::Line(l)
    };
    let upright = [[0.0, 10.0], [0.0, 3.0]];
    // The corner past a middle segment is dropped, as FILLET drops it.
    let flat = [[3.0, -5.0], [3.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
    for (upright_is_line, upright_first, flip_upright, flip_flat) in
        (0..16).map(|k| (k & 1 > 0, k & 2 > 0, k & 4 > 0, k & 8 > 0))
    {
        let (mut a, mut b) = (upright.to_vec(), flat.to_vec());
        if flip_upright {
            a.reverse();
        }
        if flip_flat {
            b.reverse();
        }
        let one = if upright_is_line { line(1, &a) } else { polyline(1, &a) };
        let mut command = ChamferCommand::new(1.0, vec![one, polyline(2, &b)]);
        command.set_distances(1.0, 2.0);
        let picks = [(1, DVec3::new(0.0, 6.0, 0.0)), (2, DVec3::new(6.0, 0.0, 0.0))];
        let (p, q) = if upright_first {
            (picks[0], picks[1])
        } else {
            (picks[1], picks[0])
        };
        assert!(matches!(
            command.on_entity_pick(Handle::new(p.0), p.1),
            CmdResult::NeedPoint
        ));
        let CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, added)) =
            command.on_entity_pick(Handle::new(q.0), q.1)
        else {
            panic!("CHAMFER should replace both objects");
        };
        assert!(added.is_empty());
        // A line goes into the polyline, a polyline into the first pick.
        let keep = if upright_is_line { 2 } else { p.0 };
        let of = |handle: u64| {
            let found = replacements.iter().find(|(h, _)| *h == Handle::new(handle));
            &found.expect("both are replaced").1
        };
        assert!(of(3 - keep).is_empty());
        let [EntityType::LwPolyline(joined)] = of(keep).as_slice() else {
            panic!("one polyline");
        };
        assert!(!joined.is_closed);
        let mut points: Vec<[f64; 2]> = joined
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect();
        // It runs whichever way the kept polyline ran.
        if points[0] != [0.0, 10.0] {
            points.reverse();
        }
        // The first distance is along the first pick.
        let (up, along) = if upright_first { (1.0, 2.0) } else { (2.0, 1.0) };
        let expected = [
            [0.0, 10.0],
            [0.0, up],
            [along, 0.0],
            [10.0, 0.0],
            [10.0, 5.0],
        ];
        assert_eq!(points.len(), expected.len(), "{points:?}");
        for (p, e) in points.iter().zip(expected) {
            assert!((p[0] - e[0]).hypot(p[1] - e[1]) < 1e-9, "{points:?}");
        }
    }
}

/// An object CHAMFER cannot cut is refused with a reason, at both picks.
#[test]
fn chamfer_refuses_an_object_it_cannot_cut() {
    let handled = |mut e: EntityType, handle: u64| {
        e.common_mut().handle = Handle::new(handle);
        e
    };
    let line = handled(EntityType::Line(LineEnt::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0)), 1);
    let point = handled(EntityType::Point(document::entities::Point::default()), 2);
    let mut command = ChamferCommand::new(1.0, vec![line, point]);
    let mut refused = |handle: u64| {
        let result = command.on_entity_pick(Handle::new(handle), DVec3::ZERO);
        matches!(result, CmdResult::ReportError(_))
    };
    assert!(refused(2), "the first pick");
    assert!(!refused(1));
    assert!(refused(2), "the second pick");
}

/// #2796: two lines in a vertical plane fillet in that plane, the arc
/// normal to it and meeting both trimmed lines.
#[test]
fn lines_out_of_plan_fillet_in_their_own_plane() {
    let l1 = LineEnt::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
    let l2 = LineEnt::from_coords(0.0, 0.0, 10.0, 0.0, 0.0, 0.0);
    let (e1, e2, arc) = fillet_lines_in_their_plane(
        &FilletEntity::Line(l1),
        DVec3::new(5.0, 0.0, 0.0),
        &FilletEntity::Line(l2),
        DVec3::new(0.0, 0.0, 5.0),
        2.0,
    )
    .expect("lines out of plan")
    .expect("a fillet");
    let ends = |e: &EntityType| match e {
        EntityType::Line(l) => [l.start, l.end].map(|v| DVec3::new(v.x, v.y, v.z)),
        _ => panic!("a line"),
    };
    let near = |a: DVec3, b: DVec3| a.distance(b) < 1e-9;
    assert!(ends(&e1).iter().any(|&p| near(p, DVec3::new(2.0, 0.0, 0.0))));
    assert!(ends(&e1).iter().any(|&p| near(p, DVec3::new(10.0, 0.0, 0.0))));
    assert!(ends(&e2).iter().any(|&p| near(p, DVec3::new(0.0, 0.0, 2.0))));
    let Some(EntityType::Arc(arc)) = arc else {
        panic!("an arc");
    };
    assert!((arc.normal.y.abs() - 1.0).abs() < 1e-12, "{:?}", arc.normal);
    assert!((arc.radius - 2.0).abs() < 1e-12);
    let normal = (arc.normal.x, arc.normal.y, arc.normal.z);
    let at = |a: f64| {
        let c = arc.center;
        let p = (c.x + 2.0 * a.cos(), c.y + 2.0 * a.sin(), c.z);
        let (x, y, z) = crate::scene::view::transform::ocs_point_to_wcs(p, normal);
        DVec3::new(x, y, z)
    };
    let (s, e) = (at(arc.start_angle), at(arc.end_angle));
    let tangents = [DVec3::new(2.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 2.0)];
    assert!(tangents.iter().any(|&t| near(s, t)), "{s}");
    assert!(tangents.iter().any(|&t| near(e, t)), "{e}");
    // The arc bulges towards the corner, through (2-√2, 0, 2-√2).
    let mid = at(arc.start_angle + norm_angle(arc.end_angle - arc.start_angle) / 2.0);
    let corner = 2.0 - 2.0_f64.sqrt();
    assert!(near(mid, DVec3::new(corner, 0.0, corner)), "{mid}");

    // CHAMFER cuts the same corner in the same plane.
    let l1 = LineEnt::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
    let l2 = LineEnt::from_coords(0.0, 0.0, 10.0, 0.0, 0.0, 0.0);
    let (first, second, cut) = compute_chamfer(
        &l1,
        DVec3::new(5.0, 0.0, 0.0),
        &l2,
        DVec3::new(0.0, 0.0, 5.0),
        ChamferCut::Distances(2.0, 3.0),
    )
    .expect("a chamfer");
    let has = |e: &EntityType, p: DVec3| ends(e).iter().any(|&q| near(q, p));
    let (at1, at2) = (DVec3::new(2.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 3.0));
    assert!(has(&first, at1) && has(&first, DVec3::new(10.0, 0.0, 0.0)));
    assert!(has(&second, at2) && has(&second, DVec3::new(0.0, 0.0, 10.0)));
    let cut = cut.expect("a cut line");
    assert!(has(&cut, at1) && has(&cut, at2));

    // At one elevation the plan fillet applies.
    let flat = |x: f64, y: f64| {
        FilletEntity::Line(LineEnt::from_coords(0.0, 0.0, 3.0, x, y, 3.0))
    };
    assert!(fillet_lines_in_their_plane(
        &flat(1.0, 0.0),
        DVec3::ZERO,
        &flat(0.0, 1.0),
        DVec3::ZERO,
        1.0
    )
    .is_none());
}

/// Parallel lines above each other, or on a slope, are joined by a half
/// circle in the plane they share, whatever the radius is.
#[test]
fn parallel_lines_out_of_plan_are_joined_by_a_half_circle() {
    let cases = [
        // One above the other.
        ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 5.0], [10.0, 0.0, 5.0]),
        // On a slope of 3 in 4, the second drawn the other way and shorter.
        ([0.0, 0.0, 0.0], [8.0, 0.0, 6.0], [4.0, 5.0, 3.0], [0.0, 5.0, 0.0]),
    ];
    for (a1, b1, a2, b2) in cases {
        let [a1, b1, a2, b2] = [a1, b1, a2, b2].map(DVec3::from_array);
        let line = |a: DVec3, b: DVec3| {
            FilletEntity::Line(LineEnt::from_coords(a.x, a.y, a.z, b.x, b.y, b.z))
        };
        let (e1, e2, arc) = fillet_lines_in_their_plane(
            &line(a1, b1),
            a1.lerp(b1, 0.9),
            &line(a2, b2),
            a2.lerp(b2, 0.4),
            1.0,
        )
        .expect("lines out of plan")
        .expect("a fillet");
        // The first line keeps its picked end, the second is cut or
        // extended to the point across from it.
        let gap = (a2 - a1).reject_from(b1 - a1);
        let ends = |e: &EntityType| match e {
            EntityType::Line(l) => [l.start, l.end].map(|v| DVec3::new(v.x, v.y, v.z)),
            _ => panic!("a line"),
        };
        let near = |a: DVec3, b: DVec3| a.distance(b) < 1e-9;
        assert!(ends(&e1).iter().any(|&p| near(p, b1)), "{:?}", ends(&e1));
        assert!(ends(&e2).iter().any(|&p| near(p, b1 + gap)), "{:?}", ends(&e2));
        let Some(EntityType::Arc(arc)) = arc else {
            panic!("an arc");
        };
        assert!((arc.radius - 2.5).abs() < 1e-9, "{}", arc.radius);
        let normal = (arc.normal.x, arc.normal.y, arc.normal.z);
        let at = |a: f64| {
            let c = arc.center;
            let p = (c.x + 2.5 * a.cos(), c.y + 2.5 * a.sin(), c.z);
            let (x, y, z) = crate::scene::view::transform::ocs_point_to_wcs(p, normal);
            DVec3::new(x, y, z)
        };
        let (s, e) = (at(arc.start_angle), at(arc.end_angle));
        assert!(
            (near(s, b1) && near(e, b1 + gap)) || (near(e, b1) && near(s, b1 + gap)),
            "{s} {e}"
        );
        // It bulges away from the lines.
        let mid = at(arc.start_angle + norm_angle(arc.end_angle - arc.start_angle) / 2.0);
        let out = b1 + gap * 0.5 + (b1 - a1).normalize() * 2.5;
        assert!(near(mid, out), "{mid} for {out}");
    }

    // Lines along each other have no plane and no half circle.
    let along = |x: f64| {
        FilletEntity::Line(LineEnt::from_coords(x, 0.0, x, x + 1.0, 0.0, x + 1.0))
    };
    let joined = fillet_lines_in_their_plane(&along(0.0), DVec3::ZERO, &along(5.0), DVec3::ZERO, 1.0);
    assert!(matches!(joined, Some(None)));
}

fn keywords(cmd: &dyn CadCommand) -> Vec<String> {
    cmd.options().into_iter().map(|o| o.keyword).collect()
}

/// The upper half of a radius-5 circle at (5, 0), scaled about the origin
/// by an infinite factor: the center becomes (inf, NaN).
fn overflowed_arc(sweep_sign: f64) -> ArcEnt {
    let mut arc = ArcEnt::new();
    arc.center = document::types::Vector3::new(f64::INFINITY, f64::NAN, 0.0);
    arc.radius = f64::INFINITY;
    arc.start_angle = 0.0;
    arc.end_angle = sweep_sign * std::f64::consts::PI;
    arc
}

#[test]
fn zero_radius_fillet_rejects_non_finite_geometry() {
    let line = LineEnt::from_coords(f64::NAN, f64::NAN, 0.0, f64::INFINITY, f64::INFINITY, 0.0);
    let arc = overflowed_arc(1.0);
    assert!(fillet_line_arc(&line, [5.0, 5.0], &arc, [5.0, 5.0], 0.0, 0.0).is_none());
    let other = overflowed_arc(-1.0);
    assert!(fillet_arc_arc(&arc, [5.0, 5.0], &other, [5.0, -5.0], 0.0, 0.0).is_none());
}

#[test]
fn fillet_undo_option_appears_after_a_fillet_and_refreshes_from_document() {
    let mut command = FilletCommand::new(
        1.0,
        vec![line(0.0, 0.0, 10.0, 0.0, 1), line(0.0, 0.0, 0.0, 10.0, 2)],
    );
    assert_eq!(keywords(&command), ["P", "R", "T", "M"]);
    assert!(command.on_text_input("U").is_none(), "nothing to undo yet");
    assert!(matches!(
        command.on_text_input("M"),
        Some(CmdResult::NeedPoint)
    ));
    assert_eq!(
        keywords(&command),
        ["P", "R", "T"],
        "Multiple is not offered twice"
    );
    command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    assert!(matches!(
        command.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)),
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(_))
    ));
    assert_eq!(keywords(&command), ["U", "P", "R", "T"]);
    assert!(matches!(
        command.on_text_input("U"),
        Some(CmdResult::UndoDocument)
    ));
    assert_eq!(keywords(&command), ["P", "R", "T"]);
    // The host hands the restored document back; the cache follows it.
    let mut doc = document::Document::new();
    let _ = doc.add_entity(line(0.0, 0.0, 20.0, 0.0, 7));
    if let Some(c) = command.document_feedback_mut() {
        c.on_document_undone(&doc);
    }
    assert_eq!(command.all_entities.len(), 1);
    assert_eq!(command.all_entities[0].common().handle, Handle::new(7));
}

/// Filleting two open polylines at their end segments joins them into
/// one polyline through the fillet arc, as the reference does (#1422).
/// #5906: the corner between two segments of a polyline rounds when one or
/// both are arcs, and the result runs smoothly through the fillet.
#[test]
fn fillet_rounds_a_polyline_corner_at_an_arc() {
    let corner = |points: &[(f64, f64, f64)], closed: bool, picks: [(f64, f64); 2], radius| {
        let mut p = LwPolyline::new();
        for &(x, y, bulge) in points {
            p.add_point_with_bulge(document::types::Vector2::new(x, y), bulge);
        }
        p.is_closed = closed;
        p.common.handle = Handle::new(1);
        let mut command = FilletCommand::new(radius, vec![EntityType::LwPolyline(p)]);
        let [a, b] = picks.map(|(x, y)| DVec3::new(x, y, 0.0));
        let _ = command.on_entity_pick(Handle::new(1), a);
        match command.on_entity_pick(Handle::new(1), b) {
            CmdResult::Edit(DocumentEdit::ReplaceMany(replaced, _)) => match &replaced[0].1[..] {
                [EntityType::LwPolyline(p)] => Some(p.clone()),
                other => panic!("expected one polyline, found {other:?}"),
            },
            _ => None,
        }
    };
    let smooth = |p: &LwPolyline, fillet: usize, radius: f64| {
        let n = p.vertices.len();
        let arc = SegmentPath::of(p, fillet);
        assert!((arc.arc.expect("a fillet arc").radius - radius).abs() < 1e-9);
        for (one, other) in [(fillet + n - 1, fillet), (fillet, fillet + 1)] {
            let (one, other) = (SegmentPath::of(p, one % n), SegmentPath::of(p, other % n));
            let (a, b) = (one.direction(one.end), other.direction(other.start));
            let cross = a[0] * b[1] - a[1] * b[0];
            let along = a[0] * b[0] + a[1] * b[1];
            assert!(cross.abs() < 1e-7 * along, "a kink: {a:?} {b:?}");
        }
    };
    // A line up to an arc that leaves it at a right angle.
    let bent = [(0.0, 0.0, 0.0), (0.0, 10.0, 0.4), (12.0, 10.0, 0.0), (12.0, 20.0, 0.0)];
    for picks in [[(0.0, 4.0), (6.0, 7.6)], [(6.0, 7.6), (0.0, 4.0)]] {
        let p = corner(&bent, false, picks, 1.0).expect("a line and an arc");
        assert_eq!(p.vertices.len(), 5);
        smooth(&p, 1, 1.0);
        assert_eq!((p.vertices[0].location.x, p.vertices[0].location.y), (0.0, 0.0));
        assert_eq!((p.vertices[3].location.x, p.vertices[3].location.y), (12.0, 10.0));
    }
    // Two arcs of a closed lens; the corner nearer to the picks rounds.
    let lens = [(0.0, 0.0, 0.5), (10.0, 0.0, 0.5)];
    let p = corner(&lens, true, [(8.5, -1.3), (8.5, 1.3)], 0.5).expect("two arcs");
    assert_eq!(p.vertices.len(), 3);
    smooth(&p, 1, 0.5);
    let p = corner(&lens, true, [(1.5, -1.3), (1.5, 1.3)], 0.5).expect("the other corner");
    smooth(&p, 0, 0.5);
    // An existing fillet between the two segments takes the new radius.
    let first = corner(&bent, false, [(0.0, 4.0), (6.0, 7.6)], 1.0).unwrap();
    let points: Vec<_> = first
        .vertices
        .iter()
        .map(|v| (v.location.x, v.location.y, v.bulge))
        .collect();
    let p = corner(&points, false, [(0.0, 4.0), (6.0, 7.6)], 0.5).expect("a new radius");
    assert_eq!(p.vertices.len(), 5);
    smooth(&p, 1, 0.5);
    // A radius with no room is refused, also in place of an old fillet.
    assert!(corner(&points, false, [(0.0, 4.0), (6.0, 7.6)], 500.0).is_none());
    assert!(corner(&bent, false, [(0.0, 4.0), (6.0, 7.6)], 500.0).is_none());
}

#[test]
fn fillet_joins_two_polylines_into_one() {
    let polyline = |handle: u64, points: &[[f64; 2]]| {
        let mut p = LwPolyline::new();
        for &[x, y] in points {
            p.add_point(document::types::Vector2::new(x, y));
        }
        p.common.handle = Handle::new(handle);
        EntityType::LwPolyline(p)
    };
    let first = [[0.0, 10.0], [0.0, 3.0]];
    // The fillet on the second one's end segment, or on a middle one:
    // the part past the fillet point is dropped.
    let seconds: [&[[f64; 2]]; 2] = [
        &[[3.0, 0.0], [10.0, 0.0], [10.0, 5.0]],
        &[[3.0, -5.0], [3.0, 0.0], [10.0, 0.0], [10.0, 5.0]],
    ];
    // Each polyline drawn either way round.
    for (second, flip_first, flip_second) in seconds.iter().flat_map(|second| {
        [(false, false), (true, false), (false, true), (true, true)]
            .map(|(a, b)| (*second, a, b))
    }) {
        let mut a = first.to_vec();
        let mut b = second.to_vec();
        if flip_first {
            a.reverse();
        }
        if flip_second {
            b.reverse();
        }
        let all = vec![polyline(1, &a), polyline(2, &b)];
        let mut command = FilletCommand::new(1.0, all);
        let _ = command.on_entity_pick(Handle::new(1), DVec3::new(0.0, 6.0, 0.0));
        let CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, _)) =
            command.on_entity_pick(Handle::new(2), DVec3::new(6.0, 0.0, 0.0))
        else {
            panic!("FILLET should replace the polylines");
        };
        let joined = replacements
            .iter()
            .find(|(handle, _)| *handle == Handle::new(1))
            .expect("the first polyline is replaced");
        assert!(replacements
            .iter()
            .any(|(handle, entities)| *handle == Handle::new(2) && entities.is_empty()));
        let [EntityType::LwPolyline(p)] = joined.1.as_slice() else {
            panic!("one polyline");
        };
        let points: Vec<[f64; 2]> = p
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect();
        let mut expected = vec![
            [0.0, 10.0],
            [0.0, 1.0],
            [1.0, 0.0],
            [10.0, 0.0],
            [10.0, 5.0],
        ];
        // The polyline runs whichever way the first one ran.
        let fillet_start = if flip_first {
            expected.reverse();
            2
        } else {
            1
        };
        assert_eq!(
            points.len(),
            expected.len(),
            "{flip_first} {flip_second}: {points:?}"
        );
        for (got, want) in points.iter().zip(&expected) {
            assert!(
                (got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9,
                "{flip_first} {flip_second}: {points:?}"
            );
        }
        // Only the fillet segment is curved, turning the same way both ways.
        for (k, v) in p.vertices.iter().enumerate() {
            let curved = v.bulge.abs() > 1e-12;
            assert_eq!(curved, k == fillet_start, "{flip_first} {flip_second}: {k}");
        }
        let turn = p.vertices[fillet_start].bulge.signum();
        assert_eq!(
            turn,
            if flip_first { -1.0 } else { 1.0 },
            "{flip_first} {flip_second}"
        );
    }
}

#[test]
fn no_trim_fillet_adds_only_an_arc_and_keeps_source_handles() {
    let first = Handle::new(1);
    let second = Handle::new(2);
    let original = vec![line(0.0, 0.0, 10.0, 0.0, 1), line(0.0, 0.0, 0.0, 10.0, 2)];
    let mut command = FilletCommand::new(1.0, original);
    command.trim = false;
    command.on_text_input("M");
    assert!(matches!(
        command.on_entity_pick(first, DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    let addition = match command.on_entity_pick(second, DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::CommitEntities(mut entities)) => {
            assert_eq!(entities.len(), 1);
            entities.pop().unwrap()
        }
        _ => panic!("no-trim FILLET should add one arc"),
    };
    assert!(matches!(addition, EntityType::Arc(_)));
    assert!(command
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == first));
    assert!(command
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == second));
    assert!(command
        .all_entities
        .iter()
        .any(|entity| matches!(entity, EntityType::Arc(arc) if arc.common.handle.is_null())));

    let mut committed = addition;
    committed.common_mut().handle = Handle::new(10);
    if let Some(c) = command.document_feedback_mut() {
        c.on_entities_committed(&[committed]);
    }
    assert!(command
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == Handle::new(10)));
    let source_lines: Vec<_> = command
        .all_entities
        .iter()
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some((line.start, line.end)),
            _ => None,
        })
        .collect();
    assert_eq!(
        source_lines[0],
        (Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0))
    );
    assert_eq!(
        source_lines[1],
        (Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.0, 10.0, 0.0))
    );
}

#[test]
fn chamfer_multiple_keeps_going_and_single_ends() {
    let lines = || vec![line(0.0, 0.0, 10.0, 0.0, 1), line(0.0, 0.0, 0.0, 10.0, 2)];
    let mut single = ChamferCommand::new(1.0, lines());
    assert_eq!(keywords(&single), ["P", "D", "A", "M", "N"]);
    single.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    assert!(matches!(
        single.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)),
        CmdResult::Edit(DocumentEdit::ReplaceMany(..))
    ));

    let mut multi = ChamferCommand::new(1.0, lines());
    assert!(matches!(
        multi.on_text_input("M"),
        Some(CmdResult::NeedPoint)
    ));
    assert_eq!(
        keywords(&multi),
        ["P", "D", "A", "N"],
        "Multiple is not offered twice"
    );
    multi.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    match multi.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) => {
            // The chamfer line rides along with the first line's replacement.
            assert_eq!(replacements[0].1.len(), 2);
            assert_eq!(replacements[1].1.len(), 1);
        }
        _ => panic!("multiple mode should keep the command active"),
    }
    assert_eq!(keywords(&multi), ["U", "P", "D", "A", "N"]);
    assert!(matches!(
        multi.on_text_input("U"),
        Some(CmdResult::UndoDocument)
    ));
}

#[test]
fn no_trim_chamfer_adds_only_the_cut_line_and_keeps_source_handles() {
    let first = Handle::new(1);
    let second = Handle::new(2);
    let lines = || vec![line(0.0, 0.0, 10.0, 0.0, 1), line(0.0, 0.0, 0.0, 10.0, 2)];

    let mut single = ChamferCommand::new(1.0, lines());
    single.dist2 = 1.0;
    single.trim = false;
    assert!(!single.trim);
    assert!(matches!(
        single.on_entity_pick(first, DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    let addition = match single.on_entity_pick(second, DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(mut entities)) => {
            assert_eq!(entities.len(), 1);
            entities.pop().unwrap()
        }
        _ => panic!("no-trim CHAMFER should add one line and exit"),
    };
    let EntityType::Line(cut) = &addition else {
        panic!("no-trim CHAMFER should add a line")
    };
    assert!((cut.start.x - 1.0).abs() < 1e-9 && cut.start.y.abs() < 1e-9);
    assert!(cut.end.x.abs() < 1e-9 && (cut.end.y - 1.0).abs() < 1e-9);
    assert!(single
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == first));
    assert!(single
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == second));

    let mut multi = ChamferCommand::new(1.0, lines());
    multi.dist2 = 1.0;
    assert!(matches!(
        multi.on_text_input("M"),
        Some(CmdResult::NeedPoint)
    ));
    multi.trim = false;
    assert!(matches!(
        multi.on_entity_pick(first, DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    match multi.on_entity_pick(second, DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::CommitEntities(entities)) => assert_eq!(entities.len(), 1),
        _ => panic!("multiple no-trim CHAMFER should keep running"),
    }
    assert!(matches!(multi.step, ChamferStep::First));
    let mut committed = addition;
    committed.common_mut().handle = Handle::new(10);
    if let Some(c) = multi.document_feedback_mut() {
        c.on_entities_committed(&[committed]);
    }
    assert!(multi
        .all_entities
        .iter()
        .any(|entity| entity.common().handle == Handle::new(10)));
}

#[test]
fn no_trim_chamfer_refuses_polyline_corners() {
    for token in ["N", "NOTRIM", "NO TRIM", "TRIM=FALSE"] {
        let mut command = ChamferCommand::new(1.0, Vec::new());
        assert!(matches!(
            command.on_text_input(token),
            Some(CmdResult::NeedPoint)
        ));
        assert!(!command.trim, "{token}");
    }
    for token in ["T", "TRIM", "TRIM=TRUE"] {
        let mut command = ChamferCommand::new(1.0, Vec::new());
        assert!(matches!(
            command.on_text_input(token),
            Some(CmdResult::NeedPoint)
        ));
        assert!(command.trim, "{token}");
    }

    let mut poly = LwPolyline::new();
    poly.add_point(document::types::Vector2::new(0.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 10.0));
    poly.common.handle = Handle::new(3);
    let mut command = ChamferCommand::new(1.0, vec![EntityType::LwPolyline(poly)]);
    command.trim = false;
    assert!(matches!(
        command.on_entity_pick(Handle::new(3), DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::ReportError(_)
    ));
    assert!(matches!(command.step, ChamferStep::First));
}

/// Two lines that stop short of their shared corner at the origin.
fn open_corner() -> Vec<EntityType> {
    vec![line(2.0, 0.0, 10.0, 0.0, 1), line(0.0, 2.0, 0.0, 10.0, 2)]
}

fn assert_meets_origin(entity: &EntityType) {
    let EntityType::Line(l) = entity else {
        panic!("expected a line, got {entity:?}")
    };
    let at_origin = |v: &Vector3| v.x.abs() < 1e-9 && v.y.abs() < 1e-9;
    assert!(
        at_origin(&l.start) || at_origin(&l.end),
        "line should reach the corner: {:?} -> {:?}",
        l.start,
        l.end
    );
    let len = (l.end.x - l.start.x).hypot(l.end.y - l.start.y);
    assert!(len > 1.0, "source line must keep its length");
}

#[test]
fn zero_distance_chamfer_closes_the_corner_without_a_zero_length_line() {
    let mut single = ChamferCommand::new(0.0, open_corner());
    single.dist2 = 0.0;
    single.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    match single.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, additions)) => {
            assert!(additions.is_empty(), "no chamfer line: {additions:?}");
            assert_eq!(replacements.len(), 2);
            for (_, entities) in &replacements {
                assert_eq!(entities.len(), 1);
                assert_meets_origin(&entities[0]);
            }
        }
        _ => panic!("zero-distance CHAMFER should replace both lines"),
    }

    let mut multi = ChamferCommand::new(0.0, open_corner());
    multi.dist2 = 0.0;
    multi.on_text_input("M");
    multi.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    match multi.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) => {
            assert_eq!(replacements.len(), 2);
            for (_, entities) in &replacements {
                assert_eq!(entities.len(), 1, "no chamfer line rides along");
                assert_meets_origin(&entities[0]);
            }
        }
        _ => panic!("multiple zero-distance CHAMFER should keep running"),
    }
}

#[test]
fn zero_distance_no_trim_chamfer_adds_nothing() {
    let mut command = ChamferCommand::new(0.0, open_corner());
    command.dist2 = 0.0;
    command.trim = false;
    command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    match command.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::ReportError(message) => assert_eq!(message, NO_TRIM_CHAMFER_ZERO),
        _ => panic!("zero-distance no-trim CHAMFER should report an error"),
    }
    assert!(matches!(command.step, ChamferStep::First));
    assert_eq!(command.all_entities.len(), 2, "nothing was added");
}

/// A zero radius with No trim makes no arc, so there is nothing to add.
/// The command says so and asks for a first object again, as a
/// zero-distance no-trim CHAMFER does, instead of waiting on the second
/// pick without a word.
#[test]
fn zero_radius_no_trim_fillet_reports_and_starts_over() {
    let mut command = FilletCommand::new(0.0, open_corner());
    command.trim = false;
    command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
    match command.on_entity_pick(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::ReportError(message) => {
            assert_eq!(message, "A zero radius with No trim leaves nothing to add.")
        }
        _ => panic!("zero-radius no-trim FILLET should report an error"),
    }
    assert!(matches!(command.step, FilletStep::First));
    assert_eq!(command.all_entities.len(), 2, "nothing was added");
}

fn wire_names(wires: &[WireModel]) -> Vec<&str> {
    wires.iter().map(|w| w.name.as_str()).collect()
}

/// Lines that are extended to meet carry their halos up to the new corner,
/// arc and cut line included; lines that are cut back keep their own.
#[test]
fn halos_follow_the_lines_to_the_previewed_corner() {
    use crate::command::HoverEntity as _;
    // A gap of 2 and 3 to the corner at 0,0, or lines crossing it.
    let gap = || vec![line(2.0, 0.0, 10.0, 0.0, 1), line(0.0, 3.0, 0.0, 10.0, 2)];
    let cross = || vec![line(-2.0, 0.0, 10.0, 0.0, 1), line(0.0, -3.0, 0.0, 10.0, 2)];
    let halos = |wires: Vec<WireModel>| -> Vec<i32> {
        wires
            .into_iter()
            .filter(|w| w.is_halo())
            .map(|w| run_length(&w).round() as i32)
            .collect()
    };
    let fillet = |radius: f64, trim: bool, lines: Vec<EntityType>| {
        let mut command = FilletCommand::new(radius, lines);
        command.trim = trim;
        command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
        halos(command.on_hover_entity(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)))
    };
    let chamfer = |dist: f64, trim: bool, lines: Vec<EntityType>| {
        let mut command = ChamferCommand::new(dist, lines);
        command.dist2 = dist;
        command.trim = trim;
        command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
        halos(command.on_hover_entity(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)))
    };
    assert_eq!(fillet(0.0, true, gap()), [10, 10]);
    assert_eq!(fillet(1.0, true, gap()), [9, 9, 2], "the arc too");
    assert_eq!(fillet(0.0, false, gap()), [8, 7], "nothing is extended");
    assert_eq!(fillet(0.0, true, cross()), [12, 13], "cut back");
    assert_eq!(chamfer(0.0, true, gap()), [10, 10]);
    assert_eq!(chamfer(1.0, true, gap()), [9, 9, 1], "the cut line too");
    assert_eq!(chamfer(1.0, false, gap()), [8, 7]);
    assert_eq!(chamfer(0.0, true, cross()), [12, 13]);

    // A polyline's picked segment, extended to meet a line.
    let mut poly = LwPolyline::new();
    for (x, y) in [(10.0, 5.0), (10.0, 0.0), (2.0, 0.0)] {
        poly.add_point(document::types::Vector2::new(x, y));
    }
    poly.common.handle = Handle::new(1);
    let objects = vec![EntityType::LwPolyline(poly), line(0.0, 3.0, 0.0, 10.0, 2)];
    assert_eq!(fillet(0.0, true, objects), [10, 10], "the segment, not the whole polyline");
}

#[test]
fn chamfer_preview_shows_a_cut_line_only_for_nonzero_distances() {
    let preview = |dist: f64, trim: bool| {
        let mut command = ChamferCommand::new(dist, open_corner());
        command.dist2 = dist;
        command.trim = trim;
        command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 0.0, 0.0));
        assert!(matches!(command.step, ChamferStep::Second { .. }));
        let wires = command
            .hover_entity_mut()
            .map_or(vec![], |c| c.on_hover_entity(Handle::new(2), DVec3::new(0.0, 5.0, 0.0)));
        // The first pick and the candidate are halos; the rest previews the cut.
        assert!(wires.iter().any(|w| w.is_halo() && w.color == WireModel::SELECTED));
        wires.into_iter().filter(|w| !w.is_halo()).collect::<Vec<_>>()
    };
    assert_eq!(
        wire_names(&preview(0.0, true)),
        ["chamfer_l1", "chamfer_l2"]
    );
    assert!(wire_names(&preview(0.0, false)).is_empty());
    assert_eq!(
        wire_names(&preview(1.0, true)),
        ["chamfer_l1", "chamfer_l2", "chamfer_line"]
    );
    assert_eq!(wire_names(&preview(1.0, false)), ["chamfer_line"]);
}

#[test]
fn zero_radius_polyline_fillet_keeps_a_single_corner_vertex() {
    let mut poly = LwPolyline::new();
    poly.add_point(document::types::Vector2::new(0.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 10.0));
    poly.common.handle = Handle::new(3);
    let assert_sharp_corner = |out: &LwPolyline| {
        let points: Vec<[f64; 2]> = out
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect();
        assert_eq!(points.len(), 3, "no duplicate corner vertex: {points:?}");
        for (got, want) in points.iter().zip([[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]) {
            assert!(
                (got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9,
                "{points:?}"
            );
        }
        assert!(out.vertices.iter().all(|v| v.bulge.abs() < 1e-12));
    };

    // The corner rebuild itself, before the command's zero-length cleanup.
    let h = Handle::new(3);
    let e1 = FilletEntity::from_lwpoly(&poly, h, [5.0, 0.0]);
    let e2 = FilletEntity::from_lwpoly(&poly, h, [10.0, 5.0]);
    let Some((EntityType::LwPolyline(rebuilt), _, None)) =
        compute_fillet_entities(&e1, [5.0, 0.0], &e2, [10.0, 5.0], 0.0)
    else {
        panic!("zero-radius polyline corner fillet should rebuild the polyline")
    };
    assert_sharp_corner(&rebuilt);

    // Through the public command.
    let mut command = FilletCommand::new(0.0, vec![EntityType::LwPolyline(poly)]);
    assert!(matches!(
        command.on_entity_pick(h, DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    match command.on_entity_pick(h, DVec3::new(10.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, additions)) => {
            assert!(additions.is_empty(), "{additions:?}");
            assert_eq!(replacements.len(), 1);
            assert_eq!(replacements[0].0, h);
            let [EntityType::LwPolyline(out)] = replacements[0].1.as_slice() else {
                panic!("one polyline and no fillet arc: {:?}", replacements[0].1)
            };
            assert_sharp_corner(out);
        }
        _ => panic!("zero-radius FILLET should replace the polyline"),
    }
}

#[test]
fn zero_distance_polyline_corner_keeps_a_single_vertex() {
    let mut poly = LwPolyline::new();
    poly.add_point(document::types::Vector2::new(0.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 0.0));
    poly.add_point(document::types::Vector2::new(10.0, 10.0));
    let Some(EntityType::LwPolyline(out)) =
        chamfer_lwpoly_corner(&poly, [5.0, 0.0], [10.0, 5.0], ChamferCut::Distances(0.0, 0.0))
    else {
        panic!("zero-distance polyline chamfer should succeed")
    };
    assert_eq!(out.vertices.len(), 3, "no duplicate corner vertex");
    assert!((out.vertices[1].location.x - 10.0).abs() < 1e-9);
    assert!(out.vertices[1].location.y.abs() < 1e-9);

    let Some(EntityType::LwPolyline(cut)) =
        chamfer_lwpoly_corner(&poly, [5.0, 0.0], [10.0, 5.0], ChamferCut::Distances(1.0, 1.0))
    else {
        panic!("polyline chamfer should succeed")
    };
    assert_eq!(cut.vertices.len(), 4, "a real chamfer still adds its edge");
}

#[test]
fn fillet_continues_with_replacement_entities() {
    let first = Handle::new(1);
    let second = Handle::new(2);
    let mut command = FilletCommand::new(
        1.0,
        vec![line(0.0, 0.0, 10.0, 0.0, 1), line(0.0, 0.0, 0.0, 10.0, 2)],
    );
    command.on_text_input("M");

    assert!(matches!(
        command.on_entity_pick(first, DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    let replacements = match command.on_entity_pick(second, DVec3::new(0.0, 5.0, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) => replacements,
        _ => panic!("fillet should replace entities and stay active"),
    };

    let mut next_handle = 10;
    for (old, entities) in replacements {
        let handles: Vec<_> = entities
            .iter()
            .map(|_| {
                let handle = Handle::new(next_handle);
                next_handle += 1;
                handle
            })
            .collect();
        if let Some(c) = command.document_feedback_mut() {
            c.on_entity_replaced(old, &handles);
        }
    }

    assert!(matches!(&command.step, FilletStep::First));
    assert!(matches!(
        command.on_entity_pick(Handle::new(10), DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    assert!(matches!(&command.step, FilletStep::Second { .. }));
}

/// A negative distance is refused and the prompt stays.
#[test]
fn chamfer_refuses_a_negative_distance() {
    let mut cmd = ChamferCommand::new(0.0, vec![]);
    assert!(cmd.on_text_input("D").is_some());
    assert!(matches!(cmd.on_text_input("-3"), Some(CmdResult::ReportError(_))));
    assert!(matches!(cmd.step, ChamferStep::WaitingForDist1));
    assert!(matches!(cmd.on_text_input("3"), Some(CmdResult::NeedPoint)));
    assert!(matches!(cmd.on_text_input("-1"), Some(CmdResult::ReportError(_))));
    assert!(matches!(cmd.step, ChamferStep::WaitingForDist2));
}
