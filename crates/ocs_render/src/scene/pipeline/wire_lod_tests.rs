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
    // A polyline's arc ends on its last sample, which can differ from the
    // next vertex in the last bits: the runs are still one line.
    let mut points = circle([0.0, 0.0, 0.0], 10.0, 128)[..65].to_vec();
    let end = *points.last().unwrap();
    let mut input = polyline(&points, 0);
    points.clear();
    for k in 0..64 {
        points.push([end[0] + 1e-12, end[1] - 0.1 * k as f64, 0.0]);
    }
    input.extend(polyline(&points, 0));
    let output = thinned(&input, Thin::Solid, 0.05);
    assert!(
        output.len() < 40,
        "{} segments of {}",
        output.len(),
        input.len()
    );
    assert!(stray(&input, &output) <= 0.05 + 1e-9);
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
    // Two runs of a dashed polyline: each restarts its pattern, so each
    // carries its own run layout and starts at arc length 0.
    let mut input = Vec::new();
    for (run, center) in [[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]].into_iter().enumerate() {
        let points = circle(center, 10.0, 256);
        let mut length = 0.0f64;
        for pair in points.windows(2) {
            let mut s = segment(pair[0], pair[1], 0);
            s.distance_a = length as f32;
            length += distance_to_segment(pair[1], pair[0], pair[0]);
            s.distance_b = length as f32;
            s.taper_ratio = [run as i16 + 1, 7];
            input.push(s);
        }
    }
    let output = thinned(&input, Thin::Dashed, 0.05);
    assert!(
        output.len() < input.len() / 2,
        "{} of {}",
        output.len(),
        input.len()
    );
    assert!(stray(&input, &output) <= 0.05 + 1e-9);
    let distance_at = |p: [f64; 3], run: i16| {
        input
            .iter()
            .filter(|s| s.taper_ratio[0] == run)
            .find_map(|s| {
                (s.a() == p)
                    .then_some(s.distance_a)
                    .or((s.b() == p).then_some(s.distance_b))
            })
    };
    for s in &output {
        let run = s.taper_ratio[0];
        assert_eq!(
            distance_at(s.a(), run),
            Some(s.distance_a),
            "kept arc length"
        );
        assert_eq!(distance_at(s.b(), run), Some(s.distance_b));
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
    // Two members of one definition: a dense circle and, from its last
    // point on, another dense circle drawn at another rank.
    let first = circle([0.0, 0.0, 0.0], 10.0, 400);
    let second = circle([20.0, 0.0, 0.0], 10.0, 400);
    let mut input: Vec<BlockWireVertex> = first
        .windows(2)
        .map(|pair| record(pair[0], pair[1], 0.0))
        .collect();
    input.extend(second.windows(2).map(|pair| record(pair[0], pair[1], 1.0)));
    let output = thinned(&input, Thin::Solid, 0.05);
    assert!(
        output.len() < input.len() / 4,
        "{} of {}",
        output.len(),
        input.len()
    );
    assert!(stray(&input[..400], &output) <= 0.05 + 1e-9);
    for s in &output {
        let center = if s.rank == 0.0 {
            [0.0, 0.0]
        } else {
            [20.0, 0.0]
        };
        for p in [s.a(), s.b()] {
            assert!(((p[0] - center[0]).hypot(p[1] - center[1]) - 10.0).abs() < 1e-6);
        }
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
            thin: Some(Thin::Solid),
        },
        BlockLodBatch {
            parts: vec![(Arc::clone(&band), 0..400)],
            thin: None,
        },
        BlockLodBatch {
            parts: vec![(Arc::clone(&split_one), 200..400)],
            thin: Some(Thin::Solid),
        },
    ];
    let segments = 400 + 400 + 400 + 200;
    // Step -2: a tolerance of 2 units.
    let (level, ranges) = stage_block_level(&batches, segments, -2).expect("a level");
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
    for record in &level[joined..joined + (count / 6) as usize] {
        assert!(
            record.a()[1] <= 1e-9 + 10.0 && record.a()[0] >= 89.0,
            "its own half"
        );
    }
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
        thin: Some(Thin::Solid),
    }];
    assert!(stage_block_level(&corner, 2, -2).is_none());
}
