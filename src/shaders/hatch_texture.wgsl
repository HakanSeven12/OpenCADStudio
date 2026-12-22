// Texture-backed hatch shader. The kernel mesh bounds the fill; this shader
// evaluates only the pattern, solid, or gradient colour.
//
// Data texture layout (row-major, width = h.tex_width, one vec4 per texel):
//   [ fam_off .. fam_off+3*n_fam )  families, 3 texels each (see load_family)
//   [ dash_off .. )                 dash values, 4 per texel (RGBA)

// ── Group 0: frame uniforms (shared) ──────────────────────────────────────

struct Uniforms {
    viewport_size:       vec2<f32>,
    world_per_pixel:     f32,
    lwdisplay_enable:    f32,
    flat_shade:          f32,
    transparency_enable: f32,
    _linetype_scale:     f32,
    lineweight_scale:    f32,
    view_rot:            mat4x4<f32>,
    eye_high:            vec3<f32>,
    _pad_eh:             f32,
    eye_low:             vec3<f32>,
    _pad_el:             f32,
    _light_position_type: array<vec4<f32>, 4>,
    _light_direction_intensity: array<vec4<f32>, 4>,
    _light_color_hotspot: array<vec4<f32>, 4>,
    _light_attenuation:  array<vec4<f32>, 4>,
    _lighting:           vec4<f32>,
    // x = the viewport's face colour mode: 2 paints faces in the background
    // colour (Hidden, Sketchy), which leaves out solid and gradient fills.
    visual_style:        vec4<f32>,
    _visual_style_color: vec4<f32>,
    _viewport_background: vec4<f32>,
    // w = 1 draws lines with sharp pixels (LINESMOOTHING off).
    view_tone:           vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

const MODEL_LINEWEIGHT_BOOST: f32 = 2.0;
const MODEL_LINEWEIGHT_MAX_PX: f32 = 10.0;

// ── Group 1: per-hatch data ────────────────────────────────────────────────

struct HatchUniforms {
    color:        vec4<f32>,  //  0
    color2:       vec4<f32>,  // 16
    mode:         u32,        // 32: 0=pattern, 1=solid, 2=gradient
    _reserved:    u32,        // 36
    angle_offset: f32,        // 40
    scale:        f32,        // 44
    grad_cos:     f32,        // 48
    grad_sin:     f32,        // 52
    grad_min:     f32,        // 56
    grad_range:   f32,        // 60
    origin:       vec2<f32>,  // 64
    origin_low:   vec2<f32>,  // 72
    n_families:   u32,        // 80
    fam_off:      u32,        // 84: texel offset of the family section
    dash_off:     u32,        // 88: texel offset of the dash section
    tex_width:    u32,        // 92: data texture width in texels
}
@group(1) @binding(0) var<uniform> h: HatchUniforms;

@group(1) @binding(1) var data_tex: texture_2d<f32>;

// One line family, reconstructed from 3 texels.
struct LineFamily {
    cos_a:      f32,
    sin_a:      f32,
    x0:         f32,
    y0:         f32,
    dx:         f32,
    dy:         f32,
    perp_step:  f32,
    along_step: f32,
    line_width: f32,
    period:     f32,
    n_dashes:   u32,
    dash_off:   u32,
}

fn texel(i: u32) -> vec4<f32> {
    let w = h.tex_width;
    return textureLoad(data_tex, vec2<u32>(i % w, i / w), 0);
}

fn load_family(fi: u32) -> LineFamily {
    let base = h.fam_off + fi * 3u;
    let t0 = texel(base);
    let t1 = texel(base + 1u);
    let t2 = texel(base + 2u);
    var f: LineFamily;
    f.cos_a = t0.x; f.sin_a = t0.y; f.x0 = t0.z; f.y0 = t0.w;
    f.dx = t1.x; f.dy = t1.y; f.perp_step = t1.z; f.along_step = t1.w;
    f.line_width = t2.x; f.period = t2.y;
    // Counts stored as exact f32 (small integers, so no denormal/bitcast hazard
    // through the float texture fetch).
    f.n_dashes = u32(t2.z); f.dash_off = u32(t2.w);
    return f;
}

// ── Vertex shader (identical to wipeout.wgsl) ──────────────────────────────

struct VIn  {
    @location(0) pos: vec3<f32>,
    @location(1) translation: vec2<f32>,
    @location(2) translation_low: vec2<f32>,
    @location(3) draw_depth: f32,
    @location(4) translation_z: f32,
    @location(5) pattern_xy: vec2<f32>,
}
struct VOut {
    @invariant @builtin(position) clip: vec4<f32>,
    @location(0)       xz:   vec2<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(1) raw_depth: vec2<f32>,
}

@vertex fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    // Double-single relative-to-eye: anchor high cancels eye_high (Sterbenz);
    // boundary-local v.pos + anchor low + (−eye_low) carry the residual.
    // v.pos.z is the fill plane's height over the vertex; a block copy adds
    // its own rise.
    let hi = vec3<f32>(h.origin.x - u.eye_high.x + v.translation.x,
                       h.origin.y - u.eye_high.y + v.translation.y,
                       v.translation_z - u.eye_high.z);
    let lo = vec3<f32>(v.pos.x + h.origin_low.x + v.translation_low.x - u.eye_low.x,
                       v.pos.y + h.origin_low.y + v.translation_low.y - u.eye_low.y,
                       v.pos.z - u.eye_low.z);
    o.clip = u.view_rot * vec4<f32>(hi + lo, 1.0);
    o.raw_depth = o.clip.zw;
    o.clip = apply_draw_order(o.clip, v.draw_depth);
    o.xz   = v.pattern_xy;
    return o;
}

// ── Per-family hatch test (identical math to wipeout.wgsl) ─────────────────

// `ddx_xz`/`ddy_xz` are screen-space derivatives of `xz`, taken once in
// fs_main: derivative builtins must run in uniform control flow, and the
// per-family loop's early return makes later iterations non-uniform.
fn display_lineweight(width: f32) -> f32 {
    if u.lineweight_scale < 0.0 {
        let base = select(
            min(width * MODEL_LINEWEIGHT_BOOST, MODEL_LINEWEIGHT_MAX_PX),
            1.0,
            width <= 1.0,
        );
        return max(base * -u.lineweight_scale, 1.0);
    }
    return max(width * u.lineweight_scale, 1.0);
}

// Lines closer on screen than 1.25 times their width (1.25 px for 1-px
// lines), counted along the line's major axis as a rasterised line steps,
// are thinned to every 2nd, 4th, 8th... line, so a zoomed-out pattern stays
// dense but still reads as lines, 1.25 to 2.5 widths apart, instead of a
// solid block. `major_px` is the distance across the lines that one pixel
// along that axis spans. A power of two keeps each thinner set inside the
// denser one: zooming in adds lines between.
fn thinning_stride(spacing_world: f32, major_px: f32, width_px: f32) -> f32 {
    if major_px <= 1e-12 { return 1.0; }
    let spacing_px = spacing_world / major_px;
    let wanted = 1.25 * max(width_px, 1.0);
    if spacing_px <= 0.0 || spacing_px >= wanted { return 1.0; }
    return exp2(ceil(log2(wanted / spacing_px)));
}

fn check_family(
    xz:      vec2<f32>,
    ddx_xz:  vec2<f32>,
    ddy_xz:  vec2<f32>,
    fam:     LineFamily,
    cos_off: f32,
    sin_off: f32,
    scale:   f32,
) -> f32 {
    let cos_a = fam.cos_a * cos_off - fam.sin_a * sin_off;
    let sin_a = fam.sin_a * cos_off + fam.cos_a * sin_off;

    let ox = (fam.x0 * cos_off - fam.y0 * sin_off) * scale;
    let oz = (fam.x0 * sin_off + fam.y0 * cos_off) * scale;

    let px = xz.x - ox;
    let pz = xz.y - oz;

    let line_step = fam.perp_step * scale;
    if abs(line_step) <= 1e-12 { return 0.0; }
    let width_px = select(1.0, display_lineweight(fam.line_width), u.lwdisplay_enable > 0.5);
    // perp is linear in xz (offsets are constant), so its derivatives are the
    // xz derivatives rotated into the family frame.
    let perp_dx = -ddx_xz.x * sin_a + ddx_xz.y * cos_a;
    let perp_dy = -ddy_xz.x * sin_a + ddy_xz.y * cos_a;
    // The distance across the lines one pixel spans along the line's major
    // axis: the step a rasterised 1-px line takes from row to row (or column
    // to column), 1.41 pixels across a 45-degree line.
    let major_px = max(abs(perp_dx), abs(perp_dy));
    // Only every `stride`-th line once they crowd (thinning_stride); `k`
    // stays the line's own index so its dashes keep their phase.
    let stride = thinning_stride(abs(line_step), major_px, width_px);
    let perp_step = line_step * stride;
    // Lines under 3 px apart get hard edges: soft one-pixel ramps from
    // neighbouring lines meet and leave no gap, so the hatch hid what lies
    // under it until zoomed well in. Hard 1-px lines keep clean gaps.
    let crowded = major_px > 1e-12 && abs(perp_step) / major_px < 3.0;

    let perp   = -px * sin_a + pz * cos_a;
    let k      = round(perp / perp_step) * stride;
    let dperp  = perp - k * line_step;
    let d      = abs(dperp);
    let half_px = length(vec2<f32>(perp_dx, perp_dy)) * 0.5;
    let half_line = half_px * width_px;
    // Crowded lines light one pixel a row or a column, along the line's
    // major axis, as a rasterised 1-px line does. A band one pixel wide
    // across the line lit one or two pixels a row on a slant, and that beat
    // against the pixel grid into thick stripes (moire).
    let half_major = major_px * 0.5 * width_px;
    // Soft edges: the share of a pixel the stroke covers, a one-pixel ramp
    // centred on its edge; LINESMOOTHING off lights whole pixels.
    let edge = select(
        clamp(0.5 + (half_line - d) / (2.0 * half_px), 0.0, 1.0),
        select(0.0, 1.0, d <= select(half_line, half_major, crowded)),
        u.view_tone.w > 0.5 || crowded,
    );

    let wpx = length(vec2<f32>(ddx_xz.x, ddy_xz.x));
    let wpy = length(vec2<f32>(ddx_xz.y, ddy_xz.y));

    if d > half_line + half_px * 2.0 { return 0.0; }

    if fam.n_dashes == 0u { return edge; }

    let along_step = fam.along_step * scale;
    let period     = fam.period * scale;
    if abs(period) <= 1e-12 { return edge; }
    let along      = px * cos_a + pz * sin_a;
    let t          = along - k * along_step;
    let t_mod      = ((t % period) + period) % period;

    var pos = 0.0;
    for (var j = 0u; j < fam.n_dashes; j++) {
        let idx = fam.dash_off + j;
        let sv  = texel(h.dash_off + idx / 4u)[idx % 4u] * scale;
        if sv > 0.0 {
            if t_mod >= pos && t_mod < pos + sv { return edge; }
            pos = pos + sv;
        } else if sv < 0.0 {
            pos = pos - sv;
        } else {
            let dtv = (t - pos) - round((t - pos) / period) * period;
            let owx = -dtv * cos_a + dperp * sin_a;
            let owy = -dtv * sin_a - dperp * cos_a;
            let dot_half = width_px * 0.5;
            if abs(owx) <= dot_half * wpx && abs(owy) <= dot_half * wpy { return 1.0; }
        }
    }
    return 0.0;
}

// ── Fragment shader ────────────────────────────────────────────────────────

// A visual style that paints faces in the background colour draws no solid
// or gradient fill: only the lines of pattern hatches remain.
fn fills_left_out() -> bool {
    return u32(max(u.visual_style.x, 0.0) + 0.5) == 2u;
}

// Entity transparency shows only while transparency display is on.
fn shown(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb, select(1.0, color.a, u.transparency_enable > 0.5));
}

// Ordered 4x4 threshold in (0, 1) for the pixel at `frag` — see hatch.wgsl.
fn dither_threshold(frag: vec2<f32>) -> f32 {
    var bayer = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0,
    );
    let x = u32(floor(frag.x)) % 4u;
    let y = u32(floor(frag.y)) % 4u;
    return (bayer[y * 4u + x] + 0.5) / 16.0;
}

// Share of the area one family's lines cover on screen — see hatch.wgsl.
fn family_coverage(fam: LineFamily, scale: f32) -> f32 {
    if u.world_per_pixel <= 1e-12 {
        return 0.0;
    }
    let spacing_px = abs(fam.perp_step) * scale / u.world_per_pixel;
    let width_px = select(1.0, display_lineweight(fam.line_width), u.lwdisplay_enable > 0.5);
    var along = 1.0;
    let period = abs(fam.period) * scale;
    if fam.n_dashes > 0u && period > 0.0 {
        var lit = 0.0;
        for (var j = 0u; j < fam.n_dashes; j++) {
            let idx = fam.dash_off + j;
            let sv = texel(h.dash_off + idx / 4u)[idx % 4u] * scale;
            if sv > 0.0 {
                lit = lit + sv;
            } else if sv == 0.0 {
                lit = lit + width_px * u.world_per_pixel;
            }
        }
        along = clamp(lit / period, 0.0, 1.0);
    }
    return select(1.0, clamp(width_px / spacing_px, 0.0, 1.0), spacing_px > 1e-12) * along;
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    // Taken here, in uniform control flow — see check_family.
    let ddx_xz = dpdx(v.xz);
    let ddy_xz = dpdy(v.xz);
    if behind_meshes(v.clip, v.raw_depth) {
        discard;
    }

    let base_mode = h.mode & 0xFFu;
    let gk = (h.mode >> 8u) & 15u;
    let ginv = ((h.mode >> 8u) & 16u) != 0u;
    if base_mode != 0u && fills_left_out() {
        discard;
    }
    if base_mode == 1u {
        return shown(h.color);
    } else if base_mode == 2u {
        let proj = v.xz.x * h.grad_cos + v.xz.y * h.grad_sin;
        let grad_range = select(h.grad_range, 1.0, abs(h.grad_range) <= 1e-12);
        var t    = clamp((proj - h.grad_min) / grad_range, 0.0, 1.0);
        // Shape profile: cylinder mirrors around the middle, curved eases in.
        if gk == 1u {
            t = 1.0 - abs(2.0 * t - 1.0);
        } else if gk == 4u {
            t = t * t;
        }
        if ginv {
            t = 1.0 - t;
        }
        return shown(mix(h.color, h.color2, t));
    } else if base_mode == 3u {
        // Radial gradient: centre is (grad_cos, grad_sin), radius is grad_range.
        let d = length(v.xz - vec2<f32>(h.grad_cos, h.grad_sin));
        let grad_range = select(h.grad_range, 1.0, abs(h.grad_range) <= 1e-12);
        var t = clamp(d / grad_range, 0.0, 1.0);
        if gk == 3u {
            t = sqrt(t);
        }
        if ginv {
            t = 1.0 - t;
        }
        // Radial stops run outside-in (colour 2 at the centre) — see hatch.wgsl.
        return shown(mix(h.color2, h.color, t));
    }


    let cos_off = cos(h.angle_offset);
    var cov = 0.0;
    let sin_off = sin(h.angle_offset);
    for (var i = 0u; i < h.n_families; i++) {
        let fam = load_family(i);
        cov = max(cov, check_family(v.xz, ddx_xz, ddy_xz, fam, cos_off, sin_off, h.scale));
        if cov >= 1.0 { break; }
    }
    if cov > 0.0 {
        let color = shown(h.color);
        return vec4<f32>(color.rgb, color.a * cov);
    }
    discard;
    // Unreachable, but FXC/DX12 requires a return after every terminal discard.
    return vec4<f32>(0.0);
}
