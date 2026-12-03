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
};

@group(0) @binding(0) var<uniform> u: Uniforms;

// ── Bind group 1: the shared glyph atlas ─────────────────────────────────────
@group(1) @binding(0) var atlas_tex: texture_2d<f32>;
@group(1) @binding(1) var atlas_samp: sampler;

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
};

struct VertOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0)       uv:       vec2<f32>,
    @location(1)       color:    vec4<f32>,
    @location(2) @interpolate(flat) pen: f32,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(3) raw_depth: vec2<f32>,
};

@vertex
fn vs_main(in: VertIn) -> VertOut {
    var out: VertOut;
    // Double-single relative-to-eye, then rotation-only projection.
    let rel = (in.pos - u.eye_high) + (in.pos_low - u.eye_low);
    out.clip_pos = u.view_rot * vec4<f32>(rel, 1.0);
    out.raw_depth = out.clip_pos.zw;
    out.clip_pos = apply_draw_order(out.clip_pos, in.draw_depth);
    out.uv = in.uv;
    out.color = in.color;
    out.pen = in.pen;
    return out;
}

// ── Fragment stage ────────────────────────────────────────────────────────────
// The height, in texels, atlas V coordinates are baked against
// (`sdf_atlas::MAX_ATLAS_PX`).
const ATLAS_V_EXTENT: f32 = 8192.0;

@fragment
fn fs_main(in: VertOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth) {
        discard;
    }
    let dims = vec2<f32>(textureDimensions(atlas_tex));
    // V is baked against the atlas's largest height, so a growth leaves
    // every glyph quad valid; the texture is only as tall as it has grown.
    let uv = vec2<f32>(in.uv.x, in.uv.y * ATLAS_V_EXTENT / dims.y);
    let uv_dx = dpdx(uv);
    let uv_dy = dpdy(uv);
    let footprint = max(length(uv_dx * dims), length(uv_dy * dims));
    let sd_center = textureSampleLevel(atlas_tex, atlas_samp, uv, 0.0).r;
    let aa = max(fwidth(sd_center), 1e-4);
    var alpha = smoothstep(0.5 - aa, 0.5 + aa, sd_center);

    if footprint > 1.0 && in.pen <= 0.0 {
        // Average coverage over the pixel footprint so thin strokes survive minification.
        let samples = select(4, 2, footprint <= 4.0);
        var sum = 0.0;
        for (var y = 0; y < samples; y += 1) {
            for (var x = 0; x < samples; x += 1) {
                let offset = (vec2<f32>(f32(x), f32(y)) + 0.5) / f32(samples) - 0.5;
                let sd = textureSampleLevel(
                    atlas_tex, atlas_samp, uv + uv_dx * offset.x + uv_dy * offset.y, 0.0
                ).r;
                sum += smoothstep(0.5 - aa, 0.5 + aa, sd);
            }
        }
        alpha = sum / f32(samples * samples);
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
        let from_centre = in.pen - (sd_center - 0.5) * 2.0 * SPREAD_UNITS;
        let half_width = max(0.5 * px, CENTRELINE_FLOOR_UNITS);
        alpha = clamp((half_width - abs(from_centre)) / px + 0.5, 0.0, 1.0);
    }
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(in.color.rgb, select(1.0, in.color.a, u.transparency_enable > 0.5) * alpha);
}
