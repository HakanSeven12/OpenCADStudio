// Face3D shader — flat-shaded triangle fill for DXF 3DFACE entities.
//
// Vertex layout (28 bytes):
//   position  [f32; 3]   offset  0   12 B
//   color     [f32; 4]   offset 12   16 B

struct Uniforms {
    viewport_size:       vec2<f32>,
    world_per_pixel:     f32,
    lwdisplay_enable:    f32,
    flat_shade:          f32,
    transparency_enable: f32,
    _pad:                vec2<f32>,
    // Relative-to-eye (double-single): see wire.wgsl.
    view_rot:            mat4x4<f32>,
    eye_high:            vec3<f32>,
    _pad_eh:             f32,
    eye_low:             vec3<f32>,
    _pad_el:             f32,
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

@group(0) @binding(0)
var<uniform> u: Uniforms;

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

struct VertexIn {
    @location(0) position:     vec3<f32>,
    @location(1) color:        vec4<f32>,
    @location(2) draw_depth:   f32,
    @location(3) position_low: vec3<f32>,
    @location(7) bg_rule: f32,
};

struct VertexOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0)       color:    vec4<f32>,
    // Clip z and w before the draw order moved them (draw_order.wgsl).
    @location(1) raw_depth: vec2<f32>,
};

// Draw-order depth bias (see draw_order.wgsl). Signed draw_depth; 0.0 (all 3D
// surface faces — 3DFACE, PolyfaceMesh, PolygonMesh) leaves real depth
// untouched so they occlude against solids; only 2D fills order by rank.

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let rel = (v.position - u.eye_high) + (v.position_low - u.eye_low);
    out.clip_pos = u.view_rot * vec4<f32>(rel, 1.0);
    // A face without a place in the draw order keeps its real depth, so the
    // depth test hides it, sample by sample. `behind_meshes` judges a whole
    // pixel: on the border of a face in front it would leave a part of the
    // pixel that nothing covers.
    let order = v.draw_depth;
    out.raw_depth = select(out.clip_pos.zw, vec2<f32>(0.0), order == 0.0);
    out.clip_pos = apply_draw_order(out.clip_pos, order);
    out.color    = resolve_bg(v.color, v.bg_rule);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if behind_meshes(in.clip_pos, in.raw_depth) {
        discard;
    }
    return vec4<f32>(in.color.rgb, select(1.0, in.color.a, u.transparency_enable > 0.5));
}
