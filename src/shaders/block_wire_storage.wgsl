// Block-wire vertex shader, storage-buffer variant.
//
// `block_wire.wgsl` carries the segment endpoints as vertex attributes, and a
// segment must reach the shader once per corner of its quad, so every record
// is written to VRAM six times: 384 bytes a segment. On a block-heavy drawing
// that is the buffer that runs a 2 GB card out of memory — the OOM names
// `block_wire.vertices` directly.
//
// Here the segments live in a read-only storage buffer indexed by
// `vertex_index / 6`, so each record is stored once: 64 bytes a segment. The
// two shaders are otherwise identical, and must stay so, but for `vs_run`,
// which draws many batches in one command (`block_runs.rs`).
//
// `Segment` is declared with scalar fields rather than `vec3<f32>`, which
// would align to 16 bytes in storage and reintroduce padding. All-f32 members
// give it align 4 and stride 64, matching `BlockWireVertex` byte for byte.
//
// Requires storage buffers in the vertex stage; callers select
// `block_wire.wgsl` when `DeviceCapabilities::supports_wire_storage` is false.

struct Uniforms {
    viewport_size: vec2<f32>,
    world_per_pixel: f32,
    lwdisplay_enable: f32,
    flat_shade: f32,
    transparency_enable: f32,
    linetype_scale: f32,
    lineweight_scale: f32,
    view_rot: mat4x4<f32>,
    eye_high: vec3<f32>,
    highlight_widen: f32,
    eye_low: vec3<f32>,
    edge_rgb: f32,
    // The shared Uniforms up to `view_tone`, whose w turns line smoothing
    // off (LINESMOOTHING 0).
    light_position_type: array<vec4<f32>, 4>,
    light_direction_intensity: array<vec4<f32>, 4>,
    light_color_hotspot: array<vec4<f32>, 4>,
    light_attenuation: array<vec4<f32>, 4>,
    lighting: vec4<f32>,
    visual_style: vec4<f32>,
    visual_style_color: vec4<f32>,
    viewport_background: vec4<f32>,
    view_tone: vec4<f32>,
    // The shared Uniforms from `background_top` to `light_web_rotation`
    // (33 vec4s), then the device pixel scale.
    _shared_tail: array<vec4<f32>, 33>,
    pixel_scale: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

// Pixels of `viewport_size` per pixel of the target: a hairline and the
// anti-aliased edge are one pixel of what is drawn to wide, on a scaled display
// as in a capture of it (#5966).
fn device_px() -> f32 {
    return 1.0 / max(u.pixel_scale.y, 1e-3);
}

// The view's background as packed by `pack_adapt_bg` in view_tone.z
// (1 + 0xRRGGBB, 0 for none), and a colour resolved against it by its
// background rule: 1 swaps pure white and black by the background's
// luminance, 2 paints the background, bits 8-15 fade toward it, bits 16-20
// name a screen palette entry. One GPU copy of a wire set then draws
// right under the Model and the sheet background alike.
fn resolve_bg(color: vec4<f32>, rule_value: f32) -> vec4<f32> {
    let rule = u32(rule_value);
    if rule == 0u {
        return color;
    }
    var rgb = color.rgb;
    let packed = u32(u.view_tone.z);
    if packed != 0u {
        let p = packed - 1u;
        let bg = vec3<f32>(f32((p >> 16u) & 255u), f32((p >> 8u) & 255u), f32(p & 255u)) / 255.0;
        if (rule & 2u) != 0u {
            return vec4<f32>(bg, 1.0);
        }
        if (rule & 1u) != 0u {
            let luminance = dot(bg, vec3<f32>(0.299, 0.587, 0.114));
            if all(rgb == vec3<f32>(1.0)) && luminance > 0.5 {
                rgb = vec3<f32>(0.0);
            } else if all(rgb == vec3<f32>(0.0)) && luminance <= 0.5 {
                rgb = vec3<f32>(1.0);
            }
            // Bits 16-20: the screen palette entry of an index colour the
            // background changes, 0 for none.
            rgb = palette_for_entry((rule >> 16u) & 31u, rgb, luminance);
        }
        // Bits 8-15: percent faded toward the background after adapting
        // (locked layers, references), as `block_cache::fade` does.
        let fade = f32(min((rule >> 8u) & 255u, 90u)) / 100.0;
        rgb = mix(rgb, bg, fade);
    }
    // Bit 4: a shaded 3-D face, dimmed after adapting.
    if (rule & 4u) != 0u {
        rgb = rgb * 0.45;
    }
    return vec4<f32>(rgb, color.a);
}

// LINESMOOTHING off: a pixel is in the stroke or out of it, so a thin line
// is one sharp pixel wide instead of shading its neighbours.
fn line_coverage(c: f32) -> f32 {
    return select(c, step(0.5, c), u.view_tone.w > 0.5);
}

// Edge colour of the filled-with-edges modes: 0x01RRGGBB in the bits of
// `edge_rgb` picks that colour, anything else black.
fn edge_color() -> vec3<f32> {
    let bits = bitcast<u32>(u.edge_rgb);
    if (bits >> 24u) != 1u {
        return vec3<f32>(0.0);
    }
    return vec3<f32>(
        f32((bits >> 16u) & 255u),
        f32((bits >> 8u) & 255u),
        f32(bits & 255u),
    ) / 255.0;
}

struct WireConst {
    color: vec4<f32>,
    pat0: vec4<f32>,
    pat1: vec4<f32>,
    half_width: f32,
    pattern_length: f32,
    draw_depth: f32,
    bg_rule: f32,
    align_total: f32,
    world_half_width: f32,
    is_tapered: f32,
    _pad2: f32,
    marker_origin_high: vec4<f32>,
    marker_origin_low: vec4<f32>,
    marker_normal_scale: vec4<f32>,
}
@group(1) @binding(0) var<uniform> batch_const: WireConst;
// The look of the line being drawn: its batch's, or in a run its own.
var<private> wire_const: WireConst;

struct Segment {
    pos_a_x: f32, pos_a_y: f32, pos_a_z: f32,
    pos_a_low_x: f32, pos_a_low_y: f32, pos_a_low_z: f32,
    pos_b_x: f32, pos_b_y: f32, pos_b_z: f32,
    pos_b_low_x: f32, pos_b_low_y: f32, pos_b_low_z: f32,
    distance_a: f32, distance_b: f32,
    // Two `u16` unorms packed into one word, as `Unorm16x2` delivered them.
    taper_ratio: u32,
    // The line's rank in its block: it draws at `depth.x + rank * depth.y`.
    rank: f32,
}
@group(1) @binding(1) var<storage, read> segments: array<Segment>;

struct VertexIn {
    @location(6) translation: vec3<f32>,
    @location(7) translation_low: vec3<f32>,
    @location(8) depth: vec2<f32>,
    // Rows of the turn applied to the block's points before `translation`
    // (the identity for a plain move, which leaves every point exact).
    @location(10) linear_x: vec3<f32>,
    @location(11) linear_y: vec3<f32>,
    @location(12) linear_z: vec3<f32>,
}

fn turned(in: VertexIn, point: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(in.linear_x, point), dot(in.linear_y, point), dot(in.linear_z, point));
}

const MODEL_LINEWEIGHT_BOOST: f32 = 2.0;
const MODEL_LINEWEIGHT_MAX_PX: f32 = 10.0;
// Must match `MITER_LIMIT` in wire_gpu.rs.
const MITER_LIMIT: f32 = 8.0;
// Anti-aliasing pad: the quad reaches this many pixels past the stroke.
const AA_PAD: f32 = 1.0;

struct VertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) distance: f32,
    @location(2) pattern_length: f32,
    @location(3) pat0: vec4<f32>,
    @location(4) pat1: vec4<f32>,
    @location(5) @interpolate(flat) min_elem: f32,
    @location(6) @interpolate(flat) align_end: f32,
    @location(7) @interpolate(flat) align_total: f32,
    @location(8) cap: vec2<f32>,
    @location(9) @interpolate(flat) cap_ends: vec3<f32>,
    // Dot half-width and signed across distance, both in world units.
    @location(10) dot: vec2<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(11) raw_depth: vec2<f32>,
}

// The selection pass widens highlighted lines by `highlight_widen` pixels;
// every other pass uploads zero.
fn resolve_hw(taper_ratio: f32, world_hw: f32, px_hw: f32) -> f32 {
    return resolve_hw_base(taper_ratio, world_hw, px_hw) + highlight_widen_px() * 0.5;
}

fn resolve_hw_base(taper_ratio: f32, world_hw: f32, px_hw: f32) -> f32 {
    if taper_ratio > 0.0 {
        return max((taper_ratio * world_hw) / u.world_per_pixel, 0.5 * device_px());
    }
    if world_hw > 0.0 {
        return max(world_hw / u.world_per_pixel, 0.5 * device_px());
    }
    if world_hw < 0.0 { return max(-world_hw, 0.5 * device_px()); }
    var display_hw = max(px_hw * u.lineweight_scale, 0.5 * device_px());
    if u.lineweight_scale < 0.0 {
        let scale = -u.lineweight_scale;
        let base_hw = select(
            min(px_hw * MODEL_LINEWEIGHT_BOOST, MODEL_LINEWEIGHT_MAX_PX * 0.5),
            0.5,
            px_hw <= 0.5,
        );
        display_hw = max(base_hw * scale, 0.5 * device_px());
    }
    return select(0.5 * device_px(), display_hw, u.lwdisplay_enable > 0.5);
}

fn marker_relative(
    position_high: vec3<f32>,
    position_low: vec3<f32>,
    translation: vec3<f32>,
    translation_low: vec3<f32>,
) -> vec3<f32> {
    if wire_const.marker_normal_scale.w <= 0.0 {
        return (position_high - u.eye_high + translation)
            + (position_low + translation_low - u.eye_low);
    }
    let origin_high = wire_const.marker_origin_high.xyz;
    let origin_low = wire_const.marker_origin_low.xyz;
    let origin_relative = (origin_high - u.eye_high + translation)
        + (origin_low + translation_low - u.eye_low);
    let delta = (position_high - origin_high) + (position_low - origin_low);
    let normal = normalize(wire_const.marker_normal_scale.xyz);
    let axial = normal * dot(delta, normal);
    let planar = delta - axial;
    let origin_clip = u.view_rot * vec4<f32>(origin_relative, 1.0);
    let projection_scale = max(length(vec3<f32>(
        u.view_rot[0].y,
        u.view_rot[1].y,
        u.view_rot[2].y,
    )), 1e-12);
    let view_height = 2.0 * max(abs(origin_clip.w), 1e-6) / projection_scale;
    let world_size = wire_const.marker_normal_scale.w * 0.01 * view_height;
    return origin_relative + axial + planar * world_size;
}

// How far along a segment its end (clip w `w`, other end `other`) moves to
// lie in front of the eye. An end behind it — a ray or xline in perspective —
// would flip through w <= 0 and stretch the band over the screen (#2801).
fn front_t(w: f32, other: f32) -> f32 {
    let eps = max(max(w, other) * 1e-4, 1e-6);
    if w >= eps || other <= w {
        return 0.0;
    }
    return (eps - w) / (other - w);
}

// How much of the screen, as a multiple of its half-size, a thin segment
// keeps around the view after `view_span` cuts it.
const VIEW_REACH: f32 = 3.0;

// The part of the segment a→b (clip space) within `VIEW_REACH` of the view,
// as parameters along it. Deep in a zoom a far end lies millions of pixels
// away, and the cap coordinate interpolated over that length loses its f32
// precision near the visible end: the pixels there failed the cap test and
// the line broke up near its vertex (#3610). A segment wholly outside keeps
// its ends (nothing of it is drawn).
fn view_span(a: vec4<f32>, b: vec4<f32>) -> vec2<f32> {
    let ea = vec4<f32>(a.w, a.w, a.w, a.w) * VIEW_REACH + vec4<f32>(-a.x, a.x, -a.y, a.y);
    let eb = vec4<f32>(b.w, b.w, b.w, b.w) * VIEW_REACH + vec4<f32>(-b.x, b.x, -b.y, b.y);
    var lo = 0.0;
    var hi = 1.0;
    for (var i = 0; i < 4; i++) {
        let da = ea[i];
        let db = eb[i];
        if da < 0.0 && db < 0.0 {
            return vec2<f32>(0.0, 1.0);
        }
        if da < 0.0 {
            lo = max(lo, da / (da - db));
        } else if db < 0.0 {
            hi = min(hi, da / (da - db));
        }
    }
    if lo >= hi {
        return vec2<f32>(0.0, 1.0);
    }
    return vec2<f32>(lo, hi);
}

// Pixels the selection pass draws a solid's highlighted edges in front of
// where they lie (`wire_selection_pipeline`, `block_wire_selection_pipeline`);
// 0 in every other pass. The highlight then wins over the same edge as the
// visual style draws it, and over its own faces where the outline is thinned
// and its chords cut inside a curve by up to half a pixel.
override selection_pull: f32 = 0.0;

// `clip` moved `selection_pull` pixels toward the eye. Orthographic views
// only: a perspective view outlines solids in full and keeps its depth.
fn pulled_to_front(clip: vec4<f32>) -> vec4<f32> {
    let perspective = vec3<f32>(u.view_rot[0].w, u.view_rot[1].w, u.view_rot[2].w);
    if selection_pull <= 0.0 || any(perspective != vec3<f32>(0.0)) {
        return clip;
    }
    // Clip depth per unit along the view, over the size of a pixel.
    let depth = length(vec3<f32>(u.view_rot[0].z, u.view_rot[1].z, u.view_rot[2].z));
    let pull = selection_pull * u.world_per_pixel * depth;
    return vec4<f32>(clip.xy, clip.z - pull * clip.w, clip.w);
}

fn block_vertex(vertex_index: u32, segment_index: u32, in: VertexIn) -> VertexOut {
    var raw_depth = vec2<f32>(0.0, 1.0);
    let corner = vertex_index % 6u;
    let seg = segments[segment_index];
    let order = in.depth.x + seg.rank * in.depth.y;
    let seg_pos_a = vec3<f32>(seg.pos_a_x, seg.pos_a_y, seg.pos_a_z);
    let seg_pos_a_low = vec3<f32>(seg.pos_a_low_x, seg.pos_a_low_y, seg.pos_a_low_z);
    let seg_pos_b = vec3<f32>(seg.pos_b_x, seg.pos_b_y, seg.pos_b_z);
    let seg_pos_b_low = vec3<f32>(seg.pos_b_low_x, seg.pos_b_low_y, seg.pos_b_low_z);
    let seg_distances = vec2<f32>(seg.distance_a, seg.distance_b);
    let seg_taper_ratio = unpack2x16snorm(seg.taper_ratio);
    let which_end_arr = array<f32, 6>(0.0, 1.0, 1.0, 0.0, 1.0, 0.0);
    let side_arr = array<f32, 6>(-1.0, -1.0, 1.0, -1.0, 1.0, 1.0);
    let which_end = which_end_arr[corner];
    let side = side_arr[corner];

    let rel_a = marker_relative(turned(in, seg_pos_a), turned(in, seg_pos_a_low), in.translation, in.translation_low);
    let rel_b = marker_relative(turned(in, seg_pos_b), turned(in, seg_pos_b_low), in.translation, in.translation_low);
    let is_tapered = wire_const.is_tapered > 0.5;
    let is_world = wire_const.world_half_width > 0.0;

    var final_clip: vec4<f32>;
    var out_dist: f32;
    var out_cap: vec2<f32>;
    var out_cap_ends: vec3<f32>;
    var out_dot: vec2<f32>;

    if is_world {
        // Wide polylines have physical world-unit width (world_half_width or taper > 0).
        // Expand the quad in 3D world space on the entity's plane (perpendicular to
        // the segment and the plane normal), so the rectangle remains hosted rigidly
        // on the 3D plane when the camera rotates, orbits, or tilts, matching CAD
        // behavior and circle.wgsl planar arcs.
        let world_hw_a = select(wire_const.world_half_width, seg_taper_ratio.x * wire_const.world_half_width, is_tapered);
        let world_hw_b = select(wire_const.world_half_width, seg_taper_ratio.y * wire_const.world_half_width, is_tapered);
        let cur_world_hw = mix(world_hw_a, world_hw_b, which_end);
        // The quad reaches one pixel past the band; the fragment fades the
        // outer pixel by coverage (edge anti-aliasing), so the band still
        // draws half a pixel wider each side as before.
        let eff_hw = cur_world_hw + AA_PAD * u.world_per_pixel;

        let world_delta = rel_b - rel_a;
        let world_len = length(world_delta);
        var world_dir = vec3<f32>(1.0, 0.0, 0.0);
        if world_len > 1e-6 {
            world_dir = world_delta / world_len;
        }

        var norm = vec3<f32>(0.0, 0.0, 1.0);
        if length(wire_const.marker_normal_scale.xyz) > 1e-4 {
            norm = normalize(wire_const.marker_normal_scale.xyz);
        }

        var perp_world = cross(norm, world_dir);
        if length(perp_world) < 1e-4 {
            perp_world = cross(vec3<f32>(0.0, 1.0, 0.0), world_dir);
            if length(perp_world) < 1e-4 {
                perp_world = cross(vec3<f32>(1.0, 0.0, 0.0), world_dir);
            }
        }
        perp_world = normalize(perp_world);

        // A constant-width band slides each corner along the segment onto
        // its joint's bisector (miter), so neighbours meet without a notch.
        let miter = select(seg_taper_ratio, vec2<f32>(0.0), is_tapered) * MITER_LIMIT;
        let along = mix(miter.x, miter.y, which_end) * eff_hw * side;
        let pos_rel = mix(rel_a, rel_b, which_end);
        let world_pos = pos_rel + perp_world * (eff_hw * side) + world_dir * along;
        var clip_pos = u.view_rot * vec4<f32>(world_pos, 1.0);
        raw_depth = clip_pos.zw;
        clip_pos = apply_draw_order(clip_pos, order);

        final_clip = clip_pos;
        out_dist = mix(seg_distances.x, seg_distances.y, which_end) + along * (seg_distances.y - seg_distances.x) / max(world_len, 1e-6);
        out_cap = vec2<f32>(which_end * world_len, eff_hw * side);
        out_cap_ends = vec3<f32>(world_len, world_hw_a + 0.5 * device_px() * u.world_per_pixel, world_hw_b + 0.5 * device_px() * u.world_per_pixel);
        out_dot = vec2<f32>(max(cur_world_hw, 0.75 * u.world_per_pixel), eff_hw * side);
    } else {
        // Thin wires expand in screen pixels facing the camera with rounded end caps / joints.
        let raw_a = u.view_rot * vec4<f32>(rel_a, 1.0);
        let raw_b = u.view_rot * vec4<f32>(rel_b, 1.0);
        let front_ta = front_t(raw_a.w, raw_b.w);
        let front_tb = front_t(raw_b.w, raw_a.w);
        let front_a = mix(raw_a, raw_b, front_ta);
        let front_b = mix(raw_b, raw_a, front_tb);
        let span = view_span(front_a, front_b);
        let clip_a = mix(front_a, front_b, span.x);
        let clip_b = mix(front_a, front_b, span.y);
        let t_a = mix(front_ta, 1.0 - front_tb, span.x);
        let t_b = 1.0 - mix(front_ta, 1.0 - front_tb, span.y);
        let screen_a = clip_a.xy / clip_a.w * u.viewport_size * 0.5;
        let screen_b = clip_b.xy / clip_b.w * u.viewport_size * 0.5;
        let segment = screen_b - screen_a;
        let segment_length = length(segment);
        var direction = vec2<f32>(1.0, 0.0);
        if segment_length > 1e-4 {
            direction = segment / segment_length;
        }
        let perpendicular = vec2<f32>(-direction.y, direction.x);
        let clip_position = mix(clip_a, clip_b, which_end);

        let half_width = resolve_hw(0.0, wire_const.world_half_width, wire_const.half_width);
        // Quad padded for the anti-aliased edge; `half_width` stays the stroke radius.
        let qhw = half_width + AA_PAD - 0.5;
        let extension = which_end * 2.0 - 1.0;
        let offset_px = perpendicular * qhw * side
            + direction * qhw * extension;
        let ndc_offset = offset_px / (u.viewport_size * 0.5);
        var clip_pos_out = clip_position + vec4<f32>(ndc_offset * clip_position.w, 0.0, 0.0);
        raw_depth = clip_pos_out.zw;
        clip_pos_out = apply_draw_order(clip_pos_out, order);

        final_clip = clip_pos_out;
        out_dist = mix(seg_distances.x, seg_distances.y, mix(t_a, 1.0 - t_b, which_end))
            + extension * qhw * u.world_per_pixel;
        out_cap = vec2<f32>(which_end * segment_length + extension * qhw, qhw * side);
        out_cap_ends = vec3<f32>(segment_length, half_width, half_width);
        out_dot = vec2<f32>(max(half_width, 0.75) * u.world_per_pixel, qhw * side * u.world_per_pixel);
    }

    let scale = u.linetype_scale;
    var min_element = wire_const.pattern_length * scale;
    let elements = array<f32, 8>(
        wire_const.pat0.x * scale,
        wire_const.pat0.y * scale,
        wire_const.pat0.z * scale,
        wire_const.pat0.w * scale,
        wire_const.pat1.x * scale,
        wire_const.pat1.y * scale,
        wire_const.pat1.z * scale,
        wire_const.pat1.w * scale,
    );
    for (var i = 0u; i < 8u; i++) {
        let value = abs(elements[i]);
        if value > 0.0 && value < min_element {
            min_element = value;
        }
    }

    var out: VertexOut;
    out.clip_pos = pulled_to_front(final_clip);
    out.raw_depth = pulled_to_front(vec4<f32>(0.0, 0.0, raw_depth)).zw;
    out.color = resolve_bg(wire_const.color, wire_const.bg_rule);
    out.distance = out_dist;
    out.cap = out_cap;
    out.cap_ends = out_cap_ends;
    out.dot = out_dot;
    out.pattern_length = wire_const.pattern_length * scale;
    out.pat0 = wire_const.pat0 * scale;
    out.pat1 = wire_const.pat1 * scale;
    out.min_elem = min_element;
    let run_total = select(bitcast<f32>(seg.taper_ratio), wire_const.align_total, wire_const.world_half_width > 0.0);
    out.align_end = aligned_end_dash(
        run_total,
        out.pattern_length,
        max(out.pat0.x, 0.0),
    );
    out.align_total = run_total;
    return out;
}


// The selection pass draws the halo mask: `highlight_widen` comes negative
// there, -(widen + 1), and the mask draws dashed lines solid so the halo
// runs on under their gaps. Every other pass uploads zero.
fn halo_mask() -> bool {
    return u.highlight_widen < 0.0;
}

fn highlight_widen_px() -> f32 {
    return select(u.highlight_widen, -u.highlight_widen - 1.0, halo_mask());
}

// The halo mask's colour factor for the last fragment `in_dash` saw: a gap
// of a dashed line comes at half its highlight colour, so the halo pass tells
// it from a dash and paints over it (the base frame shows the background
// there) in the same colour.
var<private> halo_gap: f32 = 1.0;
const HALO_GAP_ALPHA: f32 = 0.5;

fn in_dash(
    distance: f32,
    pattern_length: f32,
    pat0: vec4<f32>,
    pat1: vec4<f32>,
    align_end: f32,
    align_total: f32,
    dot: vec2<f32>,
) -> bool {
    let inside = in_dash_pattern(distance, pattern_length, pat0, pat1, align_end, align_total, dot);
    if halo_mask() {
        halo_gap = select(HALO_GAP_ALPHA, 1.0, inside);
        return true;
    }
    return inside;
}

fn in_dash_pattern(
    distance: f32,
    pattern_length: f32,
    pat0: vec4<f32>,
    pat1: vec4<f32>,
    align_end: f32,
    align_total: f32,
    dot: vec2<f32>,
) -> bool {
    let elements = array<f32, 8>(
        pat0.x, pat0.y, pat0.z, pat0.w,
        pat1.x, pat1.y, pat1.z, pat1.w,
    );
    var count = 0u;
    for (var i = 0u; i < 8u; i++) {
        if elements[i] != 0.0 {
            count = i + 1u;
        }
    }
    var value: f32;
    if align_total > 0.0 {
        if distance <= align_end || distance >= align_total - align_end {
            return true;
        }
        // The aligned pattern leads with its dash or dot (see wire.wgsl).
        let first_dash = max(elements[0], 0.0);
        value = ((distance - align_end + first_dash) % pattern_length
            + pattern_length) % pattern_length;
    } else if align_total < 0.0 {
        // A closed path (see wire.wgsl).
        if closed_dash_solid(-align_total, pattern_length) {
            return true;
        }
        value = closed_dash_phase(distance, -align_total, pattern_length);
    } else {
        // The cap before the start reads as the start (see wire.wgsl).
        value = ((max(distance, 0.0) % pattern_length) + pattern_length) % pattern_length;
    }
    var position = 0.0;
    for (var i = 0u; i < count; i++) {
        let element = elements[i];
        if element == 0.0 {
            let delta = abs(value - position);
            let along = min(delta, pattern_length - delta);
            if along * along + dot.y * dot.y <= dot.x * dot.x {
                return true;
            }
        } else if element > 0.0 {
            if value >= position && value < position + element {
                return true;
            }
            position += element;
        } else {
            position -= element;
        }
    }
    return false;
}

// Edge coverage (anti-aliasing): distance of the fragment from the stroke
// (round joints / end caps outside the segment span) against the stroke
// radius, in device pixels via the screen gradient of `cap.y`. 0 = outside
// (discard), 1 = inside, a one-pixel ramp across the edge.
fn edge_coverage(cap: vec2<f32>, cap_ends: vec3<f32>, px: vec2<f32>) -> f32 {
    // LINESMOOTHING off measures the stroke along the screen axis across
    // it, as a stepped line is drawn: one pixel per column (or row) of a
    // slanted line instead of one or two by the slanted distance (#4325).
    let sharp = u.view_tone.w > 0.5;
    var d = abs(cap.y);
    var r = mix(cap_ends.y, cap_ends.z, clamp(cap.x / max(cap_ends.x, 1e-6), 0.0, 1.0));
    if sharp {
        // A stroke midway between two pixels is as far from the one as from
        // the other: it takes one of them, and never neither (#5966).
        d = abs(cap.y / px.y - 0.002 * px.x);
        r += 0.001 * px.x;
    }
    if cap.x < 0.0 {
        d = length(cap);
        r = cap_ends.y;
    } else if cap.x > cap_ends.x {
        d = length(vec2<f32>(cap.x - cap_ends.x, cap.y));
        r = cap_ends.z;
    }
    return line_coverage(clamp(0.5 + (r - d) / px.x, 0.0, 1.0));
}

// Size of one device pixel in `cap` units. Called first in the fragment
// entry points (derivatives need uniform control flow, before any discard).
// With it, the share of that size the steeper screen axis carries (1 for
// an axis-aligned stroke, 0.707 at 45 degrees).
fn cap_pixel(cap: vec2<f32>) -> vec2<f32> {
    let g = vec2<f32>(dpdx(cap.y), dpdy(cap.y));
    let len = max(length(g), 1e-6);
    return vec2<f32>(len, max(max(abs(g.x), abs(g.y)) / len, 0.5));
}

fn visible_fragment(in: VertexOut, cov: f32) -> bool {
    if cov <= 0.0 {
        return false;
    }
    if in.pattern_length > 0.0 && in.min_elem >= u.world_per_pixel {
        return in_dash(
            in.distance,
            in.pattern_length,
            in.pat0,
            in.pat1,
            in.align_end,
            in.align_total,
            in.dot,
        );
    }
    return true;
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, in: VertexIn) -> VertexOut {
    wire_const = batch_const;
    return block_vertex(vertex_index, vertex_index / 6u, in);
}

// A run of batches: each segment it draws names its record, its placement and
// its look. All scalars, as `Segment`: 68 bytes, matching `BlockWireInstance`.
struct RunRef {
    segment: u32,
    placement: u32,
    look: u32,
}
struct Placement {
    translation_x: f32, translation_y: f32, translation_z: f32,
    translation_low_x: f32, translation_low_y: f32, translation_low_z: f32,
    depth_base: f32, depth_width: f32,
    xx: f32, xy: f32, xz: f32,
    yx: f32, yy: f32, yz: f32,
    zx: f32, zy: f32, zz: f32,
}
@group(1) @binding(2) var<storage, read> run_looks: array<WireConst>;
@group(1) @binding(3) var<storage, read> run_refs: array<RunRef>;
@group(1) @binding(4) var<storage, read> run_placements: array<Placement>;

@vertex
fn vs_run(@builtin(vertex_index) vertex_index: u32) -> VertexOut {
    let entry = run_refs[vertex_index / 6u];
    let p = run_placements[entry.placement];
    wire_const = run_looks[entry.look];
    var in: VertexIn;
    in.translation = vec3<f32>(p.translation_x, p.translation_y, p.translation_z);
    in.translation_low = vec3<f32>(p.translation_low_x, p.translation_low_y, p.translation_low_z);
    in.depth = vec2<f32>(p.depth_base, p.depth_width);
    in.linear_x = vec3<f32>(p.xx, p.xy, p.xz);
    in.linear_y = vec3<f32>(p.yx, p.yy, p.yz);
    in.linear_z = vec3<f32>(p.zx, p.zy, p.zz);
    return block_vertex(vertex_index, entry.segment, in);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth)
        || left_to_other_pass(in.color.a, u.transparency_enable) {
        discard;
    }
    let cov = edge_coverage(in.cap, in.cap_ends, cap_pixel(in.cap));
    if !visible_fragment(in, cov) {
        discard;
    }
    let alpha = select(1.0, in.color.a, u.transparency_enable > 0.5) * cov;
    return vec4<f32>(in.color.rgb * halo_gap, alpha);
}

@fragment
fn fs_black(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth) {
        discard;
    }
    let cov = edge_coverage(in.cap, in.cap_ends, cap_pixel(in.cap));
    if !visible_fragment(in, cov) {
        discard;
    }
    let alpha = select(1.0, in.color.a, u.transparency_enable > 0.5) * cov;
    return vec4<f32>(edge_color(), alpha);
}
