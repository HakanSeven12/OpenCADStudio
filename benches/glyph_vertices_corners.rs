//! push_glyph_vertices corner dedup (display/text_vertex.rs)
//! old: mk() called 6x per quad (BL/TR twice), split_ds(z) 6x. new: 4 corners built once, z split hoisted, reserve.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench glyph_vertices_corners

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_glyph_vertices_corners() {
    #[derive(Clone, Copy, PartialEq)]
    struct V {
        pos: [f32; 3],
        pos_low: [f32; 3],
        uv: [f32; 2],
        color: [f32; 4],
        draw_depth: f32,
        pen: f32,
        bg_rule: f32,
    }
    #[derive(Clone, Copy)]
    struct Q {
        corners: [[f32; 2]; 4],
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        pen: f32,
    }
    fn split(v: f64) -> (f32, f32) {
        let h = v as f32;
        (h, (v - h as f64) as f32)
    }
    let quads: Vec<Q> = (0..200_000)
        .map(|i| Q {
            corners: [[i as f32, 1.0], [2.0, 1.0], [2.0, 3.0], [i as f32, 3.0]],
            uv_min: [0.1, 0.2],
            uv_max: [0.3, 0.4],
            pen: 0.0,
        })
        .collect();
    let origin = [100.0, 200.0, 0.0];
    let old_one = |quads: &[Q]| {
        let mut out: Vec<V> = Vec::new();
        for q in quads {
            let mk = |ci: usize, uv: [f32; 2]| -> V {
                let c = q.corners[ci];
                let wx = c[0] as f64 * 2.0 + origin[0];
                let wy = c[1] as f64 * 2.0 + origin[1];
                let wz = origin[2];
                let (xh, xl) = split(wx);
                let (yh, yl) = split(wy);
                let (zh, zl) = split(wz);
                V {
                    pos: [xh, yh, zh],
                    pos_low: [xl, yl, zl],
                    uv,
                    color: [1.0, 1.0, 1.0, 1.0],
                    draw_depth: 0.5,
                    pen: q.pen,
                    bg_rule: 0.0,
                }
            };
            let bl = [q.uv_min[0], q.uv_max[1]];
            let br = [q.uv_max[0], q.uv_max[1]];
            let tr = [q.uv_max[0], q.uv_min[1]];
            let tl = [q.uv_min[0], q.uv_min[1]];
            out.push(mk(0, bl));
            out.push(mk(1, br));
            out.push(mk(2, tr));
            out.push(mk(0, bl));
            out.push(mk(2, tr));
            out.push(mk(3, tl));
        }
        out.len() as u64 + out[0].pos[0].to_bits() as u64
    };
    let new_one = |quads: &[Q]| {
        let mut out: Vec<V> = Vec::with_capacity(quads.len().saturating_mul(6));
        let (zh, zl) = split(origin[2]);
        for q in quads {
            let mk = |ci: usize, uv: [f32; 2]| -> V {
                let c = q.corners[ci];
                let wx = c[0] as f64 * 2.0 + origin[0];
                let wy = c[1] as f64 * 2.0 + origin[1];
                let (xh, xl) = split(wx);
                let (yh, yl) = split(wy);
                V {
                    pos: [xh, yh, zh],
                    pos_low: [xl, yl, zl],
                    uv,
                    color: [1.0, 1.0, 1.0, 1.0],
                    draw_depth: 0.5,
                    pen: q.pen,
                    bg_rule: 0.0,
                }
            };
            let bl = [q.uv_min[0], q.uv_max[1]];
            let br = [q.uv_max[0], q.uv_max[1]];
            let tr = [q.uv_max[0], q.uv_min[1]];
            let tl = [q.uv_min[0], q.uv_min[1]];
            let v = [mk(0, bl), mk(1, br), mk(2, tr), mk(3, tl)];
            out.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
        out.len() as u64 + out[0].pos[0].to_bits() as u64
    };
    assert_eq!(old_one(&quads[..1000]), new_one(&quads[..1000]));
    let iters = 20;
    let old = measure(iters, || old_one(black_box(&quads)));
    let new = measure(iters, || new_one(black_box(&quads)));
    report("glyph_vertices_corners", old, new);
}

fn main() {
    case_glyph_vertices_corners();
}
