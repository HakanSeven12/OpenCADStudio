use super::*;
use crate::scene::pick::interaction_index::{InteractionCandidates, InteractionIndex};
use std::sync::Arc;

fn many_wires_with_spans(count: usize, spans: usize) -> Vec<WireModel> {
    (0..count)
        .map(|i| {
            let t = i as f32 / count as f32;
            let x = -0.95 + 1.9 * t;
            let y = -0.95 + 1.9 * t;
            let points: Vec<[f32; 3]> = (0..=spans)
                .map(|s| {
                    let f = s as f32 / spans as f32;
                    [x + 0.01 * f, y + 0.01 * f, 0.0]
                })
                .collect();
            let mut w = WireModel::solid((i as u64 + 1).to_string(), points, [1.0; 4], false);
            w.aabb = [x, y, x + 0.01, y + 0.01];
            w
        })
        .collect()
}

#[test]
#[ignore = "measurement, not a check"]
fn selection_scaling_numbers() {
    use std::time::Instant;
    let wires = many_wires_with_spans(186_468, 24);
    let index = InteractionIndex::build(&wires);
    let arc = Arc::new(wires);
    let aabb = [-2.0, -2.0, 2.0, 2.0];

    let t = Instant::now();
    let full = index.query_xy(Arc::clone(&arc), aabb);
    let full_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let area = index.query_xy_area(Arc::clone(&arc), aabb);
    let area_ms = t.elapsed().as_secs_f64() * 1000.0;

    let bounds = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let run = |candidates: &InteractionCandidates| {
        let t = Instant::now();
        let hits = box_hit(
            Point::new(0.0, 0.0),
            Point::new(200.0, 200.0),
            true,
            candidates,
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
        );
        (t.elapsed().as_secs_f64() * 1000.0, hits.len())
    };
    let (scan_ms, scan_n) = run(&area);

    println!(
        "candidates: full={full_ms:.1}ms ({} wires) area={area_ms:.1}ms ({} wires)",
        full.len(),
        area.len(),
    );
    println!("crossing scan: {scan_ms:.1}ms ({scan_n} hits)");
}
