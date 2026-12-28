//! The colours an index colour (ACI) is drawn in on screen.
//!
//! An index's RGB ([`aci_to_rgb`]) is what its properties show; a plot without
//! a plot style prints a lighter shade of it ([`plot_shade`]). The screen draws the indices from the
//! DXF display palette instead, [`SCREEN`]: darker shades for most hues
//! (index 12 is 165,0,0, not 204,0,0) and another grey ramp (250-255 run
//! 0, 101, 102, 153, 204, 255, not 51 to 255).
//!
//! The background changes some of them, as it turns colour 7 black on a light
//! sheet: on a light background the greys 251-255 darken (255 to 179, so it
//! still shows on white paper) and the dark blues and purples ending in 9 lose
//! the lift that keeps them visible on a dark one ([`ON_LIGHT`]).
//!
//! Those entries reach the background adaptation (`adapt_to_bg`) with a mark:
//! their green is lowered by `(entry + 1) * MARK`, a tenth of a display step
//! at most. A colour chosen by value is a whole number of steps, so the mark
//! tells an index's screen colour from the same RGB chosen as a true colour,
//! and the entries that share a colour (129, 139, 149) from each other.
//!
//! The darker shades of a hue (12 to 19, 22 to 29 and so on) carry a mark in
//! blue instead, so that a plot knows them wherever they turn up: in one word
//! of a text, say, whose other words have another colour ([`plot_index`]).
//!
//! The shaders do not read the mark. The background rule of a marked colour
//! names its entry ([`entry_on_dark`]), and `resolve_bg` takes the colour for
//! a light background from `src/shaders/screen_palette.wgsl` by that number.

use document::types::aci_to_rgb;

/// Pure white and pure black are what the background adaptation swaps, and
/// only colour 7 may be swapped. A colour chosen as-is (255,255,255 used as a
/// white mask on a light sheet, say) is kept a hair off them so it is drawn
/// exactly as authored; the difference is below one display step.
pub fn authored_rgb(rgb: [f32; 3]) -> [f32; 3] {
    const OFF: f32 = 1.0 / 1024.0;
    if rgb == [1.0; 3] {
        [1.0 - OFF; 3]
    } else if rgb == [0.0; 3] {
        [OFF; 3]
    } else {
        rgb
    }
}

/// True for a colour [`authored_rgb`] moved off pure white.
pub fn is_authored_white(rgb: [f32; 3]) -> bool {
    rgb == authored_rgb([1.0; 3])
}

/// What a mark lowers green by, per entry of [`ON_LIGHT`].
pub const MARK: f32 = 1.0 / 65536.0;

/// The screen colour of each index on a dark background, 0-255. Index 0 is
/// unused.
///
/// These are the values of `DXF_DEFAULT_COLORS` in ezdxf (`ezdxf/colors.py`,
/// MIT), all 255 of them. They were checked against screen captures of a
/// drawing with one filled square per index on a dark model background,
/// sampled at the centre of each square.
pub const SCREEN: [[u8; 3]; 256] = [
    [0, 0, 0],
    [255, 0, 0],
    [255, 255, 0],
    [0, 255, 0],
    [0, 255, 255],
    [0, 0, 255],
    [255, 0, 255],
    [255, 255, 255],
    [128, 128, 128],
    [192, 192, 192],
    [255, 0, 0],
    [255, 127, 127],
    [165, 0, 0],
    [165, 82, 82],
    [127, 0, 0],
    [127, 63, 63],
    [76, 0, 0],
    [76, 38, 38],
    [38, 0, 0],
    [38, 19, 19],
    [255, 63, 0],
    [255, 159, 127],
    [165, 41, 0],
    [165, 103, 82],
    [127, 31, 0],
    [127, 79, 63],
    [76, 19, 0],
    [76, 47, 38],
    [38, 9, 0],
    [38, 23, 19],
    [255, 127, 0],
    [255, 191, 127],
    [165, 82, 0],
    [165, 124, 82],
    [127, 63, 0],
    [127, 95, 63],
    [76, 38, 0],
    [76, 57, 38],
    [38, 19, 0],
    [38, 28, 19],
    [255, 191, 0],
    [255, 223, 127],
    [165, 124, 0],
    [165, 145, 82],
    [127, 95, 0],
    [127, 111, 63],
    [76, 57, 0],
    [76, 66, 38],
    [38, 28, 0],
    [38, 33, 19],
    [255, 255, 0],
    [255, 255, 127],
    [165, 165, 0],
    [165, 165, 82],
    [127, 127, 0],
    [127, 127, 63],
    [76, 76, 0],
    [76, 76, 38],
    [38, 38, 0],
    [38, 38, 19],
    [191, 255, 0],
    [223, 255, 127],
    [124, 165, 0],
    [145, 165, 82],
    [95, 127, 0],
    [111, 127, 63],
    [57, 76, 0],
    [66, 76, 38],
    [28, 38, 0],
    [33, 38, 19],
    [127, 255, 0],
    [191, 255, 127],
    [82, 165, 0],
    [124, 165, 82],
    [63, 127, 0],
    [95, 127, 63],
    [38, 76, 0],
    [57, 76, 38],
    [19, 38, 0],
    [28, 38, 19],
    [63, 255, 0],
    [159, 255, 127],
    [41, 165, 0],
    [103, 165, 82],
    [31, 127, 0],
    [79, 127, 63],
    [19, 76, 0],
    [47, 76, 38],
    [9, 38, 0],
    [23, 38, 19],
    [0, 255, 0],
    [127, 255, 127],
    [0, 165, 0],
    [82, 165, 82],
    [0, 127, 0],
    [63, 127, 63],
    [0, 76, 0],
    [38, 76, 38],
    [0, 38, 0],
    [19, 38, 19],
    [0, 255, 63],
    [127, 255, 159],
    [0, 165, 41],
    [82, 165, 103],
    [0, 127, 31],
    [63, 127, 79],
    [0, 76, 19],
    [38, 76, 47],
    [0, 38, 9],
    [19, 88, 23],
    [0, 255, 127],
    [127, 255, 191],
    [0, 165, 82],
    [82, 165, 124],
    [0, 127, 63],
    [63, 127, 95],
    [0, 76, 38],
    [38, 76, 57],
    [0, 38, 19],
    [19, 88, 28],
    [0, 255, 191],
    [127, 255, 223],
    [0, 165, 124],
    [82, 165, 145],
    [0, 127, 95],
    [63, 127, 111],
    [0, 76, 57],
    [38, 76, 66],
    [0, 38, 28],
    [19, 88, 88],
    [0, 255, 255],
    [127, 255, 255],
    [0, 165, 165],
    [82, 165, 165],
    [0, 127, 127],
    [63, 127, 127],
    [0, 76, 76],
    [38, 76, 76],
    [0, 38, 38],
    [19, 88, 88],
    [0, 191, 255],
    [127, 223, 255],
    [0, 124, 165],
    [82, 145, 165],
    [0, 95, 127],
    [63, 111, 127],
    [0, 57, 76],
    [38, 66, 126],
    [0, 28, 38],
    [19, 88, 88],
    [0, 127, 255],
    [127, 191, 255],
    [0, 82, 165],
    [82, 124, 165],
    [0, 63, 127],
    [63, 95, 127],
    [0, 38, 76],
    [38, 57, 126],
    [0, 19, 38],
    [19, 28, 88],
    [0, 63, 255],
    [127, 159, 255],
    [0, 41, 165],
    [82, 103, 165],
    [0, 31, 127],
    [63, 79, 127],
    [0, 19, 76],
    [38, 47, 126],
    [0, 9, 38],
    [19, 23, 88],
    [0, 0, 255],
    [127, 127, 255],
    [0, 0, 165],
    [82, 82, 165],
    [0, 0, 127],
    [63, 63, 127],
    [0, 0, 76],
    [38, 38, 126],
    [0, 0, 38],
    [19, 19, 88],
    [63, 0, 255],
    [159, 127, 255],
    [41, 0, 165],
    [103, 82, 165],
    [31, 0, 127],
    [79, 63, 127],
    [19, 0, 76],
    [47, 38, 126],
    [9, 0, 38],
    [23, 19, 88],
    [127, 0, 255],
    [191, 127, 255],
    [82, 0, 165],
    [124, 82, 165],
    [63, 0, 127],
    [95, 63, 127],
    [38, 0, 76],
    [57, 38, 126],
    [19, 0, 38],
    [28, 19, 88],
    [191, 0, 255],
    [223, 127, 255],
    [124, 0, 165],
    [145, 82, 165],
    [95, 0, 127],
    [111, 63, 127],
    [57, 0, 76],
    [66, 38, 76],
    [28, 0, 38],
    [88, 19, 88],
    [255, 0, 255],
    [255, 127, 255],
    [165, 0, 165],
    [165, 82, 165],
    [127, 0, 127],
    [127, 63, 127],
    [76, 0, 76],
    [76, 38, 76],
    [38, 0, 38],
    [88, 19, 88],
    [255, 0, 191],
    [255, 127, 223],
    [165, 0, 124],
    [165, 82, 145],
    [127, 0, 95],
    [127, 63, 111],
    [76, 0, 57],
    [76, 38, 66],
    [38, 0, 28],
    [88, 19, 88],
    [255, 0, 127],
    [255, 127, 191],
    [165, 0, 82],
    [165, 82, 124],
    [127, 0, 63],
    [127, 63, 95],
    [76, 0, 38],
    [76, 38, 57],
    [38, 0, 19],
    [88, 19, 28],
    [255, 0, 63],
    [255, 127, 159],
    [165, 0, 41],
    [165, 82, 103],
    [127, 0, 31],
    [127, 63, 79],
    [76, 0, 19],
    [76, 38, 47],
    [38, 0, 9],
    [88, 19, 23],
    [0, 0, 0],
    [101, 101, 101],
    [102, 102, 102],
    [153, 153, 153],
    [204, 204, 204],
    [255, 255, 255],
];

/// The indices drawn in another colour on a light background, besides 7,
/// with that colour.
///
/// These are the entries where `DXF_DEFAULT_PAPERSPACE_COLORS` in ezdxf
/// (`ezdxf/colors.py`) differs from `DXF_DEFAULT_COLORS`, but 7, which the
/// background adaptation already turns black. They were checked the same way
/// as [`SCREEN`], on a white sheet. 255 ends darker than 254 there: white
/// paper would hide it otherwise.
pub const ON_LIGHT: [(u8, [u8; 3]); 26] = [
    (109, [19, 38, 23]),
    (119, [19, 38, 28]),
    (129, [19, 38, 33]),
    (139, [19, 38, 38]),
    (147, [38, 66, 76]),
    (149, [19, 33, 38]),
    (157, [38, 57, 76]),
    (159, [19, 28, 38]),
    (167, [38, 47, 76]),
    (169, [19, 23, 38]),
    (177, [38, 38, 76]),
    (179, [19, 19, 38]),
    (187, [47, 38, 76]),
    (189, [23, 19, 38]),
    (197, [57, 38, 76]),
    (199, [28, 19, 38]),
    (209, [33, 19, 38]),
    (219, [38, 19, 38]),
    (229, [38, 19, 33]),
    (239, [38, 19, 28]),
    (249, [38, 19, 23]),
    (251, [45, 45, 45]),
    (252, [91, 91, 91]),
    (253, [137, 137, 137]),
    (254, [183, 183, 183]),
    (255, [179, 179, 179]),
];

/// `rgb` with blue moved off its whole step, toward the middle: the mark of a
/// darker shade the background leaves alone.
fn shade_marked(rgb: [u8; 3]) -> [f32; 3] {
    let blue = rgb[2] as f32 / 255.0;
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        if rgb[2] < 128 { blue + MARK } else { blue - MARK },
    ]
}

/// True when blue sits off a whole display step, as [`shade_marked`] puts it.
fn blue_off_step(rgb: [f32; 3]) -> bool {
    let steps = rgb[2] * 255.0;
    (steps - steps.round()).abs() > 0.002
}

/// True for the darker shades of a hue: all but the first two of each ten.
fn is_darker_shade(index: u8) -> bool {
    (10..250).contains(&index) && index % 10 >= 2
}

fn entry(index: u8) -> Option<usize> {
    ON_LIGHT.iter().position(|(i, _)| *i == index)
}

/// True when green sits off a whole display step, as only a mark puts it: the
/// quick test that spares every other colour the table walk.
fn off_step(rgb: [f32; 3]) -> bool {
    let steps = rgb[1] * 255.0;
    (steps - steps.round()).abs() > 0.002
}

fn marked(rgb: [u8; 3], entry: usize) -> [f32; 3] {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0 - (entry + 1) as f32 * MARK,
        rgb[2] as f32 / 255.0,
    ]
}

/// Index 250's grey, its own RGB (51,51,51): what it draws in on a background
/// so dark that the screen palette's black would vanish on it.
const GREY_250: f32 = 51.0 / 255.0;

/// Index 250 as drawn in `grey`, marked by green raised a hair (it cannot be
/// lowered off black), past every [`ON_LIGHT`] entry's mark.
fn marked_250(grey: f32) -> [f32; 3] {
    [grey, grey + (ON_LIGHT.len() + 1) as f32 * MARK, grey]
}

/// Index 250 moved to a background of luminance `lum` (0-1), for a colour
/// that is index 250's screen colour; `None` for any other colour. It draws
/// black, as the screen palette has it for the default dark background and
/// for a light one, or its own grey when that stands further from the
/// background: on black, black would not show at all (#4793).
pub fn index_250_for(rgb: [f32; 3], lum: f32) -> Option<[f32; 3]> {
    if rgb != marked_250(0.0) && rgb != marked_250(GREY_250) {
        return None;
    }
    Some(marked_250(if lum < GREY_250 * 0.5 { GREY_250 } else { 0.0 }))
}

/// The colour `index` draws in on a dark background, marked when the
/// background changes it. Colour 7 is pure white, which the adaptation turns
/// black on a light background; index 250 is black, marked so that a
/// background darker than its own grey draws it in that grey instead.
pub fn screen_rgb(index: u8) -> [f32; 3] {
    if index == 7 {
        return [1.0; 3];
    }
    if index == 250 {
        return marked_250(0.0);
    }
    let rgb = SCREEN[index as usize];
    match entry(index) {
        Some(entry) => marked(rgb, entry),
        None if is_darker_shade(index) => shade_marked(rgb),
        None => authored_rgb([
            rgb[0] as f32 / 255.0,
            rgb[1] as f32 / 255.0,
            rgb[2] as f32 / 255.0,
        ]),
    }
}

/// The colour `index` draws in on a light background, colour 7 aside.
pub fn screen_rgb_on_light(index: u8) -> [f32; 3] {
    match entry(index) {
        Some(entry) => marked(ON_LIGHT[entry].1, entry),
        None => screen_rgb(index),
    }
}

/// An index's screen colour moved to a light or a dark background, for a
/// colour that is one; `None` for any other colour.
pub fn for_background(rgb: [f32; 3], light: bool) -> Option<[f32; 3]> {
    if !off_step(rgb) {
        return None;
    }
    ON_LIGHT
        .iter()
        .enumerate()
        .find_map(|(entry, (index, on_light))| {
            let dark = marked(SCREEN[*index as usize], entry);
            let lit = marked(*on_light, entry);
            if light && rgb == dark {
                Some(lit)
            } else if !light && rgb == lit {
                Some(dark)
            } else {
                None
            }
        })
}

/// The [`ON_LIGHT`] entry `rgb` is the marked screen colour of, on either
/// background, with that entry's marked colour on a dark one. Index 250, in
/// black or its grey, is the entry after the last ([`index_250_for`]).
pub fn entry_on_dark(rgb: [f32; 3]) -> Option<(usize, [f32; 3])> {
    if index_250_for(rgb, 0.0).is_some() {
        return Some((ON_LIGHT.len(), marked_250(0.0)));
    }
    if !off_step(rgb) {
        return None;
    }
    ON_LIGHT
        .iter()
        .enumerate()
        .find_map(|(entry, (index, on_light))| {
            let dark = marked(SCREEN[*index as usize], entry);
            (rgb == dark || rgb == marked(*on_light, entry)).then_some((entry, dark))
        })
}

/// True for a colour the background changes: an index's marked screen
/// colour, on either background.
pub fn is_marked(rgb: [f32; 3]) -> bool {
    entry_on_dark(rgb).is_some()
}

/// The colour a plot without a plot style prints `index` in, 0-255.
///
/// The hues keep the hue and the tint of the index's own RGB in lighter
/// shades: the five levels are 255, 221, 184, 149 and 89 where the RGB has
/// 255, 204, 153, 127 and 76. The greys 250-254 run from 84 to 219. These are
/// the colours other CAD programs write to a plot. The remaining indices print
/// their own RGB.
pub fn plot_shade(index: u8) -> Option<[u8; 3]> {
    match index {
        10..=249 => {
            let level = [255u16, 221, 184, 149, 89][(index % 10 / 2) as usize];
            // The hue in quarters of a sixth of the colour circle.
            let step = index / 10 - 1;
            let (up, down) = (u16::from(step % 4), 4 - u16::from(step % 4));
            let hue = match step / 4 {
                0 => [4, up, 0],
                1 => [down, 4, 0],
                2 => [0, 4, up],
                3 => [0, down, 4],
                4 => [up, 0, 4],
                _ => [4, 0, down],
            };
            // An odd index is halfway between its hue and white.
            let eighths = |quarters: u16| if index % 2 == 1 { 4 + quarters } else { 2 * quarters };
            Some(hue.map(|quarters| (level * eighths(quarters) / 8) as u8))
        }
        250 => Some([84; 3]),
        251 => Some([118; 3]),
        252 => Some([152; 3]),
        253 => Some([186; 3]),
        254 => Some([219; 3]),
        _ => aci_to_rgb(index).map(|(r, g, b)| [r, g, b]),
    }
}

/// The index `rgb` is the screen colour of, on either background: `index`, the
/// one its object is drawn by, or any other whose screen colour is marked (an
/// inline index colour in a text). `None` for a colour that is no index's and
/// for colour 7, which the sheet turns black.
pub fn plot_index(index: u8, rgb: [f32; 3]) -> Option<u8> {
    if index != 0 && index != 7 && (rgb == screen_rgb(index) || rgb == screen_rgb_on_light(index)) {
        return Some(index);
    }
    if index_250_for(rgb, 0.0).is_some() {
        return Some(250);
    }
    if !off_step(rgb) && !blue_off_step(rgb) {
        return None;
    }
    (10..=255).find(|&other| {
        (entry(other).is_some() || is_darker_shade(other))
            && (rgb == screen_rgb(other) || rgb == screen_rgb_on_light(other))
    })
}

/// The colour a plot prints for `rgb` drawn by `index`: the shade the index
/// plots in ([`plot_shade`]) when `rgb` is an index's screen colour
/// ([`plot_index`]); `rgb` otherwise. Colour 7 is left to the plot's own
/// adaptation to the sheet.
pub fn plot_rgb(index: u8, rgb: [f32; 3]) -> [f32; 3] {
    plot_index(index, rgb).and_then(plot_shade).map_or(rgb, |[r, g, b]| {
        authored_rgb([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shaders hold the light colours, one `case` per entry in order.
    #[test]
    fn the_shaders_hold_the_same_palette() {
        let source = include_str!("../../../src/shaders/screen_palette.wgsl");
        let rows: Vec<(usize, [u8; 3])> = source
            .split("case ")
            .skip(1)
            .filter_map(|rest| {
                let entry = rest.split('u').next()?.parse().ok()?;
                let inside = rest.split("vec3<f32>(").nth(1)?.split(')').next()?;
                let values: Vec<u8> = inside
                    .split(',')
                    .map(|v| v.trim().trim_end_matches(".0").parse().ok())
                    .collect::<Option<_>>()?;
                Some((entry, values.try_into().ok()?))
            })
            .collect();
        let light: Vec<(usize, [u8; 3])> = ON_LIGHT
            .iter()
            .enumerate()
            .map(|(entry, (_, rgb))| (entry + 1, *rgb))
            .collect();
        assert_eq!(rows, light);
        assert!(source.contains(&format!("entry == {}u", ON_LIGHT.len() + 1)));
    }

    #[test]
    fn a_marked_colour_names_its_entry_from_either_background() {
        for (entry, (index, _)) in ON_LIGHT.iter().enumerate() {
            let dark = screen_rgb(*index);
            assert_eq!(entry_on_dark(dark), Some((entry, dark)));
            assert_eq!(entry_on_dark(screen_rgb_on_light(*index)), Some((entry, dark)));
        }
        let black_250 = screen_rgb(250);
        let grey_250 = index_250_for(black_250, 0.0).unwrap();
        assert_eq!(entry_on_dark(black_250), Some((ON_LIGHT.len(), black_250)));
        assert_eq!(entry_on_dark(grey_250), Some((ON_LIGHT.len(), black_250)));
        assert_eq!(entry_on_dark([1.0; 3]), None);
        assert_eq!(entry_on_dark([101.0 / 255.0; 3]), None);
    }

    /// A mark stays below half a display step, and no two marked colours meet.
    #[test]
    fn marks_round_to_the_colour_and_stay_apart() {
        let mut seen: Vec<[f32; 3]> = Vec::new();
        for (entry, (index, on_light)) in ON_LIGHT.iter().enumerate() {
            for (rgb, steps) in [
                (screen_rgb(*index), SCREEN[*index as usize]),
                (screen_rgb_on_light(*index), *on_light),
            ] {
                assert_eq!(
                    rgb.map(|c| (c * 255.0).round() as u8),
                    steps,
                    "entry {entry}"
                );
                assert!(
                    !seen.contains(&rgb),
                    "index {index} repeats a marked colour"
                );
                seen.push(rgb);
            }
        }
    }

    #[test]
    fn a_plot_prints_an_index_in_its_plot_shade() {
        let steps = |rgb: [f32; 3]| rgb.map(|c| (c * 255.0).round() as u8);
        for (index, shade) in [
            (1, [255, 0, 0]),
            (8, [128, 128, 128]),
            (11, [255, 127, 127]),
            (12, [221, 0, 0]),
            (18, [89, 0, 0]),
            (23, [221, 138, 110]),
            (36, [149, 74, 0]),
            (63, [193, 221, 110]),
            (113, [110, 221, 165]),
            (163, [110, 138, 221]),
            (193, [165, 110, 221]),
            (222, [221, 0, 165]),
            (250, [84, 84, 84]),
            (253, [186, 186, 186]),
            (254, [219, 219, 219]),
        ] {
            assert_eq!(steps(plot_rgb(index, screen_rgb(index))), shade, "index {index}");
            assert_eq!(steps(plot_rgb(index, screen_rgb_on_light(index))), shade, "index {index}");
        }
        assert_eq!(plot_rgb(255, screen_rgb_on_light(255)), authored_rgb([1.0; 3]));
        // A true colour equal to a screen colour plots as chosen.
        let chosen = [165.0 / 255.0, 0.0, 0.0];
        assert_eq!(plot_rgb(0, chosen), chosen);
        assert_eq!(plot_rgb(7, [1.0; 3]), [1.0; 3]);
    }

    /// A word coloured by its own index inside an object of another colour.
    #[test]
    fn a_plot_knows_an_index_colour_inside_another_object() {
        for index in (10..=254).filter(|i| is_darker_shade(*i) || *i >= 250) {
            for object in [0, 1, 7] {
                assert_eq!(
                    plot_rgb(object, screen_rgb(index)),
                    plot_rgb(index, screen_rgb(index)),
                    "index {index} in an object of colour {object}"
                );
            }
        }
    }

    #[test]
    fn a_shade_mark_does_not_move_the_drawn_colour() {
        for index in (10..250).filter(|i| is_darker_shade(*i)) {
            let drawn = screen_rgb(index).map(|c| (c * 255.0).round() as u8);
            assert_eq!(drawn, SCREEN[index as usize], "index {index}");
        }
    }
}
