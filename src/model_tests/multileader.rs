use crate::entities::multileader::*;
use document::entities::{
    BlockContentConnectionType, LeaderContentType, MultiLeader, MultiLeaderPathType,
    MultiLeaderPropertyOverrideFlags, TextAlignmentType, TextAttachmentType,
};
use glam::DVec3;
use crate::entities::transform::EntityTransform;

use crate::scene::convert::multileader_tess::MultiLeaderTess;
use document::Document;

#[test]
fn mleader_arabic_text_tessellation() {
    let doc = Document::default();
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.context.text_string = "عربي".to_string();
    ml.context.text_height = 10.0;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;

    let wires = ml.tessellate(
        &doc,
        document::Handle::default(),
        false,
        [1.0, 1.0, 1.0, 1.0],
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        Default::default(),
    );

    // Find the text wire model:
    // Arabic text requires shaping, so it should emit vector fill_tris
    // instead of unshaped SDF glyph quads (text_verts).
    let text_wire = wires
        .iter()
        .find(|w| !w.fill_tris.is_empty() || !w.text_verts.is_empty())
        .expect("Should produce a text wire for mleader");

    assert!(
        text_wire.text_verts.is_empty(),
        "Arabic text must not be emitted as unshaped SDF glyph quads"
    );
    assert!(
        !text_wire.fill_tris.is_empty(),
        "Arabic text must emit shaped vector fill triangles"
    );
}

#[test]
fn background_mask_switch_masks_with_background() {
    // Switching "Background mask" on in Properties must mask with the
    // drawing background, not fill with the inherited text colour and
    // hide the text (#2131).
    let doc = Document::default();
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.context.text_string = "123".to_string();
    ml.context.text_height = 10.0;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    apply_geom_prop(&mut ml, "background_mask_fill_on", "toggle");
    assert!(ml.context.background_mask_fill_on);
    assert!(ml.context.background_fill_enabled);

    let text_color = [1.0, 1.0, 1.0, 1.0];
    let bg_color = [0.1, 0.2, 0.3, 1.0];
    let wires = ml.tessellate(
        &doc,
        document::Handle::default(),
        false,
        text_color,
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        bg_color,
        1.0,
        Default::default(),
    );
    let mask = wires
        .iter()
        .find(|w| w.fill_tris.len() == 6 && w.points.is_empty() && w.text_verts.is_empty())
        .expect("Should produce a background mask quad");
    assert_eq!(mask.color, bg_color);
    assert!(
        mask.bg_adapt
            .as_deref()
            .is_some_and(|adapt| adapt.canvas_color),
        "the drawing-background mask must keep its semantic canvas tag"
    );
}

#[test]
fn background_fill_follows_codes_292_and_291() {
    // Code 292 switches the text background fill on and code 291 picks
    // the drawing background as its colour. A label saved with 291 on and
    // 292 off has no fill: it used to be filled with its stored grey.
    let mask_color = |color_on: bool, fill_on: bool| {
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        ml.context.text_string = "LABEL".to_string();
        ml.context.text_height = 10.0;
        ml.path_type = MultiLeaderPathType::Invisible;
        ml.context.background_fill_color = document::types::Color::from_rgb(200, 200, 200);
        ml.context.background_scale_factor = 1.5;
        ml.context.background_fill_enabled = color_on;
        ml.context.background_mask_fill_on = fill_on;
        let wires = ml.tessellate(
            &Document::default(),
            document::Handle::default(),
            false,
            [1.0, 1.0, 0.0, 1.0],
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            [0.1, 0.2, 0.3, 1.0],
            1.0,
            Default::default(),
        );
        wires
            .iter()
            .find(|w| w.fill_tris.len() == 6 && w.points.is_empty() && w.text_verts.is_empty())
            .map(|w| w.color)
    };
    let grey = 200.0 / 255.0;

    assert_eq!(mask_color(true, false), None, "291 alone draws no fill");
    let stored = mask_color(false, true).expect("292 fills");
    assert!(
        stored[..3].iter().all(|c| (c - grey).abs() < 1e-3),
        "{stored:?}"
    );
    assert_eq!(mask_color(true, true), Some([0.1, 0.2, 0.3, 1.0]));
    assert_eq!(mask_color(false, false), None);
}

/// Vertical extent of everything a tessellated MLEADER draws.
fn drawn_height(wires: &[crate::display::wire_model::WireModel]) -> f32 {
    let ys = wires.iter().flat_map(|w| {
        w.points
            .iter()
            .chain(w.fill_tris.iter())
            .map(|p| p[1])
            .chain(w.text_verts.iter().map(|v| v.pos[1]))
            .filter(|y| y.is_finite())
            .collect::<Vec<_>>()
    });
    let (lo, hi) = ys.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
    hi - lo
}

#[test]
fn attachment_labels_follow_autocad() {
    // A drawing made in AutoCAD 2025, one MLEADER per option picked by
    // name in its Properties palette, stores these values.
    use document::entities::multileader::TextAttachmentType as TA;
    let autocad = [
        (TA::BottomLine, "Underline bottom line"), // 5
        (TA::BottomOfTopLineUnderlineBottomLine, "Underline top line"), // 6
        (TA::BottomOfTopLineUnderlineTopLine, "Bottom of top line"), // 7
        (TA::BottomOfTopLineUnderlineAll, "Underline all text"), // 8
    ];
    for (value, name) in autocad {
        assert_eq!(attachment_str(&value), name, "{value:?} shows as");
        assert_eq!(parse_attachment(name), value, "{name:?} stores as");
    }
    for label in ATTACH_LABELS {
        assert_eq!(
            attachment_str(&parse_attachment(label)),
            label,
            "round trip"
        );
    }
}

#[test]
fn annotative_mleader_ignores_overall_scale() {
    // AutoCAD greys out the overall scale of an annotative MLEADER and
    // draws it at its context height. A file with overall scale 50 at a
    // 1:50 annotation scale rendered its text 50× too large.
    let doc = Document::default();
    let make = |overall: f64| {
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        ml.context.text_string = "22x2.0".to_string();
        ml.enable_annotation_scale = true;
        ml.scale_factor = overall;
        ml.context.scale_factor = 50.0;
        ml.context.text_height = 250.0;
        ml
    };
    let height = |ml: &MultiLeader| {
        drawn_height(&ml.tessellate(
            &doc,
            document::Handle::default(),
            false,
            [1.0, 1.0, 1.0, 1.0],
            1.0,
            50.0,
            None,
            None,
            None,
            None,
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            Default::default(),
        ))
    };

    let unit = height(&make(1.0));
    let scaled = height(&make(50.0));
    assert!(unit > 0.0, "the text must be drawn");
    assert!(
        (scaled - unit).abs() <= unit * 1.0e-3,
        "overall scale must not resize an annotative MLEADER: {unit} vs {scaled}"
    );
}

#[test]
fn added_leader_line_takes_lowest_free_index() {
    // Remove the first leader, then add one: the new line must not repeat
    // the index of the line that is left (it takes the free 0).
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    add_leader_line(&mut ml, document::types::Vector3::new(0.0, 0.0, 0.0));
    add_leader_line(&mut ml, document::types::Vector3::new(0.0, 10.0, 0.0));
    ml.context.leader_roots[0].lines.remove(0);
    add_leader_line(&mut ml, document::types::Vector3::new(0.0, -10.0, 0.0));
    let mut indices: Vec<i32> = ml
        .context
        .leader_roots
        .iter()
        .flat_map(|root| root.lines.iter().map(|line| line.index))
        .collect();
    indices.sort();
    assert_eq!(indices, vec![0, 1]);
}

#[test]
fn mleader_right_underline_attachment_meets_landing() {
    // Text left of its leader attaches with its RIGHT attachment
    // ("underline bottom line" here, while the left one is "underline top
    // line"): the underline must lie on the landing and run on to it, and
    // extending the leader to the text must not climb to the text corner.
    use document::types::Vector3;
    let doc = Document::default();
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    ml.enable_landing = true;
    ml.enable_dogleg = true;
    ml.extend_leader_to_text = true;
    let ctx = &mut ml.context;
    ctx.text_string = "MULTILEADER\\PTEST".to_string();
    ctx.text_height = 1.0;
    ctx.landing_gap = 0.5;
    ctx.text_location = Vector3::new(7.5, 5.0, 0.0);
    ctx.text_attachment_point = document::entities::multileader::TextAttachmentPointType::TopRight;
    ctx.text_left_attachment = TextAttachmentType::BottomOfTopLineUnderlineBottomLine;
    ctx.text_right_attachment = TextAttachmentType::BottomLine;
    let root = ctx.add_leader_root();
    root.connection_point = Vector3::new(10.0, 0.0, 0.0);
    root.direction = Vector3::new(-1.0, 0.0, 0.0);
    root.landing_distance = 2.0;
    root.create_line(vec![
        Vector3::new(15.0, -5.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    ]);

    let wires = ml.tessellate(
        &doc,
        document::Handle::default(),
        false,
        [1.0, 1.0, 1.0, 1.0],
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        Default::default(),
    );
    let leader_top = wires[0]
        .points
        .iter()
        .filter(|p| p[0].is_finite())
        .fold(f32::MIN, |m, p| m.max(p[1]));
    assert!(
        leader_top <= 1.0e-4,
        "leader rises above the landing: {leader_top}"
    );
    let underline = wires
        .iter()
        .find(|w| w.points.len() == 2 && w.text_verts.is_empty())
        .expect("an underline is drawn");
    for p in &underline.points {
        assert!(p[1].abs() < 1.0e-3, "underline off the landing: {p:?}");
    }
    let right = underline.points[0][0].max(underline.points[1][0]);
    assert!(
        (right - 8.0).abs() < 1.0e-3,
        "underline stops short of the landing: {right}"
    );
}

use crate::display::wire_model::WireModel;

const H: f64 = 125.0;
const GAP: f64 = 25.0;
const DOGLEG: f64 = 18.0;

/// A text-right MLEADER whose landing runs from (0,0) to (DOGLEG,0).
fn landed_leader(text: &str, attach: TextAttachmentType) -> MultiLeader {
    use document::entities::multileader::{LeaderLine, LeaderRoot, TextAttachmentPointType};
    use document::types::Vector3;

    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    ml.context.text_string = text.to_string();
    ml.context.text_height = H;
    ml.context.landing_gap = GAP;
    ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
    ml.context.text_left_attachment = attach;
    ml.context.text_location = Vector3::new(DOGLEG + GAP, 1.2 * H, 0.0);
    let mut line = LeaderLine::default();
    line.points = vec![Vector3::new(-341.0, -387.0, 0.0)];
    let mut root = LeaderRoot::default();
    root.connection_point = Vector3::new(0.0, 0.0, 0.0);
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = DOGLEG;
    root.lines = vec![line];
    ml.context.leader_roots = vec![root];
    ml
}

fn tess(ml: &MultiLeader) -> Vec<WireModel> {
    ml.tessellate(
        &Document::default(),
        document::Handle::default(),
        false,
        [1.0, 1.0, 1.0, 1.0],
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        Default::default(),
    )
}

/// Every drawn position of an MLEADER (leader, mask, glyphs, searchable
/// text), read back in f64 and moved by `-offset`.
fn drawn_positions(wires: &[WireModel], offset: [f64; 2]) -> Vec<[f64; 2]> {
    let ds = |hi: &[[f32; 3]], lo: &[[f32; 3]]| -> Vec<[f64; 2]> {
        hi.iter()
            .enumerate()
            .filter(|(_, p)| p[0].is_finite())
            .map(|(i, p)| {
                let l = lo.get(i).copied().unwrap_or([0.0; 3]);
                [
                    p[0] as f64 + l[0] as f64 - offset[0],
                    p[1] as f64 + l[1] as f64 - offset[1],
                ]
            })
            .collect()
    };
    let mut out = Vec::new();
    for w in wires {
        out.extend(ds(&w.points, &w.points_low.iter().collect::<Vec<_>>()));
        out.extend(ds(&w.fill_tris, &w.fill_tris_low));
        let (pos, low): (Vec<_>, Vec<_>) =
            w.text_verts.iter().map(|v| (v.pos, v.pos_low)).unzip();
        out.extend(ds(&pos, &low));
        out.extend(
            w.searchable_text
                .iter()
                .map(|run| [run.origin[0] - offset[0], run.origin[1] - offset[1]]),
        );
    }
    out
}

#[test]
fn far_from_origin_label_draws_as_near_the_origin() {
    // Survey drawings sit where f32 steps are tens of units: the leader,
    // mask and text must keep the shape they have near the origin, not
    // collapse to a few rounded points.
    let mut near = landed_leader(
        "DREN 1\\PPROFUNDIDAD=1.80m",
        TextAttachmentType::MiddleOfText,
    );
    near.context.background_fill_enabled = true;
    near.context.background_mask_fill_on = true;
    near.context.background_scale_factor = 1.5;
    let offset = [334_050_780.44, 6_218_261_561.70];
    let mut far = near.clone();
    let step = DVec3::new(offset[0], offset[1], 0.0);
    apply_transform(&mut far, &EntityTransform::Translate(step));

    let near_pts = drawn_positions(&tess(&near), [0.0, 0.0]);
    let far_pts = drawn_positions(&tess(&far), offset);
    assert!(near_pts.len() > 10);
    assert_eq!(near_pts.len(), far_pts.len());
    for (a, b) in near_pts.iter().zip(&far_pts) {
        assert!(
            (a[0] - b[0]).abs() < 1.0e-3 && (a[1] - b[1]).abs() < 1.0e-3,
            "{a:?} is drawn at {b:?} far from the origin"
        );
    }
}

fn text_bottom(wires: &[WireModel]) -> f32 {
    wires
        .iter()
        .flat_map(|w| w.text_verts.iter().map(|v| v.pos[1]))
        .fold(f32::MAX, f32::min)
}

/// The landing's underline: the only bare two-point rule.
fn underline(wires: &[WireModel]) -> Option<[[f32; 3]; 2]> {
    wires
        .iter()
        .find(|w| w.points.len() == 2 && w.text_verts.is_empty() && w.fill_tris.is_empty())
        .map(|w| [w.points[0], w.points[1]])
}

#[test]
fn underline_attachment_runs_from_landing_end() {
    // Measured on AutoCAD 2025 by exploding an MLEADER with "underline"
    // attachment: the underline is the landing continued under the text,
    // from the dogleg's end to the far end of the text, and the text's
    // baseline sits 0.2 × height above it.
    let (h, gap, dogleg) = (H, GAP, DOGLEG);
    let ml = landed_leader(
        "fsfsdfs",
        TextAttachmentType::BottomOfTopLineUnderlineBottomLine,
    );
    let wires = tess(&ml);

    // Single-line text: "bottom of bottom line" puts the same baseline on
    // the landing without an underline, so the lift is the difference.
    let plain = landed_leader("fsfsdfs", TextAttachmentType::BottomOfBottomLine);
    let lift = text_bottom(&wires) - text_bottom(&tess(&plain));
    assert!(
        (lift - 0.2 * h as f32).abs() < 1.0e-2,
        "underlined text sits 0.2 × height above the landing, got {lift}"
    );

    let [a, b] = underline(&wires).expect("an underline rule");
    assert!(
        (a[0] - dogleg as f32).abs() < 1.0e-3,
        "underline starts at the landing end, got x = {}",
        a[0]
    );
    assert!(
        a[1].abs() < 1.0e-3 && b[1].abs() < 1.0e-3,
        "underline runs at the landing level, got y = {} / {}",
        a[1],
        b[1]
    );
    assert!(b[0] > (dogleg + gap) as f32, "underline spans the text");
}

#[test]
fn underline_attachment_values_match_autocad() {
    // AutoCAD 2025, three-line text, one MLEADER per attachment value
    // (see `underlined_line`): 5 underlines the bottom line, 6 and 8 the
    // top line, 7 draws no underline. The underlined line meets the
    // landing, so the text sits above it (5) or hangs below it (6, 8).
    let text = "rand unu\\Prand doi\\Prand trei";
    let cases = [
        (TextAttachmentType::BottomLine, true, true),
        (
            TextAttachmentType::BottomOfTopLineUnderlineBottomLine,
            true,
            false,
        ),
        (
            TextAttachmentType::BottomOfTopLineUnderlineTopLine,
            false,
            false,
        ),
        (TextAttachmentType::BottomOfTopLineUnderlineAll, true, false),
    ];
    for (attach, underlined, text_above) in cases {
        let wires = tess(&landed_leader(text, attach));
        match underline(&wires) {
            Some([a, b]) => {
                assert!(underlined, "{attach:?} must not draw an underline");
                assert!(
                    (a[0] - DOGLEG as f32).abs() < 1.0e-3 && a[1].abs() < 1.0e-3,
                    "{attach:?}: underline starts at the landing end, got {a:?}"
                );
                assert!(b[1].abs() < 1.0e-3, "{attach:?}: underline stays level");
            }
            None => assert!(!underlined, "{attach:?} must draw an underline"),
        }
        let bottom = text_bottom(&wires);
        if text_above {
            assert!(
                bottom > 0.0,
                "{attach:?}: text sits above the landing, got {bottom}"
            );
        } else {
            assert!(
                bottom < -H as f32,
                "{attach:?}: text hangs below the landing, got {bottom}"
            );
        }
    }
}

/// An angled label written with its anchor free of the connection — a
/// survey export leaves `text_location` a block height plus a gap away
/// from `connection_point` — must still have its attachment line ride the
/// leader's connection, exactly like an unrotated label. The ink must not
/// keep the stored, off-leader placement.
#[test]
fn rotated_text_attaches_to_its_connection() {
    use document::entities::multileader::TextAttachmentPointType;
    use document::types::Vector3;
    let doc = Document::default();
    // 55° text direction; the leader runs against the reading direction.
    let th = 1.0_f64;
    let (tx, ty) = ((55.0f64).to_radians().cos(), (55.0f64).to_radians().sin());
    let (up_x, up_y) = (-ty, tx);
    let build = |anchor_perp: f64| {
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        ml.path_type = MultiLeaderPathType::StraightLineSegments;
        ml.enable_landing = true;
        ml.enable_dogleg = true;
        let ctx = &mut ml.context;
        ctx.text_string = "R724\\P SR502-pilíř".to_string();
        ctx.text_height = th;
        ctx.landing_gap = 0.5;
        ctx.text_rotation = 0.0; // direction vector governs below
        ctx.text_direction = Vector3::new(tx, ty, 0.0);
        ctx.text_attachment_point = TextAttachmentPointType::TopCenter;
        ctx.text_left_attachment = TextAttachmentType::BottomLine;
        ctx.text_right_attachment = TextAttachmentType::BottomLine;
        // The connection the leader lands on; the writer left the anchor
        // `anchor_perp` up the text's up axis from it.
        ctx.text_location =
            Vector3::new(10.0 + up_x * anchor_perp, 5.0 + up_y * anchor_perp, 0.0);
        let root = ctx.add_leader_root();
        root.connection_point = Vector3::new(10.0, 5.0, 0.0);
        root.direction = Vector3::new(-tx, -ty, 0.0);
        root.landing_distance = 0.0;
        let mut line = document::entities::multileader::LeaderLine::default();
        line.points = vec![Vector3::new(10.0 + tx * 2.5, 5.0 + ty * 2.5, 0.0)];
        root.lines = vec![line];
        ml
    };
    let tess = |ml: &MultiLeader| {
        ml.tessellate(
            &doc,
            document::Handle::default(),
            false,
            [1.0, 1.0, 1.0, 1.0],
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            Default::default(),
        )
    };
    // Ink perp-distance above the connection: smallest projection of any
    // stroke point onto the text's up axis, measured from (10, 5).
    let ink_perp = |ml: &MultiLeader| {
        let wires = tess(ml);
        wires
            .iter()
            .skip(1) // wire 0 is the leader itself
            .flat_map(|w| w.points.iter().chain(w.fill_tris.iter()))
            .filter(|p| p[0].is_finite())
            .map(|p| (f64::from(p[0]) - 10.0) * up_x + (f64::from(p[1]) - 5.0) * up_y)
            .fold(f64::INFINITY, f64::min)
    };
    // A writer that parked the anchor a block height plus a gap above the
    // connection: before the fix the ink rode the raw anchor (~4·h away).
    let anchor_free = build(4.0 * th);
    let attached = ink_perp(&anchor_free);
    assert!(
        attached.abs() < 1.2 * th,
        "rotated ink stays {attached}·h above the connection"
    );
    let row = underline(&tess(&anchor_free)).expect("the bottom-line rule draws");
    let mut connection_distance = f64::INFINITY;
    for p in row {
        let perp = (f64::from(p[0]) - 10.0) * up_x + (f64::from(p[1]) - 5.0) * up_y;
        assert!(
            perp.abs() < 1.0e-4,
            "the rotated underline rides {perp} units off its connection"
        );
        connection_distance = connection_distance
            .min(((f64::from(p[0]) - 10.0).powi(2) + (f64::from(p[1]) - 5.0).powi(2)).sqrt());
    }
    assert!(
        connection_distance < 1.0e-4,
        "the rotated underline stops {connection_distance} units short of the connection"
    );
    // The approach edge must also sit one gap past the connection along
    // the reading direction — a writer that parked it half a block down
    // the row used to let the label pile onto its neighbour.
    let along_edge = |ml: &MultiLeader, sign: f64| {
        let wires = tess(ml);
        let (ux, uy) = (tx, ty);
        wires
            .iter()
            .skip(1)
            .flat_map(|w| w.searchable_text.iter())
            .filter(|r| r.origin[0].is_finite())
            .map(|r| (f64::from(r.origin[0]) - 10.0) * ux + (f64::from(r.origin[1]) - 5.0) * uy)
            .fold(sign * f64::INFINITY, |a, v| {
                if sign * v < a {
                    a
                } else {
                    sign * v.max(a)
                }
            })
    };
    let free_edge = along_edge(&anchor_free, -1.0);
    // Word origins sit upstream of the ink edge; what matters is that the
    // ink returned to the leader's approach side at all (before the fix
    // they hung opposite the connection), not floating blocks away.
    assert!(
        (free_edge < -0.2 * th) && (free_edge > -12.0 * th),
        "rotated ink's nearest word origin sits {free_edge}·h from the connection"
    );
    // An anchor already placed on the connection (this app's own command
    // writes one) must not move the block past the underline gap.
    let anchored = build(0.0);
    let riding = ink_perp(&anchored);
    assert!(
        riding.abs() < 1.2 * th,
        "an on-connection anchor is displaced to {riding}·h"
    );
}

/// The row of lines under a "line" (bottom line) attachment visually
/// continues the leader. A writer that stores no landing distance still
/// expects that row to touch the leader's connection — a gap between the
/// landing end (here: the connection itself) and the underline left the
/// text's lines dangling in space.
#[test]
fn underline_reaches_the_connection_without_a_landing() {
    use document::entities::multileader::TextAttachmentPointType;
    use document::types::Vector3;
    let doc = Document::default();
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    ml.enable_landing = true;
    ml.enable_dogleg = true;
    let ctx = &mut ml.context;
    ctx.text_string = "SS100-pilíř\\P (štxhv 400x240x510)".to_string();
    ctx.text_height = 1.0;
    ctx.landing_gap = 0.5;
    ctx.text_attachment_point = TextAttachmentPointType::TopCenter;
    ctx.text_left_attachment = TextAttachmentType::BottomLine;
    ctx.text_right_attachment = TextAttachmentType::BottomLine;
    ctx.text_direction = Vector3::new(1.0, 0.0, 0.0);
    // Landing distance 0: the row's attachment line is the connection.
    // The stale anchor sits half a block too far down the row; the snap
    // brings the approach edge back to one gap past the connection.
    ctx.text_location = Vector3::new(3.0, 1.2, 0.0);
    let root = ctx.add_leader_root();
    root.connection_point = Vector3::new(0.0, 0.0, 0.0);
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 0.0;
    let mut line = document::entities::multileader::LeaderLine::default();
    line.points = vec![Vector3::new(-3.0, 0.0, 0.0)];
    root.lines = vec![line];
    ml.extend_leader_to_text = false;

    let wires = ml.tessellate(
        &doc,
        document::Handle::default(),
        false,
        [1.0, 1.0, 1.0, 1.0],
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        Default::default(),
    );
    let row = wires
        .iter()
        .find(|w| w.points.len() == 2 && w.text_verts.is_empty() && w.fill_tris.is_empty())
        .expect("the attachment row draws");
    assert!(
        (row.points[0][1] - row.points[1][1]).abs() < 1e-3,
        "the row is level: {:?}",
        row.points
    );
    for point in &row.points {
        assert!(
            point[1].abs() < 1e-3,
            "the bottom line's descenders must not lift its underline off the connection: {point:?}"
        );
    }
    // The leader advances with the reading direction: the row's left end
    // must touch the connection at the origin, past the landing gap.
    let left = row.points[0][0].min(row.points[1][0]);
    assert!(
        left.abs() < 1e-3,
        "the row stops short of the connection: left={left}"
    );

    // At survey coordinates, rebuilding the connection from an f32 text
    // insertion used to leave a visible residual even when the local math
    // was right. The joined endpoint must come from the leader itself.
    let mut far = ml.clone();
    far.translate(Vector3::new(-547_468.676429, -1_043_053.245158, 0.0));
    let far_row = underline(&tess(&far)).expect("the far-from-origin rule draws");
    let cp = far.context.leader_roots[0].connection_point;
    let rendered_cp = [cp.x as f32, cp.y as f32];
    let distance = far_row
        .iter()
        .map(|p| {
            ((f64::from(p[0]) - f64::from(rendered_cp[0])).powi(2)
                + (f64::from(p[1]) - f64::from(rendered_cp[1])).powi(2))
            .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    assert!(
        distance < 2.0e-5,
        "the survey-coordinate underline misses the leader by {distance}"
    );
    assert!(
        (far_row[0][1] - far_row[1][1]).abs() < 1.0e-5,
        "the survey-coordinate underline must stay level: {far_row:?}"
    );
}

/// Values from an MLEADER made in the reference program: block LABEL (circle r4 at its
/// base point), landing from 60,5 to the right, 0.36 long. It stores
/// the block's insertion point 64.36,5 as the block content location: the gap
/// stands between the landing and a text, not a block (measured).
#[test]
fn block_content_insert_uses_the_stored_insertion_point() {
    use document::types::Vector3;
    let mut doc = Document::default();
    let mut record = document::tables::BlockRecord::new("LABEL");
    record.handle = doc.allocate_handle();
    let circle =
        document::entities::Circle::from_center_radius(Vector3::new(0.0, 0.0, 0.0), 4.0);
    let handle = doc
        .add_entity(document::EntityType::Circle(circle))
        .unwrap();
    record.entity_handles.push(handle);
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::Block;
    ml.block_connection_type = BlockContentConnectionType::BlockExtents;
    ml.block_content_handle = Some(record.handle);
    doc.block_records.add(record).unwrap();
    ml.context.has_block_contents = true;
    ml.context.content_base_point = Vector3::new(60.36, 5.0, 0.0);
    ml.context.block_content_location = Vector3::new(64.36, 5.0, 0.0);
    let root = ml.context.add_leader_root();
    root.connection_point = Vector3::new(60.0, 5.0, 0.0);
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 0.36;
    ml.context.landing_gap = 0.09;
    // A landing that is not drawn is still there: the leader runs along it.
    for drawn in [true, false] {
        ml.enable_dogleg = drawn;
        let insert = block_content_insert(&doc, &ml).expect("block content");
        assert!(
            (insert.insert_point - Vector3::new(64.36, 5.0, 0.0)).length() < 1e-4,
            "insertion {:?}",
            insert.insert_point
        );
    }
    // A leader from the right (#2640): AutoCAD keeps the content base
    // point at the block's left edge; the circle still meets the landing.
    ml.context.landing_gap = 0.0;
    ml.context.content_base_point = Vector3::new(52.0, 5.0, 0.0);
    let root = &mut ml.context.leader_roots[0];
    root.connection_point = Vector3::new(70.0, 5.0, 0.0);
    root.direction = Vector3::new(-1.0, 0.0, 0.0);
    root.landing_distance = 10.0;
    ml.enable_landing = true;
    ml.enable_dogleg = true;
    let insert = block_content_insert(&doc, &ml).expect("block content");
    assert!(
        (insert.insert_point - Vector3::new(56.0, 5.0, 0.0)).length() < 1e-4,
        "insertion {:?}",
        insert.insert_point
    );
}

/// The context holds the scale the block is drawn at: SCALE and MIRROR change
/// it alone, and a 0.5 balloon at 1:30 holds 15 (measured). #6096
#[test]
fn a_block_is_drawn_at_the_scale_its_context_keeps() {
    use document::types::Vector3;
    let mut doc = Document::default();
    let mut record = document::tables::BlockRecord::new("LABEL");
    record.handle = doc.allocate_handle();
    let circle = document::entities::Circle::from_center_radius(Vector3::new(1.0, 0.0, 0.0), 1.0);
    let handle = doc
        .add_entity(document::EntityType::Circle(circle))
        .unwrap();
    record.entity_handles.push(handle);
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::Block;
    ml.block_connection_type = BlockContentConnectionType::BlockExtents;
    ml.block_content_handle = Some(record.handle);
    doc.block_records.add(record).unwrap();
    ml.context.has_block_contents = true;
    ml.context.block_content_handle = ml.block_content_handle;
    ml.context.block_connection_type = ml.block_connection_type;
    let root = ml.context.add_leader_root();
    root.connection_point = Vector3::new(60.0, 5.0, 0.0);
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 0.0;
    // Scale, and where the block's ends come: 0 and 2 along its own X.
    let drawn = |ml: &MultiLeader| {
        let insert = block_content_insert(&doc, ml).expect("block content");
        let far = insert.rotation.cos() * insert.x_scale() * 2.0;
        let at = insert.insert_point.x;
        (insert.x_scale(), at.min(at + far), at.max(at + far))
    };
    let near = |a: (f64, f64, f64), b: (f64, f64, f64)| {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-6
    };
    ml.context.block_content_scale = Vector3::new(46.0, 46.0, 46.0);
    assert!(near(drawn(&ml), (46.0, 60.0, 152.0)), "{:?}", drawn(&ml));
    // Mirrored, it still begins where the leader ends.
    ml.context.block_content_scale.x = -46.0;
    assert!(near(drawn(&ml), (-46.0, 60.0, 152.0)), "{:?}", drawn(&ml));

    // The landing can still point the way it did before the mirror. The stored
    // place of the block then tells the side: its end at 60 again.
    ml.context.leader_roots[0].direction.x = -1.0;
    ml.context.block_content_location = Vector3::new(152.0, 5.0, 0.0);
    ml.context.content_base_point = Vector3::new(60.0, 5.0, 0.0);
    assert!(near(drawn(&ml), (-46.0, 60.0, 152.0)), "{:?}", drawn(&ml));
    ml.context.block_content_location = Vector3::ZERO;
    ml.context.content_base_point = Vector3::ZERO;
    ml.context.leader_roots[0].direction.x = 1.0;

    // SCALE takes the block along.
    let mut scaled = ml.clone();
    apply_transform(
        &mut scaled,
        &EntityTransform::Scale {
            center: DVec3::ZERO,
            factor: 0.5,
        },
    );
    assert!(near(drawn(&scaled), (-23.0, 30.0, 76.0)), "{:?}", drawn(&scaled));

    // A new overall scale counts once, and a new block scale at that scale.
    apply_geom_prop(&mut ml, "scale_factor", "2");
    assert!((drawn(&ml).0 + 92.0).abs() < 1e-6, "{:?}", drawn(&ml));
    assert_eq!(ml.block_scale.x, 1.0);
    apply_geom_prop(&mut ml, "block_scale", "3");
    assert!((drawn(&ml).0 + 6.0).abs() < 1e-6, "{:?}", drawn(&ml));

    // A style edit keeps a scale of the leader's own, at the size it is drawn.
    let mut styled = ml.clone();
    styled.context.block_content_scale = Vector3::new(46.0, 46.0, 46.0);
    styled.property_override_flags |=
        MultiLeaderPropertyOverrideFlags::CONTENT_TYPE | MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT;
    let style = document::objects::MultiLeaderStyle::new("Balloons");
    crate::scene::annotative::apply_mleader_style(&mut styled, &style);
    let expected = 46.0 * styled.context.scale_factor / 2.0;
    assert!((drawn(&styled).0 - expected).abs() < 1e-6, "{:?}", drawn(&styled));

    // Drawings saved before hold the entity's own scale there.
    ml.block_scale = Vector3::new(0.5, 0.5, 0.5);
    ml.context.block_content_scale = ml.block_scale;
    ml.context.scale_factor = 30.0;
    assert!((drawn(&ml).0 - 15.0).abs() < 1e-6, "{:?}", drawn(&ml));
}

/// The number of a mirrored balloon stands in the middle of its circle and
/// reads as any other text, turned half round or not. #6096
#[test]
fn the_number_of_a_mirrored_balloon_is_readable_in_its_circle() {
    use document::entities::attribute_definition::{HorizontalAlignment as H, VerticalAlignment as V};
    use document::types::Vector3;
    for (h, v) in [(H::Middle, V::Baseline), (H::Center, V::Middle)] {
        let mut doc = Document::default();
        let mut record = document::tables::BlockRecord::new("TAG");
        record.handle = doc.allocate_handle();
        let circle = document::entities::Circle::from_center_radius(Vector3::ZERO, 1.0);
        record.entity_handles.push(doc.add_entity(document::EntityType::Circle(circle)).unwrap());
        let mut tag = document::entities::AttributeDefinition::new("NO".into(), "".into(), "12".into());
        (tag.horizontal_alignment, tag.vertical_alignment, tag.height) = (h, v, 0.8);
        record.entity_handles.push(doc.add_entity(document::EntityType::AttributeDefinition(Box::new(tag))).unwrap());
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::Block;
        ml.block_connection_type = BlockContentConnectionType::BasePoint;
        ml.block_content_handle = Some(record.handle);
        doc.block_records.add(record).unwrap();
        ml.context.has_block_contents = true;
        ml.context.block_content_location = Vector3::new(100.0, 50.0, 0.0);
        let mut number = |sx: f64, rotation: f64| {
            ml.context.block_content_scale = Vector3::new(sx, 46.0, 46.0);
            ml.context.block_rotation = rotation;
            let mut insert = block_content_insert(&doc, &ml).expect("block content");
            insert.attributes.pop().expect("its number")
        };
        let plain = number(46.0, 0.0);
        for rotation in [0.0, std::f64::consts::PI] {
            let got = number(-46.0, rotation);
            let turn = (got.rotation - plain.rotation).sin().abs() + 1.0 - (got.rotation - plain.rotation).cos();
            assert!(turn < 1e-9, "{h:?} {v:?} at {rotation}: turned to {}", got.rotation);
            // A digit is not quite in the middle of its own width.
            let off = got.insertion_point - plain.insertion_point;
            assert!(off.length() < 0.05 * 46.0, "{h:?} {v:?} at {rotation}: off by {off:?}");
            assert!((got.height - plain.height).abs() < 1e-9);
        }
    }
}

/// MIRROR about x = 0, values as AutoCAD writes them: text stays readable
/// and moves to the other side, block content is mirrored in place.
#[test]
fn mirror_matches_autocad() {
    use document::entities::multileader::TextAttachmentPointType;
    use document::types::Vector3;
    let mut ml = MultiLeader::default();
    ml.context.text_location = Vector3::new(60.0, 81.18, 0.0);
    ml.context.text_direction = Vector3::new(1.0, 0.0, 0.0);
    ml.context.base_direction = Vector3::new(1.0, 0.0, 0.0);
    ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
    ml.context.text_alignment = TextAlignmentType::Left;
    ml.text_attachment_point = TextAttachmentPointType::TopLeft;
    ml.context.content_base_point = Vector3::new(65.0, 41.0, 0.0);
    ml.context.block_content_location = Vector3::new(60.0, 40.0, 0.0);
    let mirror = EntityTransform::Mirror {
        p1: DVec3::ZERO,
        p2: DVec3::Y,
        working_normal: DVec3::Z,
    };
    apply_transform(&mut ml, &mirror);
    let ctx = &ml.context;
    assert_eq!((ctx.text_location.x, ctx.text_location.y), (-60.0, 81.18));
    assert_eq!(
        ctx.text_direction,
        Vector3::new(1.0, 0.0, 0.0),
        "text stays readable"
    );
    assert_eq!(ctx.base_direction, Vector3::new(1.0, 0.0, 0.0));
    assert_eq!(ctx.text_attachment_point, TextAttachmentPointType::TopRight);
    assert_eq!(ctx.text_alignment, TextAlignmentType::Right);
    assert!(ml
        .property_override_flags
        .contains(MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT));
    assert_eq!(
        (ctx.content_base_point.x, ctx.content_base_point.y),
        (-65.0, 41.0)
    );
    assert_eq!(
        (ctx.block_content_location.x, ctx.block_content_location.y),
        (-60.0, 40.0)
    );
    assert_eq!(ctx.block_content_scale.x, -1.0);
    let rotation = ctx.block_rotation;
    assert!(
        rotation.sin().abs() < 1e-9 && rotation.cos() > 0.0,
        "rotation {rotation}"
    );
    // AutoCAD keeps the entity-level overrides.
    assert_eq!(ml.block_scale.x, 1.0);
    assert_eq!(ml.block_rotation, 0.0);
    assert_eq!(ml.text_attachment_point, TextAttachmentPointType::TopLeft);
}

#[test]
fn leader_type_none_draws_no_arrowhead_or_landing() {
    // A leader of type None (path type Invisible) shows only its content.
    // The arrowhead used to be drawn at the hidden leader's tip and the
    // landing beside the text, so a site plan's street labels picked up
    // stray dots and dashes.
    let tip = [-341.0, -387.0];
    let near = |p: &[f64; 2], q: [f64; 2], r: f64| (p[0] - q[0]).hypot(p[1] - q[1]) < r;
    let on_landing = |p: &[f64; 2]| p[1].abs() < 1.0 && p[0] > -1.0 && p[0] < DOGLEG;

    let mut shown = landed_leader("LABEL", TextAttachmentType::MiddleOfText);
    shown.context.arrowhead_size = 40.0;
    let shown_pts = drawn_positions(&tess(&shown), [0.0, 0.0]);
    assert!(shown_pts.iter().any(|p| near(p, tip, 50.0)));
    assert!(shown_pts.iter().any(on_landing));

    let mut hidden = shown.clone();
    hidden.path_type = MultiLeaderPathType::Invisible;
    let hidden_pts = drawn_positions(&tess(&hidden), [0.0, 0.0]);
    assert!(!hidden_pts.is_empty(), "the text still draws");
    assert!(
        !hidden_pts.iter().any(|p| near(p, tip, 50.0)),
        "no arrowhead at the hidden leader's tip"
    );
    assert!(!hidden_pts.iter().any(on_landing), "no landing");
}

mod inline_bylayer_tests {
    use super::*;
    use crate::entities::text_support::{resolve_inline_color, InlineColor};
    use crate::scene::convert::multileader_tess::MultiLeaderTess;

    /// A cyan-text MLEADER on a red layer whose content is `\C256;` (ByLayer).
    fn leader_on_a_red_layer() -> (document::Document, MultiLeader) {
        let mut document = document::Document::new();
        let mut layer = document::tables::Layer::new("ROJO");
        layer.color = document::types::Color::Index(1);
        document.layers.add(layer).unwrap();
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        ml.context.text_string = r"{\C256;BYLAYER} TEXT".to_string();
        ml.context.text_height = 2.5;
        ml.path_type = MultiLeaderPathType::StraightLineSegments;
        ml.common.layer = "ROJO".to_string();
        ml.text_color = document::types::Color::Index(4);
        ml.context.text_color = document::types::Color::Index(4);
        (document, ml)
    }

    #[test]
    fn inline_bylayer_run_takes_the_layer_colour_on_screen() {
        let (document, ml) = leader_on_a_red_layer();
        let cyan = [0.0, 1.0, 1.0, 1.0];
        let wires = ml.tessellate(
            &document,
            document::Handle::default(),
            false,
            cyan,
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            Default::default(),
        );
        let red = resolve_inline_color(&InlineColor::Aci(1), None).expect("red");
        let runs: Vec<_> = wires
            .iter()
            .flat_map(|w| w.searchable_text.iter())
            .map(|r| (r.text.clone(), r.color))
            .collect();
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("BYLAYER") && [c[0], c[1], c[2]] == red),
            "the `\\C256;` run is not in the layer's red: {runs:?}"
        );
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("TEXT") && *c == cyan),
            "the rest keeps the leader's text colour: {runs:?}"
        );
    }

    #[test]
    fn underline_of_a_coloured_run_takes_the_run_colour_on_screen() {
        // The underline of a `\C256;` run is in the layer's red, as its
        // glyphs are, not in the leader's cyan text colour.
        let (document, mut ml) = leader_on_a_red_layer();
        ml.context.text_string = r"{\C256;\LBYLAYER\l} TEXT".to_string();
        let cyan = [0.0, 1.0, 1.0, 1.0];
        let wires = ml.tessellate(
            &document,
            document::Handle::default(),
            false,
            cyan,
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            Default::default(),
        );
        let red = resolve_inline_color(&InlineColor::Aci(1), None).expect("red");
        let strokes: Vec<_> = wires
            .iter()
            .filter(|w| !w.points.is_empty())
            .map(|w| (w.color, w.points.len()))
            .collect();
        assert!(
            strokes.iter().any(|(c, _)| [c[0], c[1], c[2]] == red),
            "no stroke wire in the layer's red: {strokes:?}"
        );
    }
}

mod colour_seven_on_paper_tests {
    use super::*;
    use crate::scene::convert::multileader_tess::MultiLeaderTess;

    const PAPER: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
    const BLACK: [f32; 3] = [0.0, 0.0, 0.0];

    /// A yellow-text MLEADER drawn on white paper.
    fn on_paper(text: &str, text_color: document::types::Color) -> Vec<WireModel> {
        let mut ml = MultiLeader::default();
        ml.content_type = LeaderContentType::MText;
        ml.context.text_string = text.to_string();
        ml.context.text_height = 2.5;
        ml.path_type = MultiLeaderPathType::StraightLineSegments;
        ml.text_color = text_color;
        ml.context.text_color = text_color;
        ml.tessellate(
            &document::Document::new(),
            document::Handle::default(),
            false,
            [1.0, 1.0, 0.0, 1.0],
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            PAPER,
            1.0,
            Default::default(),
        )
    }

    fn runs(wires: &[WireModel]) -> Vec<(String, [f32; 3])> {
        wires
            .iter()
            .flat_map(|w| w.searchable_text.iter())
            .map(|r| (r.text.clone(), [r.color[0], r.color[1], r.color[2]]))
            .collect()
    }

    #[test]
    fn an_inline_colour_seven_run_is_black_on_paper() {
        // `\C7;` is white on a dark screen and black on white paper, as a
        // plain MTEXT draws it.
        let wires = on_paper(r"{\C7;SEVEN} YELLOW", document::types::Color::Index(2));
        let runs = runs(&wires);
        assert!(
            runs.iter().any(|(t, c)| t.contains("SEVEN") && *c == BLACK),
            "the `\\C7;` run is not black on white paper: {runs:?}"
        );
        assert!(
            runs.iter()
                .any(|(t, c)| t.contains("YELLOW") && *c == [1.0, 1.0, 0.0]),
            "the rest keeps the leader's yellow text colour: {runs:?}"
        );
    }

    #[test]
    fn the_underline_of_a_colour_seven_run_is_black_on_paper() {
        let wires = on_paper(r"{\C7;\LSEVEN\l} YELLOW", document::types::Color::Index(2));
        let strokes: Vec<_> = wires
            .iter()
            .filter(|w| !w.points.is_empty())
            .map(|w| [w.color[0], w.color[1], w.color[2]])
            .collect();
        assert!(
            strokes.contains(&BLACK),
            "the underline of the `\\C7;` run is not black on white paper: {strokes:?}"
        );
    }

    #[test]
    fn a_colour_seven_text_colour_is_black_on_paper() {
        let wires = on_paper("SEVEN", document::types::Color::Index(7));
        let runs = runs(&wires);
        assert!(
            runs.iter().any(|(t, c)| t.contains("SEVEN") && *c == BLACK),
            "text colour 7 is not black on white paper: {runs:?}"
        );
    }
}

/// A DWG keeps the text height in the context only: the panel shows that one,
/// before its scale, and not the entity's default.
#[test]
fn panel_shows_the_drawn_text_and_arrowhead_size() {
    let mut ml = landed_leader("A", TextAttachmentType::MiddleOfTopLine);
    ml.text_height = 0.18;
    ml.arrowhead_size = 2.5;
    ml.context.text_height = 1.44;
    ml.context.arrowhead_size = 1.2;
    ml.context.scale_factor = 1.0;
    let shown = |ml: &MultiLeader, field: &str| {
        crate::entities::multileader::properties(ml)
            .into_iter()
            .flat_map(|section| section.props)
            .find(|prop| prop.field == field)
            .map(|prop| format!("{:?}", prop.value))
            .unwrap()
    };
    assert!(shown(&ml, "text_height").contains("1.44"));
    assert!(shown(&ml, "arrowhead_size").contains("1.2"));
    // At another scale, the size a typed value would be.
    ml.context.scale_factor = 2.0;
    assert!(shown(&ml, "text_height").contains("0.72"));
    assert!(shown(&ml, "arrowhead_size").contains("0.6"));
}

/// Ink x-extents of the upper and lower line of a two-line label.
fn two_line_extents(wires: &[WireModel]) -> ([f32; 2], [f32; 2]) {
    let pts: Vec<[f32; 3]> = wires
        .iter()
        .flat_map(|w| w.text_verts.iter().map(|v| v.pos))
        .collect();
    assert!(!pts.is_empty(), "no glyphs drawn");
    let (lo, hi) = pts
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    let mid = 0.5 * (lo + hi);
    let span = |upper: bool| {
        pts.iter()
            .filter(|p| (p[1] > mid) == upper)
            .fold([f32::MAX, f32::MIN], |[a, b], p| [a.min(p[0]), b.max(p[0])])
    };
    (span(true), span(false))
}

#[test]
fn justify_aligns_lines_inside_the_attachment_block() {
    use document::entities::multileader::TextAttachmentPointType;
    // Glyph quads, not ink: a quad's padding and the font's side bearings
    // differ between W and I by a fraction of the height.
    let tol = 0.3 * H as f32;
    let label = |point, align| {
        let mut ml = landed_leader(r"WWWWWWWWWW\PII", TextAttachmentType::MiddleOfText);
        ml.context.text_attachment_point = point;
        ml.context.text_alignment = align;
        ml.text_alignment = align;
        ml.property_override_flags
            .insert(MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT);
        two_line_extents(&tess(&ml))
    };

    for point in [
        TextAttachmentPointType::TopLeft,
        TextAttachmentPointType::TopCenter,
        TextAttachmentPointType::TopRight,
    ] {
        let (l1, l2) = label(point, TextAlignmentType::Left);
        let (c1, c2) = label(point, TextAlignmentType::Center);
        let (r1, r2) = label(point, TextAlignmentType::Right);
        // The long line spans the block: the attachment point alone places it.
        for (a, b) in [(l1, c1), (l1, r1)] {
            assert!(
                (a[0] - b[0]).abs() < tol && (a[1] - b[1]).abs() < tol,
                "{point:?}: block moved {a:?} -> {b:?}"
            );
        }
        // The short line follows Justify inside it.
        assert!((l2[0] - l1[0]).abs() < tol, "{point:?} Left: {l1:?} / {l2:?}");
        assert!((r2[1] - r1[1]).abs() < tol, "{point:?} Right: {r1:?} / {r2:?}");
        assert!(
            ((c2[0] + c2[1]) - (c1[0] + c1[1])).abs() < 2.0 * tol,
            "{point:?} Center: {c1:?} / {c2:?}"
        );
        assert!(r2[0] - l2[0] > 3.0 * H as f32, "{point:?}: short line did not move");
    }

    // An inline paragraph alignment keeps priority over Justify.
    let mut ml = landed_leader(r"\pxqr;WWWWWWWWWW\PII", TextAttachmentType::MiddleOfText);
    ml.context.text_alignment = TextAlignmentType::Left;
    ml.property_override_flags
        .insert(MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT);
    let (a1, a2) = two_line_extents(&tess(&ml));
    assert!((a2[1] - a1[1]).abs() < tol, r"inline \pqr lost: {a1:?} / {a2:?}");
}

/// A vertically attached label (the leader meets the text block's bottom or
/// top edge) sits where its stored text location puts it, read through the
/// stored attachment point, as the commercial application draws it. Its
/// top/bottom attachment ("centre of text") says where along that edge the
/// leader meets it, not how high the block sits, and the left/right landing
/// snap of a horizontal label does not apply. Survey exporters write such
/// labels over each structure of a plan and profile.
#[test]
fn vertical_attachment_keeps_the_stored_text_location() {
    use document::entities::multileader::{
        LeaderLine, LeaderRoot, TextAttachmentDirectionType, TextAttachmentPointType,
    };
    use document::types::Vector3;

    const TH: f64 = 8.0;
    let location = Vector3::new(-39.3, 119.3, 0.0);
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    ml.text_attachment_direction = TextAttachmentDirectionType::Vertical;
    ml.text_top_attachment = TextAttachmentType::CenterOfText;
    ml.text_bottom_attachment = TextAttachmentType::CenterOfText;
    ml.enable_landing = true;
    ml.enable_dogleg = true;
    ml.context.text_string = r"21/1\PRS-LT-PR-3-1\Psta=21+185.41".to_string();
    ml.context.text_height = TH;
    ml.context.landing_gap = 4.0;
    ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
    ml.context.text_location = location;
    let mut line = LeaderLine::default();
    line.points = vec![Vector3::new(40.1, -294.1, 0.0)];
    let mut root = LeaderRoot::default();
    root.connection_point = Vector3::new(0.0, 0.0, 0.0);
    // Exporters leave the horizontal default here on vertical labels.
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 0.36;
    root.lines = vec![line];
    ml.context.leader_roots = vec![root];

    let glyphs: Vec<[f32; 3]> = tess(&ml)
        .iter()
        .flat_map(|w| w.text_verts.iter().map(|v| v.pos))
        .collect();
    assert!(!glyphs.is_empty(), "no glyphs drawn");
    let left = glyphs.iter().map(|p| p[0]).fold(f32::MAX, f32::min) as f64;
    let top = glyphs.iter().map(|p| p[1]).fold(f32::MIN, f32::max) as f64;
    assert!(
        (left - location.x).abs() < 0.5 * TH,
        "the block's left edge is at {left:.2}, its stored location at {:.2}",
        location.x
    );
    assert!(
        top <= location.y + 0.5 * TH && top >= location.y - TH,
        "the block's top is at {top:.2}, its stored location at {:.2}",
        location.y
    );
}
