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
    // The plain colour the frame is cleared to, w = 1 when there is one: the
    // halo stays behind anything else the frame draws.
    backdrop: vec4<f32>,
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
// objects as a mask (premultiplied, in their highlight colour, anti-aliased).
// Each pixel outside it takes the colour of the nearest masked pixel within
// the halo reach (`u_blit.glow.y`, in pixels) and a strength from its
// distance to the mask's edge; the objects themselves are left as the base
// frame drew them, so their own colour and linetype show.
//
// The halo is found at full size, and only when the mask changes:
// `fs_halo_rows` stores per pixel the nearest masked pixel along its row,
// and `fs_halo_bake` takes the nearest of those over the column. A masked
// pixel's coverage (its alpha) places the edge inside it, so the distance
// moves smoothly with the object instead of in whole pixels: a slanted line
// gets a halo with straight, anti-aliased edges. Every frame, `fs_glow`
// reads one mask pixel and one halo pixel.
// Reach follows the selection halo width and extra width, strength the
// selection highlight opacity (all set in Options > Selection).
fn glow_radius() -> i32 {
    return clamp(i32(u_blit.glow.y), 1, 14);
}

// How far the passes look for a masked pixel: one beyond the reach, where
// the halo's soft outer edge ends.
fn search_radius() -> i32 {
    return glow_radius() + 1;
}

// Highlight colours peak at about 1 in their brightest channel; gaps of
// dashed lines come at half that. The mask's alpha is the pixel's coverage,
// so a pixel counts as masked from a low floor: a higher one left a vertical
// line without a halo at low opacity (#4317).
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

// How far the object's edge lies beyond the centre of an edge pixel with
// coverage `c`, seen along `v` (from that pixel towards the one measuring):
// a straight edge across the pixel, square to `v`, that leaves the pixel `c`
// covered (Gustavson's anti-aliased distance transform). Half a pixel for a
// full pixel seen straight on, nothing for a half covered one.
fn edge_offset(v: vec2<f32>, c: f32) -> f32 {
    let a = clamp(c, 0.0, 1.0);
    let len = length(v);
    if len < 1e-4 || v.x == 0.0 || v.y == 0.0 {
        return 0.5 - a;
    }
    var g = abs(v) / len;
    if g.x < g.y {
        g = g.yx;
    }
    let a1 = 0.5 * g.y / g.x;
    if a < a1 {
        return 0.5 * (g.x + g.y) - sqrt(2.0 * g.x * g.y * a);
    }
    if a < 1.0 - a1 {
        return (0.5 - a) * g.x;
    }
    return -0.5 * (g.x + g.y) + sqrt(2.0 * g.x * g.y * (1.0 - a));
}

// A masked pixel on the edge of the mask: partly covered, or beside a pixel
// with nothing masked. The distance is measured to these only; a pixel
// inside the object is always farther than the edge in front of it.
fn is_edge(p: vec2<i32>, size: vec2<i32>, tap: vec4<f32>) -> bool {
    if tap.a < 0.99 {
        return true;
    }
    let sides = array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1));
    for (var i = 0; i < 4; i = i + 1) {
        let q = p + sides[i];
        if any(q < vec2<i32>(0)) || any(q >= size) {
            return true;
        }
        if !is_masked(textureLoad(t_resolved, q, 0)) {
            return true;
        }
    }
    return false;
}

// Binding 3 holds tile occupancy during the distance passes, then the
// full-resolution highlight mask during the composite.
@group(0) @binding(3) var t_mask: texture_2d<f32>;

// One fragment per 16x16 mask tile. Each linear sample covers four
// pixels. Any coverage keeps the tile, including subpixel strokes.
@fragment
fn fs_halo_tiles(in: VertexOutput) -> @location(0) vec4<f32> {
    let origin = floor(in.position.xy) * 16.0;
    let size = vec2<f32>(textureDimensions(t_resolved));
    for (var y = 1; y < 16; y += 2) {
        for (var x = 1; x < 16; x += 2) {
            let uv = (origin + vec2<f32>(f32(x), f32(y))) / size;
            if textureSampleLevel(t_resolved, s_resolved, uv, 0.0).a > 0.0 {
                return vec4<f32>(1.0);
            }
        }
    }
    return vec4<f32>(0.0);
}

// The search reaches at most 15 pixels. Four bilinear samples cover
// the tile and its eight neighbours, including the diagonal corners.
fn empty_neighbourhood(p: vec2<i32>) -> bool {
    let tile = vec2<f32>(p / 16);
    let size = vec2<f32>(textureDimensions(t_mask));
    let a = textureSampleLevel(t_mask, s_resolved, tile / size, 0.0).r;
    let b = textureSampleLevel(t_mask, s_resolved, (tile + vec2<f32>(1, 0)) / size, 0.0).r;
    let c = textureSampleLevel(t_mask, s_resolved, (tile + vec2<f32>(0, 1)) / size, 0.0).r;
    let d = textureSampleLevel(t_mask, s_resolved, (tile + vec2<f32>(1, 1)) / size, 0.0).r;
    return a + b + c + d == 0.0;
}

// Row pass output: rgb = tint of the nearest edge pixel in the row (its
// colour over its brightest channel), a = (|dx| * 16 + coverage * 15) / 255
// for its row distance dx (at most 15) and coverage; all zero when no edge
// pixel is in reach. Nearest by centre, as the column pass needs; of two
// as near, the one whose edge is nearer.
@fragment
fn fs_halo_rows(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = vec2<i32>(in.position.xy);
    if empty_neighbourhood(p) {
        return vec4<f32>(0.0);
    }
    let radius = search_radius();
    var best_dx = radius + 1;
    var best_d = 1e9;
    var out = vec4<f32>(0.0);
    for (var dx = -radius; dx <= radius; dx = dx + 1) {
        let q = vec2<i32>(p.x + dx, p.y);
        if q.x < 0 || q.x >= size.x || abs(dx) > best_dx {
            continue;
        }
        let tap = textureLoad(t_resolved, q, 0);
        if !is_masked(tap) || !is_edge(q, size, tap) {
            continue;
        }
        let coverage = clamp(tap.a, 0.0, 1.0);
        let d = f32(abs(dx)) + 0.5 - coverage;
        if abs(dx) < best_dx || d < best_d {
            best_dx = abs(dx);
            best_d = d;
            let c = unpremultiplied(tap);
            let code = f32(abs(dx) * 16) + round(coverage * 15.0);
            out = vec4<f32>(c / peak(c), code / 255.0);
        }
    }
    return out;
}

// The halo: the tint of the edge pixel whose edge is nearest, and in alpha
// the distance to that edge over `glow_radius() + 2` (1 when none is in
// reach). Distances are in pixels with sub-pixel steps.
@fragment
fn fs_halo_bake(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_resolved));
    let p = vec2<i32>(in.position.xy);
    if empty_neighbourhood(p) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let radius = search_radius();
    var best = 1e9;
    var tint = vec3<f32>(0.0);
    for (var dy = -radius; dy <= radius; dy = dy + 1) {
        let y = p.y + dy;
        if y < 0 || y >= size.y {
            continue;
        }
        let row = textureLoad(t_resolved, vec2<i32>(p.x, y), 0);
        if peak(row.rgb) < 0.01 {
            continue;
        }
        let code = i32(round(row.a * 255.0));
        let v = vec2<f32>(f32(code / 16), f32(dy));
        let coverage = f32(code % 16) / 15.0;
        let d = length(v) + edge_offset(v, coverage);
        if d < best {
            best = d;
            tint = row.rgb;
        }
    }
    if best > 1e8 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return vec4<f32>(tint, clamp(best / f32(glow_radius() + 2), 0.0, 1.0));
}

// The frame the halo is laid over.
@group(0) @binding(4) var t_frame: texture_2d<f32>;

// How much of a pixel the frame draws something other than its plain
// background: 0 on bare background, 1 on another object.
fn drawn_over(p: vec2<i32>) -> f32 {
    if u_blit.backdrop.w < 0.5 {
        return 0.0;
    }
    let size = vec2<i32>(textureDimensions(t_frame));
    let frame = textureLoad(t_frame, clamp(p, vec2<i32>(0), size - 1), 0).rgb;
    let diff = abs(frame - u_blit.backdrop.rgb);
    return smoothstep(0.02, 0.12, max(max(diff.r, diff.g), diff.b));
}

// Composite, every frame: `t_resolved` is the halo. The halo is at full
// strength for the first pixel beside the object, so the object looks a
// little thicker, then fades smoothly to a quarter of that and ends in a soft
// edge about a pixel and a half wide at the reach. It is laid only over bare
// background, so another object drawn beside or over the highlighted one
// keeps its own colour. Where the object itself covers
// a pixel the halo gives way by that coverage, so it meets the object's own
// anti-aliased edge without a stair step; there the object is left as the
// frame drew it, or takes the highlight colour by the same coverage.
@fragment
fn fs_glow(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * u_blit.uv_scale + u_blit.uv_offset;
    let size = vec2<i32>(textureDimensions(t_mask));
    let p = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let own = textureLoad(t_mask, p, 0);
    var cover = 0.0;
    var object = vec4<f32>(0.0);
    if is_object(own) {
        cover = clamp(own.a, 0.0, 1.0);
        let colour = unpremultiplied(own);
        let recolour = clamp(u_blit.glow.z, 0.0, 1.0);
        object = vec4<f32>(colour / peak(colour) * recolour, recolour);
    }
    var glow = vec4<f32>(0.0);
    if u_blit.glow.x > 0.0 && cover < 1.0 {
        let halo = textureLoad(t_resolved, p, 0);
        let reach = f32(glow_radius());
        let distance = max(halo.a * (reach + 2.0), 0.0);
        let body = mix(1.0, 0.25, smoothstep(1.0, reach, distance));
        let edge = 1.0 - smoothstep(reach - 1.0, reach + 0.5, distance);
        let fade = body * edge;
        // Off the object, the halo stays behind what else the frame draws.
        let behind = select(1.0 - drawn_over(p), 1.0, cover > 0.0);
        glow = vec4<f32>(halo.rgb * fade, fade) * clamp(u_blit.glow.x, 0.0, 1.0) * behind;
    }
    return mix(glow, object, cover);
}
