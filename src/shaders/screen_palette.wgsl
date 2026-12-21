// The index colours whose screen colour depends on the background, as
// `ocs_model::display::screen_palette` lists them (`ON_LIGHT`): the colour on a
// dark background, then on a light one, 0-255. Entry i reaches the shaders
// with its green lowered by (i + 1) / 65536, below a display step, which tells
// it from any colour chosen by value.
const PALETTE_ON_DARK = array<vec3<f32>, 26>(
    vec3<f32>(19.0, 88.0, 23.0),
    vec3<f32>(19.0, 88.0, 28.0),
    vec3<f32>(19.0, 88.0, 88.0),
    vec3<f32>(19.0, 88.0, 88.0),
    vec3<f32>(38.0, 66.0, 126.0),
    vec3<f32>(19.0, 88.0, 88.0),
    vec3<f32>(38.0, 57.0, 126.0),
    vec3<f32>(19.0, 28.0, 88.0),
    vec3<f32>(38.0, 47.0, 126.0),
    vec3<f32>(19.0, 23.0, 88.0),
    vec3<f32>(38.0, 38.0, 126.0),
    vec3<f32>(19.0, 19.0, 88.0),
    vec3<f32>(47.0, 38.0, 126.0),
    vec3<f32>(23.0, 19.0, 88.0),
    vec3<f32>(57.0, 38.0, 126.0),
    vec3<f32>(28.0, 19.0, 88.0),
    vec3<f32>(88.0, 19.0, 88.0),
    vec3<f32>(88.0, 19.0, 88.0),
    vec3<f32>(88.0, 19.0, 88.0),
    vec3<f32>(88.0, 19.0, 28.0),
    vec3<f32>(88.0, 19.0, 23.0),
    vec3<f32>(101.0, 101.0, 101.0),
    vec3<f32>(102.0, 102.0, 102.0),
    vec3<f32>(153.0, 153.0, 153.0),
    vec3<f32>(204.0, 204.0, 204.0),
    vec3<f32>(255.0, 255.0, 255.0),
);
const PALETTE_ON_LIGHT = array<vec3<f32>, 26>(
    vec3<f32>(19.0, 38.0, 23.0),
    vec3<f32>(19.0, 38.0, 28.0),
    vec3<f32>(19.0, 38.0, 33.0),
    vec3<f32>(19.0, 38.0, 38.0),
    vec3<f32>(38.0, 66.0, 76.0),
    vec3<f32>(19.0, 33.0, 38.0),
    vec3<f32>(38.0, 57.0, 76.0),
    vec3<f32>(19.0, 28.0, 38.0),
    vec3<f32>(38.0, 47.0, 76.0),
    vec3<f32>(19.0, 23.0, 38.0),
    vec3<f32>(38.0, 38.0, 76.0),
    vec3<f32>(19.0, 19.0, 38.0),
    vec3<f32>(47.0, 38.0, 76.0),
    vec3<f32>(23.0, 19.0, 38.0),
    vec3<f32>(57.0, 38.0, 76.0),
    vec3<f32>(28.0, 19.0, 38.0),
    vec3<f32>(33.0, 19.0, 38.0),
    vec3<f32>(38.0, 19.0, 38.0),
    vec3<f32>(38.0, 19.0, 33.0),
    vec3<f32>(38.0, 19.0, 28.0),
    vec3<f32>(38.0, 19.0, 23.0),
    vec3<f32>(45.0, 45.0, 45.0),
    vec3<f32>(91.0, 91.0, 91.0),
    vec3<f32>(137.0, 137.0, 137.0),
    vec3<f32>(183.0, 183.0, 183.0),
    vec3<f32>(179.0, 179.0, 179.0),
);

fn palette_marked(rgb: vec3<f32>, entry: u32) -> vec3<f32> {
    return vec3<f32>(rgb.x / 255.0, rgb.y / 255.0 - f32(entry + 1u) / 65536.0, rgb.z / 255.0);
}

// An index's marked screen colour moved to a background of `luminance`;
// any other colour as it is. Index 250 (`index_250_for`) is black marked by
// green raised past the 26 entries' marks, or its grey (51) on a background
// darker than half of it.
fn palette_for_bg(rgb: vec3<f32>, luminance: f32) -> vec3<f32> {
    let light = luminance > 0.5;
    let mark_250 = 27.0 / 65536.0;
    let grey_250 = 51.0 / 255.0;
    let is_250 = all(abs(rgb - vec3<f32>(0.0, mark_250, 0.0)) < vec3<f32>(1.0 / 262144.0))
        || all(abs(rgb - vec3<f32>(grey_250, grey_250 + mark_250, grey_250)) < vec3<f32>(1.0 / 262144.0));
    if is_250 {
        let grey = select(0.0, grey_250, luminance < grey_250 * 0.5);
        return vec3<f32>(grey, grey + mark_250, grey);
    }
    var on_dark = PALETTE_ON_DARK;
    var on_light = PALETTE_ON_LIGHT;
    for (var entry = 0u; entry < 26u; entry = entry + 1u) {
        let source = palette_marked(select(on_light[entry], on_dark[entry], light), entry);
        if all(abs(rgb - source) < vec3<f32>(1.0 / 262144.0)) {
            return palette_marked(select(on_dark[entry], on_light[entry], light), entry);
        }
    }
    return rgb;
}
