use super::*;
use document::EntityType;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

// Two nested rectangles, regardless of draw order, the resolution must be
// deterministic and independent of which was drawn first.
fn nested(draw_order: bool) -> Vec<Vec<[f64; 2]>> {
    let big = rect(-10.0, -10.0, 10.0, 10.0);
    let small = rect(-5.0, -5.0, 5.0, 5.0);
    if draw_order {
        vec![big, small]
    } else {
        vec![small, big]
    }
}

#[test]
fn click_inside_small_hatches_only_small() {
    for order in [true, false] {
        let rings = resolve_hatch_rings(&nested(order), [0.0, 0.0]).unwrap();
        // Exactly one ring (no hole) and it is the small rectangle.
        assert_eq!(rings.len(), 1, "order {order}");
        assert_eq!(rings[0].len(), 4);
        assert!((rings[0][0][0] - (-5.0)).abs() < 1e-9, "order {order}");
    }
}

#[test]
fn click_between_hatches_ring_with_hole() {
    for order in [true, false] {
        let rings = resolve_hatch_rings(&nested(order), [8.0, 0.0]).unwrap();
        // Outer ring + the small rectangle as a hole.
        assert_eq!(rings.len(), 2, "order {order}");
        // Outer is the big rectangle.
        assert!((rings[0][0][0] - (-10.0)).abs() < 1e-9, "order {order}");
        // Hole is the small rectangle.
        assert!((rings[1][0][0] - (-5.0)).abs() < 1e-9, "order {order}");
    }
}

/// The boundary sources of closed rings and loose lines, one per outline.
fn sources_of(
    outlines: &[Vec<[f64; 2]>],
) -> rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource> {
    outlines
        .iter()
        .enumerate()
        .map(|(index, outline)| {
            let closing = usize::from(outline.len() > 2);
            let segments: Vec<Line> = outline
                .iter()
                .copied()
                .zip(outline.iter().copied().cycle().skip(1))
                .take(outline.len() - 1 + closing)
                .map(|(start, end)| Line { start, end })
                .collect();
            let source = crate::scene::BoundarySource {
                curves: segments.iter().copied().map(Curve::Line).collect(),
                segments,
            };
            (Handle::new(1 + index as u64), source)
        })
        .collect()
}

fn circle(radius: f64) -> Vec<[f64; 2]> {
    (0..64)
        .map(|step| {
            let (sin, cos) = (step as f64 / 64.0 * std::f64::consts::TAU).sin_cos();
            [1000.0 + radius * cos, 2000.0 + radius * sin]
        })
        .collect()
}

/// Half a ring lies round the half disc that was cut off with it. Both
/// meet the cut and share the inner arc, so the half disc is a neighbour.
#[test]
fn half_a_ring_leaves_out_the_half_disc_beside_it() {
    let upright = vec![[1000.0, 1994.0], [1000.0, 2006.0]];
    let flat = vec![[994.0, 2000.0], [1006.0, 2000.0]];
    for (cut, picks) in [
        (upright, [[1004.0, 2000.5], [996.0, 2000.5]]),
        (flat, [[1000.5, 2004.0], [1000.5, 1996.0]]),
    ] {
        let sources = sources_of(&[circle(5.0), circle(3.0), cut]);
        for pick in picks {
            let faces = crate::scene::boundary_faces_around(&sources, pick, 0.0);
            for rings in [picked_hatch_rings(&faces, pick), resolve_hatch_rings(&faces, pick)] {
                let rings = rings.expect("the pick is inside half the ring");
                assert_eq!(rings.len(), 1, "a loop too many for the pick at {pick:?}");
                let half_ring = (polygon_area(&circle(5.0)) - polygon_area(&circle(3.0))) / 2.0;
                assert!((polygon_area(&rings[0]) - half_ring).abs() < 1e-6);
            }
        }
    }
}

/// An island in two halves is two islands: they touch each other, not the
/// outline round them.
#[test]
fn an_island_cut_in_two_stays_out_of_the_fill() {
    let around = rect(-10.0, -10.0, 10.0, 10.0);
    let sources = sources_of(&[around, rect(-4.0, -4.0, 0.0, 4.0), rect(0.0, -4.0, 4.0, 4.0)]);
    let faces = crate::scene::boundary_faces_around(&sources, [8.0, 0.0], 0.0);
    let rings = picked_hatch_rings(&faces, [8.0, 0.0]).expect("the pick is inside the outline");
    assert_eq!(rings.len(), 3);
}

#[test]
fn click_outside_returns_none() {
    assert!(resolve_hatch_rings(&nested(true), [50.0, 50.0]).is_none());
}

#[test]
fn hatch_pick_finds_region_and_island_among_far_clutter() {
    let mut sources = rustc_hash::FxHashMap::default();
    let mut add_ring = |base: u64, ring: &[[f64; 2]]| {
        for (index, (start, end)) in ring
            .iter()
            .copied()
            .zip(ring.iter().copied().cycle().skip(1))
            .take(ring.len())
            .enumerate()
        {
            let segment = Line { start, end };
            sources.insert(
                Handle::new(base + index as u64),
                crate::scene::BoundarySource {
                    segments: vec![segment],
                    curves: vec![Curve::Line(segment)],
                },
            );
        }
    };
    add_ring(1, &rect(-10.0, -10.0, 10.0, 10.0));
    add_ring(10, &rect(-2.0, -2.0, 2.0, 2.0));
    for index in 0..64 {
        let x = 100.0 + index as f64 * 4.0;
        let segment = Line {
            start: [x, 100.0],
            end: [x + 1.0, 100.0],
        };
        sources.insert(
            Handle::new(100 + index),
            crate::scene::BoundarySource {
                segments: vec![segment],
                curves: Vec::new(),
            },
        );
    }

    let mut command = HatchCommand::new(sources, Vec::new(), None, WorkingPlane::default());
    command.on_point(DVec3::new(5.0, 5.0, 0.0));
    assert_eq!(command.point_regions.len(), 1);
    assert_eq!(command.point_regions[0].len(), 2, "outer ring plus island");
}

/// A hatch over many selected outlines reads each boundary source a few
/// times. Reading every source again for each outline made HATCH take
/// seconds to start on a few thousand selected objects, and four times
/// as long for twice as many.
#[test]
fn hatch_over_many_selected_outlines_reads_each_source_a_few_times() {
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;

    const OUTLINES: usize = 400;
    let mut scene = crate::scene::Scene::new();
    let handles: Vec<Handle> = (0..OUTLINES)
        .map(|index| {
            let x = (index % 20) as f64 * 10.0;
            let y = (index / 20) as f64 * 10.0;
            let mut outline = LwPolyline::new();
            outline.vertices = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]
                .into_iter()
                .map(|(dx, dy)| LwVertex::new(Vector2::new(x + dx, y + dy)))
                .collect();
            outline.is_closed = true;
            scene.add_entity(EntityType::LwPolyline(outline))
        })
        .collect();
    let plane = WorkingPlane::default();
    let sources = scene.boundary_sources_on_plane(plane, 1.0e-6);
    assert_eq!(sources.len(), OUTLINES);
    let command = HatchCommand::new(sources, handles.clone(), None, plane);
    assert_eq!(command.object_regions.len(), OUTLINES);

    let examined = || crate::scene::PLACES_EXAMINED.with(std::cell::Cell::get);
    let before = examined();
    let preview = command.hatch_panel().and_then(|c| c.hatch_preview_models()).expect("a hatch preview");
    let examined = examined() - before;

    // The hatch is the same whatever the search costs: one loop for each
    // outline, bounded by that outline alone.
    assert_eq!(preview.len(), 1);
    let paths = preview[0].boundary_paths.as_ref().expect("boundary paths");
    assert_eq!(paths.len(), OUTLINES);
    let mut bounded_by: Vec<Handle> = paths
        .iter()
        .map(|path| match path.boundary_handles.as_slice() {
            [handle] => *handle,
            other => panic!("a loop bounded by {other:?}"),
        })
        .collect();
    bounded_by.sort_by_key(|handle| handle.value());
    let mut expected = handles;
    expected.sort_by_key(|handle| handle.value());
    assert_eq!(bounded_by, expected);

    assert!(
        examined <= 100 * OUTLINES,
        "the hatch read {examined} places for {OUTLINES} outlines"
    );
}

/// A block reference is one boundary source however much it holds. Reading
/// all of it for each of its outlines froze HATCH for minutes.
#[test]
fn hatch_over_one_source_with_many_outlines_reads_what_is_near_each() {
    const OUTLINES: usize = 400;
    let segments: Vec<Line> = (0..OUTLINES)
        .flat_map(|index| {
            let (x, y) = ((index % 20) as f64 * 10.0, (index / 20) as f64 * 10.0);
            let ring = rect(x, y, x + 8.0, y + 6.0);
            (0..4).map(move |side| Line {
                start: ring[side],
                end: ring[(side + 1) % 4],
            })
        })
        .collect();
    let handle = Handle::new(1);
    let sources = [(
        handle,
        crate::scene::BoundarySource {
            curves: Vec::new(),
            segments,
        },
    )]
    .into_iter()
    .collect();
    let command = HatchCommand::new(sources, vec![handle], None, WorkingPlane::default());
    assert_eq!(command.object_regions.len(), OUTLINES);

    let examined = || crate::scene::PLACES_EXAMINED.with(std::cell::Cell::get);
    let before = examined();
    let preview = command
        .hatch_panel()
        .and_then(|c| c.hatch_preview_models())
        .expect("a hatch preview");
    let examined = examined() - before;

    let paths = preview[0].boundary_paths.as_ref().expect("boundary paths");
    assert_eq!(paths.len(), OUTLINES);
    assert!(paths.iter().all(|path| path.boundary_handles == [handle]));
    assert!(
        examined <= 100 * OUTLINES,
        "the hatch read {examined} places for {OUTLINES} outlines"
    );
}

#[test]
fn three_nested_levels() {
    let a = rect(-30.0, -30.0, 30.0, 30.0);
    let b = rect(-15.0, -15.0, 15.0, 15.0);
    let c = rect(-5.0, -5.0, 5.0, 5.0);
    // Click in the middle ring (between b and c).
    let rings = resolve_hatch_rings(&[a.clone(), b.clone(), c.clone()], [10.0, 0.0]).unwrap();
    assert_eq!(rings.len(), 2, "middle ring fill with inner hole");
    // Click inside the innermost.
    let rings = resolve_hatch_rings(&[a, b, c], [0.0, 0.0]).unwrap();
    assert_eq!(rings.len(), 1, "innermost fill has no hole");
}

#[test]
fn click_outer_band_only_direct_child_is_hole() {
    let a = rect(-30.0, -30.0, 30.0, 30.0);
    let b = rect(-15.0, -15.0, 15.0, 15.0);
    let c = rect(-5.0, -5.0, 5.0, 5.0);
    // Click in the outermost band (between a and b): fill = a with only its
    // direct child b as a hole. The grandchild c must be excluded — adding
    // it would flip the innermost square back on under even-odd fill.
    let rings = resolve_hatch_rings(&[a, b, c], [20.0, 0.0]).unwrap();
    assert_eq!(rings.len(), 2, "outer band = a with b as its only hole");
    assert!((rings[0][0][0] - (-30.0)).abs() < 1e-9, "outer ring is a");
    assert!(
        (rings[1][0][0] - (-15.0)).abs() < 1e-9,
        "hole is direct child b"
    );
}

#[test]
fn boundary_region_keeps_a_selected_hole_in_one_entity() {
    let rings = vec![rect(-10.0, -10.0, 10.0, 10.0), rect(-2.0, -2.0, 2.0, 2.0)];
    let segments: Vec<Line> = rings
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .copied()
                .zip(ring.iter().copied().cycle().skip(1))
                .take(ring.len())
                .map(|(start, end)| Line { start, end })
        })
        .collect();
    let mut sources = rustc_hash::FxHashMap::default();
    sources.insert(
        Handle::new(1),
        crate::scene::BoundarySource {
            curves: segments.iter().cloned().map(Curve::Line).collect(),
            segments,
        },
    );
    let mut command = BoundaryCommand::new(sources, Vec::new(), WorkingPlane::default(), 0.0);
    command.point_regions = vec![rings];
    command.output_region = true;

    let entities = command.make_entities();
    let [EntityType::Region(region)] = entities.as_slice() else {
        panic!("expected one region");
    };
    assert_eq!(region.wires.len(), 2);
}

#[test]
fn hatch_panel_settings_reach_the_hatch() {
    let mut command = HatchCommand::new(
        Default::default(),
        Vec::new(),
        None,
        WorkingPlane::default(),
    );
    let mut settings = command.hatch_panel().and_then(|c| c.hatch_settings()).unwrap();
    assert_eq!(
        (settings.fill.clone(), settings.scale),
        (HatchFill::Solid, 1.0)
    );
    settings.fill = HatchFill::Pattern("ANSI37".into());
    settings.scale = 2.5;
    settings.angle_deg = 30.0;
    settings.method = 2;
    settings.keep_boundaries = true;
    if let Some(c) = command.hatch_panel_mut() {
        c.set_hatch_settings(settings);
    }
    // Separate hatches turned on drops keeping boundaries, as at the prompt.
    let mut settings = command.hatch_panel().and_then(|c| c.hatch_settings()).unwrap();
    settings.separate = true;
    if let Some(c) = command.hatch_panel_mut() {
        c.set_hatch_settings(settings);
    }
    let settings = command.hatch_panel().and_then(|c| c.hatch_settings()).unwrap();
    assert_eq!(settings.method, 2);
    assert!(settings.separate && !settings.keep_boundaries);
    assert!((settings.angle_deg - 30.0).abs() < 1e-4);
    let hatch = command.make_hatch(vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]);
    assert_eq!((hatch.name.as_str(), hatch.scale), ("ANSI37", 2.5));
}
