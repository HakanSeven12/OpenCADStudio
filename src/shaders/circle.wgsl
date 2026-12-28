// GPU-instanced analytical circle shader — renders 2D/planar circles as screen/plane-aligned quads.
// Topology: TriangleList, 6 vertices drawn per INSTANCE.
//
// One instance = one complete circle. The six vertex IDs map to the corners of a
// two-triangle quad covering the circle's bounding box (+ lineweight margin).
//
// The fragment shader analytically computes the exact distance to the circle perimeter:
//   d_world = abs(length(local_xy) - radius)
// and uses screen-space derivatives (fwidth) to achieve perfect sub-pixel anti-aliasing
// at any zoom level, without any polygon faceting or CPU re-tessellation.

struct Uniforms {
    viewport_size:       vec2<f32>,
    world_per_pixel:     f32,
    lwdisplay_enable:    f32,
    flat_shade:          f32,
    transparency_enable: f32,
    linetype_scale:      f32,
    lineweight_scale:    f32,
    // Relative-to-eye (double-single)
    view_rot:            mat4x4<f32>,
    eye_high:            vec3<f32>,
    highlight_widen:             f32,
    eye_low:             vec3<f32>,
    _pad_el:             f32,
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

const MODEL_LINEWEIGHT_BOOST: f32 = 2.0;
const MODEL_LINEWEIGHT_MAX_PX: f32 = 10.0;
const TAU: f32 = 6.283185307179586;

struct InstanceIn {
    @location(0) center_high: vec4<f32>, // xyz = center_high, w = start_width
    @location(1) center_low:  vec4<f32>, // xyz = center_low, w = radius
    @location(2) axis_x:      vec4<f32>, // xyz = axis_x, w = start_angle
    @location(3) axis_y:      vec4<f32>, // xyz = axis_y, w = end_angle
    @location(4) color:       vec4<f32>, // rgba
    @location(5) params:      vec4<f32>, // half_width_px, pattern_length, draw_depth, end_width
    @location(6) pat0:        vec4<f32>,
    @location(7) pat1:        vec4<f32>,
    @location(8) extra:       vec4<f32>, // x = background rule
}

struct VertexOut {
    @invariant @builtin(position) clip_pos:       vec4<f32>,
    @location(0)       local_pos:      vec2<f32>,
    @location(1)       radius:         f32,
    @location(2) @interpolate(flat) hw_ends: vec2<f32>,
    @location(3)       color:          vec4<f32>,
    @location(4)       pattern_length: f32,
    @location(5)       pat0:           vec4<f32>,
    @location(6)       pat1:           vec4<f32>,
    @location(7) @interpolate(flat) min_elem:       f32,
    @location(8) @interpolate(flat) start_angle:    f32,
    @location(9) @interpolate(flat) end_angle:      f32,
    @location(10) @interpolate(flat) is_world:     f32,
    @location(11) clip_xyw:        vec3<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(12) raw_depth: vec2<f32>,
}

// The selection pass widens highlighted lines by `highlight_widen` pixels;
// every other pass uploads zero.
fn resolve_px_hw(px_hw: f32) -> f32 {
    return resolve_px_hw_base(px_hw) + highlight_widen_px() * 0.5;
}

fn resolve_px_hw_base(px_hw: f32) -> f32 {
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

@vertex fn vs_main(@builtin(vertex_index) vid: u32, in: InstanceIn) -> VertexOut {
    var raw_depth = vec2<f32>(0.0, 1.0);
    // Two-triangle unit quad corner table:
    //   vid 0,1,2 = (-1,-1) ( 1,-1) ( 1, 1)
    //   vid 3,4,5 = (-1,-1) ( 1, 1) (-1, 1)
    let u_arr = array<f32, 6>(-1.0,  1.0,  1.0, -1.0,  1.0, -1.0);
    let v_arr = array<f32, 6>(-1.0, -1.0,  1.0, -1.0,  1.0,  1.0);
    let u_val = u_arr[vid];
    let v_val = v_arr[vid];

    let center_high = in.center_high.xyz;
    let center_low = in.center_low.xyz;
    let radius = in.center_low.w;
    let axis_x = in.axis_x.xyz;
    let axis_y = in.axis_y.xyz;
    let color = resolve_bg(in.color, in.extra.x);
    let world_w_a = in.center_high.w;
    let world_w_b = in.params.w;
    let is_world = select(0.0, 1.0, world_w_a > 0.0 || world_w_b > 0.0);

    var hw_a: f32;
    var hw_b: f32;
    var margin_world: f32;

    if is_world > 0.5 {
        hw_a = world_w_a * 0.5;
        hw_b = world_w_b * 0.5;
        let max_hw = max(hw_a, hw_b);
        // Expand bounding quad so anti-aliasing margin and physical width never clip under 3D tilt
        margin_world = max_hw + 16.0 * max(u.world_per_pixel, 1e-6);
    } else {
        let px_hw = resolve_px_hw(in.params.x);
        hw_a = px_hw;
        hw_b = px_hw;
        margin_world = (px_hw + 2.0) * max(u.world_per_pixel, 1e-6);
    }

    let pattern_length = in.params.y;
    let draw_depth = in.params.z;

    let center_rel = (center_high - u.eye_high) + (center_low - u.eye_low);
    // An arc's quad covers the arc alone, not its whole circle: a flat
    // polyline bulge has a huge radius, and a circle-sized quad per segment
    // shaded the screen many times over (#5205).
    let local_xy = arc_quad_corner(u_val, v_val, radius, margin_world, in.axis_x.w, in.axis_y.w);
    let world_pos_rel = center_rel + local_xy.x * axis_x + local_xy.y * axis_y;

    var clip_pos = u.view_rot * vec4<f32>(world_pos_rel, 1.0);
    raw_depth = clip_pos.zw;
    clip_pos = apply_draw_order(clip_pos, draw_depth);

    var out: VertexOut;
    out.clip_pos = clip_pos;
    out.raw_depth = raw_depth;
    // Divided per fragment: WebGL2 has no noperspective interpolation (#3543).
    out.clip_xyw = vec3<f32>(clip_pos.xy, clip_pos.w);
    out.local_pos = local_xy;
    out.radius = radius;
    out.hw_ends = vec2<f32>(hw_a, hw_b);
    out.color = color;
    out.pattern_length = pattern_length;
    out.pat0 = in.pat0;
    out.pat1 = in.pat1;

    // Compute smallest non-zero pattern element for LOD short-circuiting
    let elems = array<f32, 8>(in.pat0.x, in.pat0.y, in.pat0.z, in.pat0.w, in.pat1.x, in.pat1.y, in.pat1.z, in.pat1.w);
    var min_elem = 1e9;
    for (var i = 0u; i < 8u; i++) {
        let e = abs(elems[i]);
        if e > 0.0 && e < min_elem {
            min_elem = e;
        }
    }
    out.min_elem = select(0.0, min_elem, min_elem < 1e8);

    out.start_angle = in.axis_x.w;
    out.end_angle = in.axis_y.w;
    out.is_world = is_world;

    return out;
}

// The quad corner (u, v in -1..1) in the circle's plane: a tight oriented
// box for arcs <= 180 deg, an axis-aligned arc box for major arcs, or the
// whole circle's square, grown directly by `margin` (avoiding `ext - radius`
// f32 cancellation on large-radius shallow arcs).
fn arc_quad_corner(u_val: f32, v_val: f32, radius: f32, margin: f32, sa: f32, ea: f32) -> vec2<f32> {
    var sweep = mod_tau(ea - sa);
    if sweep <= 1e-5 && (ea - sa) > 1e-5 {
        sweep = TAU;
    }
    if sweep >= TAU - 1e-5 {
        return vec2<f32>(u_val, v_val) * (radius + margin);
    }
    if sweep <= 0.5 * TAU {
        let half = sweep * 0.5;
        let mid = sa + half;
        let dir = vec2<f32>(cos(mid), sin(mid));
        let tan_dir = vec2<f32>(-dir.y, dir.x);
        let s_q = sin(half * 0.5);
        let sagitta = 2.0 * radius * s_q * s_q;
        let r_mid = radius - 0.5 * sagitta;
        let r_half = 0.5 * sagitta + margin;
        let t_half = radius * sin(half) + margin;
        return dir * (r_mid + u_val * r_half) + tan_dir * (v_val * t_half);
    }
    let ps = vec2<f32>(cos(sa), sin(sa)) * radius;
    let pe = vec2<f32>(cos(sa + sweep), sin(sa + sweep)) * radius;
    var lo = min(ps, pe);
    var hi = max(ps, pe);
    for (var k = 0u; k < 4u; k++) {
        let a = f32(k) * 0.25 * TAU;
        if mod_tau(a - sa) <= sweep {
            let p = vec2<f32>(cos(a), sin(a)) * radius;
            lo = min(lo, p);
            hi = max(hi, p);
        }
    }
    lo -= vec2<f32>(margin);
    hi += vec2<f32>(margin);
    return mix(lo, hi, vec2<f32>(u_val, v_val) * 0.5 + 0.5);
}

fn mod_tau(val: f32) -> f32 {
    let m = val % TAU;
    return select(m, m + TAU, m < 0.0);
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

fn in_dash(dist: f32, pat_len: f32, p0: vec4<f32>, p1: vec4<f32>) -> bool {
    let inside = in_dash_pattern(dist, pat_len, p0, p1);
    if halo_mask() {
        halo_gap = select(HALO_GAP_ALPHA, 1.0, inside);
        return true;
    }
    return inside;
}

fn in_dash_pattern(dist: f32, pat_len: f32, p0: vec4<f32>, p1: vec4<f32>) -> bool {
    let elems = array<f32, 8>(p0.x, p0.y, p0.z, p0.w, p1.x, p1.y, p1.z, p1.w);
    var count = 0u;
    for (var i = 0u; i < 8u; i++) {
        if elems[i] != 0.0 { count = i + 1u; }
    }
    if count == 0u {
        return true;
    }

    let d = ((dist % pat_len) + pat_len) % pat_len;
    var pos = 0.0f;
    let dot_half = u.world_per_pixel * 0.75;
    for (var i = 0u; i < count; i++) {
        let elem = elems[i];
        if elem == 0.0 {
            let dd = abs(d - pos);
            if min(dd, pat_len - dd) <= dot_half { return true; }
        } else if elem > 0.0 {
            if d >= pos && d < pos + elem { return true; }
            pos += elem;
        } else {
            pos += -elem;
        }
    }
    return false;
}

// Physical pixels per logical pixel at this fragment. Lineweights are in
// logical pixels (`u.viewport_size`, as the wire shader extrudes lines), but
// the coverage below measures distance in framebuffer pixels; on a scaled
// display (200 %) an arc would otherwise come out half as wide as a line.
fn physical_per_logical(ndc: vec2<f32>) -> f32 {
    let step = abs(dpdx(ndc.x)) * u.viewport_size.x;
    return select(1.0, 2.0 / step, step > 1e-6);
}

@fragment fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth)
        || left_to_other_pass(in.color.a, u.transparency_enable) {
        discard;
    }
    let r = length(in.local_pos);
    let px_scale = physical_per_logical(in.clip_xyw.xy / in.clip_xyw.z);

    // Screen-space derivative anti-aliasing:
    // Use the gradient of the monotonic radial distance `r` instead of `abs(r - radius)`.
    // Taking derivatives across the cusp of abs() cancels out at scanline crossings,
    // which previously collapsed fw to near-zero and punched periodic 1-2px holes (false dashes).
    let grad = vec2<f32>(dpdx(r), dpdy(r));
    let grad_len = length(grad);
    let fw = max(select(u.world_per_pixel, grad_len, grad_len > 1e-6), 1e-6);

    let sa = in.start_angle;
    let ea = in.end_angle;
    var sweep = mod_tau(ea - sa);
    if sweep <= 1e-5 && (ea - sa) > 1e-5 {
        sweep = TAU;
    }

    let angle = atan2(in.local_pos.y, in.local_pos.x);
    let theta = select(angle, angle + TAU, angle < 0.0);
    let d_theta = mod_tau(theta - sa);

    var alpha_cov: f32 = 0.0;
    var arc_dist: f32 = 0.0;

    let is_full_or_in_sweep = (sweep >= TAU - 1e-5) || (d_theta <= sweep);

    if in.is_world > 0.5 {
        let is_full = sweep >= TAU - 1e-5;
        if is_full {
            let eff_hw = in.hw_ends.x + 0.5 * fw;
            let d_world = abs(r - in.radius);
            let delta_px = (eff_hw - d_world) / fw;
            // A band is drawn one pixel wider than its width (a zero width
            // still shows as a full pixel), as the reference draws it.
            alpha_cov = clamp(0.5 + delta_px, 0.0, 1.0);
            arc_dist = in.radius * d_theta;
        } else {
            // Flat (radial) end caps perpendicular to arc tangent at start_angle and end_angle.
            let d_start_rad = r * d_theta;
            let d_end_rad = r * (sweep - d_theta);
            let d_before_sa = r * mod_tau(sa - theta);
            let d_after_ea = r * mod_tau(theta - ea);

            var cov_angular: f32 = 0.0;
            var world_hw: f32 = 0.0;

            if is_full_or_in_sweep {
                let t = select(0.0, clamp(d_theta / sweep, 0.0, 1.0), sweep > 1e-5);
                world_hw = mix(in.hw_ends.x, in.hw_ends.y, t);
                let d_inside = min(d_start_rad, d_end_rad);
                cov_angular = clamp(0.5 + d_inside / fw, 0.0, 1.0);
                arc_dist = in.radius * d_theta;
            } else {
                let d_outside = min(d_before_sa, d_after_ea);
                if d_outside <= 0.5 * fw {
                    cov_angular = clamp(0.5 - d_outside / fw, 0.0, 1.0);
                    world_hw = select(in.hw_ends.y, in.hw_ends.x, d_before_sa <= d_after_ea);
                    arc_dist = select(in.radius * sweep, 0.0, d_before_sa <= d_after_ea);
                }
            }

            if cov_angular > 0.0 {
                let eff_hw = world_hw + 0.5 * fw;
                let d_world = abs(r - in.radius);
                let delta_px = (eff_hw - d_world) / fw;
                let cov_radial = clamp(0.5 + delta_px, 0.0, 1.0);
                alpha_cov = cov_radial * cov_angular;
            }
        }
    } else {
        // Lineweight stroke (screen-pixel width)
        if is_full_or_in_sweep {
            let t = select(0.0, clamp(d_theta / sweep, 0.0, 1.0), sweep > 1e-5);
            let cur_hw = mix(in.hw_ends.x, in.hw_ends.y, t) * px_scale;
            let d_world = abs(r - in.radius);
            let d_px = d_world / fw;
            alpha_cov = clamp(0.5 + cur_hw - d_px, 0.0, 1.0);
            arc_dist = in.radius * d_theta;
        } else {
            let p_start = in.radius * vec2<f32>(cos(sa), sin(sa));
            let p_end = in.radius * vec2<f32>(cos(ea), sin(ea));
            let d_start_px = length(in.local_pos - p_start) / fw;
            let d_end_px = length(in.local_pos - p_end) / fw;
            let cov_start = clamp(0.5 + in.hw_ends.x * px_scale - d_start_px, 0.0, 1.0);
            let cov_end = clamp(0.5 + in.hw_ends.y * px_scale - d_end_px, 0.0, 1.0);
            alpha_cov = max(cov_start, cov_end);
            arc_dist = select(in.radius * sweep, 0.0, cov_start >= cov_end);
        }
    }

    alpha_cov = line_coverage(alpha_cov);
    if alpha_cov <= 0.0 {
        discard;
    }

    // Linetype dash pattern test
    if in.pattern_length > 0.0 {
        let pat_len = in.pattern_length * u.linetype_scale;
        if in.min_elem * u.linetype_scale >= u.world_per_pixel && pat_len > 0.0 {
            // The elements scale with the pattern length (PSLTSCALE,
            // annotation scale), or the dashes fall out of step with it.
            let lt = u.linetype_scale;
            if !in_dash(arc_dist, pat_len, in.pat0 * lt, in.pat1 * lt) {
                discard;
            }
        }
    }

    let alpha = select(1.0, in.color.a, u.transparency_enable > 0.5) * alpha_cov;
    return vec4<f32>(in.color.rgb * halo_gap, alpha);
}
