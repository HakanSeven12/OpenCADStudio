use crate::command::{DocumentFeedback, DragSelection, HoverEntity, PreviewExtras};
use super::*;
use std::f64::consts::PI;
use crate::command::result::DocumentEdit;

mod curves;
mod extrim;

/// The lines each trimmed object became, as their two ends.
type LineEnds = Vec<(Handle, Vec<([f64; 2], [f64; 2])>)>;

fn rect_hatch(handle: u64, associative: bool) -> document::entities::Hatch {
    use document::entities::{BoundaryEdge, BoundaryPath, PolylineEdge};
    use document::types::Vector2;
    let mut hatch = document::entities::Hatch::new();
    hatch.common.handle = Handle::new(handle);
    hatch.is_associative = associative;
    hatch.is_solid = true;
    let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let mut boundary = BoundaryPath::new();
    boundary.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        corners
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    if associative {
        boundary.boundary_handles.push(Handle::new(50));
        boundary.flags.set_external(true);
    }
    hatch.paths.push(boundary);
    hatch
}

fn add_rect_hole(
    hatch: &mut document::entities::Hatch,
    xmin: f64,
    ymin: f64,
    xmax: f64,
    ymax: f64,
) {
    use document::entities::{BoundaryEdge, BoundaryPath, PolylineEdge};
    use document::types::Vector2;
    let points = [[xmin, ymin], [xmax, ymin], [xmax, ymax], [xmin, ymax]];
    let mut hole = BoundaryPath::new();
    hole.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        points
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(hole);
}

#[test]
fn trim_hover_spatial_index_is_lazily_cached_and_invalidated_on_rebuild() {
    let target = xline_at(0.0, 0.0, 10.0, 0.0, 1);
    let cutter = xline_at(5.0, -5.0, 5.0, 5.0, 2);
    let mut command = TrimCommand::new(vec![target, cutter]);
    assert!(command.geo_spatial.borrow().is_none());
    let nearby = command.nearby_geos(Handle::new(1));
    assert!(!nearby.is_empty());
    assert!(command.geo_spatial.borrow().is_some());
    command.rebuild_geos();
    assert!(command.geo_spatial.borrow().is_none());
}

#[test]
fn spatial_cut_index_retains_remote_unbounded_edges_but_omits_distant_lines() {
    let mut geos = vec![Geo::Line {
        handle: Handle::new(11),
        p1: [5.0, -1.0],
        p2: [5.0, 1.0],
    }];
    for index in 0..2_000u64 {
        let x = 100.0 + index as f64;
        geos.push(Geo::Line {
            handle: Handle::new(index + 100),
            p1: [x, 10.0],
            p2: [x, 20.0],
        });
    }
    geos.push(Geo::InfLine {
        handle: Handle::new(20_000),
        bx: 1000.0,
        by: 1000.0,
        dx: 0.0,
        dy: 1.0,
    });
    let index = TrimAabbIndex::new(geos.iter().map(trim_geo_aabb));
    let nearby = index.overlapping([0.0, -2.0, 10.0, 2.0]);
    assert_eq!(nearby, vec![0, geos.len() - 1]);
    let retained: Vec<_> = nearby.into_iter().map(|slot| geos[slot].clone()).collect();
    assert_eq!(
        line_seg_ts(0.0, 0.0, 10.0, 0.0, Handle::new(1), &retained),
        line_seg_ts(0.0, 0.0, 10.0, 0.0, Handle::new(1), &geos),
    );
}

#[test]
fn indexed_lowpoly_cut_matches_crossing_positions_with_thousands_of_edges() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = (0..=200)
        .map(|x| LwVertex::from_coords(x as f64, 0.0))
        .collect();
    let mut geos = vec![
        Geo::Line {
            handle: Handle::new(2),
            p1: [35.5, -3.0],
            p2: [35.5, 3.0],
        },
        Geo::Line {
            handle: Handle::new(3),
            p1: [155.5, -3.0],
            p2: [155.5, 3.0],
        },
    ];
    for index in 0..2_000u64 {
        let x = 400.0 + index as f64;
        geos.push(Geo::Line {
            handle: Handle::new(index + 100),
            p1: [x, -1.0],
            p2: [x, 1.0],
        });
    }
    let cuts = lwpoly_cut_params(&poly, &geos);
    assert_eq!(cuts.len(), 2);
    assert!((cuts[0] - 35.5).abs() < 1e-7);
    assert!((cuts[1] - 155.5).abs() < 1e-7);
}

#[test]
fn indexed_self_intersection_preserves_nonadjacent_bowtie_crossings() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [[0.0, 0.0], [2.0, 2.0], [0.0, 2.0], [2.0, 0.0]]
        .into_iter()
        .map(|xy| LwVertex::from_coords(xy[0], xy[1]))
        .collect();
    let geos = vec![Geo::Line {
        handle: poly.common.handle,
        p1: [0.0, 0.0],
        p2: [2.0, 2.0],
    }];
    assert_eq!(lwpoly_self_cut_params(&poly, &geos), vec![0.5, 2.5]);
}

#[test]
fn broadphase_trim_keeps_real_crossings_and_discards_distant_lines() {
    let target = Curve::Line(KernelLine {
        start: [0.0, 0.0],
        end: [10.0, 0.0],
    });
    let mut geos = vec![Geo::Line {
        handle: Handle::new(2),
        p1: [5.0, -3.0],
        p2: [5.0, 3.0],
    }];
    for n in 0..1000 {
        let x = 100.0 + n as f64;
        geos.push(Geo::Line {
            handle: Handle::new(n + 3),
            p1: [x, -1.0],
            p2: [x, 1.0],
        });
    }
    let cuts = cut_params(&target, Handle::new(1), &geos);
    assert_eq!(cuts.len(), 1);
    assert!((cuts[0] - 0.5).abs() < 1e-8);
    assert_eq!(
        trim_target_bounds(&Curve::Ray(KernelRay {
            origin: [0.0, 0.0],
            direction: [1.0, 0.0],
        })),
        None
    );
}

#[test]
fn hover_cut_cache_reuses_cuts_and_clears_on_boundary_rebuild() {
    let all = vec![
        xline_at(0.0, 5.0, 10.0, 5.0, 1),
        xline_at(5.0, -5.0, 5.0, 15.0, 2),
    ];
    let mut cmd = TrimCommand::new(all);
    let target = Handle::new(1);
    let first = cmd.cached_hover_cut_params(target).unwrap();
    assert_eq!(first.len(), 1);
    assert!(cmd.hover_cut_cache.contains_key(&target));
    assert_eq!(first, cmd.cached_hover_cut_params(target).unwrap());

    cmd.all_entities[1] = xline_at(50.0, -5.0, 50.0, 15.0, 2);
    cmd.rebuild_geos();
    assert!(cmd.hover_cut_cache.is_empty());
    assert!(cmd.cached_hover_cut_params(target).unwrap().is_empty());
}

#[test]
fn coincident_line_boundaries_produce_one_cut_even_with_reversed_duplicates() {
    let all = vec![
        xline_at(0.0, 5.0, 10.0, 5.0, 1),
        xline_at(5.0, -5.0, 5.0, 15.0, 2),
        xline_at(5.0, -5.0, 5.0, 15.0, 3),
        xline_at(5.0, 15.0, 5.0, -5.0, 4),
    ];
    let geos = build_geos(&all);
    let cuts = line_seg_ts(0.0, 5.0, 10.0, 5.0, Handle::new(1), &geos);
    assert_eq!(cuts.len(), 1, "duplicate cutters should create one cut");
    assert!((cuts[0] - 0.5).abs() < 1e-8);
}

#[test]
fn fence_candidates_skip_far_entities_without_losing_long_crossing_lines() {
    let all = vec![
        xline_at(-100.0, 5.0, 100.0, 5.0, 1),
        xline_at(3.0, 3.0, 8.0, 8.0, 2),
        xline_at(500.0, 500.0, 600.0, 600.0, 3),
    ];
    let index = ModifyEntityIndex::build(&all);
    let window = CrossingWindow {
        min: [0.0, 0.0],
        max: [10.0, 10.0],
    };
    let hits = trim_fence_candidates(&index, &[], Some(window)).unwrap();
    assert!(hits.contains(&Handle::new(1)));
    assert!(hits.contains(&Handle::new(2)));
    assert!(!hits.contains(&Handle::new(3)));
}

#[test]
fn crowded_crossing_preview_is_skipped_but_does_not_affect_final_cut() {
    let mut all: Vec<_> = (0..70)
        .map(|i| {
            xline_at(
                -2.0,
                1.0 + i as f64 * 0.1,
                12.0,
                1.0 + i as f64 * 0.1,
                i + 1,
            )
        })
        .collect();
    all.push(xline_at(5.0, -2.0, 5.0, 12.0, 100));
    let index = ModifyEntityIndex::build(&all);
    let geos = build_geos(&all);
    let window = CrossingWindow {
        min: [1.0, 1.0],
        max: [9.0, 9.0],
    };
    let fence = [[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0], [1.0, 1.0]];
    assert!(
        fence_result_preview(&all, &index, &geos, &fence, Some(window), false, false).is_empty()
    );
    let replacements = fence_pass(&all, &index, &geos, &fence, Some(window), false);
    assert!(
        !replacements.is_empty(),
        "actual TRIM must not inherit the preview cap"
    );
}

#[test]
fn trim_hatch_removes_clicked_side_and_detaches_association() {
    let hatch = rect_hatch(1, true);
    let boundary = xline_at(5.0, -2.0, 5.0, 12.0, 50);
    let all = vec![EntityType::Hatch(Box::new(hatch.clone())), boundary];
    let mut cmd = TrimCommand::new(all);
    assert!(cmd.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()));
    assert!(!cmd
        .hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(Handle::new(1), DVec3::new(2.0, 5.0, 0.0)))
        .is_empty());
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, edited)) =
        cmd.on_entity_pick(Handle::new(1), DVec3::new(2.0, 5.0, 0.0))
    else {
        panic!("TRIM should clip a picked hatch");
    };
    assert_eq!(handle, Handle::new(1));
    let EntityType::Hatch(trimmed) = &edited[0] else {
        panic!("HATCH expected");
    };
    assert!(!trimmed.is_associative);
    assert!(trimmed.paths.iter().all(|p| p.boundary_handles.is_empty()));
    assert_eq!(trimmed.common.handle, Handle::new(1));
    assert_eq!(trimmed.paths.len(), 1);
    let ring = crate::scene::hatch_path_ring(&trimmed.paths[0]).unwrap();
    assert!(ring.iter().all(|p| p[0] >= 5.0 - 1e-8));
    assert!((crate::entities::hatch::boundary_area(trimmed) - 50.0).abs() < 1e-7);
    assert!(hatch.is_associative, "input is unchanged");
    assert!(!hatch.paths[0].boundary_handles.is_empty());
}

#[test]
fn trim_hatch_preserves_untouched_hole_and_refuses_hole_crossing() {
    let mut hatch = rect_hatch(1, false);
    add_rect_hole(&mut hatch, 6.0, 3.0, 8.0, 7.0);
    let cutter = [Geo::Line {
        handle: Handle::new(50),
        p1: [5.0, -2.0],
        p2: [5.0, 12.0],
    }];
    let kept = trim_hatch_at(&hatch, &cutter, 2.0, 5.0).expect("hole retained");
    assert_eq!(kept.paths.len(), 2);
    assert!((crate::entities::hatch::boundary_area(&kept) - 42.0).abs() < 1e-7);
    let mut crossing = rect_hatch(1, false);
    add_rect_hole(&mut crossing, 4.0, 3.0, 6.0, 7.0);
    assert!(trim_hatch_at(&crossing, &cutter, 2.0, 5.0).is_none());
}

#[test]
fn trim_circle_inside_hatch_creates_exact_round_hole() {
    use std::f64::consts::PI;
    let hatch = rect_hatch(1, true);
    let cutter = [Geo::Circle {
        handle: Handle::new(70),
        cx: 5.0,
        cy: 5.0,
        r: 3.0,
    }];
    let result =
        trim_hatch_at(&hatch, &cutter, 5.0, 5.0).expect("circle inside hatch must make a hole");
    assert_eq!(result.paths.len(), 2);
    assert!(!result.is_associative);
    assert!(result
        .paths
        .iter()
        .all(|path| path.boundary_handles.is_empty()));
    assert!(matches!(result.paths[1].edges.first(),
            Some(document::entities::BoundaryEdge::CircularArc(arc))
                if arc.counter_clockwise && (arc.end_angle - arc.start_angle - std::f64::consts::TAU).abs() < 1e-9));
    assert!((crate::entities::hatch::boundary_area(&result) - (100.0 - PI * 9.0)).abs() < 1e-5);
    let render = crate::scene::Scene::hatch_model_from_dxf(&result, [1.0; 4])
        .expect("round hole must render as a HATCH");
    assert!(!render.fill_mesh().1.is_empty());
}

#[test]
fn trim_circle_intersecting_side_creates_exact_arc_notch() {
    let hatch = rect_hatch(1, false);
    let cutter = [Geo::Circle {
        handle: Handle::new(70),
        cx: 10.5,
        cy: 5.0,
        r: 3.0,
    }];
    let result = trim_hatch_at(&hatch, &cutter, 9.0, 5.0)
        .expect("circle crossing one side must cut a curved notch");
    assert_eq!(result.paths.len(), 1);
    let arcs: Vec<_> = result.paths[0]
        .edges
        .iter()
        .filter_map(|edge| {
            let document::entities::BoundaryEdge::CircularArc(arc) = edge else {
                return None;
            };
            Some(arc)
        })
        .collect();
    assert_eq!(arcs.len(), 1);
    assert!((arcs[0].center.x - 10.5).abs() < 1e-9);
    assert!((arcs[0].radius - 3.0).abs() < 1e-9);
    let area = crate::entities::hatch::boundary_area(&result);
    assert!(area > 0.0 && area < 100.0, "clipped area={area}");
    let render = crate::scene::Scene::hatch_model_from_dxf(&result, [1.0; 4])
        .expect("mixed lines and arc must render as a HATCH");
    assert!(!render.fill_mesh().1.is_empty());
}

#[test]
fn trim_command_click_and_hover_accepts_circle_as_cutting_boundary() {
    let mut circle = CircleEnt::from_coords(5.0, 5.0, 0.0, 3.0);
    circle.common.handle = Handle::new(70);
    let all = vec![
        EntityType::Hatch(Box::new(rect_hatch(1, true))),
        EntityType::Circle(circle),
    ];
    let mut cmd = TrimCommand::with_cutting_edges(all, vec![Handle::new(70)]);
    assert!(cmd.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()));
    let preview = cmd.on_hover_entity(Handle::new(1), DVec3::new(5.0, 5.0, 0.0));
    assert!(
        !preview.is_empty(),
        "circle cutter must produce hatch hover preview"
    );
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, results)) =
        cmd.on_entity_pick(Handle::new(1), DVec3::new(5.0, 5.0, 0.0))
    else {
        panic!("circle cutting edge must trim the picked hatch");
    };
    assert_eq!(handle, Handle::new(1));
    let EntityType::Hatch(hatch) = &results[0] else {
        panic!("hatch expected");
    };
    assert_eq!(hatch.paths.len(), 2);
}

#[test]
fn line_trim_preserves_exact_round_hole_after_circle_trim() {
    use std::f64::consts::PI;
    let source = rect_hatch(1, true);
    let circle = [Geo::Circle {
        handle: Handle::new(70),
        cx: 7.0,
        cy: 7.0,
        r: 1.0,
    }];
    let cut_circle =
        trim_hatch_at(&source, &circle, 7.0, 7.0).expect("first trim must make a round hole");
    assert_eq!(cut_circle.paths.len(), 2);
    let line = [Geo::Line {
        handle: Handle::new(71),
        p1: [5.0, -1.0],
        p2: [5.0, 11.0],
    }];
    let cut_line = trim_hatch_at(&cut_circle, &line, 2.0, 5.0)
        .expect("next trim by line must retain round hole");
    assert_eq!(cut_line.paths.len(), 2);
    assert!(matches!(
        cut_line.paths[1].edges.first(),
        Some(document::entities::BoundaryEdge::CircularArc(_))
    ));
    assert!((crate::entities::hatch::boundary_area(&cut_line) - (50.0 - PI)).abs() < 1.0e-5);
}

#[test]
fn line_trim_after_circular_notch_keeps_exact_analytic_arc() {
    let source = rect_hatch(1, false);
    let circle = [Geo::Circle {
        handle: Handle::new(70),
        cx: 10.5,
        cy: 5.0,
        r: 3.0,
    }];
    let notch =
        trim_hatch_at(&source, &circle, 9.0, 5.0).expect("first trim must create arc notch");
    let original_area = crate::entities::hatch::boundary_area(&notch);
    let line = [Geo::Line {
        handle: Handle::new(71),
        p1: [3.0, -1.0],
        p2: [3.0, 11.0],
    }];
    let trimmed = trim_hatch_at(&notch, &line, 1.0, 5.0)
        .expect("subsequent line must trim the already notched hatch");
    assert_eq!(trimmed.paths.len(), 1);
    assert!(trimmed.paths[0].edges.iter().any(|edge| matches!(
        edge, document::entities::BoundaryEdge::CircularArc(arc)
            if (arc.center.x - 10.5).abs() < 1.0e-9
                && (arc.radius - 3.0).abs() < 1.0e-9
    )));
    let area = crate::entities::hatch::boundary_area(&trimmed);
    assert!(area > 0.0 && area < original_area);
    assert!(crate::scene::Scene::hatch_model_from_dxf(&trimmed, [1.0; 4]).is_some());
}

#[test]
fn trim_click_erases_standalone_circular_hatch_not_plain_rectangle() {
    use document::entities::{BoundaryEdge, BoundaryPath, CircularArcEdge};
    use document::types::Vector2;
    let mut round = document::entities::Hatch::new();
    round.common.handle = Handle::new(90);
    round.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::CircularArc(CircularArcEdge {
        center: Vector2::new(5.0, 5.0),
        radius: 3.0,
        start_angle: 0.0,
        end_angle: std::f64::consts::TAU,
        counter_clockwise: true,
    }));
    round.paths.push(path);
    let all = vec![
        EntityType::Hatch(Box::new(round)),
        EntityType::Hatch(Box::new(rect_hatch(91, false))),
    ];
    let mut cmd = TrimCommand::new(all);
    cmd.mode = TrimMode::Pick;
    assert!(!cmd
        .hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(Handle::new(90), DVec3::new(5.0, 5.0, 0.0)))
        .is_empty());
    assert!(matches!(
        cmd.on_entity_pick(Handle::new(90), DVec3::new(5.0, 5.0, 0.0)),
        CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, pieces))
            if handle == Handle::new(90) && pieces.is_empty()
    ));
    assert!(
        matches!(
            cmd.on_entity_pick(Handle::new(91), DVec3::new(1.0, 1.0, 0.0)),
            CmdResult::ReportError(_)
        ),
        "ordinary polygon hatch without cutting boundary must survive"
    );
}

#[test]
fn trim_circle_never_cuts_holes_or_unrelated_regions() {
    let mut hatch = rect_hatch(1, false);
    add_rect_hole(&mut hatch, 4.0, 4.0, 6.0, 6.0);
    let cutter = [Geo::Circle {
        handle: Handle::new(70),
        cx: 5.0,
        cy: 5.0,
        r: 3.0,
    }];
    assert!(trim_hatch_at(&hatch, &cutter, 5.0, 5.0).is_none());
    let clean = rect_hatch(1, false);
    assert!(trim_hatch_at(&clean, &cutter, 1.0, 1.0).is_none());
    let outside = [Geo::Circle {
        handle: Handle::new(70),
        cx: 20.0,
        cy: 20.0,
        r: 3.0,
    }];
    assert!(trim_hatch_at(&clean, &outside, 5.0, 5.0).is_none());
}

#[test]
fn trim_hatch_rejects_cutter_that_does_not_span_boundary() {
    let hatch = rect_hatch(1, false);
    let too_short = [Geo::Line {
        handle: Handle::new(50),
        p1: [5.0, 3.0],
        p2: [5.0, 7.0],
    }];
    assert!(trim_hatch_at(&hatch, &too_short, 2.0, 5.0).is_none());
    let tangent = [Geo::Line {
        handle: Handle::new(50),
        p1: [10.0, -2.0],
        p2: [10.0, 12.0],
    }];
    assert!(trim_hatch_at(&hatch, &tangent, 2.0, 5.0).is_none());
}

fn xline_at(x1: f64, y1: f64, x2: f64, y2: f64, h: u64) -> EntityType {
    let mut l = LineEnt::new();
    l.start = Vector3::new(x1, y1, 0.0);
    l.end = Vector3::new(x2, y2, 0.0);
    l.common.handle = Handle::new(h);
    EntityType::Line(l)
}

fn vertical_boundary(x: f64, y1: f64, y2: f64, handle: u64) -> EntityType {
    xline_at(x, y1, x, y2, handle)
}

#[test]
fn extend_live_box_preview_shows_all_targets_without_modifying_them() {
    let all = vec![
        xline_at(0.0, 0.0, 0.0, 4.0, 1),
        xline_at(2.0, 0.0, 2.0, 5.0, 2),
        xline_at(-2.0, 10.0, 5.0, 10.0, 100),
    ];
    let mut cmd = ExtendCommand::new(all);
    cmd.mode = TrimMode::Pick;
    cmd.edge_set = vec![Handle::new(100)];
    cmd.rebuild_geos();
    let fence = [
        [-1.0, 3.0],
        [3.0, 3.0],
        [3.0, 6.0],
        [-1.0, 6.0],
        [-1.0, 3.0],
    ];
    let window = Some(([-1.0, 3.0], [3.0, 6.0]));
    let preview = cmd
        .drag_selection_mut().and_then(|c| c.on_drag_selection_preview(
            &fence,
            window,
            true,
            &[Handle::new(1), Handle::new(2), Handle::new(100)],
        ))
        .expect("EXTEND must preview crossing boxes");
    // Same cyan complete-object overlay and dashed added tail as a single
    // hover, once for every valid target (not for the cutting boundary).
    assert_eq!(
        preview.iter().filter(|w| w.name == "extend_prev").count(),
        2
    );
    assert_eq!(
        preview.iter().filter(|w| w.name == "extend_tail").count(),
        2
    );
    for wire in preview.iter().filter(|w| w.name == "extend_prev") {
        assert!(wire.points.iter().any(|p| (p[1] - 10.0).abs() < 1e-6));
    }
    assert!(cmd.pending.is_empty(), "preview must not commit geometry");
    assert_eq!(cmd.all_entities.len(), 3);
    // Mouse-up still computes actual edits even if a cached preview exists.
    assert!(matches!(
        cmd.drag_selection_mut().and_then(|c| c.on_drag_selection(&fence, window, true)),
        Some(CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements))) if replacements.len() == 2
    ));
}

#[test]
fn extend_crossing_box_reaches_one_common_horizontal_boundary() {
    let all = vec![
        xline_at(0.0, 0.0, 0.0, 4.0, 1),
        // Reversed direction: the upper endpoint is START, not END.
        xline_at(2.0, 5.0, 2.0, 1.0, 2),
        // Both ends in the box: only the upward extension is reachable.
        xline_at(4.0, 2.0, 4.0, 3.0, 3),
        xline_at(8.0, 0.0, 8.0, 4.0, 4),
        xline_at(-2.0, 10.0, 10.0, 10.0, 100),
    ];
    let mut cmd = ExtendCommand::new(all);
    cmd.mode = TrimMode::Pick;
    cmd.edge_set = vec![Handle::new(100)];
    cmd.rebuild_geos();
    let fence = [
        [-0.5, 1.5],
        [4.5, 1.5],
        [4.5, 6.0],
        [-0.5, 6.0],
        [-0.5, 1.5],
    ];
    let CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) = cmd
        .drag_selection_mut().and_then(|c| c.on_drag_selection(&fence, Some(([-0.5, 1.5], [4.5, 6.0])), true))
        .expect("EXTEND accepts crossing-box selection")
    else {
        panic!("the crossing box must extend all selected lines");
    };
    assert_eq!(replacements.len(), 3);
    assert!(replacements
        .iter()
        .all(|(handle, _)| *handle != Handle::new(4) && *handle != Handle::new(100)));
    for (handle, entities) in replacements {
        let EntityType::Line(line) = &entities[0] else {
            panic!("line expected");
        };
        if handle == Handle::new(2) {
            assert!((line.start.y - 10.0).abs() < 1e-9);
            assert!((line.end.y - 1.0).abs() < 1e-9);
        } else {
            assert!((line.end.y - 10.0).abs() < 1e-9);
            assert!((line.start.y - if handle == Handle::new(1) { 0.0 } else { 2.0 }).abs() < 1e-9);
        }
    }
}

#[test]
fn extend_box_does_not_modify_targets_without_reachable_boundary() {
    let lines = vec![
        xline_at(0.0, 0.0, 0.0, 4.0, 1),
        xline_at(2.0, 0.0, 2.0, 4.0, 2),
    ];
    let mut cmd = ExtendCommand::new(lines);
    cmd.mode = TrimMode::Pick;
    let fence = [
        [-1.0, 3.0],
        [3.0, 3.0],
        [3.0, 5.0],
        [-1.0, 5.0],
        [-1.0, 3.0],
    ];
    assert!(matches!(
        cmd.drag_selection_mut().and_then(|c| c.on_drag_selection(&fence, Some(([-1.0, 3.0], [3.0, 5.0])), true)),
        Some(CmdResult::NeedPoint)
    ));
}

#[test]
fn extend_box_window_left_to_right_requires_full_containment() {
    let all = vec![
        xline_at(0.0, 0.0, 0.0, 4.0, 1),
        xline_at(-1.0, 10.0, 1.0, 10.0, 100),
    ];
    let mut cmd = ExtendCommand::new(all);
    cmd.mode = TrimMode::Pick;
    let fence = [
        [-0.5, 3.0],
        [0.5, 3.0],
        [0.5, 5.0],
        [-0.5, 5.0],
        [-0.5, 3.0],
    ];
    assert!(matches!(
        cmd.drag_selection_mut().and_then(|c| c.on_drag_selection(&fence, Some(([-0.5, 3.0], [0.5, 5.0])), false)),
        Some(CmdResult::NeedPoint)
    ));
}

#[test]
fn edge_drag_window_selects_only_fully_contained_objects() {
    let entities = vec![
        xline_at(2.0, 2.0, 4.0, 2.0, 1),
        xline_at(0.0, 3.0, 5.0, 3.0, 2),
        xline_at(6.0, 3.0, 8.0, 3.0, 3),
    ];
    let window = CrossingWindow {
        min: [1.0, 1.0],
        max: [5.0, 4.0],
    };
    let rectangle = [[1.0, 1.0], [5.0, 1.0], [5.0, 4.0], [1.0, 4.0], [1.0, 1.0]];

    assert_eq!(
        drag_selected_handles(
            &entities,
            &ModifyEntityIndex::build(&entities),
            &rectangle,
            Some(window),
            false,
        ),
        vec![Handle::new(1)]
    );
}

#[test]
fn edge_drag_crossing_selects_inside_and_intersecting_objects() {
    let entities = vec![
        xline_at(2.0, 2.0, 4.0, 2.0, 1),
        xline_at(0.0, 3.0, 5.0, 3.0, 2),
        xline_at(6.0, 3.0, 8.0, 3.0, 3),
    ];
    let window = CrossingWindow {
        min: [1.0, 1.0],
        max: [5.0, 4.0],
    };
    let rectangle = [[1.0, 1.0], [5.0, 1.0], [5.0, 4.0], [1.0, 4.0], [1.0, 1.0]];

    assert_eq!(
        drag_selected_handles(
            &entities,
            &ModifyEntityIndex::build(&entities),
            &rectangle,
            Some(window),
            true,
        ),
        vec![Handle::new(1), Handle::new(2)]
    );
}

#[test]
fn trim_cutting_edge_selection_drag_adds_and_shift_removes_edges() {
    let entities = vec![
        xline_at(2.0, 2.0, 4.0, 2.0, 1),
        xline_at(2.0, 3.0, 4.0, 3.0, 2),
    ];
    let mut command = TrimCommand::new(entities);
    command.mode = TrimMode::SelectEdges;
    let fence = [[1.0, 1.0], [5.0, 1.0], [5.0, 4.0], [1.0, 4.0], [1.0, 1.0]];
    let window = Some(([1.0, 1.0], [5.0, 4.0]));

    assert!(matches!(
        command.on_drag_selection(&fence, window, false),
        Some(CmdResult::NeedPoint)
    ));
    assert_eq!(command.edge_set, vec![Handle::new(1), Handle::new(2)]);
    if let Some(c) = command.modifier_keys_mut() {
        c.set_shift(true);
    }
    command.on_drag_selection(&fence, window, false);
    assert!(command.edge_set.is_empty());
}

#[test]
fn trim_selected_edge_glow_is_persistent_and_subtle() {
    let mut command = TrimCommand::new(vec![xline_at(0.0, 0.0, 5.0, 0.0, 1)]);
    command.mode = TrimMode::SelectEdges;
    command.edge_set.push(Handle::new(1));

    let initial = command.persistent_preview_wires();
    command.on_hover_entity(Handle::NULL, DVec3::ZERO);
    let after_empty_hover = command.persistent_preview_wires();

    assert_eq!(initial.len(), 1);
    assert_eq!(after_empty_hover.len(), initial.len());
    assert!(after_empty_hover.iter().all(WireModel::is_halo));
}

#[test]
fn selected_legacy_polyline_boundary_has_visible_glow() {
    use document::entities::{Polyline2D, Vertex2D};

    let mut boundary = Polyline2D::new();
    boundary.vertices = vec![
        Vertex2D::new(Vector3::new(2.0, -1.0, 0.0)),
        Vertex2D::new(Vector3::new(2.0, 1.0, 0.0)),
    ];
    boundary.common.handle = Handle::new(2);
    let mut command = TrimCommand::new(vec![EntityType::Polyline2D(Box::new(boundary))]);
    command.mode = TrimMode::SelectEdges;

    assert!(matches!(
        command.on_entity_pick(Handle::new(2), DVec3::new(2.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    let preview = command.persistent_preview_wires();
    assert_eq!(preview.len(), 1);
    assert!(preview.iter().all(|wire| wire.points.len() >= 2));
}

#[test]
fn trim_can_select_a_polyline2d_as_cutting_edge() {
    use document::entities::{Polyline2D, Vertex2D};

    let target = xline_at(0.0, 0.0, 4.0, 0.0, 1);
    let mut boundary = Polyline2D::new();
    boundary.vertices = vec![
        Vertex2D::new(Vector3::new(2.0, -1.0, 0.0)),
        Vertex2D::new(Vector3::new(2.0, 1.0, 0.0)),
    ];
    boundary.common.handle = Handle::new(2);
    let mut command = TrimCommand::new(vec![target, EntityType::Polyline2D(Box::new(boundary))]);
    command.quick = false;
    command.mode = TrimMode::SelectEdges;

    command.on_entity_pick(Handle::new(2), DVec3::new(2.0, 0.0, 0.0));
    assert_eq!(command.persistent_preview_wires().len(), 1);
    assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
    let result = command.on_entity_pick(Handle::new(1), DVec3::new(3.0, 0.0, 0.0));
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, entities)) = result else {
        panic!("expected target line to trim against selected POLYLINE2D");
    };
    assert_eq!(handle, Handle::new(1));
    let EntityType::Line(line) = &entities[0] else {
        panic!("expected a line survivor");
    };
    assert!((line.start.x - 0.0).abs() < 1e-6);
    assert!((line.end.x - 2.0).abs() < 1e-6);
}

#[test]
fn survey_trim_and_extend_mark_the_exact_interval() {
    let (x, y) = (6_517_637.156_6, 6_568_363.349_7);
    let at = |dx: f64| DVec3::new(x + dx, y, 0.0);
    let edge = |dx: f64, id| xline_at(x + dx, y - 0.5, x + dx, y + 0.5, id);
    let h = Handle::new(1);
    let mut cmd = TrimCommand::with_cutting_edges(
        vec![xline_at(x - 1.0, y, x + 1.0, y, 1), edge(-0.1, 2), edge(0.1, 3)],
        vec![Handle::new(2), Handle::new(3)],
    );
    let wires = cmd.on_hover_entity(h, at(0.0));
    assert_eq!(wires.len(), 1);
    assert!(wires[0].is_halo());
    assert!(wires[0].point_world(0, 2.0).distance(at(-0.1)) < 1e-6);
    assert!(wires[0].point_world(1, 2.0).distance(at(0.1)) < 1e-6);

    let mut extend = ExtendCommand::with_boundary_edges(
        vec![xline_at(x - 1.0, y, x, y, 1), edge(0.2, 2)],
        vec![Handle::new(2)],
    );
    let wires = extend.on_hover_entity(h, at(0.0));
    let tail = wires.iter().find(|w| w.name == "extend_tail").unwrap();
    assert!(tail.point_world(0, 2.0).distance(at(0.0)) < 1e-6);
    assert!(tail.point_world(1, 2.0).distance(at(0.2)) < 1e-6);
}

#[test]
fn survey_spline_extension_keeps_the_curve_on_both_sides() {
    let (x, y) = (6_517_637.156_6, 6_568_363.349_7);
    let mut spline = SplineEnt::new();
    spline.common.handle = Handle::new(1);
    spline.degree = 3;
    spline.knots = vec![2., 2., 2., 2., 3., 5., 5., 5., 5.];
    spline.control_points = [(-1., 0.), (-0.5, 0.), (0., 1.), (0.5, 0.), (1., 0.)]
        .map(|(dx, dy)| Vector3::new(x + dx, y + dy, 3.25))
        .to_vec();
    spline.weights = vec![1.0, 0.75, 1.5, 0.75, 1.0];
    spline.flags.rational = true;
    let original = spline_to_nurbs(&spline).unwrap();
    for side in [-1.0, 1.0] {
        let limit = x + side * 1.2;
        let edge = xline_at(limit, y - 0.5, limit, y + 0.5, 2);
        let pick = if side < 0.0 { 0.0 } else { 1.0 };
        let result = extend_spline(&spline, pick, &build_geos(&[edge])).unwrap();
        let EntityType::Spline(ref ext) = result else { panic!("expected a spline") };
        let after = spline_to_nurbs(ext).unwrap();
        for i in 0..=80 {
            let t = 2.0 + 3.0 * i as f64 / 80.0;
            let [a, b] = original.point_at_knot(t);
            let [c, d] = after.point_at_knot(t);
            assert!((a - c).hypot(b - d) < 1e-7, "original span changed at {t}");
        }
        let [a, b] = after.point_at(pick);
        assert!((a - limit).hypot(b - y) < 1e-7);
        assert_eq!(ext.control_points.len(), ext.weights.len());
        assert!(ext.control_points.iter().all(|p| p.z == 3.25));
    }
}

#[test]
fn survey_xline_trim_has_no_spurious_gap_at_the_virtual_extent() {
    let (x, y) = (6_517_637.156_6, 6_568_363.349_7);
    let line = XLineEnt::new(Vector3::new(x, y, 0.0), Vector3::new(1.0, -0.405, 0.0));
    for pick in [-0.5, 0.0, 0.5] {
        let pieces = trim_xline(&line, &[-0.2, 0.2], pick);
        let wires = trim_result_preview(&EntityType::XLine(line.clone()), &pieces);
        assert_eq!(wires.len(), 1);
        let cut = |t: f64| {
            DVec3::new(x + t * line.direction.x, y + t * line.direction.y, 0.0)
        };
        if pick >= 0.0 {
            let from = if pick > 0.0 { 0.2 } else { -0.2 };
            assert!(wires[0].point_world(0, 2.0).distance(cut(from)) < 1e-6);
        }
        if pick <= 0.0 {
            let to = if pick < 0.0 { -0.2 } else { 0.2 };
            let last = wires[0].points.len() - 1;
            assert!(wires[0].point_world(last, 2.0).distance(cut(to)) < 1e-6);
        }
    }
}

#[test]
fn survey_fence_box_and_implied_guide_preserve_short_distances() {
    let (x, y) = (6_517_637.156_6, 6_568_363.349_7);
    let corner = [x, y];
    let cursor = [x + 0.2, y + 0.1];
    let mut fence = FencePick::fence();
    fence.push(corner);
    let path = fence.preview(cursor, "test");
    let rect = crossing_box_preview(corner, cursor, "test");
    for (wire, i) in [(path, 1), (rect, 2)] {
        let p = DVec3::new(cursor[0], cursor[1], 0.0);
        assert!(wire.point_world(i, 2.0).distance(p) < 1e-6);
    }
    let boundary = xline_at(x, y + 0.2, x, y + 0.5, 2);
    let guides = implied_cut_guides(&[boundary], Handle::new(1), &[corner]);
    assert_eq!(guides.len(), 1);
    let from = DVec3::new(x, y + 0.2, 0.0);
    let to = DVec3::new(x, y, 0.0);
    assert!(guides[0].point_world(0, 2.0).distance(from) < 1e-6);
    assert!(guides[0].point_world(1, 2.0).distance(to) < 1e-6);
}

#[test]
fn survey_circle_trim_marks_both_sides_of_the_seam() {
    let centre = DVec3::new(6_517_637.156_6, 6_568_363.349_7, 0.0);
    let mut circle = CircleEnt::new();
    circle.common.handle = Handle::new(1);
    circle.center = Vector3::new(centre.x, centre.y, 0.0);
    circle.radius = 0.4;
    let edge = xline_at(centre.x, centre.y - 0.8, centre.x, centre.y + 0.8, 2);
    let mut cmd = TrimCommand::with_cutting_edges(
        vec![EntityType::Circle(circle), edge],
        vec![Handle::new(2)],
    );
    for side in [-1.0, 1.0] {
        let wires = cmd.on_hover_entity(Handle::new(1), centre + DVec3::X * (side * 0.4));
        assert!(!wires.is_empty());
        let mut ends = [false; 2];
        for wire in wires {
            assert!(wire.is_halo());
            for i in 0..wire.points.len() {
                let p = wire.point_world(i, 2.0) - centre;
                assert!((p.length() - 0.4).abs() < 1e-6 && side * p.x > -1e-6, "{p}");
                if p.x.abs() < 1e-6 {
                    ends[usize::from(p.y > 0.0)] = true;
                }
            }
        }
        assert_eq!(ends, [true; 2]);
    }
}

#[test]
fn trim_line_removed_preview_marks_only_the_deleted_end_or_gap_in_gray() {
    let line = match xline_at(0.0, 0.0, 10.0, 0.0, 1) {
        EntityType::Line(line) => line,
        _ => unreachable!(),
    };
    let survivors = vec![
        xline_at(0.0, 0.0, 3.0, 0.0, 2),
        xline_at(7.0, 0.0, 10.0, 0.0, 3),
    ];
    let removed = trimmed_line_removed_preview(&line, &survivors, 0.5).unwrap();
    let removed_end =
        trimmed_line_removed_preview(&line, &[xline_at(0.0, 0.0, 6.0, 0.0, 2)], 0.8).unwrap();

    assert_eq!(removed, vec![[3.0, 0.0, 0.0], [7.0, 0.0, 0.0]]);
    assert_eq!(removed_end, vec![[6.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
}

#[test]
fn quick_trim_without_intersection_previews_and_erases_line() {
    let all = vec![xline_at(0.0, 0.0, 10.0, 0.0, 1)];
    assert!(pick_trim_at(&all, &build_geos(&all), Handle::new(1), 5.0, 0.0).is_none());
    assert!(
        quick_trim_at(&all, &build_geos(&all), Handle::new(1), 5.0, 0.0)
            .is_some_and(|pieces| pieces.is_empty())
    );

    let mut standard = TrimCommand::new(all.clone());
    standard.quick = false;
    standard.mode = TrimMode::Pick;
    assert!(matches!(
        standard.on_entity_pick(Handle::new(1), glam::DVec3::new(5.0, 0.0, 0.0)),
        CmdResult::ReportError(_)
    ));

    let mut command = TrimCommand::new(all);
    command.quick = true;
    command.mode = TrimMode::Pick;
    let cursor = glam::DVec3::new(5.0, 0.0, 0.0);
    assert!(!command.on_hover_entity(Handle::new(1), cursor).is_empty());
    match command.on_entity_pick(Handle::new(1), cursor) {
        CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, entities)) => {
            assert_eq!(handle, Handle::new(1));
            assert!(entities.is_empty());
        }
        _ => panic!("expected full-line erase"),
    }
    command.on_entity_replaced(Handle::new(1), &[]);
    assert!(command.all_entities.is_empty());
}

/// #5906: a polyline that nothing crosses loses the segment clicked in Quick
/// mode, and is left alone in Standard mode.
#[test]
fn quick_trim_takes_the_clicked_segment_of_an_uncrossed_polyline() {
    let square = |closed| {
        let mut p = LwPolyline::new();
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
            p.add_point(document::types::Vector2::new(x, y));
        }
        p.is_closed = closed;
        p.common.handle = Handle::new(1);
        vec![EntityType::LwPolyline(p)]
    };
    let left = |all: &[EntityType], quick| {
        let mut command = TrimCommand::new(all.to_vec());
        command.quick = quick;
        command.mode = TrimMode::Pick;
        let at = glam::DVec3::new(10.0, 4.0, 0.0);
        let marked = !command.on_hover_entity(Handle::new(1), at).is_empty();
        let pieces: Vec<Vec<(f64, f64)>> = match command.on_entity_pick(Handle::new(1), at) {
            CmdResult::Edit(DocumentEdit::ReplaceEntity(_, pieces)) => pieces
                .iter()
                .map(|piece| match piece {
                    EntityType::LwPolyline(p) => {
                        assert!(!p.is_closed);
                        p.vertices.iter().map(|v| (v.location.x, v.location.y)).collect()
                    }
                    other => panic!("expected a polyline, found {other:?}"),
                })
                .collect(),
            CmdResult::ReportError(_) => vec![],
            _ => panic!("expected a trim"),
        };
        assert_eq!(marked, !pieces.is_empty(), "the preview shows what goes");
        pieces
    };
    let opened: Vec<Vec<(f64, f64)>> =
        vec![vec![(10.0, 10.0), (0.0, 10.0), (0.0, 0.0), (10.0, 0.0)]];
    assert_eq!(left(&square(true), true), opened);
    assert_eq!(
        left(&square(false), true),
        [vec![(0.0, 0.0), (10.0, 0.0)], vec![(10.0, 10.0), (0.0, 10.0)]]
    );
    assert!(left(&square(true), false).is_empty());
}

#[test]
fn lightweight_polyline_hover_reuses_click_independent_cut_points() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(10);
    poly.vertices = vec![
        LwVertex::from_coords(0.0, 0.0),
        LwVertex::from_coords(5.0, 0.0),
        LwVertex::from_coords(10.0, 0.0),
    ];
    let all = vec![
        EntityType::LwPolyline(poly.clone()),
        xline_at(7.5, -1.0, 7.5, 1.0, 20),
    ];
    let geos = build_geos(&all);
    let cuts = lwpoly_cut_params(&poly, &geos);
    assert_eq!(cuts.len(), 1);

    let direct_first = trim_lwpolyline(&poly, 2.0, 0.0, &geos).unwrap();
    let cached_first = trim_lwpolyline_with_cuts(&poly, 2.0, 0.0, &cuts).unwrap();
    assert_eq!(format!("{direct_first:?}"), format!("{cached_first:?}"));

    let direct_second = trim_lwpolyline(&poly, 9.0, 0.0, &geos).unwrap();
    let cached_second = trim_lwpolyline_with_cuts(&poly, 9.0, 0.0, &cuts).unwrap();
    assert_eq!(format!("{direct_second:?}"), format!("{cached_second:?}"));

    let mut command = TrimCommand::new(all);
    assert_eq!(
        command.cached_hover_cut_params(Handle::new(10)).unwrap(),
        cuts
    );
    assert!(command.hover_cut_cache.contains_key(&Handle::new(10)));
    assert_eq!(
        command.cached_hover_cut_params(Handle::new(10)).unwrap(),
        cuts
    );
}

#[test]
fn virtual_block_reference_is_not_a_trim_hover_or_pick_target() {
    let virtual_handle = Handle::new(90);
    let mut command = TrimCommand::with_block_boundaries(
        vec![xline_at(0.0, 5.0, 10.0, 5.0, 1)],
        vec![(virtual_handle, vec![xline_at(5.0, 0.0, 5.0, 10.0, 101)])],
        Vec::new(),
    );
    let point = DVec3::new(5.0, 5.0, 0.0);
    assert!(command.on_hover_entity(virtual_handle, point).is_empty());
    assert!(command.hover_cut_cache.is_empty());
    assert!(matches!(
        command.on_entity_pick(virtual_handle, point),
        CmdResult::ReportError(_)
    ));
    // The block is still a valid cutting boundary for a real LINE.
    assert_eq!(
        command
            .cached_hover_cut_params(Handle::new(1))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn virtual_block_cutters_are_filtered_by_bounds_without_scanning_all_owners() {
    let target = xline_at(0.0, 5.0, 10.0, 5.0, 1);
    let near_handle = Handle::new(90);
    let far_handle = Handle::new(91);
    let command = TrimCommand::with_block_boundaries(
        vec![target],
        vec![
            (near_handle, vec![xline_at(5.0, 0.0, 5.0, 10.0, 101)]),
            (far_handle, vec![xline_at(500.0, 0.0, 500.0, 10.0, 102)]),
        ],
        Vec::new(),
    );
    assert!(command.block_boundary_owners.contains(&near_handle));
    assert!(command.block_boundary_owners.contains(&far_handle));
    let nearby = command.nearby_geos(Handle::new(1));
    assert!(nearby.iter().any(|g| g.handle() == near_handle));
    assert!(!nearby.iter().any(|g| g.handle() == far_handle));
    assert_eq!(
        line_seg_ts(0.0, 5.0, 10.0, 5.0, Handle::new(1), &nearby).len(),
        1
    );
}

#[test]
fn trim_against_block_contents_keeps_only_the_clicked_block_interval() {
    let target = xline_at(0.0, 5.0, 10.0, 5.0, 1);
    let block_handle = Handle::new(90);
    let triangle = vec![
        xline_at(3.0, 3.0, 7.0, 5.0, 101),
        xline_at(7.0, 5.0, 3.0, 7.0, 102),
        xline_at(3.0, 7.0, 3.0, 3.0, 103),
    ];

    for (quick, initial_edges) in [(true, Vec::new()), (false, vec![block_handle])] {
        let mut command = TrimCommand::with_block_boundaries(
            vec![target.clone()],
            vec![(block_handle, triangle.clone())],
            initial_edges,
        );
        command.quick = quick;
        command.mode = TrimMode::Pick;

        let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, survivors)) =
            command.on_entity_pick(Handle::new(1), DVec3::new(5.0, 5.0, 0.0))
        else {
            panic!("TRIM should cut against the block contents");
        };
        assert_eq!(handle, Handle::new(1));
        assert_eq!(survivors.len(), 2);
        let spans: Vec<_> = survivors
            .iter()
            .map(|entity| match entity {
                EntityType::Line(line) => (line.start.x, line.end.x),
                _ => panic!("expected line survivors"),
            })
            .collect();
        assert!((spans[0].0 - 0.0).abs() < 1e-6);
        assert!((spans[0].1 - 3.0).abs() < 1e-6);
        assert!((spans[1].0 - 7.0).abs() < 1e-6);
        assert!((spans[1].1 - 10.0).abs() < 1e-6);
    }
}

#[test]
fn extend_shift_uses_quick_trim_full_erase_for_line_without_boundaries() {
    let all = vec![xline_at(0.0, 0.0, 10.0, 0.0, 1)];
    let mut command = ExtendCommand::new(all);
    command.quick = true;
    command.mode = TrimMode::Pick;
    command.shift = true;
    let cursor = glam::DVec3::new(5.0, 0.0, 0.0);

    assert!(!command.hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(Handle::new(1), cursor)).is_empty());
    assert!(matches!(
        command.on_entity_pick(Handle::new(1), cursor),
        CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, entities))
            if handle == Handle::new(1) && entities.is_empty()
    ));
}

#[test]
fn implied_edge_option_is_available_only_in_standard_mode() {
    let mut trim = TrimCommand::new(Vec::new());
    trim.mode = TrimMode::Pick;
    trim.quick = true;
    assert!(!trim.options().iter().any(|option| option.keyword == "E"));
    assert!(matches!(
        trim.on_text_input("E"),
        Some(CmdResult::ReportError(_))
    ));
    assert!(!trim.implied_edges);
    trim.quick = false;
    assert!(trim.options().iter().any(|option| option.keyword == "E"));
    assert!(matches!(
        trim.on_text_input("E"),
        Some(CmdResult::NeedPoint)
    ));
    assert!(trim.implied_edges);

    let mut extend = ExtendCommand::new(Vec::new());
    extend.mode = TrimMode::Pick;
    extend.quick = true;
    assert!(!extend.options().iter().any(|option| option.keyword == "E"));
    assert!(matches!(
        extend.on_text_input("E"),
        Some(CmdResult::ReportError(_))
    ));
    assert!(!extend.implied_edges);
    extend.quick = false;
    assert!(extend.options().iter().any(|option| option.keyword == "E"));
    assert!(matches!(
        extend.on_text_input("E"),
        Some(CmdResult::NeedPoint)
    ));
    assert!(extend.implied_edges);

    // Outside the main prompt the keywords are swallowed, never handed
    // back to be read as hex handles.
    trim.mode = TrimMode::SelectEdges;
    extend.mode = TrimMode::SelectEdges;
    for keyword in ["E", "F", "C"] {
        assert!(trim.on_text_input(keyword).is_some());
        assert!(extend.on_text_input(keyword).is_some());
    }
}

#[test]
fn canceling_boundary_selection_restores_quick_mode_and_discards_temporary_edges() {
    let line = xline_at(0.0, 0.0, 10.0, 0.0, 1);
    let mut trim = TrimCommand::new(vec![line.clone()]);
    trim.mode = TrimMode::Pick;
    trim.quick = true;
    assert!(matches!(
        trim.on_text_input("B"),
        Some(CmdResult::NeedPoint)
    ));
    assert!(!trim.quick);
    trim.on_entity_pick(Handle::new(1), glam::DVec3::ZERO);
    assert_eq!(trim.edge_set, vec![Handle::new(1)]);
    assert!(matches!(trim.on_escape(), CmdResult::NeedPoint));
    assert!(trim.quick);
    assert!(trim.edge_set.is_empty());
    assert!(matches!(trim.mode, TrimMode::Pick));

    let mut extend = ExtendCommand::new(vec![line]);
    extend.mode = TrimMode::Pick;
    extend.quick = true;
    assert!(matches!(
        extend.on_text_input("B"),
        Some(CmdResult::NeedPoint)
    ));
    extend.on_entity_pick(Handle::new(1), glam::DVec3::ZERO);
    assert!(matches!(extend.on_escape(), CmdResult::NeedPoint));
    assert!(extend.quick);
    assert!(extend.edge_set.is_empty());
    assert!(matches!(extend.mode, TrimMode::Pick));
}

#[test]
fn fence_edits_commit_as_one_undoable_gesture_and_leave_commands_active() {
    let trim_all = vec![
        xline_at(0.0, 0.0, 10.0, 0.0, 1),
        vertical_boundary(6.0, -2.0, 2.0, 2),
    ];
    let mut trim = TrimCommand::new(trim_all);
    trim.mode = TrimMode::Pick;
    let trim_result = trim.fence_run(&[[8.0, -1.0], [8.0, 1.0]], None);
    assert!(matches!(trim_result, CmdResult::Edit(DocumentEdit::ReplaceManyContinue(_))));
    assert!(matches!(trim.mode, TrimMode::Pick));
    // A rejected edit (locked layer) never calls back: snapshot untouched.
    let trim_result = trim.fence_run(&[[8.0, -1.0], [8.0, 1.0]], None);
    assert!(matches!(trim_result, CmdResult::Edit(DocumentEdit::ReplaceManyContinue(_))));
    assert!(trim
        .all_entities
        .iter()
        .all(|e| !e.common().handle.is_null()));
    // An accepted one swaps in the pieces under their document handles.
    trim.on_entities_replaced(&[(Handle::new(1), vec![Handle::new(10)])]);
    let handles: Vec<_> = trim
        .all_entities
        .iter()
        .map(|e| e.common().handle)
        .collect();
    assert_eq!(handles, vec![Handle::new(2), Handle::new(10)]);

    let extend_all = vec![
        xline_at(0.0, 0.0, 4.0, 0.0, 1),
        vertical_boundary(8.0, -2.0, 2.0, 2),
    ];
    let mut extend = ExtendCommand::new(extend_all);
    extend.mode = TrimMode::Pick;
    let extend_result = extend.fence_run(&[[3.5, -1.0], [3.5, 1.0]], None);
    assert!(matches!(extend_result, CmdResult::Edit(DocumentEdit::ReplaceManyContinue(_))));
    assert!(matches!(extend.mode, TrimMode::Pick));
    extend.on_entities_replaced(&[(Handle::new(1), vec![Handle::new(10)])]);
    let handles: Vec<_> = extend
        .all_entities
        .iter()
        .map(|e| e.common().handle)
        .collect();
    assert_eq!(handles, vec![Handle::new(2), Handle::new(10)]);
}

#[test]
fn extend_polyline_terminal_bulge_follows_arc_and_keeps_circle_center() {
    let mut poly = LwPolyline::new();
    let mut start = LwVertex::from_coords(0.0, 0.0);
    start.bulge = 0.5;
    poly.vertices = vec![start, LwVertex::from_coords(2.0, 0.0)];
    poly.common.handle = Handle::new(1);
    let boundary = xline_at(1.5, 0.75, 3.0, 0.75, 2);
    let all = vec![EntityType::LwPolyline(poly.clone()), boundary];

    let result = pick_extend_at(&all, &build_geos(&all), Handle::new(1), 1.9, 0.05)
        .expect("the terminal arc meets the boundary ahead of its endpoint");
    let EntityType::LwPolyline(extended) = result else {
        panic!("expected an extended lightweight polyline");
    };
    let old_arc = BulgeArc::from_bulge([0.0, 0.0], [2.0, 0.0], 0.5).unwrap();
    let new_end = extended.vertices.last().unwrap();
    let distance_to_center =
        (new_end.location.x - old_arc.center[0]).hypot(new_end.location.y - old_arc.center[1]);
    assert!((distance_to_center - old_arc.radius).abs() < 1e-6);
    assert!((new_end.location.x - 2.25).abs() < 1e-6);
    assert!((new_end.location.y - 0.75).abs() < 1e-6);
    assert!(extended.vertices[0].bulge > 0.5);
    assert!(extended.vertices[0].bulge.is_finite());
}

#[test]
fn trim_circle_with_two_boundaries_is_stable_under_entity_order() {
    let mut circle = CircleEnt::new();
    circle.center = Vector3::new(0.0, 0.0, 0.0);
    circle.radius = 10.0;
    circle.common.handle = Handle::new(1);
    let left = vertical_boundary(-5.0, -12.0, 12.0, 2);
    let right = vertical_boundary(5.0, -12.0, 12.0, 3);
    let variants = [
        vec![
            EntityType::Circle(circle.clone()),
            left.clone(),
            right.clone(),
        ],
        vec![right, EntityType::Circle(circle.clone()), left],
    ];
    let mut canonical: Option<Vec<(f64, f64)>> = None;
    for all in variants {
        let result = pick_trim_at(&all, &build_geos(&all), Handle::new(1), 0.0, 10.0)
            .expect("circle has two cutting boundaries");
        let mut arcs: Vec<_> = result
            .iter()
            .map(|entity| match entity {
                EntityType::Arc(arc) => (arc.start_angle, arc.end_angle),
                other => panic!("expected circle trim arcs, got {other:?}"),
            })
            .collect();
        arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(expected) = &canonical {
            assert_eq!(arcs.len(), expected.len());
            for (actual, expected) in arcs.iter().zip(expected) {
                assert!((actual.0 - expected.0).abs() < 1e-7);
                assert!((actual.1 - expected.1).abs() < 1e-7);
            }
        } else {
            canonical = Some(arcs);
        }
    }
}

#[test]
fn polyline2d_bulge_segment_is_used_as_a_curved_trim_boundary() {
    use document::entities::{Polyline2D, Vertex2D};

    let target = xline_at(-2.0, 0.0, 4.0, 0.0, 1);
    let mut boundary = Polyline2D::new();
    let mut first = Vertex2D::new(Vector3::new(0.0, -2.0, 0.0));
    first.bulge = 1.0;
    boundary.vertices = vec![first, Vertex2D::new(Vector3::new(0.0, 2.0, 0.0))];
    boundary.common.handle = Handle::new(2);
    let all = vec![target, EntityType::Polyline2D(Box::new(boundary))];

    let result = pick_trim_at(&all, &build_geos(&all), Handle::new(1), 3.0, 0.0)
        .expect("the bulged POLYLINE2D boundary crosses the target line twice");
    assert_eq!(result.len(), 1);
    let EntityType::Line(line) = &result[0] else {
        panic!("expected a line survivor");
    };
    // The half-circle bulge reaches x=2, so the clicked right interval is
    // removed and the left interval survives.
    assert!((line.start.x + 2.0).abs() < 1e-6);
    assert!((line.end.x - 2.0).abs() < 1e-6);
}

#[test]
fn extend_line_reaches_polyline2d_boundary() {
    use document::entities::{Polyline2D, Vertex2D};

    let target = xline_at(0.0, 0.0, 1.0, 0.0, 1);
    let mut boundary = Polyline2D::new();
    boundary.vertices = vec![
        Vertex2D::new(Vector3::new(3.0, -1.0, 0.0)),
        Vertex2D::new(Vector3::new(3.0, 1.0, 0.0)),
    ];
    boundary.common.handle = Handle::new(2);
    let all = vec![target, EntityType::Polyline2D(Box::new(boundary))];
    let result = pick_extend_at(&all, &build_geos(&all), Handle::new(1), 0.9, 0.0)
        .expect("the line should extend to the POLYLINE2D boundary");
    let EntityType::Line(line) = result else {
        panic!("expected an extended line");
    };
    assert!((line.end.x - 3.0).abs() < 1e-6);
}

#[test]
fn trim_can_select_a_lightweight_polyline_as_cutting_edge() {
    let target = xline_at(0.0, 0.0, 4.0, 0.0, 1);
    let mut boundary = LwPolyline::new();
    boundary.common.handle = Handle::new(2);
    boundary.vertices = vec![
        LwVertex::from_coords(2.0, -1.0),
        LwVertex::from_coords(2.0, 1.0),
    ];
    let mut command =
        TrimCommand::with_cutting_edges(vec![target, EntityType::LwPolyline(boundary)], Vec::new());
    command.quick = false;
    command.mode = TrimMode::SelectEdges;

    assert!(matches!(
        command.on_entity_pick(Handle::new(2), DVec3::new(2.0, 0.0, 0.0)),
        CmdResult::NeedPoint
    ));
    assert_eq!(command.edge_set, vec![Handle::new(2)]);
    assert!(matches!(command.on_enter(), CmdResult::NeedPoint));
    let result = command.on_entity_pick(Handle::new(1), DVec3::new(3.0, 0.0, 0.0));
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, entities)) = result else {
        panic!("expected target line to trim against selected polyline");
    };
    assert_eq!(handle, Handle::new(1));
    assert_eq!(entities.len(), 1);
    let EntityType::Line(line) = &entities[0] else {
        panic!("expected a line survivor");
    };
    assert!((line.start.x - 0.0).abs() < 1e-6);
    assert!((line.end.x - 2.0).abs() < 1e-6);
}

#[test]
fn trim_uses_projected_fallback_for_imported_lwpolyline_with_tilted_ocs() {
    let target = xline_at(-5.0, 0.0, 5.0, 0.0, 1);
    let mut boundary = LwPolyline::new();
    boundary.common.handle = Handle::new(2);
    boundary.normal = Vector3::new(0.5, 0.0, 3.0_f64.sqrt() / 2.0);
    boundary.is_closed = true;
    boundary.vertices = vec![
        LwVertex::from_coords(-1.0, -1.0),
        LwVertex::from_coords(1.0, -1.0),
        LwVertex::from_coords(1.0, 1.0),
        LwVertex::from_coords(-1.0, 1.0),
    ];
    let boundary = EntityType::LwPolyline(boundary);

    // This is the imported OCS case: the existing explode helper cannot
    // materialize world-XY segments, but the shared curve projection can.
    assert!(crate::modules::draw::modify::explode::explode_polyline_segments(&boundary).is_empty());
    let mut command = TrimCommand::new(vec![target, boundary]);
    command.quick = false;
    command.mode = TrimMode::SelectEdges;
    command.on_entity_pick(Handle::new(2), DVec3::ZERO);
    assert_eq!(command.persistent_preview_wires().len(), 1);
    assert!(matches!(command.on_enter(), CmdResult::NeedPoint));

    let result = command.on_entity_pick(Handle::new(1), DVec3::ZERO);
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, pieces)) = result else {
        panic!("expected the imported polyline boundary to trim the target");
    };
    assert_eq!(handle, Handle::new(1));
    assert_eq!(pieces.len(), 2);
}

#[test]
fn extend_line_can_reach_a_lightweight_polyline_boundary() {
    let target = xline_at(0.0, 0.0, 1.0, 0.0, 1);
    let mut boundary = LwPolyline::new();
    boundary.common.handle = Handle::new(2);
    boundary.vertices = vec![
        LwVertex::from_coords(3.0, -1.0),
        LwVertex::from_coords(3.0, 1.0),
    ];
    let all = vec![target, EntityType::LwPolyline(boundary)];
    let result = pick_extend_at(&all, &build_geos(&all), Handle::new(1), 0.9, 0.0)
        .expect("the line should extend to the polyline boundary");
    let EntityType::Line(line) = result else {
        panic!("expected an extended line");
    };
    assert!((line.start.x - 0.0).abs() < 1e-6);
    assert!((line.end.x - 3.0).abs() < 1e-6);
}

#[test]
fn fence_handles_repeated_crossings_and_multiple_targets_independent_of_order() {
    let targets = [
        xline_at(0.0, 0.0, 10.0, 0.0, 1),
        xline_at(0.0, 4.0, 10.0, 4.0, 4),
    ];
    let boundaries = [
        vertical_boundary(3.0, -2.0, 6.0, 2),
        vertical_boundary(7.0, -2.0, 6.0, 3),
    ];
    let fence = [[2.0, -1.0], [2.0, 5.0], [5.0, -1.0], [5.0, 5.0]];
    let mut expected: Option<LineEnds> = None;
    for all in [
        vec![
            targets[0].clone(),
            targets[1].clone(),
            boundaries[0].clone(),
            boundaries[1].clone(),
        ],
        vec![
            boundaries[1].clone(),
            targets[1].clone(),
            boundaries[0].clone(),
            targets[0].clone(),
        ],
    ] {
        let replacements = fence_pass(
            &all,
            &ModifyEntityIndex::build(&all),
            &build_geos(&all),
            &fence,
            None,
            false,
        );
        let mut actual: Vec<_> = replacements
            .into_iter()
            .map(|(handle, pieces)| {
                let mut segments: Vec<_> = pieces
                    .iter()
                    .map(|piece| match piece {
                        EntityType::Line(line) => {
                            ([line.start.x, line.start.y], [line.end.x, line.end.y])
                        }
                        other => panic!("expected line piece, got {other:?}"),
                    })
                    .collect();
                segments.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
                (handle, segments)
            })
            .collect();
        actual.sort_by_key(|(handle, _)| format!("{handle:?}"));
        assert!(actual.iter().any(|(handle, _)| *handle == Handle::new(1)));
        assert!(actual.iter().any(|(handle, _)| *handle == Handle::new(4)));
        assert!(actual.iter().all(|(_, pieces)| !pieces.is_empty()));
        if let Some(expected) = &expected {
            assert_eq!(actual.len(), expected.len());
            for ((ha, pa), (he, pe)) in actual.iter().zip(expected) {
                assert_eq!(ha, he);
                assert_eq!(pa.len(), pe.len());
                for (a, e) in pa.iter().zip(pe) {
                    for axis in 0..2 {
                        assert!((a.0[axis] - e.0[axis]).abs() < 1e-6);
                        assert!((a.1[axis] - e.1[axis]).abs() < 1e-6);
                    }
                }
            }
        } else {
            expected = Some(actual);
        }
    }
}

#[test]
fn crossing_window_trims_objects_inside_and_crossing_it() {
    let all = vec![
        xline_at(2.0, 2.0, 8.0, 2.0, 1),
        xline_at(-2.0, 5.0, 12.0, 5.0, 2),
        vertical_boundary(5.0, -1.0, 11.0, 3),
    ];
    let window = CrossingWindow {
        min: [1.0, 1.0],
        max: [9.0, 9.0],
    };
    let replacements = fence_pass(
        &all,
        &ModifyEntityIndex::build(&all),
        &build_geos(&all),
        &[],
        Some(window),
        false,
    );
    assert!(replacements
        .iter()
        .any(|(handle, _)| *handle == Handle::new(1)));
    assert!(replacements
        .iter()
        .any(|(handle, _)| *handle == Handle::new(2)));
}

#[test]
fn drag_lasso_applies_to_multiple_entities_in_any_entity_order() {
    let target_a = xline_at(0.0, 0.0, 10.0, 0.0, 1);
    let target_b = xline_at(0.0, 4.0, 10.0, 4.0, 2);
    let boundary_a = vertical_boundary(5.0, -2.0, 6.0, 3);
    let boundary_b = vertical_boundary(6.0, -2.0, 6.0, 4);
    let mut canonical: Option<LineEnds> = None;
    for all in [
        vec![
            target_a.clone(),
            target_b.clone(),
            boundary_a.clone(),
            boundary_b.clone(),
        ],
        vec![
            boundary_b.clone(),
            target_b.clone(),
            boundary_a.clone(),
            target_a.clone(),
        ],
    ] {
        let mut command = TrimCommand::new(all);
        command.mode = TrimMode::Pick;
        let fence = [[4.0, -1.0], [4.0, 5.0], [7.0, 5.0]];
        let result = command.on_drag_selection(&fence, None, false);
        let Some(CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements))) = result else {
            panic!("expected a multi-entity lasso trim");
        };
        assert!(replacements
            .iter()
            .any(|(handle, _)| *handle == Handle::new(1)));
        assert!(replacements
            .iter()
            .any(|(handle, _)| *handle == Handle::new(2)));
        let mut actual: Vec<_> = replacements
            .into_iter()
            .map(|(handle, pieces)| {
                let mut segments: Vec<_> = pieces
                    .iter()
                    .map(|piece| match piece {
                        EntityType::Line(line) => {
                            ([line.start.x, line.start.y], [line.end.x, line.end.y])
                        }
                        other => panic!("expected lasso line survivor, got {other:?}"),
                    })
                    .collect();
                segments.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
                (handle, segments)
            })
            .collect();
        actual.sort_by_key(|(handle, _)| format!("{handle:?}"));
        assert!(actual.iter().all(|(_, pieces)| !pieces.is_empty()));
        if let Some(expected) = &canonical {
            assert_eq!(actual, *expected, "lasso output must ignore entity order");
        } else {
            canonical = Some(actual);
        }
    }
}

/// Edge: Extend — the target must lengthen to the BOUNDARY'S extrapolation
/// when the boundary doesn't physically cross the target's path (#336).
#[test]
fn edge_extend_reaches_implied_boundary() {
    let target = xline_at(0.0, 0.0, 2.0, 0.0, 1);
    let boundary = xline_at(5.0, 2.0, 5.0, 8.0, 2);
    let all = vec![target.clone(), boundary];
    // Edge off: the boundary's drawn extent never meets y=0 — no extend.
    let geos = build_geos(&all);
    assert!(pick_extend_at(&all, &geos, Handle::new(1), 1.9, 0.0).is_none());
    // Edge on: the implied boundary crosses y=0 at x=5 — extend to (5,0).
    let mut implied = build_geos(&all);
    imply_edge_geos(&mut implied);
    match pick_extend_at(&all, &implied, Handle::new(1), 1.9, 0.0) {
        Some(EntityType::Line(l)) => {
            assert!(
                (l.end.x - 5.0).abs() < 1e-6 && l.end.y.abs() < 1e-6,
                "extends to the implied boundary, got ({}, {})",
                l.end.x,
                l.end.y
            );
        }
        other => panic!("expected an extended Line, got {other:?}"),
    }
}

/// A fence EXTEND reaches the first boundary in the way and stops there: the
/// near side of a rectangle, the near side of a circle, not the next object.
/// The line is slanted: its new end then lands a rounding error past the
/// boundary, where a second round set off again for the next object.
#[test]
fn fence_extend_stops_at_the_first_boundary() {
    let fenced_end_y = |boundary: EntityType, lean: f64| -> f64 {
        let all = vec![
            xline_at(0.0, -50.0, lean, -5.0, 1),
            boundary,
            xline_at(-20.0, 30.0, 20.0, 30.0, 3),
        ];
        let fence = [[-1.0, -6.0], [1.5, -6.0]];
        let replacements = fence_pass(
            &all,
            &ModifyEntityIndex::build(&all),
            &build_geos(&all),
            &fence,
            None,
            true,
        );
        let (_, pieces) = replacements
            .iter()
            .find(|(handle, _)| *handle == Handle::new(1))
            .expect("the fenced line is extended");
        let EntityType::Line(line) = &pieces[0] else {
            panic!("expected a line, got {:?}", pieces[0]);
        };
        line.end.y
    };
    let mut rect = LwPolyline::new();
    rect.common.handle = Handle::new(2);
    rect.is_closed = true;
    rect.vertices = [(-3.0, 0.0), (3.0, 0.0), (3.0, 4.0), (-3.0, 4.0)]
        .into_iter()
        .map(|(x, y)| LwVertex::from_coords(x, y))
        .collect();
    let mut circle = CircleEnt::from_coords(0.0, 4.0, 0.0, 2.0);
    circle.common.handle = Handle::new(2);
    for k in 0..40 {
        let lean = 0.013 + 0.0127 * k as f64;
        let y = fenced_end_y(EntityType::LwPolyline(rect.clone()), lean);
        assert!(
            y.abs() < 1e-6,
            "rectangle, lean {lean}: near edge y=0, got {y}"
        );
        // The near side of the circle is below its centre, the far side above.
        let y = fenced_end_y(EntityType::Circle(circle.clone()), lean);
        assert!(y < 4.0, "circle, lean {lean}: near side, got {y}");
    }
}

/// #336 repro: two lines forming an X; a fence across one overhanging arm
/// must trim that arm back to the intersection.
#[test]
fn fence_trims_x_arm() {
    let all = vec![
        xline_at(0.0, 0.0, 10.0, 10.0, 1),
        xline_at(0.0, 10.0, 10.0, 0.0, 2),
    ];
    let geos = build_geos(&all);
    let fence = [[8.0, 10.0], [10.0, 8.0]];
    let repl = fence_pass(
        &all,
        &ModifyEntityIndex::build(&all),
        &geos,
        &fence,
        None,
        false,
    );
    assert_eq!(
        repl.len(),
        1,
        "exactly the crossed line is trimmed: {repl:?}"
    );
    assert_eq!(repl[0].0, Handle::new(1));
    assert_eq!(repl[0].1.len(), 1);
    match &repl[0].1[0] {
        EntityType::Line(l) => {
            assert!(
                (l.end.x - 5.0).abs() < 1e-6 && (l.end.y - 5.0).abs() < 1e-6,
                "arm cut back to the intersection, got end ({}, {})",
                l.end.x,
                l.end.y
            );
        }
        other => panic!("expected a Line, got {other:?}"),
    }
}

/// A fence that crosses one self-crossing polyline twice removes only the two
/// pieces it touches: the crossing of the polyline with itself stays a cut
/// after the first piece is gone, and a piece stops at the corners of the
/// segments the polyline crosses itself on (#3505).
#[test]
fn fence_keeps_the_self_crossing_cut_of_a_polyline() {
    let mut poly = LwPolyline::new();
    poly.common.handle = Handle::new(1);
    poly.vertices = [(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]
        .into_iter()
        .map(|(x, y)| LwVertex::from_coords(x, y))
        .collect();
    let all = vec![EntityType::LwPolyline(poly)];
    // Crosses the first segment at (2, 2) and the last one at (8, 2).
    let fence = [[1.0, 3.0], [3.0, 1.0], [7.0, 1.0], [9.0, 3.0]];
    let replacements = fence_pass(
        &all,
        &ModifyEntityIndex::build(&all),
        &build_geos(&all),
        &fence,
        None,
        false,
    );
    let (_, pieces) = replacements
        .iter()
        .find(|(handle, _)| *handle == Handle::new(1))
        .expect("the polyline is trimmed");
    let ends: Vec<_> = pieces
        .iter()
        .map(|piece| {
            let EntityType::LwPolyline(kept) = piece else {
                panic!("expected a polyline piece, got {piece:?}");
            };
            let (a, b) = (kept.vertices[0].location, kept.vertices[kept.vertices.len() - 1].location);
            [(a.x, a.y), (b.x, b.y)]
        })
        .collect();
    // (5,5) -> (10,10) -> (10,0) stays: the piece crossed at (8,2) stops at
    // the corner (10,0).
    assert_eq!(ends, vec![[(5.0, 5.0), (10.0, 0.0)], [(5.0, 5.0), (0.0, 10.0)]]);
}

/// #3504: a TRIM preview marks only the removed part. On an arc sampled
/// alike for the object and its kept pieces, the uncovered run is the middle
/// third, reaching the cuts.
#[test]
fn trim_preview_marks_only_the_removed_part() {
    let arc = |from: f64, to: f64, n: usize| -> Vec<[f64; 3]> {
        (0..=n)
            .map(|i| {
                let a = from + (to - from) * i as f64 / n as f64;
                [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
            })
            .collect()
    };
    let whole = arc(0.0, 3.0, 60);
    let first = arc(0.0, 1.0, 17);
    let last = arc(2.0, 3.0, 23);
    let runs = uncovered_runs(&whole, &[&first, &last]);
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    let angle = |p: [f64; 3]| p[1].atan2(p[0]);
    assert!((angle(run[0]) - 1.0).abs() < 0.06, "{}", angle(run[0]));
    assert!((angle(*run.last().unwrap()) - 2.0).abs() < 0.06);
    // Everything covered: nothing to mark; no cover: all of it.
    assert!(uncovered_runs(&whole, &[&whole]).is_empty());
    assert_eq!(uncovered_runs(&whole, &[]), vec![whole.clone()]);
    // #5217: long kept pieces do not stretch over the removed part: on a
    // rectangle's three sides the mark runs from one cut to the other.
    let sides = [[0.0, 0.0, 0.0], [0.0, 10.0, 0.0], [10.0, 10.0, 0.0], [10.0, 0.0, 0.0]];
    let runs = uncovered_runs(
        &sides,
        &[&[[0.0, 0.0, 0.0], [0.0, 4.0, 0.0]], &[[10.0, 6.0, 0.0], [10.0, 0.0, 0.0]]],
    );
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(runs[0][0][1] <= 4.0 + 0.8, "{:?}", runs[0]);
    assert!((runs[0].last().unwrap()[1] - 6.0).abs() < 0.8, "{:?}", runs[0]);
    // #4725: a line trimmed in the middle has no sample there of its own.
    let line = [[0.0, 0.0, 0.0], [9.0, 0.0, 0.0]];
    let runs = uncovered_runs(&line, &[&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]], &[[6.0, 0.0, 0.0], [9.0, 0.0, 0.0]]]);
    assert_eq!(runs.len(), 1);
    assert!((runs[0][0][0] - 3.0).abs() < 0.1, "{:?}", runs[0]);
    assert!((runs[0].last().unwrap()[0] - 6.0).abs() < 0.1, "{:?}", runs[0]);

    let wires = vec![
        WireModel::solid_f64("trim_rm".into(), whole.clone(), TRIM_REMOVE_GRAY, false),
        WireModel::solid_f64("trim_keep_0".into(), first, WireModel::CYAN, false),
        WireModel::solid_f64("trim_keep_1".into(), last, WireModel::CYAN, false),
    ];
    let marked = trim_removed_only(wires);
    assert_eq!(marked.len(), 1);
    assert_eq!(&*marked[0].name, "halo:trim_rm_0");
    assert_eq!(marked[0].color, WireModel::remove());
}

/// Where a polyline crosses itself one point has two places on it: the mark
/// covers the removed loop or tail, not the piece that stays.
#[test]
fn trim_preview_marks_the_right_part_of_a_self_crossing() {
    let path = [[0.0, 0.0, 0.0], [10.0, 10.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    let cross = [5.0, 5.0, 0.0];
    // The tail goes: everything up to the second pass of the crossing stays.
    let runs = uncovered_runs(&path, &[&[path[0], path[1], path[2], cross]]);
    assert_eq!(runs, vec![vec![cross, path[3]]]);
    // The piece from the corner to the crossing goes.
    let runs = uncovered_runs(&path, &[&path[..3], &[cross, path[3]]]);
    assert_eq!(runs, vec![vec![path[2], cross]]);
}

/// #5359: the mark ends at the cuts, not at the last sample before them,
/// which lies up to a quarter of the longest kept segment away.
#[test]
fn trim_preview_mark_ends_at_the_cuts() {
    // A rectangle's three sides cut at (0, 4) and (10, 6).
    let sides = [[0.0, 0.0, 0.0], [0.0, 10.0, 0.0], [10.0, 10.0, 0.0], [10.0, 0.0, 0.0]];
    let runs = uncovered_runs(
        &sides,
        &[&[[0.0, 0.0, 0.0], [0.0, 4.0, 0.0]], &[[10.0, 6.0, 0.0], [10.0, 0.0, 0.0]]],
    );
    assert_eq!(runs.len(), 1, "{runs:?}");
    let (first, last) = (runs[0][0], *runs[0].last().unwrap());
    assert!(first[0].abs() < 1e-4 && (first[1] - 4.0).abs() < 0.05, "{first:?}");
    assert!((last[0] - 10.0).abs() < 1e-4 && (last[1] - 6.0).abs() < 0.05, "{last:?}");

    // An arc cut at 1 and 2 radians, its kept pieces sampled apart.
    let arc = |from: f64, to: f64, n: usize| -> Vec<[f64; 3]> {
        (0..=n)
            .map(|i| {
                let a = from + (to - from) * i as f64 / n as f64;
                [10.0 * a.cos(), 10.0 * a.sin(), 0.0]
            })
            .collect()
    };
    let runs = uncovered_runs(&arc(0.0, 3.0, 60), &[&arc(0.0, 1.0, 17), &arc(2.0, 3.0, 23)]);
    assert_eq!(runs.len(), 1);
    let angle = |p: [f64; 3]| p[1].atan2(p[0]);
    assert!((angle(runs[0][0]) - 1.0).abs() < 0.01, "{}", angle(runs[0][0]));
    let end = angle(*runs[0].last().unwrap());
    assert!((end - 2.0).abs() < 0.01, "{end}");
}

/// TRIM and EXTEND move a linear dimension's extension line on the picked
/// side to the boundary the dimension line meets (#3434).
#[test]
fn trim_and_extend_move_a_linear_dimensions_extension_line() {
    use document::entities::{Dimension, DimensionLinear};
    let dimension = |second: f64| {
        let mut d = DimensionLinear::horizontal(Vector3::ZERO, Vector3::new(second, 0.0, 0.0));
        d.definition_point = Vector3::new(second, 3.0, 0.0);
        d.base.common.handle = Handle::new(1);
        EntityType::Dimension(Box::new(Dimension::Linear(d)))
    };
    let linear = |entity: &EntityType| match entity {
        EntityType::Dimension(d) => match &**d {
            Dimension::Linear(d) => d.clone(),
            _ => panic!("expected a linear dimension"),
        },
        _ => panic!("expected a dimension"),
    };

    let all = vec![dimension(10.0), vertical_boundary(4.0, -5.0, 5.0, 2)];
    let trimmed = pick_trim_at(&all, &build_geos(&all), Handle::new(1), 2.0, 3.0)
        .expect("the dimension should trim to the boundary");
    let d = linear(&trimmed[0]);
    assert!((d.first_point.x - 4.0).abs() < 1e-9, "{:?}", d.first_point);
    assert!((d.second_point.x - 10.0).abs() < 1e-9);
    assert!((d.base.actual_measurement - 6.0).abs() < 1e-9);

    let all = vec![dimension(4.0), vertical_boundary(7.0, -5.0, 5.0, 2)];
    let extended = pick_extend_at(&all, &build_geos(&all), Handle::new(1), 3.5, 3.0)
        .expect("the dimension should extend to the boundary");
    let d = linear(&extended);
    assert!((d.first_point.x).abs() < 1e-9);
    assert!((d.second_point.x - 7.0).abs() < 1e-9, "{:?}", d.second_point);
    assert!((d.definition_point.x - 7.0).abs() < 1e-9);
    assert!((d.base.actual_measurement - 7.0).abs() < 1e-9);
    // The base point follows and default text is placed again, not dragged
    // off the dimension line.
    assert_eq!(d.base.definition_point, d.definition_point);
    assert_eq!(d.base.text_middle_point, Vector3::ZERO);
}

#[test]
fn trimmed_cutting_edge_keeps_cutting_for_the_other_line() {
    // Two lines crossing as an X, both picked as cutting edges: each one's
    // outer end trims back to the crossing, one after the other.
    let all = vec![
        xline_at(0.0, 0.0, 10.0, 10.0, 1),
        xline_at(0.0, 10.0, 10.0, 0.0, 2),
    ];
    let mut cmd = TrimCommand::with_cutting_edges(all, vec![Handle::new(1), Handle::new(2)]);
    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, pieces)) =
        cmd.on_entity_pick(Handle::new(1), DVec3::new(9.0, 9.0, 0.0))
    else {
        panic!("the first line must trim at the second");
    };
    assert_eq!((handle, pieces.len()), (Handle::new(1), 1));
    cmd.on_entity_replaced(Handle::new(1), &[Handle::new(3)]);

    let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, pieces)) =
        cmd.on_entity_pick(Handle::new(2), DVec3::new(9.0, 1.0, 0.0))
    else {
        panic!("the trimmed first line must still cut the second");
    };
    assert_eq!((handle, pieces.len()), (Handle::new(2), 1));
    let EntityType::Line(line) = &pieces[0] else {
        panic!("line expected");
    };
    let far = if line.start.x < line.end.x {
        line.end
    } else {
        line.start
    };
    assert!(
        (far.x - 5.0).abs() < 1e-9 && (far.y - 5.0).abs() < 1e-9,
        "{far:?}"
    );
}
