//! A wire's segments thinned to a level of detail keep everything the wire
//! covers within the tolerance, and leave out what a view at that step
//! cannot show.

use super::wire_gpu::{BlockWireVertex, WireConst, WireInstance};
use super::wire_lod::{pick, thin_kind, thin_segments, view_step, Segment, Thin};

fn split(point: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let high = point.map(|value| value as f32);
    let low = std::array::from_fn(|axis| (point[axis] - f64::from(high[axis])) as f32);
    (high, low)
}

/// One segment of wire `wire_id` from `a` to `b`.
fn segment(a: [f64; 3], b: [f64; 3], wire_id: u32) -> WireInstance {
    let (pos_a, pos_a_low) = split(a);
    let (pos_b, pos_b_low) = split(b);
    WireInstance {
        pos_a,
        pos_a_low,
        pos_b,
        pos_b_low,
        distance_a: 0.0,
        distance_b: 0.0,
        wire_id,
        taper_ratio: [0; 2],
    }
}

/// The segments of a polyline through `points`, one after the other.
fn polyline(points: &[[f64; 3]], wire_id: u32) -> Vec<WireInstance> {
    points
        .windows(2)
        .map(|pair| segment(pair[0], pair[1], wire_id))
        .collect()
}

fn circle(center: [f64; 3], radius: f64, sides: usize) -> Vec<[f64; 3]> {
    (0..=sides)
        .map(|k| {
            let a = k as f64 / sides as f64 * std::f64::consts::TAU;
            [
                center[0] + radius * a.cos(),
                center[1] + radius * a.sin(),
                center[2],
            ]
        })
        .collect()
}

fn distance_to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let ap: [f64; 3] = std::array::from_fn(|k| p[k] - a[k]);
    let length: f64 = ab.iter().map(|v| v * v).sum();
    let t = if length > 0.0 {
        (ab.iter().zip(&ap).map(|(x, y)| x * y).sum::<f64>() / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (0..3)
        .map(|k| (p[k] - (a[k] + t * ab[k])).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The farthest any end of `input` lies from the segments of `output`.
fn stray<S: Segment>(input: &[S], output: &[S]) -> f64 {
    input
        .iter()
        .flat_map(|s| [s.a(), s.b()])
        .map(|p| {
            output
                .iter()
                .map(|s| distance_to_segment(p, s.a(), s.b()))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

fn thinned<S: Segment>(input: &[S], kind: Thin, tolerance: f64) -> Vec<S> {
    let mut out = Vec::new();
    thin_segments(input, kind, tolerance, &mut out);
    out
}

#[test]
fn a_polyline_drawn_one_run_per_vertex_thins_as_one_line() {
    // A circle of radius 100 in 512 sides, one run per side as a polyline
    // without PLINEGEN is drawn, far from the origin.
    let points = circle([334_050_000.0, 6_218_260_000.0, 0.0], 100.0, 512);
    let input = polyline(&points, 3);
    let output = thinned(&input, Thin::Solid, 0.5);
    assert!(
        (8..=64).contains(&output.len()),
        "{} segments of 512 at half a unit",
        output.len()
    );
    assert!(stray(&input, &output) <= 0.5 + 1e-9);
    let ends: std::collections::HashSet<[u64; 3]> = input
        .iter()
        .flat_map(|s| [s.a(), s.b()])
        .map(|p| p.map(f64::to_bits))
        .collect();
    for s in &output {
        assert!(
            ends.contains(&s.a().map(f64::to_bits)),
            "a kept point is a point of the wire"
        );
        assert!(ends.contains(&s.b().map(f64::to_bits)));
        assert_eq!(s.wire_id, 3);
    }
}

#[test]
fn the_end_of_an_arc_joins_the_next_run() {
    // Two runs of one line that meet where the end of an arc's last sample
    // and the next vertex differ in the last bits: one line, so one segment.
    let first = polyline(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], 0);
    let second = polyline(
        &[[2.0 + 1e-12, 0.0, 0.0], [3.0, 0.0, 0.0], [4.0, 0.0, 0.0]],
        0,
    );
    let input: Vec<WireInstance> = first.into_iter().chain(second).collect();
    let output = thinned(&input, Thin::Solid, 0.05);
    assert_eq!(output.len(), 1, "the runs are one line");
    assert_eq!(output[0].a(), [0.0, 0.0, 0.0]);
    assert_eq!(output[0].b(), [4.0, 0.0, 0.0]);
}

#[test]
fn no_point_of_a_wire_strays_past_the_tolerance_in_3d() {
    // A helix of 3,000 points: dense on screen from above, steep from aside.
    let points: Vec<[f64; 3]> = (0..3000)
        .map(|k| {
            let a = k as f64 * 0.04;
            [5.0 * a.cos(), 5.0 * a.sin(), 0.02 * k as f64]
        })
        .collect();
    let input = polyline(&points, 1);
    for tolerance in [1e-2, 0.5, 2.0] {
        let output = thinned(&input, Thin::Solid, tolerance);
        assert!(
            stray(&input, &output) <= tolerance + 1e-9,
            "tolerance {tolerance}"
        );
    }
    let output = thinned(&input, Thin::Solid, 0.5);
    assert!(
        output.len() * 4 < input.len(),
        "{} segments of {} at half a unit",
        output.len(),
        input.len()
    );
}

#[test]
fn every_run_under_the_tolerance_keeps_one_segment() {
    // 2,000 rings of 48 sides an eighth of the tolerance across, apart.
    let tolerance = 0.5;
    let mut input = Vec::new();
    for k in 0..2000 {
        let center = [(k % 50) as f64 * 3.0, (k / 50) as f64 * 3.0, 0.0];
        input.extend(polyline(&circle(center, tolerance / 16.0, 48), 0));
    }
    let output = thinned(&input, Thin::Solid, tolerance);
    assert_eq!(output.len(), 2000, "one segment a ring");
    for (k, s) in output.iter().enumerate() {
        let center = [(k % 50) as f64 * 3.0, (k / 50) as f64 * 3.0];
        for p in [s.a(), s.b()] {
            assert!((p[0] - center[0]).hypot(p[1] - center[1]) <= tolerance / 16.0 + 1e-9);
        }
        assert!(s.a() != s.b(), "a ring keeps a length: its farthest point");
    }
}

#[test]
fn a_tiny_segment_of_a_long_line_stays_in_its_line() {
    // 100 units in 10,000 collinear segments of 0.01: a line from the first
    // point to the last, cut at most where the long line is thinned in
    // pieces.
    let points: Vec<[f64; 3]> = (0..=10_000).map(|k| [0.01 * k as f64, 0.0, 0.0]).collect();
    let input = polyline(&points, 0);
    let output = thinned(&input, Thin::Solid, 0.5);
    assert!(output.len() <= 10, "{} segments", output.len());
    assert_eq!(output[0].a(), [0.0, 0.0, 0.0]);
    assert!((output[output.len() - 1].b()[0] - 100.0).abs() < 1e-9);
    for pair in output.windows(2) {
        assert_eq!(pair[0].b(), pair[1].a(), "one line");
    }
}

#[test]
fn a_dashed_run_keeps_its_arc_lengths_and_is_never_joined() {
    // A dashed polyline without PLINEGEN: each side is a run of its own that
    // restarts its pattern at 0, though it starts where the last one ended
    // and, sides being as long, carries the same run layout. Thinned, each
    // side stays one segment over its own arc lengths.
    let mut input = Vec::new();
    for (side, (from, to)) in [(0.0, 10.0), (10.0, 20.0)].into_iter().enumerate() {
        for k in 0..100 {
            let x0 = from + (to - from) * k as f64 / 100.0;
            let x1 = from + (to - from) * (k + 1) as f64 / 100.0;
            let mut s = segment([x0, 0.0, 0.0], [x1, 0.0, 0.0], 0);
            s.distance_a = (x0 - from) as f32;
            s.distance_b = (x1 - from) as f32;
            s.taper_ratio = [9, 7];
            input.push(s);
        }
        let _ = side;
    }
    let output = thinned(&input, Thin::Dashed, 0.05);
    assert_eq!(output.len(), 2, "one segment a side, never one across both");
    for (s, from) in output.iter().zip([0.0, 10.0]) {
        assert_eq!(s.a()[0], from);
        assert_eq!(s.b()[0], from + 10.0);
        assert_eq!(
            (s.distance_a, s.distance_b),
            (0.0, 10.0),
            "the side's own arc lengths"
        );
    }
    // A dense dashed circle keeps the arc lengths of its kept points.
    let points = circle([0.0, 0.0, 0.0], 10.0, 256);
    let mut length = 0.0f64;
    let mut ring = Vec::new();
    for pair in points.windows(2) {
        let mut s = segment(pair[0], pair[1], 0);
        s.distance_a = length as f32;
        length += distance_to_segment(pair[1], pair[0], pair[0]);
        s.distance_b = length as f32;
        s.taper_ratio = [1, 7];
        ring.push(s);
    }
    let output = thinned(&ring, Thin::Dashed, 0.05);
    assert!(
        output.len() < ring.len() / 2,
        "{} of {}",
        output.len(),
        ring.len()
    );
    assert!(stray(&ring, &output) <= 0.05 + 1e-9);
    let distance_at = |p: [f64; 3]| {
        ring.iter().find_map(|s| {
            (s.a() == p)
                .then_some(s.distance_a)
                .or((s.b() == p).then_some(s.distance_b))
        })
    };
    for s in &output {
        assert_eq!(distance_at(s.a()), Some(s.distance_a), "kept arc length");
    }
}

#[test]
fn a_closed_dashed_line_thinner_than_the_tolerance_keeps_its_way_back() {
    // A closed slot 10 x 0.1 drawn dashed as one run (PLINEGEN): there and
    // back lie on the same pixels, but each way carries its own dashes.
    let corners = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 0.1, 0.0],
        [0.0, 0.1, 0.0],
        [0.0, 0.0, 0.0],
    ];
    let mut input = Vec::new();
    let mut length = 0.0f64;
    for pair in corners.windows(2) {
        let mut s = segment(pair[0], pair[1], 0);
        s.distance_a = length as f32;
        length += distance_to_segment(pair[1], pair[0], pair[0]);
        s.distance_b = length as f32;
        s.taper_ratio = [3, 7];
        input.push(s);
    }
    let output = thinned(&input, Thin::Dashed, 0.5);
    let mut covered: Vec<(f32, f32)> = output
        .iter()
        .map(|s| (s.distance_a, s.distance_b))
        .collect();
    covered.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(covered.first().map(|c| c.0), Some(0.0));
    assert_eq!(
        covered.last().map(|c| c.1),
        Some(length as f32),
        "the way back is drawn"
    );
    for pair in covered.windows(2) {
        assert_eq!(pair[0].1, pair[1].0, "no arc length left out");
    }
}

#[test]
fn block_records_thin_by_member_and_keep_their_rank() {
    let record = |a: [f64; 3], b: [f64; 3], rank: f32| {
        let (pos_a, pos_a_low) = split(a);
        let (pos_b, pos_b_low) = split(b);
        BlockWireVertex {
            pos_a,
            pos_a_low,
            pos_b,
            pos_b_low,
            distances: [0.0; 2],
            taper_ratio: [0; 2],
            rank,
        }
    };
    // Two members of one definition, one after the other along one line:
    // only their ranks keep them apart.
    let mut input = Vec::new();
    for (rank, from) in [(0.0f32, 0.0), (1.0, 10.0)] {
        for k in 0..100 {
            let x0 = from + 0.1 * k as f64;
            input.push(record([x0, 0.0, 0.0], [x0 + 0.1, 0.0, 0.0], rank));
        }
    }
    let output = thinned(&input, Thin::Solid, 0.05);
    assert_eq!(output.len(), 2, "one segment a member");
    for s in &output {
        let from = if s.rank == 0.0 { 0.0 } else { 10.0 };
        assert!((s.a()[0] - from).abs() < 1e-9 && (s.b()[0] - from - 10.0).abs() < 1e-9);
    }
}

#[test]
fn only_thin_lines_are_thinned() {
    let mut plain: WireConst = bytemuck::Zeroable::zeroed();
    plain.half_width = 0.5;
    assert_eq!(thin_kind(&plain), Some(Thin::Solid));
    let dashed = WireConst {
        pattern_length: 2.0,
        ..plain
    };
    assert_eq!(thin_kind(&dashed), Some(Thin::Dashed));
    let band = WireConst {
        world_half_width: 0.2,
        ..plain
    };
    assert_eq!(thin_kind(&band), None, "a band's width follows its points");
    let taper = WireConst {
        is_tapered: 1.0,
        ..plain
    };
    assert_eq!(thin_kind(&taper), None);
    let marker = WireConst {
        marker_normal_scale: [0.0, 0.0, 1.0, 3.0],
        ..plain
    };
    assert_eq!(thin_kind(&marker), None, "a marker scales with the view");
}

/// A parallel view showing `half_w` x `half_h` units around its centre.
fn ortho(half_w: f32, half_h: f32) -> glam::Mat4 {
    glam::Mat4::from_cols(
        glam::Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, -0.0005, 0.0),
        glam::Vec4::new(0.0, 0.0, 0.5, 1.0),
    )
}

#[test]
fn a_parallel_views_step_follows_its_pixels_per_unit() {
    // 800 x 600 px over 266.7 x 200 units: 3 px a unit, step 2.
    assert_eq!(view_step(ortho(400.0 / 3.0, 100.0), [800, 600]), Some(2));
    // Ten times further: 0.3 px a unit, step -1.
    assert_eq!(view_step(ortho(4000.0 / 3.0, 1000.0), [800, 600]), Some(-1));
    // Turned about any axis, the same scale.
    let turned = ortho(400.0 / 3.0, 100.0)
        * glam::Mat4::from_rotation_x(0.7)
        * glam::Mat4::from_rotation_z(0.3);
    assert_eq!(view_step(turned, [800, 600]), Some(2));
    let f = 1.0 / 0.4_f32.tan();
    let perspective = glam::Mat4::from_cols(
        glam::Vec4::new(f * 0.75, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, f, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, -1.0, -1.0),
        glam::Vec4::new(0.0, 0.0, -0.2, 0.0),
    );
    assert_eq!(
        view_step(perspective, [800, 600]),
        None,
        "no level in perspective"
    );
}

#[test]
fn a_view_draws_the_coarsest_level_within_half_a_pixel() {
    assert_eq!(pick(&[3, 5, 8], 4), Some(5));
    assert_eq!(pick(&[3, 5, 8], 5), Some(5));
    assert_eq!(pick(&[3, 5, 8], 6), Some(8));
    assert_eq!(pick(&[3, 5, 8], 2), Some(3));
    assert_eq!(
        pick(&[3, 5, 8], 9),
        None,
        "nothing fine enough: the full detail"
    );
    assert_eq!(pick(&[], 0), None);
}

#[test]
fn a_block_level_thins_each_definition_apart_and_keeps_the_rest() {
    use super::wire_gpu::BlockGeometryRecords;
    use super::wire_lod::{stage_block_level, BlockLodBatch};
    use std::sync::Arc;
    let records = |center: [f64; 3], rank: f32| {
        let points = circle(center, 10.0, 400);
        let records: Vec<BlockWireVertex> = points
            .windows(2)
            .map(|pair| {
                let (pos_a, pos_a_low) = split(pair[0]);
                let (pos_b, pos_b_low) = split(pair[1]);
                BlockWireVertex {
                    pos_a,
                    pos_a_low,
                    pos_b,
                    pos_b_low,
                    distances: [0.0; 2],
                    taper_ratio: [0; 2],
                    rank,
                }
            })
            .collect();
        Arc::new(BlockGeometryRecords {
            constant: bytemuck::Zeroable::zeroed(),
            records,
        })
    };
    // Batch 0 joins two definitions drawn at the same placements; batch 1 is
    // left as it is (say, a band); batch 2 draws half of a definition the
    // arena could not hold whole.
    let first = records([0.0, 0.0, 0.0], 0.0);
    let second = records([0.0, 0.0, 0.0], 3.0);
    let band = records([50.0, 0.0, 0.0], 0.0);
    let split_one = records([100.0, 0.0, 0.0], 0.0);
    let batches = vec![
        BlockLodBatch {
            parts: vec![(Arc::clone(&first), 0..400), (Arc::clone(&second), 0..400)],
            segments: 800,
            thin: Some(Thin::Solid),
        },
        BlockLodBatch {
            parts: Vec::new(),
            segments: band.records.len(),
            thin: None,
        },
        BlockLodBatch {
            parts: vec![(Arc::clone(&split_one), 200..400)],
            segments: 200,
            thin: Some(Thin::Solid),
        },
    ];
    let segments = 400 + 400 + 400 + 200;
    // Step -2: a tolerance of 2 units.
    let (level, ranges) = stage_block_level(&batches, segments, -2, |_| false).expect("a level");
    let (start, count) = ranges[0].expect("batch 0 is thinned");
    assert_eq!(start, 0);
    let joined = (count / 6) as usize;
    assert!(joined < 100, "{joined} records for 800");
    // The two definitions keep apart: each record is one of them, by rank,
    // and the ones of the first come first.
    let ranks: Vec<f32> = level[..joined].iter().map(|r| r.rank).collect();
    let switch = ranks
        .iter()
        .position(|&rank| rank == 3.0)
        .expect("the second");
    assert!(ranks[..switch].iter().all(|&rank| rank == 0.0));
    assert!(ranks[switch..].iter().all(|&rank| rank == 3.0));
    assert_eq!(
        ranges[1], None,
        "a batch left as it is draws the arena's records"
    );
    let (start, count) = ranges[2].expect("the half definition is thinned");
    assert_eq!(start as usize, joined * 6, "right after batch 0");
    let half = &level[joined..joined + (count / 6) as usize];
    for record in half {
        assert!(
            record.a()[1] <= 1e-9 && record.b()[1] <= 1e-9,
            "its own half, below the axis"
        );
    }
    assert!((half[0].a()[0] - 90.0).abs() < 1e-9);
    assert!((half[half.len() - 1].b()[0] - 110.0).abs() < 1e-9);

    // Drawn by a run, which draws one buffer: the batch left as it is comes
    // whole into the level, in its place.
    let kept = BlockLodBatch {
        parts: vec![(Arc::clone(&band), 0..400)],
        segments: 400,
        thin: None,
    };
    let mut batches = batches;
    batches[1] = kept;
    let (all, in_runs) = stage_block_level(&batches, segments, -2, |_| true).expect("a level");
    assert_eq!(in_runs[0], ranges[0]);
    assert_eq!(in_runs[1], Some((joined as u32 * 6, 2400)));
    assert_eq!(all.len(), level.len() + 400);
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&all[joined..joined + 400]),
        bytemuck::cast_slice::<_, u8>(&band.records)
    );

    // A level that would keep most segments is not built.
    let lines = Arc::new(BlockGeometryRecords {
        constant: bytemuck::Zeroable::zeroed(),
        records: polyline(&[[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0]], 0)
            .iter()
            .map(|s| BlockWireVertex {
                pos_a: s.pos_a,
                pos_a_low: s.pos_a_low,
                pos_b: s.pos_b,
                pos_b_low: s.pos_b_low,
                distances: [0.0; 2],
                taper_ratio: [0; 2],
                rank: 0.0,
            })
            .collect(),
    });
    let corner = vec![BlockLodBatch {
        parts: vec![(lines, 0..2)],
        segments: 2,
        thin: Some(Thin::Solid),
    }];
    assert!(stage_block_level(&corner, 2, -2, |_| false).is_none());
}

#[test]
fn a_level_in_use_is_never_let_go_for_another() {
    use super::wire_lod::{place, Now, MAX_LEVELS};
    assert_eq!(MAX_LEVELS, 3);
    let at = |frame: u64| Now {
        frame,
        ms: frame * 16,
    };
    // Room left: the new level is added; one of its step is replaced.
    assert_eq!(place(&[(1, at(9))], 2, 9), Ok(None));
    assert_eq!(
        place(&[(1, at(9)), (2, at(9)), (3, at(9))], 2, 9),
        Ok(Some(1))
    );
    // Four views at four steps draw three levels in every frame: the fourth
    // finds no room, neither when asked for at the end of frame 10 nor
    // landing in frame 11 (in use: drawn in the frame or the one before, as
    // views of other widgets may draw theirs later in a frame), instead of
    // throwing out one in use, which would be asked for again and throw out
    // another.
    // Asked for at the end of frame 10, a view of a widget prepared later
    // has not drawn its level yet.
    let asked = [(1, at(10)), (2, at(10)), (3, at(9))];
    assert_eq!(place(&asked, 4, 10 - 1), Err(()), "asked for");
    let landing = [(1, at(10)), (2, at(10)), (3, at(10))];
    assert_eq!(place(&landing, 4, 11 - 1), Err(()), "landing");
    // A zoom passed through steps 1 to 3 and rests at 4: a view draws one
    // level a frame, so the least recently drawn makes room, both ways,
    // though the zoom crossed into step 4 a frame before.
    let crossed = [(1, at(5)), (2, at(7)), (3, at(9))];
    assert_eq!(place(&crossed, 4, 10 - 1), Ok(Some(0)), "asked for");
    assert_eq!(place(&crossed, 4, 11 - 1), Ok(Some(0)), "landing");
}

#[test]
fn a_window_left_alone_ages_no_level_it_shows() {
    use super::wire_lod::{unused, Now, IDLE_MS};
    let drawn = Now {
        frame: 40,
        ms: 1_000,
    };
    // Half an hour without a frame: the next frame finds the level it
    // showed still on screen, and keeps it.
    let back = Now {
        frame: 41,
        ms: 1_000 + 1_800_000,
    };
    assert!(!unused(drawn, back, IDLE_MS));
    // Off the screen for the idle time it goes; under memory pressure (no
    // idle time) as soon as it is off the screen.
    let off = |ms: u64| Now { frame: 42, ms };
    assert!(unused(drawn, off(1_000 + IDLE_MS), IDLE_MS));
    assert!(!unused(drawn, off(1_000 + IDLE_MS - 1), IDLE_MS));
    assert!(unused(drawn, off(1_001), 0));
    assert!(
        !unused(drawn, Now { frame: 41, ms: 1_001 }, 0),
        "on screen: never"
    );
}

#[test]
fn a_step_that_kept_too_much_turns_down_every_finer_one() {
    use super::wire_lod::{Book, Outcome};
    let mut book = Book::default();
    assert!(book.wants(4, 0));
    book.start(4);
    assert!(!book.wants(5, 0), "one level at a time");
    book.ended(4, Outcome::TooMuch, 0);
    for finer in [4, 5, 9] {
        assert!(!book.wants(finer, 0), "step {finer} keeps at least as much");
    }
    assert!(book.wants(3, 0), "a coarser step may pay");
    // No room, or a device error: the same step later, others now.
    book.start(2);
    book.ended(2, Outcome::NoRoom, 1_000);
    assert!(!book.wants(2, 1_500));
    assert!(book.wants(1, 1_500));
    assert!(book.wants(2, 1_000 + 10_000));
    // A job let go before it ran leaves nothing behind.
    book.start(1);
    book.ended(1, Outcome::Dropped, 2_000);
    assert!(book.wants(1, 2_000));
}
