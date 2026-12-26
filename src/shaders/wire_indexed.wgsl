// Wire shader (native) — same as wire.wgsl, but the per-wire constants
// (color / half_width / dash pattern / draw_depth) live in a per-wire storage
// buffer indexed by `wire_id` instead of being replicated on every segment
// instance. Cuts the instance from 104 B to one 64-byte cache line and removes
// the redundant per-segment re-fetch of constants. WebGL2 has no vertex-stage
// storage buffers, so the wasm build uses wire.wgsl (fat instance) instead.

struct Uniforms {
    viewport_size:    vec2<f32>,
    world_per_pixel:  f32,
    lwdisplay_enable: f32,
    flat_shade: f32,
    transparency_enable: f32,
    linetype_scale: f32,
    lineweight_scale: f32,
    view_rot:         mat4x4<f32>,
    eye_high:         vec3<f32>,
    highlight_widen:          f32,
    eye_low:          vec3<f32>,
    edge_rgb:         f32,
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

// Per-wire constants (std430). Must match `WireConst` in wire_gpu.rs.
struct WireConst {
    color:          vec4<f32>,
    pat0:           vec4<f32>,
    pat1:           vec4<f32>,
    half_width:     f32,
    pattern_length: f32,
    draw_depth:     f32,
    bg_rule:        f32,
    align_total:    f32,
    world_half_width: f32,
    is_tapered:     f32,
    hidden:         f32,
    marker_origin_high: vec4<f32>,
    marker_origin_low: vec4<f32>,
    marker_normal_scale: vec4<f32>,
}
@group(1) @binding(0) var<storage, read> wire_consts: array<WireConst>;

struct InstanceIn {
    @location(0) pos_a:      vec3<f32>,
    @location(1) pos_b:      vec3<f32>,
    @location(2) pos_a_low:  vec3<f32>,
    @location(3) pos_b_low:  vec3<f32>,
    @location(4) distance_a: f32,
    @location(5) distance_b: f32,
    @location(6) wire_id:    u32,
    // Per-endpoint width / per-wire maximum width, as snorm16 for a band: 0..1
    // once converted, zero keeps the constant-width fallback. A thin wire has
    // its dash run's layout here instead (`dash_run_total`).
    @location(7) taper_bits: vec2<i32>,
}

const MODEL_LINEWEIGHT_BOOST: f32 = 2.0;
const MODEL_LINEWEIGHT_MAX_PX: f32 = 10.0;
// Must match `MITER_LIMIT` in wire_gpu.rs.
const MITER_LIMIT: f32 = 8.0;
// Anti-aliasing pad: the quad reaches this many pixels past the stroke.
const AA_PAD: f32 = 1.0;

struct VertexOut {
    @invariant @builtin(position)              clip_pos:       vec4<f32>,
    @location(0)                    color:          vec4<f32>,
    @location(1)                    distance:       f32,
    @location(2)                    pattern_length: f32,
    @location(3)                    pat0:           vec4<f32>,
    @location(4)                    pat1:           vec4<f32>,
    @location(5) @interpolate(flat) min_elem:       f32,
    @location(6) @interpolate(flat) align_end:      f32,
    @location(7) @interpolate(flat) align_total:    f32,
    // Round-cap support: (along, across) of this fragment in screen pixels,
    // where `along` runs -hw_a … seg_len+hw_b over the extended quad and
    // `across` is the signed distance from the centreline.
    @location(8)                    cap:            vec2<f32>,
    // (segment pixel length, end half-width at A, end half-width at B).
    @location(9) @interpolate(flat) cap_ends:       vec3<f32>,
    // Dot half-width and signed across distance, both in world units.
    @location(10)                   dot:            vec2<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(11) raw_depth: vec2<f32>,
}

// Half-width of one segment end: a tapered band's own end width wins, then a
// constant world-unit band, then the screen-pixel lineweight (LWDISPLAY off
// collapses to a hairline).
// The selection pass widens highlighted lines by `highlight_widen` pixels;
// every other pass uploads zero.
fn resolve_hw(taper_ratio: f32, world_hw: f32, px_hw: f32) -> f32 {
    return resolve_hw_base(taper_ratio, world_hw, px_hw) + highlight_widen_px() * 0.5;
}

fn resolve_hw_base(taper_ratio: f32, world_hw: f32, px_hw: f32) -> f32 {
    if taper_ratio > 0.0 {
        return max((taper_ratio * world_hw) / u.world_per_pixel, 0.5 * device_px());
    }
    if world_hw > 0.0 { return max(world_hw / u.world_per_pixel, 0.5 * device_px()); }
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

fn marker_relative(position_high: vec3<f32>, position_low: vec3<f32>, c: WireConst) -> vec3<f32> {
    if c.marker_normal_scale.w <= 0.0 {
        return (position_high - u.eye_high) + (position_low - u.eye_low);
    }
    let origin_high = c.marker_origin_high.xyz;
    let origin_low = c.marker_origin_low.xyz;
    let origin_relative = (origin_high - u.eye_high) + (origin_low - u.eye_low);
    let delta = (position_high - origin_high) + (position_low - origin_low);
    let normal = normalize(c.marker_normal_scale.xyz);
    let axial = normal * dot(delta, normal);
    let planar = delta - axial;
    let origin_clip = u.view_rot * vec4<f32>(origin_relative, 1.0);
    let projection_scale = max(length(vec3<f32>(
        u.view_rot[0].y,
        u.view_rot[1].y,
        u.view_rot[2].y,
    )), 1e-12);
    let view_height = 2.0 * max(abs(origin_clip.w), 1e-6) / projection_scale;
    let world_size = c.marker_normal_scale.w * 0.01 * view_height;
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

@vertex fn vs_main(@builtin(vertex_index) vid: u32, in: InstanceIn) -> VertexOut {
    var raw_depth = vec2<f32>(0.0, 1.0);
    let c = wire_consts[in.wire_id];

    let which_end_arr = array<f32, 6>(0.0, 1.0, 1.0, 0.0, 1.0, 0.0);
    let side_arr      = array<f32, 6>(-1.0, -1.0, 1.0, -1.0, 1.0, 1.0);
    let which_end = which_end_arr[vid];
    let side      = side_arr[vid];

    let rel_a = marker_relative(in.pos_a, in.pos_a_low, c);
    let rel_b = marker_relative(in.pos_b, in.pos_b_low, c);
    let is_tapered = c.is_tapered > 0.5;
    let is_world = c.world_half_width > 0.0;
    let taper_ratio = vec2<f32>(in.taper_bits) / 32767.0;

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
        let world_hw_a = select(c.world_half_width, taper_ratio.x * c.world_half_width, is_tapered);
        let world_hw_b = select(c.world_half_width, taper_ratio.y * c.world_half_width, is_tapered);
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
        if length(c.marker_normal_scale.xyz) > 1e-4 {
            norm = normalize(c.marker_normal_scale.xyz);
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
        let miter = select(taper_ratio, vec2<f32>(0.0), is_tapered) * MITER_LIMIT;
        let along = mix(miter.x, miter.y, which_end) * eff_hw * side;
        let pos_rel = mix(rel_a, rel_b, which_end);
        let world_pos = pos_rel + perp_world * (eff_hw * side) + world_dir * along;
        var clip_pos = u.view_rot * vec4<f32>(world_pos, 1.0);
        raw_depth = clip_pos.zw;
        clip_pos = apply_draw_order(clip_pos, c.draw_depth);

        final_clip = clip_pos;
        out_dist = mix(in.distance_a, in.distance_b, which_end) + along * (in.distance_b - in.distance_a) / max(world_len, 1e-6);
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

        let ndc_a = clip_a.xy / clip_a.w;
        let ndc_b = clip_b.xy / clip_b.w;

        let screen_a = ndc_a * u.viewport_size * 0.5;
        let screen_b = ndc_b * u.viewport_size * 0.5;

        let seg = screen_b - screen_a;
        let seg_len = length(seg);
        var dir: vec2<f32>;
        if seg_len > 1e-4 {
            dir = seg / seg_len;
        } else {
            dir = vec2<f32>(1.0, 0.0);
        }
        let perp = vec2<f32>(-dir.y, dir.x);

        let clip_pos = mix(clip_a, clip_b, which_end);

        let hw = resolve_hw(0.0, c.world_half_width, c.half_width);
        // Quad padded for the anti-aliased edge; `hw` stays the stroke radius.
        let qhw = hw + AA_PAD - 0.5;
        let ext = which_end * 2.0 - 1.0;
        let offset_px = perp * qhw * side + dir * qhw * ext;
        let ndc_offset = offset_px / (u.viewport_size * 0.5);
        var clip_pos_out = clip_pos + vec4<f32>(ndc_offset * clip_pos.w, 0.0, 0.0);
        raw_depth = clip_pos_out.zw;
        clip_pos_out = apply_draw_order(clip_pos_out, c.draw_depth);

        final_clip = clip_pos_out;
        out_dist = mix(in.distance_a, in.distance_b, mix(t_a, 1.0 - t_b, which_end)) + ext * qhw * u.world_per_pixel;
        out_cap = vec2<f32>(which_end * seg_len + ext * qhw, qhw * side);
        out_cap_ends = vec3<f32>(seg_len, hw, hw);
        out_dot = vec2<f32>(max(hw, 0.75) * u.world_per_pixel, qhw * side * u.world_per_pixel);
    }

    let lt_scale = u.linetype_scale;
    var min_elem: f32 = c.pattern_length * lt_scale;
    let elems = array<f32, 8>(
        c.pat0.x * lt_scale, c.pat0.y * lt_scale,
        c.pat0.z * lt_scale, c.pat0.w * lt_scale,
        c.pat1.x * lt_scale, c.pat1.y * lt_scale,
        c.pat1.z * lt_scale, c.pat1.w * lt_scale,
    );
    for (var i = 0u; i < 8u; i++) {
        let e = abs(elems[i]);
        if e > 0.0 && e < min_elem { min_elem = e; }
    }

    var out: VertexOut;
    out.clip_pos       = pulled_to_front(final_clip);
    out.raw_depth = pulled_to_front(vec4<f32>(0.0, 0.0, raw_depth)).zw;
    out.color          = resolve_bg(c.color, c.bg_rule);
    out.distance       = out_dist;
    out.cap            = out_cap;
    out.cap_ends       = out_cap_ends;
    out.dot            = out_dot;
    out.pattern_length = c.pattern_length * lt_scale;
    out.pat0           = c.pat0 * lt_scale;
    out.pat1           = c.pat1 * lt_scale;
    out.min_elem       = min_elem;
    let run_total = select(dash_run_total(in.taper_bits.x, in.taper_bits.y), c.align_total, is_world);
    out.align_end      = aligned_end_dash(
        run_total,
        out.pattern_length,
        max(out.pat0.x, 0.0),
    );
    out.align_total    = run_total;
    // A hidden entity's arena slab stays resident; collapse it outside the
    // clip volume and take the tombstone discard.
    if c.hidden != 0.0 {
        out.clip_pos = vec4<f32>(0.0, 0.0, -2.0, 1.0);
        out.pattern_length = -1.0;
    }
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

fn in_dash(dist: f32, pat_len: f32, p0: vec4<f32>, p1: vec4<f32>, align_end: f32, align_total: f32, dot: vec2<f32>) -> bool {
    let inside = in_dash_pattern(dist, pat_len, p0, p1, align_end, align_total, dot);
    if halo_mask() {
        halo_gap = select(HALO_GAP_ALPHA, 1.0, inside);
        return true;
    }
    return inside;
}

fn in_dash_pattern(dist: f32, pat_len: f32, p0: vec4<f32>, p1: vec4<f32>, align_end: f32, align_total: f32, dot: vec2<f32>) -> bool {
    let elems = array<f32, 8>(p0.x, p0.y, p0.z, p0.w, p1.x, p1.y, p1.z, p1.w);
    var count = 0u;
    for (var i = 0u; i < 8u; i++) {
        if elems[i] != 0.0 { count = i + 1u; }
    }

    var d: f32;
    if align_total > 0.0 {
        // "A"-type alignment: the line begins and ends with a solid dash of
        // length `align_end`. Force the two end regions lit, then phase the
        // interior so the element AFTER the first dash resumes exactly at
        // `align_end` (the interior meets each end dash on a gap boundary).
        if dist <= align_end || dist >= align_total - align_end {
            return true;
        }
        // The aligned pattern leads with its dash or dot (see wire.wgsl).
        let first_dash = max(elems[0], 0.0);
        d = ((dist - align_end + first_dash) % pat_len + pat_len) % pat_len;
    } else if align_total < 0.0 {
        // A closed path: whole periods, stretched to fit. One shorter than a
        // period is drawn solid.
        if closed_dash_solid(-align_total, pat_len) {
            return true;
        }
        d = closed_dash_phase(dist, -align_total, pat_len);
    } else {
        // The cap before the start reads as the start (see wire.wgsl).
        let from_start = max(dist, 0.0);
        d = ((from_start % pat_len) + pat_len) % pat_len;
    }

    var pos = 0.0f;
    for (var i = 0u; i < count; i++) {
        let elem = elems[i];
        if elem == 0.0 {
            let dd = abs(d - pos);
            let along = min(dd, pat_len - dd);
            if along * along + dot.y * dot.y <= dot.x * dot.x { return true; }
        } else if elem > 0.0 {
            if d >= pos && d < pos + elem { return true; }
            pos += elem;
        } else {
            pos += -elem;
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

@fragment fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth)
        || left_to_other_pass(in.color.a, u.transparency_enable) {
        discard;
    }
    // Negative pattern length is the persistent-arena tombstone sentinel.
    // Discard before cap/alpha work so deleted slabs cannot write color/depth.
    let px = cap_pixel(in.cap);
    if in.pattern_length < 0.0 {
        discard;
    }
    let cov = edge_coverage(in.cap, in.cap_ends, px);
    if cov <= 0.0 {
        discard;
    }
    if in.pattern_length > 0.0 {
        if in.min_elem >= u.world_per_pixel {
            if !in_dash(in.distance, in.pattern_length, in.pat0, in.pat1, in.align_end, in.align_total, in.dot) {
                discard;
            }
        }
    }
    let alpha = select(1.0, in.color.a, u.transparency_enable > 0.5) * cov;
    return vec4<f32>(in.color.rgb * halo_gap, alpha);
}

// Black variant: used for 3D mesh outline edges in filled render modes so the
// mesh reads as a shaded surface framed by black edges. Keeps the dash/LOD
// logic identical to `fs_main`; only the RGB is forced to the edge colour.
@fragment fn fs_black(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth) {
        discard;
    }
    let px = cap_pixel(in.cap);
    if in.pattern_length < 0.0 {
        discard;
    }
    let cov = edge_coverage(in.cap, in.cap_ends, px);
    if cov <= 0.0 {
        discard;
    }
    if in.pattern_length > 0.0 {
        if in.min_elem >= u.world_per_pixel {
            if !in_dash(in.distance, in.pattern_length, in.pat0, in.pat1, in.align_end, in.align_total, in.dot) {
                discard;
            }
        }
    }
    let alpha = select(1.0, in.color.a, u.transparency_enable > 0.5) * cov;
    return vec4<f32>(edge_color(), alpha);
}
