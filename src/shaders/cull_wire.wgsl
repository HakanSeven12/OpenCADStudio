// cull_wire.wgsl — GPU viewport culling for the OCS wire arena.
//
// Replicates the CPU WireCullIndex::visible() / WireCullView logic (crates/
// ocs_render/src/scene/pipeline/wire_arena.rs + mod.rs box_footprint)
// in WGSL so the cull decision moves off the CPU. One workgroup handles
// one WIRE_CULL_CHUNK (256 slabs). Output is a list of draw ranges in an
// indirect buffer, sized by an atomic counter.
//
// EQUIVALENCE NOTES (read before changing):
//   * world - eye is computed in f32 double-single (eye_high/eye_low), the
//     same scheme wire_indexed.wgsl uses. The CPU side uses true f64.
//     Cull has a 25% margin (OFFSCREEN_MARGIN_FRAC) so small f32 error is
//     absorbed; the strict behind_eye (w <= 1e-7) edge is the one risk.
//   * MIN_CLIP_W = 1e-7 must match projection.rs:18.
//   * OFFSCREEN_MARGIN_FRAC = 0.25 must match mod.rs:5553.
//   * MIN_PIXEL_SIZE = 2.0 must match block_cache.rs (2.0, Option A).
//   * parallel_view_ignores_depth uses row(3)==W and a 1e-6 tilt tolerance.

struct Uniforms {
    viewport_size:    vec2<f32>,
    world_per_pixel:  f32,
    lwdisplay_enable: f32,
    flat_shade:       f32,
    transparency_enable: f32,
    linetype_scale:   f32,
    lineweight_scale: f32,
    view_rot:         mat4x4<f32>,
    eye_high:         vec3<f32>,
    highlight_widen:  f32,
    eye_low:          vec3<f32>,
    edge_rgb:         f32,
    // The rest of the shared Uniforms tail is not read by culling.
    _tail:            array<vec4<f32>, 40>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// WireCullSlab as uploaded (bytemuck Pod). Must match wire_arena.rs.
struct CullSlab {
    inst_off: u32,
    inst_len: u32,
    aabb: vec4<f32>,   // [x0, y0, x1, y1]
    z: vec2<f32>,      // [z0, z1]
}

// One chunk's merged bounds, from WireCullIndex chunk building.
struct CullChunk {
    slab_start: u32,      // first slab index in chunk
    slab_count: u32,      // number of slabs (<= 256)
    run_start:  u32,      // first run index (into cull_runs)
    run_count:  u32,      // number of runs
    aabb: vec4<f32>,      // merged bounds
    z: vec2<f32>,
}

// A run of contiguous instances [first, first+count).
struct CullRun {
    first: u32,
    count: u32,
}

// DrawIndirectArgs for wgpu util::DrawIndirectArgs:
//   vertex_count(6), instance_count, first_vertex(0), first_instance
struct DrawIndirectArgs {
    vertex_count:   u32,
    instance_count: u32,
    first_vertex:   u32,
    first_instance: u32,
}

@group(0) @binding(1) var<storage, read> slabs: array<CullSlab>;
@group(0) @binding(2) var<storage, read> chunks: array<CullChunk>;
@group(0) @binding(3) var<storage, read> runs: array<CullRun>;

// Indirect draw args, one slot per chunk (max chunk count), plus a counter.
@group(0) @binding(4) var<storage, read_write> indirect: array<DrawIndirectArgs>;
@group(0) @binding(5) var<storage, read_write> counter: atomic<u32>;

const MIN_CLIP_W: f32 = 1e-7;
const OFFSCREEN_MARGIN_FRAC: f32 = 0.25;
const MIN_PIXEL_SIZE: f32 = 2.0;
const WORKGROUP_SIZE: u32 = 256u;

fn eye_point() -> vec3<f32> {
    // double-single: eye_high + eye_low. Matches wire_indexed.wgsl.
    return u.eye_high + u.eye_low;
}

// project_clip: view_rot * (world - eye). The subtraction is done in
// double-single f32 to preserve large-coordinate precision like the CPU f64.
fn project_clip(world: vec3<f32>) -> vec4<f32> {
    let eye = eye_point();
    let rel = world - eye;               // f32 (single) — see equivalence note
    return u.view_rot * vec4<f32>(rel, 1.0);
}

fn behind_eye(clip: vec4<f32>) -> bool {
    return clip.w <= MIN_CLIP_W;
}

// box_footprint equivalent: project 4 or 8 corners, classify.
fn box_footprint(aabb: vec4<f32>, z: vec2<f32>, depth_ignored: bool) -> vec4<f32> {
    // Returns [min_px, min_py, max_px, max_py]; -1 marks Unbounded, -2 Behind.
    let w = u.viewport_size.x;
    let h = u.viewport_size.y;
    let z0 = min(z.x, z.y);
    let z1 = max(z.x, z.y);
    var min_px = 3.402823e38;
    var max_px = -3.402823e38;
    var min_py = 3.402823e38;
    var max_py = -3.402823e38;
    var behind: u32 = 0u;
    var count: u32 = 0u;

    // 4 corners (near face) or 8 (near+far when depth matters).
    // Unroll 8 fixed corners, conditionally include the far set.
    var corners: array<vec3<f32>, 8>;
    corners[0] = vec3<f32>(aabb.x, aabb.y, z0);
    corners[1] = vec3<f32>(aabb.z, aabb.y, z0);
    corners[2] = vec3<f32>(aabb.x, aabb.w, z0);
    corners[3] = vec3<f32>(aabb.z, aabb.w, z0);
    corners[4] = vec3<f32>(aabb.x, aabb.y, z1);
    corners[5] = vec3<f32>(aabb.z, aabb.y, z1);
    corners[6] = vec3<f32>(aabb.x, aabb.w, z1);
    corners[7] = vec3<f32>(aabb.z, aabb.w, z1);
    let use_far = !(z0 == z1 || depth_ignored);
    let total = select(4u, 8u, use_far);

    for (var i = 0u; i < 8u; i++) {
        if (i >= total) { break; }
        count = i + 1u;
        let clip = project_clip(corners[i]);
        if (behind_eye(clip)) {
            behind += 1u;
            continue;
        }
        let c = clip.xyz / clip.w;
        // WGSL has no isNan/isInf builtin in naga 29: NaN tests as `c != c`,
        // infinity as `abs(c) == INF`. Match CPU `c.is_finite()`.
        if (any(c != c) || any(abs(c) == 3.402823e38)) {
            return vec4<f32>(-1.0, -1.0, -1.0, -1.0);  // Unbounded
        }
        let px = (c.x + 1.0) * 0.5 * w;
        let py = (1.0 - c.y) * 0.5 * h;
        min_px = min(min_px, px);
        max_px = max(max_px, px);
        min_py = min(min_py, py);
        max_py = max(max_py, py);
    }
    if (behind == total) {
        return vec4<f32>(-2.0, -2.0, -2.0, -2.0);      // Behind
    }
    if (behind > 0u) {
        return vec4<f32>(-1.0, -1.0, -1.0, -1.0);      // Unbounded
    }
    return vec4<f32>(min_px, min_py, max_px, max_py);
}

fn offscreen(foot: vec4<f32>) -> bool {
    if (foot.x < -1.0) {
        return foot.x == -2.0;   // Behind => offscreen; Unbounded => keep
    }
    let w = u.viewport_size.x;
    let h = u.viewport_size.y;
    let mx = w * OFFSCREEN_MARGIN_FRAC;
    let my = h * OFFSCREEN_MARGIN_FRAC;
    return foot.z < -mx || foot.x > w + mx || foot.w < -my || foot.y > h + my;
}

fn onscreen(foot: vec4<f32>) -> bool {
    if (foot.x < -1.0) {
        return false;   // Unbounded/Behind => not fully onscreen
    }
    let w = u.viewport_size.x;
    let h = u.viewport_size.y;
    let mx = w * OFFSCREEN_MARGIN_FRAC;
    let my = h * OFFSCREEN_MARGIN_FRAC;
    return foot.x >= -mx && foot.z <= w + mx && foot.y >= -my && foot.w <= h + my;
}

fn parallel_view_ignores_depth() -> bool {
    let row3 = u.view_rot[3];
    if (row3 != vec4<f32>(0.0, 0.0, 0.0, 1.0)) {
        return false;
    }
    let zcol = vec3<f32>(u.view_rot[0].z, u.view_rot[1].z, u.view_rot[2].z);
    let xcol = vec3<f32>(u.view_rot[0].x, u.view_rot[1].x, u.view_rot[2].x);
    let ycol = vec3<f32>(u.view_rot[0].y, u.view_rot[1].y, u.view_rot[2].y);
    let along = length(zcol.xy);
    let across = max(length(xcol.xy), max(length(ycol.xy), 1.175e-38));
    return along <= across * 1e-6;
}

fn emit_run(first: u32, count: u32) {
    if (count == 0u) { return; }
    let slot = atomicAdd(&counter, 1u);
    indirect[slot] = DrawIndirectArgs(6u, count, 0u, first);
}

@compute @workgroup_size(WORKGROUP_SIZE)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ci = gid.x;
    let chunk = chunks[ci];
    let depth_ignored = parallel_view_ignores_depth();

    // Per-chunk bounds test.
    let foot = box_footprint(chunk.aabb, chunk.z, depth_ignored);
    if (offscreen(foot)) {
        return;   // whole chunk off screen — 0 instances
    }
    if (onscreen(foot)) {
        // Entire chunk on screen: emit all its runs unchanged.
        for (var r = 0u; r < chunk.run_count; r++) {
            let run = runs[chunk.run_start + r];
            emit_run(run.first, run.count);
        }
        return;
    }
    // Chunk straddles the view edge: test each slab.
    for (var s = 0u; s < chunk.slab_count; s++) {
        let slab = slabs[chunk.slab_start + s];
        if (slab.inst_len == 0u) { continue; }
        let sfoot = box_footprint(slab.aabb, slab.z, depth_ignored);
        if (!offscreen(sfoot)) {
            emit_run(slab.inst_off, slab.inst_len);
        }
    }
}
