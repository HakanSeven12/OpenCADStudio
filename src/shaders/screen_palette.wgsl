// The index colours whose screen colour depends on the background, as
// `ocs_model::display::screen_palette` lists them (`ON_LIGHT`): the colour of
// entry `entry` (counted from 1) on a light background, 0-255. The background
// rule of such a colour names its entry, and the colour goes up as it is on a
// dark background, so `resolve_bg` asks here only under a light one.
fn palette_on_light(entry: u32, rgb: vec3<f32>) -> vec3<f32> {
    var out = rgb;
    switch entry {
        case 1u: { out = vec3<f32>(19.0, 38.0, 23.0) / 255.0; }
        case 2u: { out = vec3<f32>(19.0, 38.0, 28.0) / 255.0; }
        case 3u: { out = vec3<f32>(19.0, 38.0, 33.0) / 255.0; }
        case 4u: { out = vec3<f32>(19.0, 38.0, 38.0) / 255.0; }
        case 5u: { out = vec3<f32>(38.0, 66.0, 76.0) / 255.0; }
        case 6u: { out = vec3<f32>(19.0, 33.0, 38.0) / 255.0; }
        case 7u: { out = vec3<f32>(38.0, 57.0, 76.0) / 255.0; }
        case 8u: { out = vec3<f32>(19.0, 28.0, 38.0) / 255.0; }
        case 9u: { out = vec3<f32>(38.0, 47.0, 76.0) / 255.0; }
        case 10u: { out = vec3<f32>(19.0, 23.0, 38.0) / 255.0; }
        case 11u: { out = vec3<f32>(38.0, 38.0, 76.0) / 255.0; }
        case 12u: { out = vec3<f32>(19.0, 19.0, 38.0) / 255.0; }
        case 13u: { out = vec3<f32>(47.0, 38.0, 76.0) / 255.0; }
        case 14u: { out = vec3<f32>(23.0, 19.0, 38.0) / 255.0; }
        case 15u: { out = vec3<f32>(57.0, 38.0, 76.0) / 255.0; }
        case 16u: { out = vec3<f32>(28.0, 19.0, 38.0) / 255.0; }
        case 17u: { out = vec3<f32>(33.0, 19.0, 38.0) / 255.0; }
        case 18u: { out = vec3<f32>(38.0, 19.0, 38.0) / 255.0; }
        case 19u: { out = vec3<f32>(38.0, 19.0, 33.0) / 255.0; }
        case 20u: { out = vec3<f32>(38.0, 19.0, 28.0) / 255.0; }
        case 21u: { out = vec3<f32>(38.0, 19.0, 23.0) / 255.0; }
        case 22u: { out = vec3<f32>(45.0, 45.0, 45.0) / 255.0; }
        case 23u: { out = vec3<f32>(91.0, 91.0, 91.0) / 255.0; }
        case 24u: { out = vec3<f32>(137.0, 137.0, 137.0) / 255.0; }
        case 25u: { out = vec3<f32>(183.0, 183.0, 183.0) / 255.0; }
        case 26u: { out = vec3<f32>(179.0, 179.0, 179.0) / 255.0; }
        default: {}
    }
    return out;
}

// The colour of palette entry `entry` (0 for none) on a background of
// `luminance`. Entry 27 is index 250 (`index_250_for`): black, or its own
// grey (51) on a background darker than half of it, where black would not
// show.
fn palette_for_entry(entry: u32, rgb: vec3<f32>, luminance: f32) -> vec3<f32> {
    if entry == 27u {
        return vec3<f32>(select(0.0, 51.0 / 255.0, luminance < 51.0 / 510.0));
    }
    if entry == 0u || luminance <= 0.5 {
        return rgb;
    }
    return palette_on_light(entry, rgb);
}
