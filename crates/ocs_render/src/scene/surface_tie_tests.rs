//! SURFACETIE at survey coordinates (E 500,000 / N 6,000,000).

use super::*;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

fn p(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(E + x, N + y, z)
}

/// A 200 m square centred on (E, N) in 10 m squares at `z(x, y)` (local),
/// `hole(column, row)` hidden (column 10 starts at x = 0, row 10 at y = 0).
fn ground_mesh(
    z: impl Fn(f64, f64) -> f64,
    hole: impl Fn(usize, usize) -> bool,
) -> (Vec<Vector3>, Vec<[usize; 3]>, Vec<bool>) {
    let n = 20;
    let mut vertices = Vec::new();
    for r in 0..=n {
        for c in 0..=n {
            let (x, y) = (10.0 * c as f64 - 100.0, 10.0 * r as f64 - 100.0);
            vertices.push(p(x, y, z(x, y)));
        }
    }
    let at = |c: usize, r: usize| r * (n + 1) + c;
    let (mut triangles, mut drawn) = (Vec::new(), Vec::new());
    for r in 0..n {
        for c in 0..n {
            triangles.push([at(c, r), at(c + 1, r), at(c + 1, r + 1)]);
            triangles.push([at(c, r), at(c + 1, r + 1), at(c, r + 1)]);
            drawn.extend([!hole(c, r); 2]);
        }
    }
    (vertices, triangles, drawn)
}

fn ground(
    z: impl Fn(f64, f64) -> f64,
    hole: impl Fn(usize, usize) -> bool,
) -> ocs_tin::TriangleCut {
    let (v, t, d) = ground_mesh(z, hole);
    let v = v.into_iter().map(engine_point).collect();
    ocs_tin::TriangleCut::new(v, t, &d).unwrap()
}

fn flat() -> ocs_tin::TriangleCut {
    ground(|_, _| 10.0, |_, _| false)
}

/// 1 in 2 in cut, 1 in 4 in fill, every metre, out to 50 m.
fn settings(side: TieSide, corners: Corners) -> TieSettings {
    TieSettings {
        side,
        cut_grade: 0.5,
        fill_grade: 0.25,
        interval: 1.0,
        corners,
        start: None,
        stop: None,
        max_distance: 50.0,
        batter_lines: true,
    }
}

fn all(_: f64, _: Vector3) -> bool {
    true
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Local (x, y, z) of a point.
fn local(q: Vector3) -> (f64, f64, f64) {
    (q.x - E, q.y - N, q.z)
}

/// An L: east 20 m from the origin, then north 20 m, at elevation `z`.
fn ell(z: f64) -> Vec<Vector3> {
    vec![p(0.0, 0.0, z), p(20.0, 0.0, z), p(20.0, 20.0, z)]
}

#[test]
fn slopes_are_read_as_1_in_x_x_to_1_or_percent() {
    for text in ["1 in 4", "4:1", "25%", " 1 IN 4 ", "25 %"] {
        assert!(parse_slope(text).is_some_and(|g| near(g, 0.25)), "{text}");
    }
    assert!(parse_slope("1 in 1.5").is_some_and(|g| near(g, 1.0 / 1.5)));
    for text in ["", "4", "0:1", "1 in 0", "-25%", "x:1"] {
        assert_eq!(parse_slope(text), None, "{text}");
    }
}

#[test]
fn fill_batters_on_the_right_run_down_to_level_ground() {
    // 2 m above level ground at 1 in 4: daylight 8 m to the right (south).
    let base = [p(0.0, 0.0, 12.0), p(20.0, 0.0, 12.0)];
    let tie = work_out(
        &base,
        &flat(),
        &settings(TieSide::Right, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.stations, 21);
    assert!(tie.missing.is_empty());
    assert_eq!(tie.strings.len(), 1);
    let s = &tie.strings[0];
    assert_eq!(s.points.len(), 21);
    assert_eq!(s.batters.len(), 21);
    for (k, q) in s.points.iter().enumerate() {
        let (x, y, z) = local(*q);
        assert!(
            near(x, k as f64) && near(y, -8.0) && near(z, 10.0),
            "{k}: {:?}",
            local(*q)
        );
    }
}

#[test]
fn cut_batters_on_the_left_run_up_to_level_ground() {
    // 3 m below at 1 in 2: daylight 6 m to the left (north).
    let base = [p(0.0, 0.0, 7.0), p(20.0, 0.0, 7.0)];
    let tie = work_out(
        &base,
        &flat(),
        &settings(TieSide::Left, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.strings.len(), 1);
    assert!(tie.strings[0]
        .points
        .iter()
        .all(|q| near(local(*q).1, 6.0) && near(q.z, 10.0)));
}

#[test]
fn stations_fall_every_interval_and_at_every_vertex() {
    let base = [p(0.0, 0.0, 12.0), p(2.5, 0.0, 12.0), p(5.0, 0.0, 12.0)];
    let tie = work_out(
        &base,
        &flat(),
        &settings(TieSide::Right, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    let chainages: Vec<f64> = tie.strings[0].batters.iter().map(|b| b.chainage).collect();
    assert_eq!(chainages.len(), 7, "{chainages:?}");
    assert!(
        [0.0, 1.0, 2.0, 2.5, 3.0, 4.0, 5.0]
            .iter()
            .zip(&chainages)
            .all(|(a, b)| near(*a, *b)),
        "{chainages:?}"
    );
}

#[test]
fn a_round_corner_fans_its_batters_round_the_vertex() {
    let tie = work_out(
        &ell(12.0),
        &flat(),
        &settings(TieSide::Right, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.strings.len(), 1);
    let s = &tie.strings[0];
    let fan: Vec<&Batter> = s
        .batters
        .iter()
        .filter(|b| near(b.chainage, 20.0))
        .collect();
    // A quarter turn 8 m out, about a metre apart: 13 steps.
    assert_eq!(fan.len(), 14);
    for b in &fan {
        let (x, y, z) = local(b.daylight);
        assert!(
            near((x - 20.0).hypot(y), 8.0) && near(z, 10.0),
            "{:?}",
            local(b.daylight)
        );
    }
    let (first, last) = (local(fan[0].daylight), local(fan[13].daylight));
    assert!(
        near(first.0, 20.0) && near(first.1, -8.0) && near(last.0, 28.0) && near(last.1, 0.0),
        "{first:?} {last:?}"
    );
    assert_eq!(tie.stations, 20 + 14 + 20);
}

#[test]
fn a_square_corner_runs_both_faces_on_until_they_meet() {
    let tie = work_out(
        &ell(12.0),
        &flat(),
        &settings(TieSide::Right, Corners::Square),
        &[],
        &all,
    )
    .unwrap();
    let s = &tie.strings[0];
    let corner: Vec<&Batter> = s
        .batters
        .iter()
        .filter(|b| near(b.chainage, 20.0))
        .collect();
    assert_eq!(corner.len(), 1);
    let (x, y, z) = local(corner[0].daylight);
    assert!(
        near(x, 28.0) && near(y, -8.0) && near(z, 10.0),
        "{:?}",
        local(corner[0].daylight)
    );
    // The daylight string is the square outline 8 m out.
    assert!(s
        .points
        .iter()
        .map(|q| local(*q))
        .all(|(x, y, _)| near(y, -8.0) || near(x, 28.0)));
}

#[test]
fn an_inside_corner_meets_along_its_valley_without_loops() {
    let tie = work_out(
        &ell(12.0),
        &flat(),
        &settings(TieSide::Left, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.strings.len(), 1);
    let s = &tie.strings[0];
    let pts: Vec<(f64, f64, f64)> = s.points.iter().map(|q| local(*q)).collect();
    // Along y = 8 to x = 12, then up x = 12: the valley's daylight at (12, 8).
    assert!(
        pts.iter()
            .all(|&(x, y, _)| (near(y, 8.0) && x <= 12.0 + 1e-6)
                || (near(x, 12.0) && y >= 8.0 - 1e-6)),
        "{pts:?}"
    );
    assert!(pts.iter().any(|&(x, y, _)| near(x, 12.0) && near(y, 8.0)));
    assert!(
        pts.windows(2)
            .all(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) > 1e-9),
        "no doubled point: {pts:?}"
    );
    assert!(tie.trimmed > 0);
    assert!(tie.missing.is_empty());
}

#[test]
fn start_and_stop_chainages_limit_the_batters() {
    let base = [p(0.0, 0.0, 12.0), p(20.0, 0.0, 12.0)];
    let s = TieSettings {
        start: Some(3.5),
        stop: Some(12.0),
        ..settings(TieSide::Right, Corners::Round)
    };
    let ends = [3.5, 12.0];
    let keep = |c: f64, _: Vector3| (3.5 - 1e-9..=12.0 + 1e-9).contains(&c);
    let tie = work_out(&base, &flat(), &s, &ends, &keep).unwrap();
    let chainages: Vec<f64> = tie.strings[0].batters.iter().map(|b| b.chainage).collect();
    assert_eq!(chainages.len(), 10, "{chainages:?}");
    assert!(near(chainages[0], 3.5) && near(chainages[9], 12.0));
    assert!(near(local(tie.strings[0].points[0]).0, 3.5));
    let base_under = &tie.strings[0].base;
    assert!(
        near(local(base_under[0]).0, 3.5) && near(local(base_under[base_under.len() - 1]).0, 12.0)
    );
}

#[test]
fn stations_without_daylight_break_the_string_and_are_listed() {
    // The square x 10..20, y -10..0 is a hole: the batters from x 11 to 19
    // daylight 8 m south, in it.
    let g = ground(|_, _| 10.0, |c, r| c == 11 && r == 9);
    let base = [p(0.0, 0.0, 12.0), p(30.0, 0.0, 12.0)];
    let tie = work_out(
        &base,
        &g,
        &settings(TieSide::Right, Corners::Round),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.strings.len(), 2);
    for c in 11..=19 {
        assert!(
            tie.missing
                .iter()
                .any(|m| near(m.chainage, f64::from(c)) && m.why == Missing::InGap),
            "{c}: {:?}",
            tie.missing
        );
    }
    assert!(
        tie.missing
            .iter()
            .all(|m| (10.0..=20.0).contains(&m.chainage)),
        "{:?}",
        tie.missing
    );
    // And a batter longer than the maximum distance is not reached.
    let short = TieSettings {
        max_distance: 5.0,
        ..settings(TieSide::Right, Corners::Round)
    };
    let tie = work_out(&base, &flat(), &short, &[], &all).unwrap();
    assert!(tie.strings.is_empty());
    assert_eq!(tie.missing.len(), 31);
    assert!(tie.missing.iter().all(|m| m.why == Missing::NotReached));
}

#[test]
fn a_closed_string_gives_a_closed_daylight_ring() {
    // A 20 m square pad 2 m up, batters outside (on the right, going round
    // anticlockwise), square corners: the ring 8 m out.
    let pad = vec![
        p(0.0, 0.0, 12.0),
        p(20.0, 0.0, 12.0),
        p(20.0, 20.0, 12.0),
        p(0.0, 20.0, 12.0),
        p(0.0, 0.0, 12.0),
    ];
    let tie = work_out(
        &pad,
        &flat(),
        &settings(TieSide::Right, Corners::Square),
        &[],
        &all,
    )
    .unwrap();
    assert_eq!(tie.strings.len(), 1);
    let s = &tie.strings[0];
    assert!(s.closed);
    assert_eq!(s.points.len(), 80);
    assert!(s
        .points
        .iter()
        .map(|q| local(*q))
        .all(|(x, y, _)| near(x, -8.0) || near(x, 28.0) || near(y, -8.0) || near(y, 28.0)));
    let defs = surface_definitions(&tie);
    assert!(matches!(
        defs[1].operation,
        c3d::TinOperation::Boundary {
            boundary_type: c3d::TinBoundaryType::Outer,
            ..
        }
    ));
    assert!(matches!(
        defs[2].operation,
        c3d::TinOperation::Boundary {
            boundary_type: c3d::TinBoundaryType::Hide,
            ..
        }
    ));
}

/// A drawing with a level TIN surface at `z` and a 3D polyline base string.
fn drawing(z: f64, base: Vec<Vector3>) -> (Document, Handle, Handle) {
    ocs_model::entities::civil::use_surface_engine();
    let mut doc = Document::new();
    let target = target_surface(&mut doc, z);
    let polyline = Polyline3D::from_points(base);
    let base = doc.add_entity(EntityType::Polyline3D(Box::new(polyline))).unwrap();
    (doc, base, target)
}

fn target_surface(doc: &mut Document, z: f64) -> Handle {
    let (v, t, d) = ground_mesh(|_, _| z, |_, _| false);
    let hidden: Vec<bool> = d.iter().map(|d| !d).collect();
    c3d::add_tin_surface_from_triangles(doc, "Ground", &v, &t, &hidden, None).unwrap()
}

fn link(base: Handle, target: Handle) -> TieLink {
    TieLink {
        base,
        target,
        alignment: None,
        surface: None,
        settings: settings(TieSide::Right, Corners::Square),
    }
}

/// The 3D polylines a tie's block holds.
fn strings(doc: &Document, insert: Handle) -> Vec<Polyline3D> {
    let record = record_of(doc, insert).unwrap();
    let record = doc
        .block_records
        .iter()
        .find(|r| r.handle == record)
        .unwrap();
    record
        .entity_handles
        .iter()
        .filter_map(|h| match doc.get_entity(*h) {
            Some(EntityType::Polyline3D(p)) => Some(p.as_ref().clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tie_keeps_its_inputs_and_follows_a_raised_surface() {
    let (mut doc, base, target) = drawing(10.0, ell(12.0));
    let (insert, report) = create(&mut doc, link(base, target), "0", true).unwrap();
    assert_eq!(report.strings, 1);
    assert!(report.missing.is_empty());
    let kept = link_of(doc.get_entity(insert).unwrap()).unwrap();
    assert_eq!(
        (kept.base, kept.target, kept.alignment),
        (base, target, None)
    );
    assert_eq!(kept.settings, link(base, target).settings);
    let surface = kept.surface.expect("its surface");
    // One daylight string and a batter line per station.
    let made = strings(&doc, insert);
    assert_eq!(made.len(), 1 + 41);
    assert!(made[0].vertices.iter().all(|v| near(v.position.z, 10.0)));
    // The tie's own surface runs from the base string out to the daylight.
    let tin = |doc: &Document| match doc.get_entity(surface) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a.tin_surface().unwrap(),
            _ => panic!("not a surface"),
        },
        _ => panic!("no surface"),
    };
    let zs = |doc: &Document| {
        let v = t_vertices(doc, surface);
        let used: Vec<f64> = tin(doc)
            .triangles
            .iter()
            .filter(|tr| tr.is_visible())
            .flat_map(|tr| tr.vertices.map(|i| v[i as usize].z))
            .collect();
        (
            used.iter().copied().fold(f64::INFINITY, f64::min),
            used.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let (lo, hi) = zs(&doc);
    assert!(near(lo, 10.0) && near(hi, 12.0), "{lo} {hi}");
    // The ground raised to 11 m: the daylight comes in to 4 m.
    let raised = target_surface(&mut doc, 11.0);
    let mut edited = doc.get_entity(raised).unwrap().clone();
    doc.remove_entity(raised);
    edited.common_mut().handle = target;
    *doc.get_entity_mut(target).unwrap() = edited;
    let report = update(&mut doc, insert).unwrap();
    assert_eq!(report.surface, Some(surface));
    let made = strings(&doc, insert);
    assert_eq!(made.len(), 1 + 41);
    let corner = made[0]
        .vertices
        .iter()
        .map(|v| local(v.position))
        .find(|(x, _, _)| near(*x, 24.0))
        .expect("the corner 4 m out");
    assert!(near(corner.1, -4.0) && near(corner.2, 11.0), "{corner:?}");
    let (lo, hi) = zs(&doc);
    assert!(near(lo, 11.0) && near(hi, 12.0), "{lo} {hi}");
}

fn t_vertices(doc: &Document, surface: Handle) -> Vec<Vector3> {
    match doc.get_entity(surface) {
        Some(EntityType::Extended(x)) => match &x.data {
            ExtendedEntityData::Civil(a) => a
                .tin_surface()
                .unwrap()
                .vertices
                .iter()
                .map(|v| v.position)
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

#[test]
fn a_tie_is_refused_for_bad_settings_and_unreadable_inputs() {
    let (mut doc, base, target) = drawing(10.0, ell(12.0));
    let bad = TieLink {
        settings: TieSettings {
            interval: 0.0,
            ..link(base, target).settings
        },
        ..link(base, target)
    };
    assert!(create(&mut doc, bad, "0", false).is_err());
    let reversed = TieLink {
        settings: TieSettings {
            start: Some(10.0),
            stop: Some(5.0),
            ..link(base, target).settings
        },
        ..link(base, target)
    };
    assert!(create(&mut doc, reversed, "0", false).is_err());
    // The surface as the base string, the base string as the surface.
    assert!(create(&mut doc, link(target, base), "0", false).is_err());
    assert!(!doc.entities().any(|e| link_of(e).is_some()));
}

/// A surface detached from its grading group covers what it covered before:
/// an area with a hole, one graded inside that hole, and so many others that
/// it takes more than 31 definitions.
#[test]
fn a_detached_surface_covers_the_same_ground() {
    ocs_model::entities::civil::use_surface_engine();
    let square = |x: f64, y: f64, side: f64, z: f64| -> Vec<Vector3> {
        [(0.0, 0.0), (side, 0.0), (side, side), (0.0, side), (0.0, 0.0)].map(|(u, v)| Vector3::new(x + u, y + v, z)).to_vec()
    };
    let mut faces = vec![vec![square(0.0, 0.0, 40.0, 5.0), square(10.0, 10.0, 20.0, 8.0)], vec![square(15.0, 15.0, 10.0, 9.0)]];
    faces.extend((0..18).map(|k| vec![square(50.0 + 12.0 * k as f64, 3.0, 10.0, k as f64)]));
    let expected = 40.0 * 40.0 - 20.0 * 20.0 + 100.0 + 18.0 * 100.0;
    let corners = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(10.0, 0.0, 2.0), Vector3::new(0.0, 10.0, 3.0)];
    let covered = |definitions: Vec<c3d::TinDefinition>| {
        let mut document = Document::new();
        let surface = c3d::create::add_tin_surface(&mut document, "Pad", &corners, None).unwrap();
        c3d::set_tin_surface_definitions(&mut document, surface, &definitions, true).unwrap();
        let tin = document.get_entity(surface).and_then(arch).and_then(|a| a.tin_surface()).expect("the mesh");
        tin.visible_triangles().map(|t| area(&t).abs()).sum::<f64>()
    };
    let attached = surface_definitions_with(&Tie::default(), faces.clone());
    let none = vec![(Vec::new(), Vec::new()); faces.len()];
    let mut detached = detached_definitions(&Tie::default(), faces, none);
    detached.iter_mut().for_each(as_detached);
    assert!(detached.len() > 31);
    let (attached, detached) = (covered(attached), covered(detached));
    assert!((attached - expected).abs() < 1e-6, "{attached} of {expected}");
    assert!((detached - expected).abs() < 1e-6, "{detached} of {expected}");
}
