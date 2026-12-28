// The halo of a text on a layer a plugin asked it for: the background's colour
// around the letters, so that they read over an image and over the lines they
// cross. Background rule bit 3 marks the quads that draw it.
const HALO_PX: f32 = 2.0;
const HALO_STRENGTH: f32 = 0.8;
// Atlas texels in one pixel: a capital (9 units of 6 texels) about 9 pixels
// tall keeps the whole halo, one of 6 pixels none. Text too small to read
// would only turn into specks.
const HALO_FULL_TEXELS: f32 = 6.0;
const HALO_GONE_TEXELS: f32 = 9.0;

fn draws_halo(rule_value: f32) -> bool {
    return (u32(rule_value) & 8u) != 0u;
}

// The background's colour as `pack_adapt_bg` packs it, or the opposite tone
// around a text of about that colour.
fn halo_tone(packed_bg: f32, text: vec3<f32>) -> vec3<f32> {
    let p = max(u32(packed_bg), 1u) - 1u;
    let bg = vec3<f32>(f32((p >> 16u) & 255u), f32((p >> 8u) & 255u), f32(p & 255u)) / 255.0;
    if any(abs(text - bg) > vec3<f32>(0.1)) {
        return bg;
    }
    return vec3<f32>(select(1.0, 0.0, dot(bg, vec3<f32>(0.299, 0.587, 0.114)) > 0.5));
}

// How strong the halo is `outside` pixels from the edge of its glyph, where
// `field` is the glyph's distance field: 0 says it ended before that pixel.
fn halo_cover(outside: f32, texels_per_px: f32, field: f32) -> f32 {
    let readable = 1.0 - smoothstep(HALO_FULL_TEXELS, HALO_GONE_TEXELS, texels_per_px);
    return HALO_STRENGTH * readable * clamp(HALO_PX + 0.5 - outside, 0.0, 1.0) * step(1e-3, field);
}
