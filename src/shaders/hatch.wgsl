// Batched hatch shader. Kernel mesh vertices carry their source instance.
//
// Layout — matches `hatch_gpu/storage.rs`:
//   group 1 binding 0  InstanceBuffer  HatchInstance[]
//   group 1 binding 1  FamilyBuffer    LineFamilyGpu[]
//   group 1 binding 2  DashBuffer      f32[]
//   group 1 binding 3  Visibility      u32[]

// ── Group 0: shared frame uniforms (matches hatch.wgsl) ──────────────────

struct Uniforms {
    viewport_size:       vec2<f32>,
    world_per_pixel:     f32,
    lwdisplay_enable:    f32,
    flat_shade:          f32,
    transparency_enable: f32,
    _linetype_scale:     f32,
    lineweight_scale:    f32,
    // Relative-to-eye (double-single): see wire.wgsl.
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
    // The shared Uniforms from `background_top` to `light_web_rotation`
    // (33 vec4s), then the pixel scales: y = pixels of this frame's target
    // per pixel of `viewport_size`.
    _shared_tail:        array<vec4<f32>, 33>,
    pixel_scale:         vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

// ── Group 1: batched hatch storage ───────────────────────────────────────

struct HatchInstance {
    color:           vec4<f32>,
    color2:          vec4<f32>,
    aabb:            vec4<f32>,   // (xmin, ymin, xmax, ymax) — local space
    world_origin:    vec2<f32>,     // anchor high half
    world_origin_low: vec2<f32>,    // anchor low residual (double-single)
    angle_offset:    f32,
    scale:           f32,
    grad_cos:        f32,
    grad_sin:        f32,
    grad_min:        f32,
    grad_range:      f32,
    mode:            u32,         // 0=pattern, 1=solid, 2=gradient
    visible:         u32,         // 0 = skip (CPU writes via compute_hatch_lod)
    family_offset:   u32,
    family_count:    u32,
    draw_depth:      f32,          // signed (-1,1) draw-order bias; 0 = neutral
    grad_kind:       u32,         // shape (0=linear,1=cyl,2=sph,3=hemi,4=curved), bit4=invert
}

const MODEL_LINEWEIGHT_BOOST: f32 = 2.0;
const MODEL_LINEWEIGHT_MAX_PX: f32 = 10.0;

struct LineFamily {
    cos_a:       f32,
    sin_a:       f32,
    x0:          f32,
    y0:          f32,
    dx:          f32,
    dy:          f32,
    perp_step:   f32,
    along_step:  f32,
    line_width:  f32,
    period:      f32,
    n_dashes:    u32,
    dash_offset: u32,
}

@group(1) @binding(0) var<storage, read> instances:  array<HatchInstance>;
@group(1) @binding(1) var<storage, read> families:   array<LineFamily>;
@group(1) @binding(2) var<storage, read> dashes:     array<f32>;
// Per-instance visibility (Phase 4-B frustum skip and dots).
// CPU writes `1` to draw the fill's triangles, `2` to draw it as a dot
// (under 2 px on screen) and `0` to skip it; vertex shader emits an
// out-of-NDC clip position for 0-instances so the GPU rasterizer culls
// the primitive before any fragment runs.
@group(1) @binding(3) var<storage, read> visibility: array<u32>;

// The top two bits of a vertex's instance index tag the corners of its
// fill's lead triangle (`hatch_gpu::dot_ready_mesh`): 1 and 2 for the ends
// of the triangle's outline edge, 0 for every other vertex.
const DOT_INDEX_MASK: u32 = 0x3fffffffu;
const DOT_CORNER_SHIFT: u32 = 30u;
// How far the dot's triangle reaches around the fill's centre, in pixels of
// the target: every sample of the one or two pixels the dot lights (at most
// 1 + 0.375 px from the centre) lies inside it.
const DOT_REACH_PX: f32 = 1.75;
// A pattern hatch's dot shows the share of the area its lines cover, and
// never less than this: a sparse pattern does not vanish.
const DOT_MIN_TONE: f32 = 0.5;

// ── Vertex shader ────────────────────────────────────────────────────────

struct VIn {
    @location(0) local_xy:       vec2<f32>,
    @location(1) instance_index: u32,
    @location(2) translation: vec2<f32>,
    @location(3) translation_low: vec2<f32>,
    @location(4) draw_depth: f32,
    @location(5) visible: u32,
    @location(6) z: f32,
    @location(7) translation_z: f32,
    // The point in the pattern's frame: `local_xy` for a level fill, the
    // fill's own plane for any other (#4896).
    @location(8) pattern_xy: vec2<f32>,
}

struct VOut {
    @invariant @builtin(position) clip:           vec4<f32>,
    @location(0)       xz:             vec2<f32>,
    @location(1) @interpolate(flat) instance_index: u32,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(2) raw_depth: vec2<f32>,
    // A dot: the offset from the fill's centre, in NDC, and the fill's box
    // on screen, in NDC per axis (negative when the fill draws its
    // triangles).
    @location(3) dot_ndc: vec2<f32>,
    @location(4) @interpolate(flat) dot_box: vec2<f32>,
}

@vertex fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    let index = v.instance_index & DOT_INDEX_MASK;
    let inst = instances[index];
    o.dot_ndc = vec2<f32>(0.0, 0.0);
    o.dot_box = vec2<f32>(-1.0, -1.0);

    // Per-frame visibility (CPU-driven frustum skip and dots): a fill's
    // or a copy's own state, the other one being 1.
    // 0 → emit a clip position whose x/y exceed |w| so the GPU
    // frustum-culls the primitive and no fragment runs. (WGSL
    // forbids literal NaN so this out-of-NDC trick replaces the
    // usual NaN-degenerate-triangle.)
    let state = visibility[index] * v.visible;
    if state == 0u {
        o.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        o.xz = vec2<f32>(0.0, 0.0);
        o.instance_index = index;
        return o;
    }

    // A dot is drawn around the centre of the fill's box.
    let dot = state >= 2u;
    let local = select(v.local_xy, 0.5 * (inst.aabb.xy + inst.aabb.zw), dot);
    // Double-single relative-to-eye: the anchor high half cancels exactly
    // against eye_high (Sterbenz); local + anchor low + (−eye_low) carry the
    // residual. `local` is small (boundary-relative), so adding it in the low
    // term keeps full precision at UTM-scale anchors. The instance delta is
    // added after that cancellation: summed onto the anchor first it rounds to
    // the anchor's f32 step (1 unit at X≈8e6) and block copies drift. (#2638)
    // `v.z` is the fill plane's height over the vertex; a block copy adds
    // its own rise.
    let hi = vec3<f32>(inst.world_origin.x - u.eye_high.x + v.translation.x,
                       inst.world_origin.y - u.eye_high.y + v.translation.y,
                       v.translation_z - u.eye_high.z);
    let lo = vec3<f32>(local.x + inst.world_origin_low.x + v.translation_low.x - u.eye_low.x,
                       local.y + inst.world_origin_low.y + v.translation_low.y - u.eye_low.y,
                       v.z - u.eye_low.z);
    o.clip = u.view_rot * vec4<f32>(hi + lo, 1.0);
    if dot {
        // Only the lead triangle keeps an area: the ends of its outline
        // edge move apart, every other vertex of the fill stays on the
        // first corner. The triangle reaches DOT_REACH_PX pixels of the target around the
        // centre.
        let corner = v.instance_index >> DOT_CORNER_SHIFT;
        var k = vec2<f32>(-1.0, -1.0);
        if corner == 1u {
            k = vec2<f32>(3.0, -1.0);
        } else if corner == 2u {
            k = vec2<f32>(-1.0, 3.0);
        }
        // Pixels of the target this frame is drawn to per logical pixel
        // (`pixel_scale.y`).
        let per_logical = select(u.pixel_scale.y, 1.0, u.pixel_scale.y <= 0.0);
        let reach = DOT_REACH_PX / max(per_logical, 1e-3);
        let offset = k * reach * 2.0 / max(u.viewport_size, vec2<f32>(1.0, 1.0));
        let size = inst.aabb.zw - inst.aabb.xy;
        o.dot_ndc = offset;
        o.dot_box = vec2<f32>(
            abs(u.view_rot[0].x) * size.x + abs(u.view_rot[1].x) * size.y,
            abs(u.view_rot[0].y) * size.x + abs(u.view_rot[1].y) * size.y,
        ) / o.clip.w;
        o.clip = vec4<f32>(o.clip.xy + offset * o.clip.w, o.clip.zw);
    }
    o.raw_depth = o.clip.zw;
    o.clip = apply_draw_order(o.clip, inst.draw_depth + v.draw_depth);
    o.xz = select(v.pattern_xy, local, dot);
    o.instance_index = index;
    return o;
}

// ── Per-family hatch test (same math as hatch.wgsl, dashes from
// global DashBuffer instead of per-hatch FamilyBatch) ────────────────────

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

    // World units per screen pixel on each axis — used to light exactly the
    // one pixel that contains a dot's centre (pixel-snapped, so the dot stays
    // a steady single pixel at any pattern angle instead of flickering).
    let wpx = length(vec2<f32>(ddx_xz.x, ddy_xz.x));
    let wpy = length(vec2<f32>(ddx_xz.y, ddy_xz.y));

    // A fragment within ~1px of a line may be a dot; everything further out is
    // empty fill. (A dot's pixel sits on a line, so its perp offset is < 1px.)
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
        let sv = dashes[fam.dash_offset + j] * scale;
        if sv > 0.0 {
            if t_mod >= pos && t_mod < pos + sv { return edge; }
            pos = pos + sv;
        } else if sv < 0.0 {
            pos = pos - sv;
        } else {
            // Dot: signed distance to its lattice centre (along the line and
            // across lines), rotated back to world, then snapped to the pixel
            // grid. The dot grid rotates with the pattern; the lit pixel does
            // not, so it never thins/flickers.
            let dtv = (t - pos) - round((t - pos) / period) * period;
            let owx = -dtv * cos_a + dperp * sin_a;
            let owy = -dtv * sin_a - dperp * cos_a;
            let dot_half = width_px * 0.5;
            if abs(owx) <= dot_half * wpx && abs(owy) <= dot_half * wpy { return 1.0; }
        }
    }
    return 0.0;
}

// ── Fragment shader ──────────────────────────────────────────────────────

// Ordered 4x4 threshold in (0, 1) for the pixel at `frag`: lights a steady
// share of the pixels of a region, the same ones every frame.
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

// Share of the area one family's lines cover on screen: line width over
// line spacing, times the share of each period the dashes draw (a dot
// draws one line width). Used once the lines are closer than 2 px.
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
            let sv = dashes[fam.dash_offset + j] * scale;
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


// A visual style that paints faces in the background colour draws no solid
// or gradient fill: only the lines of pattern hatches remain.
fn fills_left_out() -> bool {
    return u32(max(u.visual_style.x, 0.0) + 0.5) == 2u;
}

// Entity transparency shows only while transparency display is on.
fn shown(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb, select(1.0, color.a, u.transparency_enable > 0.5));
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    // Taken here, in uniform control flow — see check_family.
    let ddx_xz = dpdx(v.xz);
    let ddy_xz = dpdy(v.xz);
    // NDC per framebuffer pixel across a dot's triangle.
    let dot_px = vec2<f32>(dpdx(v.dot_ndc.x), dpdy(v.dot_ndc.y));
    let dot = v.dot_box.x >= 0.0;
    if dot {
        // Light exactly n pixels per axis around the fill's centre: one for a
        // box under 1.5 px, two above, in full colour (every sample of a lit
        // pixel lies in the triangle). The centre, found back from this
        // fragment, lies on the rasterizer's 1/256 px grid: snapped there,
        // every fragment of the dot finds the same one, and whole pixels are
        // compared, so no centre on a pixel's edge lights none or one more.
        let step = max(abs(dot_px), vec2<f32>(1e-12, 1e-12));
        let off = v.dot_ndc / select(dot_px, step, dot_px == vec2<f32>(0.0, 0.0));
        let n = clamp(round(v.dot_box / step), vec2<f32>(1.0, 1.0), vec2<f32>(2.0, 2.0));
        let centre = round((v.clip.xy - off) * 256.0) / 256.0;
        let first = floor(centre - 0.5 * (n - vec2<f32>(1.0, 1.0)));
        let at = floor(v.clip.xy);
        if any(at < first) || any(at >= first + n) {
            discard;
        }
    }
    if behind_meshes(v.clip, v.raw_depth) {
        discard;
    }

    let inst = instances[v.instance_index];

    if inst.mode != 0u && fills_left_out() {
        discard;
    }
    // Mode dispatch.
    if inst.mode == 1u {
        return shown(inst.color);
    } else if inst.mode == 2u {
        let proj = v.xz.x * inst.grad_cos + v.xz.y * inst.grad_sin;
        let grad_range = select(inst.grad_range, 1.0, abs(inst.grad_range) <= 1e-12);
        var t = clamp((proj - inst.grad_min) / grad_range, 0.0, 1.0);
        // Shape profile: cylinder mirrors around the middle, curved eases in.
        let k = inst.grad_kind & 15u;
        if k == 1u {
            t = 1.0 - abs(2.0 * t - 1.0);
        } else if k == 4u {
            t = t * t;
        }
        if (inst.grad_kind & 16u) != 0u {
            t = 1.0 - t;
        }
        return shown(mix(inst.color, inst.color2, t));
    } else if inst.mode == 3u {
        // Radial gradient: centre is (grad_cos, grad_sin), radius is grad_range.
        let d = length(v.xz - vec2<f32>(inst.grad_cos, inst.grad_sin));
        let grad_range = select(inst.grad_range, 1.0, abs(inst.grad_range) <= 1e-12);
        var t = clamp(d / grad_range, 0.0, 1.0);
        // Hemispherical shades faster near the centre (dome profile).
        if (inst.grad_kind & 15u) == 3u {
            t = sqrt(t);
        }
        if (inst.grad_kind & 16u) != 0u {
            t = 1.0 - t;
        }
        // Radial stops run OUTSIDE-IN: colour 1 at the rim, colour 2 at the
        // centre; the INV bit above swaps them back.
        return shown(mix(inst.color2, inst.color, t));
    }

    // A pattern hatch's dot: the tone its lines give the area, at least
    // DOT_MIN_TONE. A family without spacing draws no line (check_family),
    // and a hatch made only of such families draws no dot.
    if dot {
        var uncovered = 1.0;
        var drawn = false;
        for (var i = 0u; i < inst.family_count; i++) {
            let fam = families[inst.family_offset + i];
            if abs(fam.perp_step * inst.scale) <= 1e-12 {
                continue;
            }
            drawn = true;
            uncovered = uncovered * (1.0 - family_coverage(fam, inst.scale));
        }
        if !drawn {
            discard;
        }
        let color = shown(inst.color);
        return vec4<f32>(color.rgb, color.a * max(1.0 - uncovered, DOT_MIN_TONE));
    }


    // Pattern evaluation.
    let cos_off = cos(inst.angle_offset);
    var cov = 0.0;
    let sin_off = sin(inst.angle_offset);
    for (var i = 0u; i < inst.family_count; i++) {
        let fam = families[inst.family_offset + i];
        cov = max(cov, check_family(v.xz, ddx_xz, ddy_xz, fam, cos_off, sin_off, inst.scale));
        if cov >= 1.0 { break; }
    }
    if cov > 0.0 {
        let color = shown(inst.color);
        return vec4<f32>(color.rgb, color.a * cov);
    }
    discard;
    // Unreachable: `discard` kills the fragment before this runs, but
    // DX12/FXC reports E_FAIL X3507 ("not all control paths return a
    // value") without an explicit return after every terminal discard.
    return vec4<f32>(0.0);
}
