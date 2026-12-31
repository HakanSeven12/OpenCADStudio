// EXTRIM, splines, sloped lines, heavy and 3D polylines.

use super::*;

/// EXTRIM of `target` against the square 0,0–10,10, picked at its middle: the
/// pieces, or `None` when the object is left alone.
fn extrim_in_square(target: EntityType, erase: bool) -> Option<Vec<EntityType>> {
    let mut square = LwPolyline::new();
    square.common.handle = Handle::new(1);
    square.is_closed = true;
    square.vertices = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
        .map(|p| LwVertex::from_coords(p[0], p[1]))
        .to_vec();
    let mut target = target;
    target.common_mut().handle = Handle::new(2);
    target.common_mut().color = document::types::Color::from_index(2);
    let all = vec![
        (Handle::new(1), EntityType::LwPolyline(square)),
        (Handle::new(2), target),
    ];
    let mut cmd = ExtrimCommand::new(all);
    cmd.on_entity_pick(Handle::new(1), DVec3::ZERO);
    if erase {
        assert!(cmd.on_text_input("E").is_some());
    }
    match cmd.on_point(DVec3::new(5.1, 4.9, 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceMany(mut edits, added)) => {
            assert!(added.is_empty() && edits.len() == 1 && edits[0].0 == Handle::new(2));
            let pieces = edits.remove(0).1;
            for piece in &pieces {
                assert_eq!(piece.common().color, document::types::Color::from_index(2));
                assert!(piece.common().handle.is_null());
            }
            Some(pieces)
        }
        CmdResult::ReportError(_) => None,
        _ => panic!("EXTRIM neither edits nor says why"),
    }
}

fn extrim_circle_at(x: f64, y: f64, radius: f64) -> EntityType {
    let mut circle = CircleEnt::new();
    circle.center = Vector3::new(x, y, 0.0);
    circle.radius = radius;
    EntityType::Circle(circle)
}

fn extrim_line_between(a: [f64; 2], b: [f64; 2]) -> EntityType {
    let mut line = LineEnt::new();
    line.start = Vector3::new(a[0], a[1], 0.0);
    line.end = Vector3::new(b[0], b[1], 0.0);
    EntityType::Line(line)
}

/// A closed spline round 5,5 over the corners of a square, its seam at the right side.
fn closed_spline() -> SplineEnt {
    let round = [[12.0, 5.0], [12.0, 12.0], [-2.0, 12.0], [-2.0, -2.0], [12.0, -2.0]];
    let mut spline = SplineEnt::new();
    spline.common.handle = Handle::new(2);
    spline.degree = 3;
    spline.flags.closed = true;
    spline.flags.periodic = true;
    spline.control_points =
        round.iter().chain(&round[..3]).map(|p| Vector3::new(p[0], p[1], 2.0)).collect();
    spline.knots = (0..12).map(f64::from).collect();
    spline
}

/// The only piece, which must be an open spline with whole knots at both ends on `spline`.
fn only_open_piece(pieces: &[EntityType], spline: &SplineEnt) -> SplineEnt {
    let [EntityType::Spline(piece)] = pieces else { panic!("{pieces:?}") };
    assert!(!piece.flags.closed && !piece.flags.periodic);
    let count = |knot: f64| piece.knots.iter().filter(|k| **k == knot).count();
    assert_eq!(count(piece.knots[0]), 4, "{:?}", piece.knots);
    assert_eq!(count(*piece.knots.last().unwrap()), 4, "{:?}", piece.knots);
    let (whole, part) = (spline_to_nurbs(spline).unwrap(), spline_to_nurbs(piece).unwrap());
    for i in 0..=60 {
        let p = part.point_at(f64::from(i) / 60.0);
        let q = whole.point_at(whole.parameter_at(p));
        assert!((p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6, "{p:?} is not on the spline");
    }
    (**piece).clone()
}

#[test]
fn a_closed_spline_is_cut_to_one_open_piece() {
    let spline = closed_spline();
    let whole = spline_to_nurbs(&spline).unwrap();
    let edges = build_geos(&[xline_at(5.0, -20.0, 5.0, 20.0, 3)]);
    let all = [EntityType::Spline(Box::new(spline.clone()))];
    // The seam lies in the right half; either half is taken away as a whole.
    for (pick, left_stays) in [([20.0, 5.0], true), ([-20.0, 5.0], false)] {
        let pieces = pick_trim_at(&all, &edges, Handle::new(2), pick[0], pick[1]).unwrap();
        let piece = only_open_piece(&pieces, &spline);
        let part = spline_to_nurbs(&piece).unwrap();
        for i in 0..=60 {
            let x = part.point_at(f64::from(i) / 60.0)[0];
            assert!(if left_stays { x < 5.0 + 1e-6 } else { x > 5.0 - 1e-6 }, "{x}");
        }
        assert!((part.point_at(0.0)[0] - 5.0).abs() < 1e-6);
        assert!((part.point_at(1.0)[0] - 5.0).abs() < 1e-6);
        assert!(piece.control_points.iter().all(|p| (p.z - 2.0).abs() < 1e-9));
    }

    // Cut once only, it stays: an edge that ends inside it.
    let [x, y] = whole.point_at(0.4);
    let once = build_geos(&[xline_at(5.0, 5.0, 2.0 * x - 5.0, 2.0 * y - 5.0, 3)]);
    assert!(pick_trim_at(&all, &once, Handle::new(2), 20.0, 5.0).is_none());

    // EXTRIM on both sides of a boundary.
    let left = |p: [f64; 2]| p[0] < 5.0;
    let right = |p: [f64; 2]| p[0] > 5.0;
    let sides: [&dyn Fn([f64; 2]) -> bool; 2] = [&left, &right];
    for side in sides {
        only_open_piece(&extrim_entity(&all[0], &edges, side).unwrap(), &spline);
    }
}

#[test]
fn a_cut_spline_keeps_its_heights() {
    let mut spline = SplineEnt::new();
    spline.common.handle = Handle::new(2);
    spline.degree = 3;
    spline.control_points = [[0.0, 0.0, 0.0], [3.0, 6.0, 4.0], [7.0, -6.0, 1.0], [10.0, 0.0, 9.0]]
        .map(|p| Vector3::new(p[0], p[1], p[2]))
        .to_vec();
    spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let mut through_points = SplineEnt::new();
    through_points.common.handle = Handle::new(2);
    through_points.degree = 3;
    through_points.fit_points =
        [[0.0, 0.0, 0.0], [3.0, 2.0, 9.0], [7.0, -2.0, 1.0], [10.0, 0.0, 9.0]]
            .map(|p| Vector3::new(p[0], p[1], p[2]))
            .to_vec();
    let edges = build_geos(&[xline_at(4.0, -20.0, 4.0, 20.0, 3)]);
    for spline in [spline, through_points] {
        let whole = crate::entities::spline::nurbs3(&spline).unwrap();
        let all = [EntityType::Spline(Box::new(spline.clone()))];
        let pieces = pick_trim_at(&all, &edges, Handle::new(2), 10.0, 0.0).unwrap();
        let [EntityType::Spline(piece)] = pieces.as_slice() else { panic!("{pieces:?}") };
        assert!(piece.fit_points.is_empty());
        let part = crate::entities::spline::nurbs3(piece).unwrap();
        for i in 0..=20 {
            let p = part.point_at(f64::from(i) / 20.0);
            let q = whole.point_at_knot(whole.parameter_at(p));
            let gap = DVec3::from_array(p).distance(DVec3::from_array(q));
            assert!(gap < 1e-6, "{p:?} lies {gap} off the spline");
        }
        let end = part.point_at(1.0);
        assert!((end[0] - 4.0).abs() < 1e-6, "it ends at {end:?}");
    }
}

#[test]
fn a_cut_or_extended_line_keeps_its_slope() {
    // It rises by one for every five along x.
    let mut line = LineEnt::new();
    line.start = Vector3::new(-20.0, 5.0, 0.0);
    line.end = Vector3::new(20.0, 5.0, 8.0);
    let ends = |piece: &EntityType| {
        let EntityType::Line(line) = piece else { panic!("{piece:?}") };
        [line.start.x, line.start.z, line.end.x, line.end.z]
    };
    let same = |found: Vec<[f64; 4]>, wanted: &[[f64; 4]]| {
        assert_eq!(found.len(), wanted.len(), "{found:?}");
        for (a, b) in found.iter().flatten().zip(wanted.iter().flatten()) {
            assert!((a - b).abs() < 1e-9, "{found:?} instead of {wanted:?}");
        }
    };

    let trimmed = trim_line(&line, &[0.25, 0.75], 0.5);
    same(trimmed.iter().map(ends).collect(), &[[-20.0, 0.0, -10.0, 2.0], [10.0, 6.0, 20.0, 8.0]]);

    let edges = build_geos(&[xline_at(30.0, -5.0, 30.0, 15.0, 2), xline_at(-30.0, -5.0, -30.0, 15.0, 3)]);
    let longer = [1.0, 0.0].map(|pick| extend_line(&line, pick, &edges).unwrap());
    same(longer.iter().map(ends).collect(), &[[-20.0, 0.0, 30.0, 10.0], [-30.0, -2.0, 20.0, 8.0]]);

    let outside = extrim_in_square(EntityType::Line(line), false).unwrap();
    same(outside.iter().map(ends).collect(), &[[-20.0, 0.0, 0.0, 4.0], [10.0, 6.0, 20.0, 8.0]]);
}

#[test]
fn extrim_leaves_objects_the_boundary_does_not_cut() {
    let inside = || {
        [
            extrim_circle_at(3.0, 3.0, 1.0),
            extrim_line_between([1.0, 1.0], [4.0, 2.0]),
        ]
    };
    for target in inside() {
        assert!(extrim_in_square(target, false).is_none());
    }
    for target in inside() {
        assert_eq!(extrim_in_square(target, true).map(|pieces| pieces.len()), Some(0));
    }
    // Outside, also touching a corner: never cut, never erased.
    for target in [
        extrim_circle_at(20.0, 3.0, 1.0),
        extrim_line_between([-5.0, 5.0], [5.0, -5.0]),
    ] {
        assert!(extrim_in_square(target, true).is_none());
    }
}

#[test]
fn extrim_pieces_keep_type_and_shape() {
    let on_edge = |p: [f64; 2]| {
        assert!(p[0].abs() < 1e-6 || p[0] > 10.0 - 1e-6 || p[1].abs() < 1e-6, "{p:?}");
    };
    // A line through the square: two lines.
    let pieces = extrim_in_square(extrim_line_between([-5.0, 5.0], [15.0, 5.0]), false).unwrap();
    assert_eq!(pieces.len(), 2);
    assert!(pieces.iter().all(|p| matches!(p, EntityType::Line(_))));

    // A circle round the corner 0,0: one arc over its own seam at 0 degrees
    // of three quarters.
    let pieces = extrim_in_square(extrim_circle_at(0.0, 0.0, 3.0), false).unwrap();
    let [EntityType::Arc(arc)] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert!((arc.start_angle - PI / 2.0).abs() < 1e-6 && norm(arc.end_angle) < 1e-6, "{arc:?}");
    let pieces = extrim_in_square(extrim_circle_at(10.0, 5.0, 3.0), false).unwrap();
    let [EntityType::Arc(arc)] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert!((norm(arc.start_angle) - 1.5 * PI).abs() < 1e-6, "{arc:?}");
    assert!((norm(arc.end_angle) - 0.5 * PI).abs() < 1e-6, "{arc:?}");

    // The same with a closed ellipse.
    let mut ellipse = EllipseEnt::new();
    ellipse.center = Vector3::new(10.0, 5.0, 0.0);
    ellipse.major_axis = Vector3::new(4.0, 0.0, 0.0);
    ellipse.minor_axis_ratio = 0.5;
    ellipse.start_parameter = 0.0;
    ellipse.end_parameter = TAU;
    let pieces = extrim_in_square(EntityType::Ellipse(Box::new(ellipse)), false).unwrap();
    let [EntityType::Ellipse(half)] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert!((norm(half.start_parameter) - 1.5 * PI).abs() < 1e-6, "{half:?}");
    assert!((norm(half.end_parameter) - 0.5 * PI).abs() < 1e-6, "{half:?}");

    // A closed polyline whose second segment is an arc outside the square:
    // one open polyline, the arc still an arc.
    let mut poly = LwPolyline::new();
    poly.is_closed = true;
    poly.vertices = [[5.0, 3.0], [15.0, 3.0], [15.0, 7.0], [5.0, 7.0]]
        .map(|p| LwVertex::from_coords(p[0], p[1]))
        .to_vec();
    poly.vertices[1].bulge = 1.0;
    let pieces = extrim_in_square(EntityType::LwPolyline(poly), false).unwrap();
    let [EntityType::LwPolyline(open)] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert!(!open.is_closed && open.vertices.len() == 4, "{open:?}");
    assert_eq!(open.vertices[1].bulge, 1.0);
    for end in [&open.vertices[0], &open.vertices[3]] {
        on_edge([end.location.x, end.location.y]);
    }

    // A construction line keeps both endless ends.
    let xline = XLineEnt::new(Vector3::new(5.0, 5.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    let pieces = extrim_in_square(EntityType::XLine(xline), false).unwrap();
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        let EntityType::Ray(ray) = piece else { panic!("{piece:?}") };
        on_edge([ray.base_point.x, ray.base_point.y]);
        assert!((ray.base_point.x - 5.0) * ray.direction.x > 0.0);
    }

    // A spline stays one.
    let mut spline = SplineEnt::new();
    spline.degree = 3;
    spline.control_points = [[-4.0, 5.0], [0.0, 9.0], [4.0, 1.0], [8.0, 5.0]]
        .map(|p| Vector3::new(p[0], p[1], 0.0))
        .to_vec();
    spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let pieces = extrim_in_square(EntityType::Spline(Box::new(spline)), false).unwrap();
    let [EntityType::Spline(rest)] = pieces.as_slice() else { panic!("{pieces:?}") };
    let end = rest.control_points.last().unwrap();
    on_edge([end.x, end.y]);
}

/// A U open to the left: along y = 0, up a half circle, back along y = 4.
fn heavy_u() -> document::entities::Polyline2D {
    let mut poly = document::entities::Polyline2D::new();
    for (point, bulge) in [([0.0, 0.0], 0.0), ([10.0, 0.0], 1.0), ([10.0, 4.0], 0.0), ([0.0, 4.0], 0.0)] {
        let mut vertex = document::entities::Vertex2D::new(Vector3::new(point[0], point[1], 0.0));
        vertex.bulge = bulge;
        poly.vertices.push(vertex);
    }
    poly.start_width = 0.5;
    poly.end_width = 0.5;
    poly.elevation = 3.0;
    poly
}

/// Up from 0 to 10 along x, level along y, up again along x.
fn stairs() -> Polyline3D {
    let mut poly = Polyline3D::new();
    poly.vertices = [[0.0, 0.0, 0.0], [10.0, 0.0, 10.0], [10.0, 10.0, 10.0], [20.0, 10.0, 30.0]]
        .map(|p| Vertex3DPolyline::new(Vector3::new(p[0], p[1], p[2])))
        .to_vec();
    poly
}

fn upright(x: f64, handle: u64) -> EntityType {
    let mut line = extrim_line_between([x, -20.0], [x, 20.0]);
    line.common_mut().handle = Handle::new(handle);
    line
}

fn with_handle(mut entity: EntityType, handle: u64) -> EntityType {
    entity.common_mut().handle = Handle::new(handle);
    entity
}

/// What a pick at `at` on object 1 makes of it.
fn picked(command: &mut dyn CadCommand, at: [f64; 2]) -> Vec<EntityType> {
    match command.on_entity_pick(Handle::new(1), DVec3::new(at[0], at[1], 0.0)) {
        CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, pieces)) => {
            assert_eq!(handle, Handle::new(1));
            pieces
        }
        _ => panic!("no edit"),
    }
}

fn path(entity: &EntityType) -> Vec<[f64; 3]> {
    let EntityType::Polyline3D(poly) = entity else { panic!("{entity:?}") };
    assert!(!poly.is_closed());
    poly.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect()
}

#[test]
fn a_heavy_polyline_is_trimmed_and_extended_like_a_light_one() {
    let heavy = || with_handle(EntityType::Polyline2D(Box::new(heavy_u())), 1);

    // The far end goes, arc and all; what stays keeps width and height.
    let mut trim = TrimCommand::with_cutting_edges(vec![heavy(), upright(5.0, 2)], vec![Handle::new(2)]);
    let pieces = picked(&mut trim, [8.0, 0.0]);
    let [EntityType::LwPolyline(low), EntityType::LwPolyline(high)] = pieces.as_slice() else {
        panic!("{pieces:?}")
    };
    for piece in [low, high] {
        assert_eq!((piece.vertices.len(), piece.elevation), (2, 3.0));
        assert_eq!((piece.vertices[0].start_width, piece.vertices[0].end_width), (0.5, 0.5));
    }

    let mut extend =
        ExtendCommand::with_boundary_edges(vec![heavy(), upright(-5.0, 2)], vec![Handle::new(2)]);
    let pieces = picked(&mut extend, [1.0, 0.0]);
    let [EntityType::LwPolyline(longer)] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert!((longer.vertices[0].location.x + 5.0).abs() < 1e-9, "{longer:?}");
    assert_eq!(longer.vertices[1].bulge, 1.0);
}

#[test]
fn a_trimmed_polyline_keeps_the_widths_of_its_segments() {
    // An arrow: 1 wide up to x = 10, then from 4 down to a point at x = 20.
    let mut arrow = LwPolyline::new();
    arrow.vertices = [(0.0, 1.0, 1.0), (10.0, 4.0, 0.0), (20.0, 0.0, 0.0)]
        .map(|(x, start, end)| {
            let mut vertex = LwVertex::from_coords(x, 0.0);
            (vertex.start_width, vertex.end_width) = (start, end);
            vertex
        })
        .to_vec();
    let widths = |poly: &LwPolyline| -> Vec<(f64, f64, f64)> {
        poly.vertices.iter().map(|v| (v.location.x, v.start_width, v.end_width)).collect()
    };
    let tail = extract_sub_polyline(&arrow, 0.5, 1.5).unwrap();
    assert_eq!(widths(&tail), [(5.0, 1.0, 1.0), (10.0, 4.0, 2.0), (15.0, 0.0, 0.0)]);
    let head = extract_sub_polyline(&arrow, 1.25, 2.0).unwrap();
    assert_eq!(widths(&head), [(12.5, 3.0, 0.0), (20.0, 0.0, 0.0)]);
}

#[test]
fn extrim_keeps_the_arcs_of_a_heavy_polyline() {
    // Drawn from below, so the arc runs the other way seen from above.
    for facing in [1.0, -1.0] {
        let mut heavy = heavy_u();
        heavy.normal = Vector3::new(0.0, 0.0, facing);
        for vertex in &mut heavy.vertices {
            vertex.location.x = (vertex.location.x + 1.0) * facing;
            vertex.location.y += 1.0;
            vertex.bulge *= facing;
        }
        let pieces = extrim_in_square(EntityType::Polyline2D(Box::new(heavy)), false).unwrap();
        let [EntityType::LwPolyline(rest)] = pieces.as_slice() else { panic!("{pieces:?}") };
        let points: Vec<_> = rest.vertices.iter().map(|v| (v.location.x, v.location.y)).collect();
        assert_eq!(points, [(10.0, 1.0), (11.0, 1.0), (11.0, 5.0), (10.0, 5.0)]);
        assert_eq!(rest.vertices[1].bulge, 1.0);
        assert_eq!(rest.normal.z, 1.0);
        assert_eq!(rest.elevation, 3.0 * facing);
    }
}

#[test]
fn a_3d_polyline_is_cut_and_extended_in_space() {
    let poly = || with_handle(EntityType::Polyline3D(Box::new(stairs())), 1);

    let mut trim = TrimCommand::with_cutting_edges(
        vec![poly(), upright(5.0, 2), upright(15.0, 3)],
        vec![Handle::new(2), Handle::new(3)],
    );
    let pieces = picked(&mut trim, [10.0, 5.0]);
    let [low, high] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert_eq!(path(low), [[0.0, 0.0, 0.0], [5.0, 0.0, 5.0]]);
    assert_eq!(path(high), [[15.0, 10.0, 20.0], [20.0, 10.0, 30.0]]);

    let mut extend =
        ExtendCommand::with_boundary_edges(vec![poly(), upright(25.0, 2)], vec![Handle::new(2)]);
    let pieces = picked(&mut extend, [19.0, 10.0]);
    let [longer] = pieces.as_slice() else { panic!("{pieces:?}") };
    let points = path(longer);
    assert_eq!(points.len(), 4);
    assert_eq!((points[0], points[3]), ([0.0, 0.0, 0.0], [25.0, 10.0, 40.0]));

    let mut leaving = stairs();
    leaving.vertices = [[5.0, 5.0, 0.0], [15.0, 5.0, 10.0], [15.0, 15.0, 20.0]]
        .map(|p| Vertex3DPolyline::new(Vector3::new(p[0], p[1], p[2])))
        .to_vec();
    let pieces = extrim_in_square(EntityType::Polyline3D(Box::new(leaving)), false).unwrap();
    let [rest] = pieces.as_slice() else { panic!("{pieces:?}") };
    assert_eq!(path(rest), [[10.0, 5.0, 5.0], [15.0, 5.0, 10.0], [15.0, 15.0, 20.0]]);
}

#[test]
fn a_closed_3d_polyline_opens_where_it_is_trimmed() {
    let mut ring = Polyline3D::new();
    ring.vertices = [[0.0, 0.0, 0.0], [10.0, 0.0, 10.0], [10.0, 10.0, 10.0], [0.0, 10.0, 0.0]]
        .map(|p| Vertex3DPolyline::new(Vector3::new(p[0], p[1], p[2])))
        .to_vec();
    ring.close();
    let ring = with_handle(EntityType::Polyline3D(Box::new(ring)), 1);
    let mut trim = TrimCommand::with_cutting_edges(vec![ring, upright(5.0, 2)], vec![Handle::new(2)]);
    let pieces = picked(&mut trim, [10.0, 5.0]);
    let [rest] = pieces.as_slice() else { panic!("{pieces:?}") };
    // Over the seam at the first corner, in one piece.
    assert_eq!(path(rest), [[5.0, 10.0, 5.0], [0.0, 10.0, 0.0], [0.0, 0.0, 0.0], [5.0, 0.0, 5.0]]);
}

#[test]
fn an_elliptical_arc_extends_from_either_end() {
    let arc = |start: f64, end: f64| {
        let mut e = document::entities::Ellipse::new();
        e.major_axis = Vector3::new(10.0, 0.0, 0.0);
        e.minor_axis_ratio = 0.5;
        e.start_parameter = start.to_radians();
        e.end_parameter = end.to_radians();
        with_handle(EntityType::Ellipse(Box::new(e)), 1)
    };
    let extended = |target: EntityType, at: [f64; 2]| {
        let mut extend =
            ExtendCommand::with_boundary_edges(vec![target, upright(-5.0, 2)], vec![Handle::new(2)]);
        let pieces = picked(&mut extend, at);
        let [EntityType::Ellipse(e)] = pieces.as_slice() else { panic!("{pieces:?}") };
        [e.start_parameter.to_degrees(), e.end_parameter.to_degrees()]
    };
    let near = |got: [f64; 2], want: [f64; 2]| {
        assert!((0..2).all(|i| (got[i] - want[i]).abs() < 1e-6), "{got:?} instead of {want:?}");
    };
    let point = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [10.0 * cos, 5.0 * sin]
    };
    // The upright line crosses the ellipse at 120 and 240 degrees.
    near(extended(arc(0.0, 45.0), point(40.0)), [0.0, 120.0]);
    near(extended(arc(0.0, 45.0), point(5.0)), [240.0, 45.0]);
    // One whose span runs over the zero parameter.
    near(extended(arc(300.0, 60.0), point(50.0)), [300.0, 120.0]);
    near(extended(arc(300.0, 60.0), point(310.0)), [240.0, 60.0]);
}
