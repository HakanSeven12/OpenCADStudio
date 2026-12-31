use super::*;
use crate::scene::pipeline::text_gpu::TextVertex;
use crate::scene::view::render::{adapt_to_bg, resolve_colors_for_bg};

const DARK: [f32; 4] = [0.1, 0.1, 0.1, 1.0];
const LIGHT: [f32; 4] = [0.95, 0.95, 0.95, 1.0];
/// Near-white, not pure white: the case that makes `adapt_to_bg`
/// non-re-appliable, so it must survive a round trip through the recorded
/// raw colour.
const NEAR_WHITE: [f32; 4] = [0.97, 0.99, 0.96, 1.0];

fn entry(
    color: [f32; 4],
    contrast_bg: Option<[f32; 4]>,
    preserve_color: bool,
    canvas_color: bool,
) -> BatchEntry {
    let layer = Arc::from("0");
    let mut e = BatchEntry::new(&BatchStyle {
        effective_layer: &layer,
        color,
        contrast_bg,
        preserve_color,
        canvas_color,
        pat_len: 0.0,
        pat: [0.0; 8],
        lw_px: 1.0,
        source_length: 0.0,
        world_width: 0.0,
        point_marker: None,
        aci: 1,
        plinegen: false,
        is_fill_only: false,
        fill_is_2d_solid: false,
        fill_is_3d: false,
        plot_visible: true,
        hide_unselected: false,
    });
    e.points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    e.text_verts = vec![TextVertex {
        pos: [0.0; 3],
        pos_low: [0.0; 3],
        uv: [0.0; 2],
        color,
        draw_depth: 0.0,
        pen: 0.0,
        bg_rule: 0.0,
    }];
    e
}

/// Every combination `finalize` distinguishes, in one set.
fn batches() -> Batches {
    Batches {
        by_style: HashMap::default(),
        closed: vec![
            entry(NEAR_WHITE, None, false, false),
            entry([0.0, 0.0, 0.0, 1.0], None, false, false),
            entry(NEAR_WHITE, None, true, false),
            entry(NEAR_WHITE, Some(LIGHT), false, false),
            entry(NEAR_WHITE, None, false, true),
        ],
        extra_wires: Vec::new(),
        nested_prototypes: HashMap::default(),
        stroke_run: None,
        walks: HashMap::default(),
        walks_closed: Vec::new(),
    }
}

fn colors(wires: &[WireModel]) -> Vec<([f32; 4], Vec<[f32; 4]>)> {
    wires
        .iter()
        .map(|w| (w.color, w.text_verts.iter().map(|v| v.color).collect()))
        .collect()
}

/// The contract the whole background-key removal rests on: resolving a set
/// built under one background for another must land exactly where building
/// it under that background would have.
#[test]
fn resolving_for_a_background_matches_building_under_it() {
    for (from, to) in [(DARK, LIGHT), (LIGHT, DARK), (DARK, DARK), (LIGHT, LIGHT)] {
        let mut resolved = batches().finalize("b", false, from);
        resolve_colors_for_bg(&mut resolved, to);
        let direct = batches().finalize("b", false, to);
        assert_eq!(
            colors(&resolved),
            colors(&direct),
            "built under {from:?}, resolved for {to:?}",
        );
    }
}

/// Safe to apply twice, and over a set mixing already-resolved wires with
/// freshly built ones — which is exactly what a memo hit plus a miss is.
#[test]
fn resolving_twice_changes_nothing() {
    let mut once = batches().finalize("b", false, DARK);
    resolve_colors_for_bg(&mut once, LIGHT);
    let mut twice = once.clone();
    resolve_colors_for_bg(&mut twice, LIGHT);
    assert_eq!(colors(&once), colors(&twice));
}

/// Only colour 7's exact white / black swap with the background; a colour
/// drawn as authored — near-white, or a true-colour white mask — keeps its
/// value on any background. (#1500)
#[test]
fn only_colour_seven_swaps_with_the_background() {
    assert_eq!(
        adapt_to_bg([1.0, 1.0, 1.0, 1.0], LIGHT),
        [0.0, 0.0, 0.0, 1.0]
    );
    assert_eq!(
        adapt_to_bg([0.0, 0.0, 0.0, 1.0], DARK),
        [1.0, 1.0, 1.0, 1.0]
    );
    assert_eq!(adapt_to_bg(NEAR_WHITE, LIGHT), NEAR_WHITE);
    let mask = crate::scene::convert::tess_util::aci_to_rgba(&document::types::Color::Rgb {
        r: 255,
        g: 255,
        b: 255,
    });
    assert_eq!(adapt_to_bg(mask, LIGHT), mask);
    let seven =
        crate::scene::convert::tess_util::aci_to_rgba(&document::types::Color::Index(7));
    assert_eq!(adapt_to_bg(seven, LIGHT), [0.0, 0.0, 0.0, 1.0]);
}
