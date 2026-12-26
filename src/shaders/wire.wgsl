// Wire shader — renders 1-D CAD entities as screen-aligned quads.
// Topology: TriangleList, 6 vertices drawn per INSTANCE.
//
// One instance = one segment. The six vertex IDs map to the corners of a
// two-triangle quad; the vertex shader derives `which_end` (0=A end, 1=B end)
// and `side` (±1 perpendicular) from `@builtin(vertex_index)` and expands the
// quad by `half_width` pixels perpendicular to the segment direction in
// screen space.
//
// Linetype is applied entirely on the GPU:
//   • distance = cumulative arc-length, linearly interpolated from
//     (distance_a, distance_b) by `which_end`.
//   • pattern_length > 0 enables the dash test; 0 = solid (no discard).
//   • pat0/pat1 encode up to 8 elements: positive=dash, negative=gap,
//     exactly 0=dot (rendered round at the stroke's width). Trailing 0.0 slots
//     are padding; the real element count is (index of last non-zero) + 1.

struct Uniforms {
    viewport_size:    vec2<f32>,
    world_per_pixel:  f32,
    // LWDISPLAY toggle: 0.0 = force 1 px (half_width 0.5), 1.0 = use the
    // per-instance baked half_width. Lets the LWT button switch without
    // retessellating.
    lwdisplay_enable: f32,
    // Mesh flat-shade flag (unused here; kept so the field offsets match
    // the shared Uniforms buffer layout).
    flat_shade: f32,
    // Transparency-display toggle: 1.0 = honour baked alpha, 0.0 = force
    // every line opaque.
    transparency_enable: f32,
    linetype_scale: f32,
    lineweight_scale: f32,
    // ── Relative-to-eye (double-single) ──────────────────────────────────
    // view_rot is the rotation-only view-projection; vertices subtract the eye
    // (eye_high + eye_low, two f32 emulating f64) before transforming, so the
    // large eye translation never enters the f32 matrix → no large-coordinate
    // jitter on pan / zoom / rotate.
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

// Scalars are packed into vec4 attributes: WebGL2 / WebGPU cap vertex
// attributes at 16, and the unpacked layout had grown to 17 — the wire
// pipeline failed to build and the web viewport drew no lines at all (#414).
struct InstanceIn {
    @location(0) pos_a:          vec3<f32>,
    @location(1) pos_b:          vec3<f32>,
    @location(2) color:          vec4<f32>,
    // distance_a, distance_b, half_width, pattern_length
    @location(3) dists:          vec4<f32>,
    @location(4) pat0:           vec4<f32>,
    @location(5) pat1:           vec4<f32>,
    // draw_depth, reserved, run layout (see dash_layout.wgsl), world_half_width
    // (wide-polyline band; 0 = normal wire)
    @location(6) misc:           vec4<f32>,
    // Double-single low residuals of the endpoints.
    @location(7) pos_a_low:      vec3<f32>,
    @location(8) pos_b_low:      vec3<f32>,
    // Per-endpoint world half-width for a tapered band (0 = use the constant).
    @location(9) taper:          vec2<f32>,
    @location(10) marker_origin_high: vec4<f32>,
    @location(11) marker_origin_low: vec4<f32>,
    @location(12) marker_normal_scale: vec4<f32>,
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
    // World length of the smallest non-zero dash / gap element of this
    // instance. Flat-interpolated (constant per instance) so the
    // fragment stage can short-circuit the dash test when every gap
    // projects below one pixel on screen. See the LOD branch in
    // `fs_main`.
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
fn resolve_hw(taper: f32, world_hw: f32, px_hw: f32) -> f32 {
    return resolve_hw_base(taper, world_hw, px_hw) + highlight_widen_px() * 0.5;
}

fn resolve_hw_base(taper: f32, world_hw: f32, px_hw: f32) -> f32 {
    if taper >= 0.0 { return max(taper / u.world_per_pixel, 0.5 * device_px()); }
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

fn marker_relative(position_high: vec3<f32>, position_low: vec3<f32>, instance: InstanceIn) -> vec3<f32> {
    if instance.marker_normal_scale.w <= 0.0 {
        return (position_high - u.eye_high) + (position_low - u.eye_low);
    }
    let origin_high = instance.marker_origin_high.xyz;
    let origin_low = instance.marker_origin_low.xyz;
    let origin_relative = (origin_high - u.eye_high) + (origin_low - u.eye_low);
    let delta = (position_high - origin_high) + (position_low - origin_low);
    let normal = normalize(instance.marker_normal_scale.xyz);
    let axial = normal * dot(delta, normal);
    let planar = delta - axial;
    let origin_clip = u.view_rot * vec4<f32>(origin_relative, 1.0);
    let projection_scale = max(length(vec3<f32>(
        u.view_rot[0].y,
        u.view_rot[1].y,
        u.view_rot[2].y,
    )), 1e-12);
    let view_height = 2.0 * max(abs(origin_clip.w), 1e-6) / projection_scale;
    let world_size = instance.marker_normal_scale.w * 0.01 * view_height;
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
    return expand(vid, in);
}

// The plain points of a drawing: one instance is one point, and the segments
// of the glyph they all share are in `glyph`. Must match `PointInstance` and
// `GlyphUniform` in point_gpu.rs.
struct PointIn {
    @location(0) pos:      vec3<f32>,
    @location(1) pos_low:  vec3<f32>,
    @location(2) color:    vec4<f32>,
    // draw_depth, half_width (negative: always the dot), background rule
    @location(3) look:     vec3<f32>,
}

struct Glyph {
    // Segments of the dot, segments of the glyph, size as a percentage of the
    // view's height (0: the segments are in world units).
    params:   vec4<f32>,
    // The dot's segments, then the glyph's: the XY of both ends.
    segments: array<vec4<f32>, 96>,
}
@group(1) @binding(0) var<uniform> glyph: Glyph;

@vertex fn vs_point(@builtin(vertex_index) vertex: u32, in: PointIn) -> VertexOut {
    let dots = u32(glyph.params.x);
    let is_dot = in.look.y < 0.0;
    let count = select(u32(glyph.params.y), dots, is_dot);
    let segment = vertex / 6u;
    if segment >= count {
        // The other shape has more segments than this one.
        var none: VertexOut;
        none.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return none;
    }
    let ends = glyph.segments[select(dots, 0u, is_dot) + segment];
    // The segment as the instance a wire has for it.
    var wire: InstanceIn;
    wire.pos_a = in.pos;
    wire.pos_b = in.pos;
    wire.pos_a_low = in.pos_low + vec3<f32>(ends.xy, 0.0);
    wire.pos_b_low = in.pos_low + vec3<f32>(ends.zw, 0.0);
    wire.color = in.color;
    wire.dists = vec4<f32>(0.0, 0.0, abs(in.look.y), 0.0);
    wire.misc = vec4<f32>(in.look.x, in.look.z, 0.0, 0.0);
    wire.taper = vec2<f32>(-1.0, -1.0);
    wire.marker_origin_high = vec4<f32>(in.pos, 0.0);
    wire.marker_origin_low = vec4<f32>(in.pos_low, 0.0);
    wire.marker_normal_scale = vec4<f32>(0.0, 0.0, 1.0, select(glyph.params.z, 0.0, is_dot));
    return expand(vertex % 6u, wire);
}

fn expand(vid: u32, in: InstanceIn) -> VertexOut {
    var raw_depth = vec2<f32>(0.0, 1.0);
    // Two-triangle quad corner table:
    //   vid 0,1,2 = (A,-1) (B,-1) (B,+1)
    //   vid 3,4,5 = (A,-1) (B,+1) (A,+1)
    let which_end_arr = array<f32, 6>(0.0, 1.0, 1.0, 0.0, 1.0, 0.0);
    let side_arr      = array<f32, 6>(-1.0, -1.0, 1.0, -1.0, 1.0, 1.0);
    let which_end = which_end_arr[vid];
    let side      = side_arr[vid];

    // Double-single relative-to-eye: subtract the eye from each endpoint with
    // both halves of the f64-emulating pair, then transform by the rotation-only
    // view-projection. (pos_high − eye_high) is exact in f32 for same-magnitude
    // operands (Sterbenz); adding (pos_low − eye_low) restores the residual both
    // the vertex and the eye would otherwise lose — so geometry stays put at
    // UTM-scale coordinates and after a cross-drawing paste, with no jitter.
    let rel_a = marker_relative(in.pos_a, in.pos_a_low, in);
    let rel_b = marker_relative(in.pos_b, in.pos_b_low, in);
    let is_world = in.misc.w > 0.0 || in.taper.x >= 0.0 || in.taper.y >= 0.0;

    var final_clip: vec4<f32>;
    var out_dist: f32;
    var out_cap: vec2<f32>;
    var out_cap_ends: vec3<f32>;
    var out_dot: vec2<f32>;

    if is_world {
        // Wide polylines have physical world-unit width (in.misc.w or in.taper > 0).
        // Expand the quad in 3D world space on the entity's plane (perpendicular to
        // the segment and the plane normal), so the rectangle remains hosted rigidly
        // on the 3D plane when the camera rotates, orbits, or tilts, matching CAD
        // behavior and circle.wgsl planar arcs.
        let world_hw_a = select(in.misc.w, in.taper.x, in.taper.x >= 0.0);
        let world_hw_b = select(in.misc.w, in.taper.y, in.taper.y >= 0.0);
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
        if length(in.marker_normal_scale.xyz) > 1e-4 {
            norm = normalize(in.marker_normal_scale.xyz);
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
        let miter = vec2<f32>(in.marker_origin_high.w, in.marker_origin_low.w) * MITER_LIMIT;
        let along = mix(miter.x, miter.y, which_end) * eff_hw * side;
        let pos_rel = mix(rel_a, rel_b, which_end);
        let world_pos = pos_rel + perp_world * (eff_hw * side) + world_dir * along;
        var clip_pos = u.view_rot * vec4<f32>(world_pos, 1.0);
        raw_depth = clip_pos.zw;
        clip_pos = apply_draw_order(clip_pos, in.misc.x);

        final_clip = clip_pos;
        out_dist = mix(in.dists.x, in.dists.y, which_end) + along * (in.dists.y - in.dists.x) / max(world_len, 1e-6);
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

        let hw = resolve_hw(-1.0, in.misc.w, in.dists.z);
        // Quad padded for the anti-aliased edge; `hw` stays the stroke radius.
        let qhw = hw + AA_PAD - 0.5;
        let ext = which_end * 2.0 - 1.0;
        let offset_px = perp * qhw * side + dir * qhw * ext;
        let ndc_offset = offset_px / (u.viewport_size * 0.5);
        var clip_pos_out = clip_pos + vec4<f32>(ndc_offset * clip_pos.w, 0.0, 0.0);
        raw_depth = clip_pos_out.zw;
        clip_pos_out = apply_draw_order(clip_pos_out, in.misc.x);

        final_clip = clip_pos_out;
        out_dist = mix(in.dists.x, in.dists.y, mix(t_a, 1.0 - t_b, which_end)) + ext * qhw * u.world_per_pixel;
        out_cap = vec2<f32>(which_end * seg_len + ext * qhw, qhw * side);
        out_cap_ends = vec3<f32>(seg_len, hw, hw);
        out_dot = vec2<f32>(max(hw, 0.75) * u.world_per_pixel, qhw * side * u.world_per_pixel);
    }

    // Smallest non-zero dash / gap element, in world units. Used by
    // the fragment stage to decide when the pattern's finest feature
    // would render below one pixel and should collapse to a solid line.
    let lt_scale = u.linetype_scale;
    var min_elem: f32 = in.dists.w * lt_scale;
    let elems = array<f32, 8>(
        in.pat0.x * lt_scale, in.pat0.y * lt_scale,
        in.pat0.z * lt_scale, in.pat0.w * lt_scale,
        in.pat1.x * lt_scale, in.pat1.y * lt_scale,
        in.pat1.z * lt_scale, in.pat1.w * lt_scale,
    );
    for (var i = 0u; i < 8u; i++) {
        let e = abs(elems[i]);
        if e > 0.0 && e < min_elem { min_elem = e; }
    }

    var out: VertexOut;
    out.clip_pos       = pulled_to_front(final_clip);
    out.raw_depth = pulled_to_front(vec4<f32>(0.0, 0.0, raw_depth)).zw;
    out.color          = resolve_bg(in.color, in.misc.y);
    out.distance       = out_dist;
    out.cap            = out_cap;
    out.cap_ends       = out_cap_ends;
    out.dot            = out_dot;
    out.pattern_length = in.dists.w * lt_scale;
    out.pat0           = in.pat0 * lt_scale;
    out.pat1           = in.pat1 * lt_scale;
    out.min_elem       = min_elem;
    out.align_end      = aligned_end_dash(
        in.misc.z,
        out.pattern_length,
        max(out.pat0.x, 0.0),
    );
    out.align_total    = in.misc.z;
    return out;
}

// Returns true if arc-length `dist` falls inside a dash or on a dot.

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
    // Real element count = (index of last non-zero) + 1. Trailing 0.0 slots
    // are padding; a 0.0 within this range is a real dot.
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
        // The aligned pattern leads with its dash (or dot): the interior
        // resumes right after that element.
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
        // The round cap reaches a few pixels before the line's start; read it
        // as the start, or a dash-first run shorter than its pattern (drawn as
        // one dash) lost the half of its length where the cap's negative
        // distance blends in and wrapped into the trailing gap.
        let from_start = max(dist, 0.0);
        d = ((from_start % pat_len) + pat_len) % pat_len;
    }

    var pos = 0.0f;
    for (var i = 0u; i < count; i++) {
        let elem = elems[i];
        if elem == 0.0 {
            // A zero-length element is a round dot with the stroke's own
            // half-width (and a hairline-sized minimum). Include the fragment's
            // across distance so a weighted line gets a circle, not a rectangle.
            let dd = abs(d - pos);
            let along = min(dd, pat_len - dd);
            if along * along + dot.y * dot.y <= dot.x * dot.x { return true; }
        } else if elem > 0.0 {
            if d >= pos && d < pos + elem { return true; }   // inside a dash
            pos += elem;
        } else {
            pos += -elem;                                    // skip a gap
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
        // LOD: once the pattern's smallest feature drops below ~1 px
        // on screen, dash gaps alias / shimmer (or vanish completely)
        // and the user reads the line as solid anyway. Skip the dash
        // test and return solid colour — also saves the per-fragment
        // arc-length math + `discard`.
        if in.min_elem >= u.world_per_pixel {
            if !in_dash(in.distance, in.pattern_length, in.pat0, in.pat1, in.align_end, in.align_total, in.dot) {
                discard;
            }
        }
    }
    // Transparency display off → force the line opaque.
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
