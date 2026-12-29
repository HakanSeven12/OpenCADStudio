// SDF text-quad shader. One quad per glyph, sampling the single-channel SDF
// glyph atlas (built by scene::text::sdf_atlas). The atlas stores the glyph
// edge at value 0.5; screen-space derivatives antialias it at any zoom, so no
// per-size glyph baking or text LOD is needed.

// ── Bind group 0: shared projection uniforms ─────────────────────────────────
// Must match the shared `Uniforms` struct (scene::pipeline::uniforms, 112 B).
struct Uniforms {
    viewport_size:      vec2<f32>,
    world_per_pixel:    f32,
    lwdisplay_enable:   f32,
    flat_shade:         f32,
    transparency_enable: f32,
    _pad:               vec2<f32>,
    // Relative-to-eye (double-single): see wire.wgsl.
    view_rot:           mat4x4<f32>,
    eye_high:           vec3<f32>,
    _pad_eh:            f32,
    eye_low:            vec3<f32>,
    _pad_el:            f32,
    // Up to `view_tone`, whose z carries the background colours adapt to.
    light_position_type: array<vec4<f32>, 4>,
    light_direction_intensity: array<vec4<f32>, 4>,
    light_color_hotspot: array<vec4<f32>, 4>,
    light_attenuation: array<vec4<f32>, 4>,
    lighting: vec4<f32>,
    visual_style: vec4<f32>,
    visual_style_color: vec4<f32>,
    viewport_background: vec4<f32>,
    view_tone: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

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

// ── Bind group 1: the shared glyph atlas ─────────────────────────────────────
@group(1) @binding(0) var atlas_tex: texture_2d<f32>;
@group(1) @binding(1) var atlas_samp: sampler;
// Per texel of a stroke glyph, the index of its nearest stroke segment
// (0xffffffff where none), and the segments in atlas texel coordinates.
@group(1) @binding(2) var nearest_tex: texture_2d<u32>;
@group(1) @binding(3) var segment_tex: texture_2d<f32>;

// The distance in glyph units from atlas texel point `at` to the nearest
// segments of the 3x3 texels around it: exact along a slanted stroke and
// through a joint, at any zoom (#4909).
fn stroke_distance(at: vec2<f32>) -> f32 {
    let last = vec2<i32>(textureDimensions(nearest_tex)) - 1;
    let centre = vec2<i32>(floor(at + 0.5));
    let row = textureDimensions(segment_tex).x;
    var best = 1e9;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let index = textureLoad(nearest_tex, clamp(centre + vec2<i32>(i, j), vec2<i32>(0), last), 0).r;
            if index == 0xffffffffu {
                continue;
            }
            let s = textureLoad(segment_tex, vec2<u32>(index % row, index / row), 0);
            let ab = s.zw - s.xy;
            let t = clamp(dot(at - s.xy, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
            best = min(best, length(at - s.xy - ab * t));
        }
    }
    return best / PX_PER_UNIT;
}

// Atlas texels per glyph unit and the field's half range in glyph units
// (scene::text::sdf_atlas PX_PER_UNIT / SPREAD_UNITS).
const PX_PER_UNIT: f32 = 6.0;
const SPREAD_UNITS: f32 = 1.5;
// Zoomed in past the atlas, the filtered field reads a stroke's centreline up
// to about 0.6 texel off (sdf_atlas test zoomed_in_stroke_centreline_*), so
// the centreline keeps at least this half-width (glyph units) to stay whole.
const CENTRELINE_FLOOR_UNITS: f32 = 0.11;

// ── Vertex stage ──────────────────────────────────────────────────────────────
struct VertIn {
    @location(0) pos:        vec3<f32>,
    @location(1) pos_low:    vec3<f32>,
    @location(2) uv:         vec2<f32>,
    @location(3) color:      vec4<f32>,
    @location(4) draw_depth: f32,
    @location(8) pen:        f32,
    @location(9) bg_rule:    f32,
};

struct VertOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0)       uv:       vec2<f32>,
    @location(1)       color:    vec4<f32>,
    @location(2) @interpolate(flat) pen: f32,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(3) raw_depth: vec2<f32>,
    // Not 0: the quad draws the halo of its glyph (text_halo.wgsl).
    @location(4) @interpolate(flat) halo: f32,
};

@vertex
fn vs_main(in: VertIn) -> VertOut {
    var out: VertOut;
    // Double-single relative-to-eye, then rotation-only projection.
    let rel = (in.pos - u.eye_high) + (in.pos_low - u.eye_low);
    out.clip_pos = u.view_rot * vec4<f32>(rel, 1.0);
    out.raw_depth = out.clip_pos.zw;
    out.clip_pos = apply_draw_order(out.clip_pos, in.draw_depth);
    if text_in_other_pass(in.draw_depth) {
        out.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    out.uv = in.uv;
    out.color = resolve_bg(in.color, in.bg_rule);
    out.halo = 0.0;
    if draws_halo(in.bg_rule) {
        out.color = vec4<f32>(halo_tone(u.view_tone.z, out.color.rgb), out.color.a);
        out.halo = 1.0;
    }
    out.pen = in.pen;
    return out;
}

// ── Fragment stage ────────────────────────────────────────────────────────────
// The size, in texels, atlas UV coordinates are baked against
// (`sdf_atlas::MAX_ATLAS_PX`).
const ATLAS_EXTENT: f32 = 8192.0;

@fragment
fn fs_main(in: VertOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth) {
        discard;
    }
    let dims = vec2<f32>(textureDimensions(atlas_tex));
    // UV is baked against the atlas's largest size, so a growth leaves
    // every glyph quad valid; the texture is only as large as it has grown.
    let uv = in.uv * ATLAS_EXTENT / dims;
    let uv_dx = dpdx(uv);
    let uv_dy = dpdy(uv);
    let footprint = max(length(uv_dx * dims), length(uv_dy * dims));
    let sd_center = textureSampleLevel(atlas_tex, atlas_samp, uv, 0.0).r;
    let aa = max(fwidth(sd_center), 1e-4);
    var alpha = smoothstep(0.5 - aa, 0.5 + aa, sd_center);

    // How far the pixel lies outside the glyph, in pixels.
    var outside = (0.5 - sd_center) * 2.0 * SPREAD_UNITS * PX_PER_UNIT / max(footprint, 1e-4);

    if footprint > 1.0 && in.pen <= 0.0 {
        // The part of the pixel the glyph covers, from samples across its
        // footprint each with an edge a sample wide: minified filled text
        // keeps its outline's weight (measured: the strongest sample's
        // coverage drew labels about a third heavier at 9 to 16 pixels)
        // and stays crisp instead of fading to a soft grey.
        let samples = 4;
        let edge = aa / f32(samples);
        var cover = 0.0;
        for (var y = 0; y < samples; y += 1) {
            for (var x = 0; x < samples; x += 1) {
                let offset = (vec2<f32>(f32(x), f32(y)) + 0.5) / f32(samples) - 0.5;
                let sd = textureSampleLevel(
                    atlas_tex, atlas_samp, uv + uv_dx * offset.x + uv_dy * offset.y, 0.0
                ).r;
                cover += smoothstep(0.5 - edge, 0.5 + edge, sd);
            }
        }
        alpha = cover / f32(samples * samples);
    }
    if in.pen > 0.0 {
        // Stroke fonts have no width of their own: the centreline draws one
        // pixel wide at full strength at every zoom (the field holds
        // pen - distance, SPREAD_UNITS per half range). Averaging the thin
        // pen band instead left small text faint and soft (#4018).
        let units_per_px = max(footprint, 1e-4) / PX_PER_UNIT;
        // Beyond the field's reach every texel reads as that far, so a pixel
        // wider than the reach is measured against the reach: the saturated
        // field around a glyph then stays empty.
        let px = min(units_per_px, in.pen + SPREAD_UNITS);
        var from_centre = in.pen - (sd_center - 0.5) * 2.0 * SPREAD_UNITS;
        var half_width = max(0.5 * px, CENTRELINE_FLOOR_UNITS);
        // The columns the atlas widened by hold no segments (sdf_atlas).
        let has_segments = uv.x * dims.x < f32(textureDimensions(nearest_tex).x);
        if has_segments && footprint < 1.0 && abs(from_centre) < 2.0 / PX_PER_UNIT {
            // Zoomed in past the atlas the filtered field rounds off the
            // stroke's ridge: it drew a soft line, or a broken one along a
            // slanted stroke (#4909). Measure the strokes themselves.
            from_centre = stroke_distance(uv * dims - 0.5);
            half_width = 0.5 * px;
        }
        alpha = clamp((half_width - abs(from_centre)) / px + 0.5, 0.0, 1.0);
        outside = (abs(from_centre) - half_width) / px;
    }
    if in.halo > 0.5 {
        alpha = halo_cover(outside, footprint, sd_center);
    }
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(in.color.rgb, select(1.0, in.color.a, u.transparency_enable > 0.5) * alpha);
}
