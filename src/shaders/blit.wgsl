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
// outside it takes the colour of the nearest masked pixel within the halo
// reach (`u_blit.glow.y`, in full-resolution pixels), fading with distance;
// the objects themselves are left as the base frame drew them, so their own
// colour and linetype show.
//
// The halo is soft, so it is found at half resolution, and only when the
// mask changes: `fs_halo_down` halves the mask, `fs_halo_rows` stores per
// pixel the nearest masked pixel along its row, and `fs_halo_bake` takes the
// nearest of those over the column into the halo texture. Every frame,
// `fs_glow` reads one mask pixel and one filtered halo sample.
// The halo texture holds the distance, not the fade: filtered, the distance
// follows the full-resolution pixels, so each pixel of reach counts.
// Reach follows the selection highlight extra width, strength the
// selection highlight opacity (both set in Options > Selection).
fn glow_radius() -> i32 {
    return clamp(i32(u_blit.glow.y), 1, 14);
}

// The search radius in half-resolution pixels. A pixel with nothing masked
// that near, and the pixels beside it, lie where the fade is zero.
fn half_radius() -> i32 {
    return (glow_radius() + 3) / 2;
}

// Highlight colours peak at about 1 in their brightest channel; gaps of
// dashed lines come at half that. The mask's alpha is the selection
// highlight opacity (down to 0.1), so a pixel counts as masked from the same
// low floor as an object pixel: a higher one left a vertical line without a
// halo at low opacity (#4317).
fn unpremultiplied(c: vec4<f32>) -> vec3<f32> {
    return c.rgb / max(c.a, 1e-4);
}

fn peak(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

fn is_object(c: vec4<f32>) -> bool {
    return c.a > 0.02 && peak(unpremultiplied(c)) > 0.75;
}

fn is_masked(c: vec4<f32>) -> bool {
    return c.a > 0.02 && peak(unpremultiplied(c)) > 0.05;
}

// Half-size mask: each pixel keeps the strongest of its four (object over
// masked, then the most opaque), so a one-pixel line is not lost.
@fragment
fn fs_halo_down(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let base = vec2<i32>(in.position.xy) * 2;
    var best = vec4<f32>(0.0);
    var best_rank = 0;
    for (var i = 0; i < 4; i = i + 1) {
        let p = min(base + vec2<i32>(i & 1, i >> 1u), size - 1);
        let tap = textureLoad(t_resolved, p, 0);
        let rank = select(select(0, 1, is_masked(tap)), 2, is_object(tap));
        if rank > best_rank || (rank > 0 && rank == best_rank && tap.a > best.a) {
            best_rank = rank;
            best = tap;
        }
    }
    return best;
}

// Row pass output: rgb = tint of the nearest masked pixel in the row,
// a = 1 when the pixel itself is the object, else 0.5 * (R + 1 - dx) / (R + 1)
// for the row distance dx to the nearest masked pixel, 0 when none is in reach.
@fragment
fn fs_halo_rows(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = vec2<i32>(in.position.xy);
    let center = textureLoad(t_resolved, p, 0);
    if is_object(center) {
        let colour = unpremultiplied(center);
        return vec4<f32>(colour / peak(colour), 1.0);
    }
    let radius = half_radius();
    for (var dx = 0; dx <= radius; dx = dx + 1) {
        for (var side = -1; side <= 1; side = side + 2) {
            let x = p.x + dx * side;
            if x < 0 || x >= size.x {
                continue;
            }
            let tap = textureLoad(t_resolved, vec2<i32>(x, p.y), 0);
            if is_masked(tap) {
                let c = unpremultiplied(tap);
                let reach = f32(radius + 1);
                return vec4<f32>(c / peak(c), 0.5 * (reach - f32(dx)) / reach);
            }
        }
    }
    return vec4<f32>(0.0);
}

// The halo at half resolution: the tint of the nearest masked pixel, and in
// alpha its distance in half pixels over `half_radius() + 1` (1 when none is
// in reach). A pixel that holds part of an object is at distance 0.
@fragment
fn fs_halo_bake(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = vec2<i32>(in.position.xy);
    let radius = half_radius();
    let reach = f32(radius + 1);
    var best = 1e9;
    var tint = vec3<f32>(0.0);
    for (var dy = -radius; dy <= radius; dy = dy + 1) {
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
    if best > 1e8 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return vec4<f32>(tint, clamp(sqrt(best) / reach, 0.0, 1.0));
}

// The full-resolution highlight mask, read by the composite.
@group(0) @binding(3) var t_mask: texture_2d<f32>;

// Composite, every frame: `t_resolved` is the half-resolution halo and
// `s_resolved` filters it. A pixel the object itself draws is left alone,
// or takes the highlight colour when there is no halo.
@fragment
fn fs_glow(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * u_blit.uv_scale + u_blit.uv_offset;
    let size = vec2<i32>(textureDimensions(t_mask));
    let p = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let own = textureLoad(t_mask, p, 0);
    if is_object(own) {
        let colour = unpremultiplied(own);
        let recolour = clamp(u_blit.glow.z, 0.0, 1.0);
        return vec4<f32>(colour / peak(colour) * recolour, recolour);
    }
    if u_blit.glow.x <= 0.0 {
        return vec4<f32>(0.0);
    }
    // Explicit level: this sample follows a non-uniform branch.
    let halo = textureSampleLevel(t_resolved, s_resolved, uv, 0.0);
    // Back to full-resolution pixels. Half pixels are measured from their
    // centres, half a full pixel inside the masked pixel nearest this one.
    let distance = 2.0 * halo.a * f32(half_radius() + 1) + 0.5;
    let fade = clamp(1.0 - (distance - 1.0) / f32(glow_radius()), 0.0, 1.0);
    return vec4<f32>(halo.rgb * fade, fade) * clamp(u_blit.glow.x, 0.0, 1.0);
}
