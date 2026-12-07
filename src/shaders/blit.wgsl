// blit.wgsl
// Copies the MSAA-resolved texture to the surface target. A full-screen
// NDC quad is drawn; the render pass viewport places it on the visible
// sub-rectangle of the surface, and `u_blit.uv_scale / uv_offset` crops
// the resolve texture to the corresponding portion of the full viewport
// (so a viewport that extends off the canvas still composites correctly
// from the on-surface side).

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct BlitUniforms {
    uv_offset: vec2<f32>,
    uv_scale:  vec2<f32>,
    // x = halo strength (selection highlight opacity), y = halo reach in px,
    // z = opacity of the highlight colour over the objects themselves
    // (SELECTIONEFFECT 0, when there is no halo).
    glow: vec4<f32>,
}

var<private> POSITIONS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
);

// NDC Y is up; texture V is down — flip Y.
var<private> UVS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(1.0, 0.0),
);

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4<f32>(POSITIONS[idx], 0.0, 1.0);
    out.uv = UVS[idx];
    return out;
}

@group(0) @binding(0) var t_resolved: texture_2d<f32>;
@group(0) @binding(1) var s_resolved: sampler;
@group(0) @binding(2) var<uniform> u_blit: BlitUniforms;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * u_blit.uv_scale + u_blit.uv_offset;
    return textureSample(t_resolved, s_resolved, uv);
}

// Hover and selection halo: the highlight overlay holds the highlighted
// objects as a mask (premultiplied, in their highlight colour). Each pixel
// outside it takes the colour of the nearest masked pixel within
// the halo reach (`u_blit.glow.y`), fading with distance; the objects themselves are left as
// the base frame drew them, so their own colour and linetype show.
//
// Two passes find the true distance: `fs_halo_rows` (run only when the mask
// changes) stores per pixel the nearest masked pixel along its row, and
// `fs_glow` (every frame) takes the nearest of those over the column.
// Reach follows the selection highlight extra width, strength the
// selection highlight opacity (both set in Options > Selection).
fn glow_radius() -> i32 {
    return clamp(i32(u_blit.glow.y), 1, 14);
}

// Row pass output: rgb = tint of the nearest masked pixel in the row,
// a = 1 when the pixel itself is the object, else 0.5 * (R + 1 - dx) / (R + 1)
// for the row distance dx to the nearest masked pixel, 0 when none is in reach.
@fragment
fn fs_halo_rows(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = vec2<i32>(in.position.xy);
    let center = textureLoad(t_resolved, p, 0);
    let colour = center.rgb / max(center.a, 1e-4);
    let peak = max(colour.r, max(colour.g, colour.b));
    if center.a > 0.02 && peak > 0.75 {
        return vec4<f32>(colour / peak, 1.0);
    }
    for (var dx = 0; dx <= glow_radius(); dx = dx + 1) {
        for (var side = -1; side <= 1; side = side + 2) {
            let x = p.x + dx * side;
            if x < 0 || x >= size.x {
                continue;
            }
            let tap = textureLoad(t_resolved, vec2<i32>(x, p.y), 0);
            // Highlight colours peak at about 1 in their brightest channel;
            // gaps of dashed lines come at half that. The mask's alpha is the
            // selection highlight opacity (down to 0.1), so a tap counts from
            // the same floor as the centre test: a higher one left a vertical
            // line without a halo at low opacity (#4317).
            let c = tap.rgb / max(tap.a, 1e-4);
            let m = max(c.r, max(c.g, c.b));
            if tap.a > 0.02 && m > 0.05 {
                let reach = f32(glow_radius() + 1);
                return vec4<f32>(c / m, 0.5 * (reach - f32(dx)) / reach);
            }
        }
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_glow(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * u_blit.uv_scale + u_blit.uv_offset;
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    // A pixel the object itself draws is left alone, or takes the
    // highlight colour when there is no halo.
    let own = textureLoad(t_resolved, p, 0);
    if own.a > 0.99 {
        let recolour = clamp(u_blit.glow.z, 0.0, 1.0);
        return vec4<f32>(own.rgb * recolour, recolour);
    }
    if u_blit.glow.x <= 0.0 {
        return vec4<f32>(0.0);
    }
    let reach = f32(glow_radius() + 1);
    var best = 1e9;
    var tint = vec3<f32>(0.0);
    for (var dy = -glow_radius(); dy <= glow_radius(); dy = dy + 1) {
        let y = p.y + dy;
        if y < 0 || y >= size.y {
            continue;
        }
        let row = textureLoad(t_resolved, vec2<i32>(p.x, y), 0);
        if row.a < 0.01 {
            continue;
        }
        let dx = select(round((1.0 - 2.0 * row.a) * reach), 0.0, row.a > 0.99);
        let d2 = dx * dx + f32(dy * dy);
        if d2 < best {
            best = d2;
            tint = row.rgb;
        }
    }
    let fade = clamp(1.0 - (sqrt(best) - 1.0) / f32(glow_radius()), 0.0, 1.0);
    let strength = fade * clamp(u_blit.glow.x, 0.0, 1.0);
    return vec4<f32>(tint * strength, strength);
}
