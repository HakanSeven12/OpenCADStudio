// GPU-instanced analytical ellipse shader — renders 2D/planar ellipses and elliptical arcs as quads.
// Topology: TriangleList, 6 vertices drawn per INSTANCE.
//
// Evaluates Inigo Quilez's exact 2D Ellipse Signed Distance Function (quartic closest-point solver)
// with sub-pixel anti-aliasing and parametric arc endpoint clamping for round end caps.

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
    @location(0) center_high: vec4<f32>, // xyz = center_high, w = unused
    @location(1) center_low:  vec4<f32>, // xyz = center_low, w = minor_axis_ratio
    @location(2) major_axis:  vec4<f32>, // xyz = major_axis (semi-major vector), w = start_param
    @location(3) normal:      vec4<f32>, // xyz = normal, w = end_param
    @location(4) color:       vec4<f32>, // rgba
    @location(5) params:      vec4<f32>, // half_width_px, pattern_length, draw_depth, unused
    @location(6) pat0:        vec4<f32>,
    @location(7) pat1:        vec4<f32>,
}

struct VertexOut {
    @invariant @builtin(position) clip_pos:       vec4<f32>,
    @location(0)       local_pos:      vec2<f32>,
    @location(1)       semi_axes:      vec2<f32>,
    @location(2)       hw_px:          f32,
    @location(3)       color:          vec4<f32>,
    @location(4)       pattern_length: f32,
    @location(5)       pat0:           vec4<f32>,
    @location(6)       pat1:           vec4<f32>,
    @location(7) @interpolate(flat) min_elem:    f32,
    @location(8) @interpolate(flat) start_param: f32,
    @location(9) @interpolate(flat) end_param:   f32,
    @location(10) clip_xyw:      vec3<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(11) raw_depth: vec2<f32>,
}

// The selection pass widens highlighted lines by `highlight_widen` pixels;
// every other pass uploads zero.
fn resolve_hw(px_hw: f32) -> f32 {
    return resolve_hw_base(px_hw) + highlight_widen_px() * 0.5;
}

fn resolve_hw_base(px_hw: f32) -> f32 {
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
    let u_arr = array<f32, 6>(-1.0,  1.0,  1.0, -1.0,  1.0, -1.0);
    let v_arr = array<f32, 6>(-1.0, -1.0,  1.0, -1.0,  1.0,  1.0);
    let u_val = u_arr[vid];
    let v_val = v_arr[vid];

    let center_high = in.center_high.xyz;
    let center_low = in.center_low.xyz;
    let major_vec = in.major_axis.xyz;
    let norm_vec = in.normal.xyz;

    let a = length(major_vec);
    let u_axis = select(vec3<f32>(1.0, 0.0, 0.0), major_vec / a, a > 1e-6);
    let n_len = length(norm_vec);
    let n_axis = select(vec3<f32>(0.0, 0.0, 1.0), norm_vec / n_len, n_len > 1e-6);
    let v_axis = normalize(cross(n_axis, u_axis));

    let ratio = clamp(in.center_low.w, 1e-6, 1.0);
    let b = a * ratio;

    let color = resolve_bg(in.color, in.params.w);
    let hw_px = resolve_hw(in.params.x);
    let pattern_length = in.params.y;
    let draw_depth = in.params.z;

    let margin_world = (hw_px + 2.0) * max(u.world_per_pixel, 1e-6);

    let center_rel = (center_high - u.eye_high) + (center_low - u.eye_low);
    let local_xy = ellipse_arc_quad_corner(
        u_val,
        v_val,
        a,
        b,
        margin_world,
        in.major_axis.w,
        in.normal.w,
    );
    let world_pos_rel = center_rel + local_xy.x * u_axis + local_xy.y * v_axis;

    var clip_pos = u.view_rot * vec4<f32>(world_pos_rel, 1.0);
    raw_depth = clip_pos.zw;
    clip_pos = apply_draw_order(clip_pos, draw_depth);

    var out: VertexOut;
    out.clip_pos = clip_pos;
    out.raw_depth = raw_depth;
    // Divided per fragment: WebGL2 has no noperspective interpolation (#3543).
    out.clip_xyw = vec3<f32>(clip_pos.xy, clip_pos.w);
    out.local_pos = local_xy;
    out.semi_axes = vec2<f32>(a, b);
    out.hw_px = hw_px;
    out.color = color;
    out.pattern_length = pattern_length;
    out.pat0 = in.pat0;
    out.pat1 = in.pat1;
    out.start_param = in.major_axis.w;
    out.end_param = in.normal.w;

    let elems = array<f32, 8>(in.pat0.x, in.pat0.y, in.pat0.z, in.pat0.w, in.pat1.x, in.pat1.y, in.pat1.z, in.pat1.w);
    var min_elem = 1e9;
    for (var i = 0u; i < 8u; i++) {
        let e = abs(elems[i]);
        if e > 0.0 && e < min_elem {
            min_elem = e;
        }
    }
    out.min_elem = select(0.0, min_elem, min_elem < 1e8);

    return out;
}

// Tight bounding quad corner (u, v in -1..1) in the ellipse's (u_axis, v_axis)
// plane: endpoints plus any cardinal parameter extrema covered by the arc,
// grown directly by `margin`.
fn ellipse_arc_quad_corner(
    u_val: f32,
    v_val: f32,
    a: f32,
    b: f32,
    margin: f32,
    sa: f32,
    ea: f32,
) -> vec2<f32> {
    var sweep = mod_tau(ea - sa);
    if sweep <= 1e-5 && (ea - sa) > 1e-5 {
        sweep = TAU;
    }
    if sweep >= TAU - 1e-5 {
        return vec2<f32>(u_val * (a + margin), v_val * (b + margin));
    }
    let ps = vec2<f32>(a * cos(sa), b * sin(sa));
    let pe = vec2<f32>(a * cos(sa + sweep), b * sin(sa + sweep));
    var lo = min(ps, pe);
    var hi = max(ps, pe);
    for (var k = 0u; k < 4u; k++) {
        let t = f32(k) * 0.25 * TAU;
        if mod_tau(t - sa) <= sweep {
            let p = vec2<f32>(a * cos(t), b * sin(t));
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

struct ClosestResult {
    q: vec2<f32>,
    t: f32,
}

fn closest_point_ellipse(p_in: vec2<f32>, ab: vec2<f32>) -> ClosestResult {
    let px = abs(p_in.x);
    let py = abs(p_in.y);
    let a = ab.x;
    let b = ab.y;
    if abs(a - b) < 1e-5 {
        let len = length(p_in);
        let q_circ = select(p_in, normalize(p_in) * a, len > 1e-6);
        let ang = atan2(q_circ.y, q_circ.x);
        let full_t = select(ang, ang + TAU, ang < 0.0);
        return ClosestResult(q_circ, full_t);
    }

    // Initial estimate from eccentric anomaly of radial projection
    var t = atan2(py * a, px * b);
    let k = a * a - b * b;

    // 3 iterations of Newton-Raphson for machine precision
    for (var i = 0u; i < 3u; i++) {
        let st = sin(t);
        let ct = cos(t);
        let f = k * st * ct - px * a * st + py * b * ct;
        let f_prime = k * (ct * ct - st * st) - px * a * ct - py * b * st;
        if abs(f_prime) > 1e-7 {
            t -= f / f_prime;
        }
    }
    t = clamp(t, 0.0, 1.5707963267948966);

    let q_quad = vec2<f32>(a * cos(t), b * sin(t));
    let q = vec2<f32>(
        select(-q_quad.x, q_quad.x, p_in.x >= 0.0),
        select(-q_quad.y, q_quad.y, p_in.y >= 0.0)
    );

    var full_t = t;
    if (p_in.x < 0.0) {
        full_t = 3.141592653589793 - t;
    }
    if (p_in.y < 0.0) {
        full_t = select(TAU - t, 3.141592653589793 + t, p_in.x < 0.0);
    }

    return ClosestResult(q, full_t);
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
    let ab = in.semi_axes;
    let px_scale = physical_per_logical(in.clip_xyw.xy / in.clip_xyw.z);
    let res = closest_point_ellipse(in.local_pos, ab);
    let q = res.q;
    let t = res.t;

    let sa = in.start_param;
    let ea = in.end_param;
    var sweep = mod_tau(ea - sa);
    if sweep <= 1e-5 && (ea - sa) > 1e-5 {
        sweep = TAU;
    }

    let d_t = mod_tau(t - sa);

    var d_world: f32;
    var arc_dist: f32;

    // Ramanujan approximation of ellipse perimeter for dash scaling
    let h_val = ((ab.x - ab.y) * (ab.x - ab.y)) / max((ab.x + ab.y) * (ab.x + ab.y), 1e-6);
    let perimeter = 3.141592653589793 * (ab.x + ab.y) * (1.0 + (3.0 * h_val) / max(10.0 + sqrt(max(4.0 - 3.0 * h_val, 0.0)), 1e-6));

    if sweep >= TAU - 1e-5 || d_t <= sweep {
        d_world = length(in.local_pos - q);
        arc_dist = perimeter * (d_t / TAU);
    } else {
        let p_start = vec2<f32>(ab.x * cos(sa), ab.y * sin(sa));
        let p_end = vec2<f32>(ab.x * cos(ea), ab.y * sin(ea));
        let d_start = length(in.local_pos - p_start);
        let d_end = length(in.local_pos - p_end);
        if d_start < d_end {
            d_world = d_start;
            arc_dist = 0.0;
        } else {
            d_world = d_end;
            arc_dist = perimeter * (sweep / TAU);
        }
    }

    // Isotropic quad screen-space filter width:
    // Deriving from interpolated linear coordinates eliminates scanline derivative cancellations
    let dx = dpdx(in.local_pos);
    let dy = dpdy(in.local_pos);
    let fw_len = sqrt(0.5 * (dot(dx, dx) + dot(dy, dy)));
    let fw = max(select(u.world_per_pixel, fw_len, fw_len > 1e-6), 1e-6);

    let d_px = d_world / fw;
    let alpha_cov = line_coverage(clamp(0.5 + in.hw_px * px_scale - d_px, 0.0, 1.0));
    if alpha_cov <= 0.0 {
        discard;
    }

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
