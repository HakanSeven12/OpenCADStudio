use document::entities::{
    BlockContentConnectionType, FlowDirectionType, LeaderContentType, LeaderRoot,
    LineSpacingStyle, MultiLeader, MultiLeaderPathType, MultiLeaderPropertyOverrideFlags,
    TextAlignmentType, TextAttachmentDirectionType, TextAttachmentType,
};
use document::types::Vector3;
use ocs_geom::geom2d::Transform;

use crate::entities::multileader_plane::{
    change_content, coordinates_of, dvec, leveled, own_plane, vector,
};
use crate::entities::multileader_text::{attachment_anchors, reading_angle, LeaderText};
use crate::entities::text_support::{
    layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
};
use crate::t;

/// How far an underlined text line sits above its underline, as a fraction of
/// the text height. AutoCAD keeps the underlined line's baseline 0.2 × height
/// above the landing that underlines it, whatever the landing gap.
pub const MLEADER_UNDERLINE_GAP: f32 = 0.2;

/// The text line the landing underlines, or `None` when the attachment draws
/// no underline. The codec names values 5–8 one place off from AutoCAD's:
///
/// | value | codec variant                        | AutoCAD                |
/// |-------|--------------------------------------|------------------------|
/// | 5     | `BottomLine`                         | Underline bottom line  |
/// | 6     | `BottomOfTopLineUnderlineBottomLine` | Underline top line     |
/// | 7     | `BottomOfTopLineUnderlineTopLine`    | Bottom of top line     |
/// | 8     | `BottomOfTopLineUnderlineAll`        | Underline all text     |
///
/// AutoCAD draws a single underline, the landing continued under the text.
/// "Underline all text" underlines the remaining lines through `\L` in the
/// text itself, not with extra rules.
pub fn underlined_line(attach: TextAttachmentType, line_count: usize) -> Option<usize> {
    match attach {
        TextAttachmentType::BottomLine => Some(line_count.saturating_sub(1)),
        TextAttachmentType::BottomOfTopLineUnderlineBottomLine
        | TextAttachmentType::BottomOfTopLineUnderlineAll => Some(0),
        _ => None,
    }
}

use glam::DVec3;

/// The attachment that governs the text's flow axis: the top/bottom pair for
/// vertically-attached leaders, the left/right pair otherwise — each picked
/// by which side the leader comes from. Shared by the render and the grips.
pub fn active_vertical_attachment(ml: &MultiLeader) -> TextAttachmentType {
    use document::entities::multileader::TextAttachmentDirectionType;
    match ml.text_attachment_direction {
        TextAttachmentDirectionType::Vertical => {
            let from_top = ml
                .context
                .leader_roots
                .first()
                .map(|r| r.direction.y < 0.0)
                .unwrap_or(true);
            if from_top {
                ml.text_top_attachment
            } else {
                ml.text_bottom_attachment
            }
        }
        TextAttachmentDirectionType::Horizontal => {
            // A dogleg running along the reading direction reaches the
            // text's left edge; one running against it, the right edge.
            let ctx = &ml.context;
            let td = ctx.text_direction;
            let (tx, ty) = if td.x.abs() > 1e-9 || td.y.abs() > 1e-9 {
                (td.x, td.y)
            } else {
                (ctx.text_rotation.cos(), ctx.text_rotation.sin())
            };
            let from_left = ctx
                .leader_roots
                .first()
                .is_none_or(|r| r.direction.x * tx + r.direction.y * ty >= 0.0);
            if from_left {
                ctx.text_left_attachment
            } else {
                ctx.text_right_attachment
            }
        }
    }
}

use crate::entities::common::{
    edit_angle_prop as edit_angle, edit_prop as edit, num_prop as num_row, ro_prop as ro,
    square_grip, triangle_grip,
};
use crate::entities::traits::RenderConvertible;
use crate::entities::transform::{EntityTransform, WorkingPlane};
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::{SnapHint, TangentGeom};

// ── RenderConvertible ────────────────────────────────────────────────────────

/// Catmull-Rom spline tessellation through `ctrl` points, `segs_per_span` segments each.
/// Operates in f64 so it can be applied to either WCS-direct coordinates (entity path)
/// or offset-relative coordinates (scene path) without precision loss.
pub fn catmull_rom_pts(ctrl: &[[f64; 3]], segs_per_span: u32) -> Vec<[f64; 3]> {
    let n = ctrl.len();
    let mut out = Vec::new();
    for i in 0..n.saturating_sub(1) {
        let p0 = if i == 0 { ctrl[0] } else { ctrl[i - 1] };
        let p1 = ctrl[i];
        let p2 = ctrl[i + 1];
        let p3 = if i + 2 < n { ctrl[i + 2] } else { ctrl[n - 1] };
        for j in 0..=segs_per_span {
            let t = j as f64 / segs_per_span as f64;
            let t2 = t * t;
            let t3 = t2 * t;
            let mut pt = [0.0_f64; 3];
            for k in 0..3 {
                pt[k] = 0.5
                    * ((2.0 * p1[k])
                        + (-p0[k] + p2[k]) * t
                        + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                        + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3);
            }
            out.push(pt);
        }
    }
    out
}

/// A spline leader through its bend points that runs into the landing along
/// `landing` (unit, toward the text) instead of meeting it at an angle: a
/// two-point leader then bows the way it is drawn, rather than lying straight.
pub fn spline_into_landing(ctrl: &[[f64; 3]], landing: [f64; 2]) -> Vec<[f64; 3]> {
    const SEGS: u32 = 32;
    let [prev, end] = [ctrl[ctrl.len() - 2], ctrl[ctrl.len() - 1]];
    // A Catmull-Rom tangent at `end` is half the step from `prev` to the
    // point after it: put that point where the step is along the landing.
    let reach = 2.0 * (end[0] - prev[0]).hypot(end[1] - prev[1]);
    let mut extended = ctrl.to_vec();
    extended.push([prev[0] + landing[0] * reach, prev[1] + landing[1] * reach, end[2]]);
    let mut pts = catmull_rom_pts(&extended, SEGS);
    pts.truncate(pts.len() - (SEGS as usize + 1));
    pts
}

/// Whether a leader root draws a landing (dogleg). Vertically attached
/// leaders meet the text edge directly.
pub fn draws_landing(ml: &MultiLeader, root: &LeaderRoot) -> bool {
    ml.enable_landing
        && ml.enable_dogleg
        && root.landing_distance > 0.0
        && !meets_top_or_bottom(ml)
}

/// A root whose leaders curve: they run on through the landing themselves.
pub fn spline_root(ml: &MultiLeader, root: &document::entities::multileader::LeaderRoot) -> bool {
    root.lines
        .iter()
        .any(|line| line_path_type(ml, line) == MultiLeaderPathType::Spline)
}

/// Where the landing of a root ends, drawn or not, with its length `scale`
/// times the stored one.
pub fn landing_end(ml: &MultiLeader, root: &LeaderRoot, scale: f64) -> Vector3 {
    let length = root.landing_distance.max(0.0) * scale;
    root.connection_point + toward_the_text(ml, root) * length
}

/// The direction a root's landing takes, unit length: its own, else along its
/// plane toward the side the text stands on.
pub fn toward_the_text(ml: &MultiLeader, root: &LeaderRoot) -> Vector3 {
    landing_direction(root).unwrap_or_else(|| {
        let across = coordinates_of(ml).x;
        let left = dvec(ml.context.text_location - root.connection_point).dot(across) < 0.0;
        vector(if left { -across } else { across })
    })
}

/// Where the lines of a root end: at its landing, or straight where that would
/// end when it is not drawn (measured). They meet the top or the bottom of the
/// text at the connection point.
pub fn leader_end(ml: &MultiLeader, root: &LeaderRoot, scale: f64) -> Vector3 {
    if draws_landing(ml, root) || meets_top_or_bottom(ml) {
        root.connection_point
    } else {
        landing_end(ml, root, scale)
    }
}

/// Whether the leaders come to the text from above or below.
pub fn meets_top_or_bottom(ml: &MultiLeader) -> bool {
    ml.text_attachment_direction == TextAttachmentDirectionType::Vertical
}

/// A leader root's landing direction, unit length, when it stores one.
pub fn landing_direction(root: &document::entities::multileader::LeaderRoot) -> Option<Vector3> {
    let length = root.direction.length();
    (length > 1e-9).then(|| root.direction / length)
}

pub fn to_render(ml: &MultiLeader, document: &document::Document) -> Option<RenderEntity> {
    let (level, plane) = leveled(ml);
    let mut drawn = level_to_render(&level, document)?;
    if plane.is_identity() {
        return Some(drawn);
    }
    let stand = |point: &mut [f64; 3]| *point = plane.to_world((*point).into()).into();
    if let RenderObject::Lines(points) = &mut drawn.object {
        points
            .iter_mut()
            .filter(|point| point[0].is_finite())
            .for_each(stand);
    }
    drawn
        .key_vertices
        .iter_mut()
        .chain(&mut drawn.fill_tris)
        .for_each(stand);
    for (point, _) in &mut drawn.snap_pts {
        *point = plane.to_world(*point);
    }
    for tangent in &mut drawn.tangent_geoms {
        if let TangentGeom::Line { p1, p2 } = tangent {
            for point in [p1, p2] {
                let at = glam::Vec3::from(*point).as_dvec3();
                *point = plane.to_world(at).as_vec3().into();
            }
        }
    }
    Some(drawn)
}

/// [`to_render`] of one in its object coordinates.
fn level_to_render(ml: &MultiLeader, document: &document::Document) -> Option<RenderEntity> {
    let nan = [f64::NAN; 3];
    let p3 = |v: &document::types::Vector3| -> [f64; 3] { [v.x, v.y, v.z] };

    let arrow_size = ml.context.arrowhead_size;
    let draw_arrow = arrow_size > 0.0;
    let invisible = ml.path_type == MultiLeaderPathType::Invisible;

    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut tangents: Vec<TangentGeom> = Vec::new();
    let mut key_verts: Vec<[f64; 3]> = Vec::new();
    let mut snap_pts: Vec<(glam::DVec3, SnapHint)> = Vec::new();
    let mut first = true;

    let node = |arr: [f64; 3]| (glam::DVec3::new(arr[0], arr[1], arr[2]), SnapHint::Node);

    for root in &ml.context.leader_roots {
        let cp_f = p3(&root.connection_point);
        let end = p3(&leader_end(ml, root, 1.0));
        let text_side = p3(&landing_end(ml, root, 1.0));
        snap_pts.push(node(end));

        for line in &root.lines {
            if line.points.is_empty() {
                continue;
            }
            let mut curve_start: Option<[f64; 3]> = None;

            if !invisible {
                if !first {
                    points.push(nan);
                }
                first = false;

                // Build the full control-point list: line.points + leader end
                let mut ctrl: Vec<[f64; 3]> = line.points.iter().map(&p3).collect();

                let last_f = *ctrl.last().unwrap_or(&end);

                let dist = ((last_f[0] - end[0]).powi(2) + (last_f[1] - end[1]).powi(2)).sqrt();

                if dist > 1e-9 {
                    ctrl.push(end);
                }
                for &c in &ctrl {
                    key_verts.push(c);
                    snap_pts.push(node(c));
                }

                if line_path_type(ml, line) == MultiLeaderPathType::Spline && ctrl.len() >= 2 {
                    // The curve runs on to the landing's text end; it has no
                    // separate landing.
                    let mut through = ctrl.clone();
                    if draws_landing(ml, root) {
                        *through.last_mut().unwrap() = text_side;
                    }
                    let landing = toward_the_text(ml, root);
                    let curve = spline_into_landing(&through, [landing.x, landing.y]);
                    curve_start = curve.get(1).copied();
                    points.extend(curve);
                } else {
                    for &c in &ctrl {
                        points.push(c);
                    }
                }

                for i in 0..ctrl.len().saturating_sub(1) {
                    let a = ctrl[i];
                    let b = ctrl[i + 1];
                    tangents.push(TangentGeom::Line {
                        p1: [a[0] as f32, a[1] as f32, a[2] as f32],
                        p2: [b[0] as f32, b[1] as f32, b[2] as f32],
                    });
                }
            }

            // Arrowhead; a leader of type None draws neither it nor the landing.
            if draw_arrow && !invisible {
                let tip_f = p3(&line.points[0]);
                // A curve leaves the tip along its own first step.
                let next = match curve_start {
                    Some(c) => c,
                    None => line.points.get(1).map_or(end, p3),
                };
                let dx = next[0] - tip_f[0];
                let dy = next[1] - tip_f[1];
                let dl = (dx * dx + dy * dy).sqrt().max(1e-9);
                let (dx, dy) = (dx / dl, dy / dl);
                let a = std::f64::consts::PI / 6.0;
                let (s, c) = a.sin_cos();
                points.push(nan);
                points.push([
                    tip_f[0] + (dx * c - dy * s) * arrow_size,
                    tip_f[1] + (dx * s + dy * c) * arrow_size,
                    tip_f[2],
                ]);
                points.push(tip_f);
                points.push([
                    tip_f[0] + (dx * c + dy * s) * arrow_size,
                    tip_f[1] + (-dx * s + dy * c) * arrow_size,
                    tip_f[2],
                ]);
            }
        }

        // The landing, from the leader's end to its own on the text's side.
        if draws_landing(ml, root) && !invisible && !spline_root(ml, root) {
            points.push(nan);
            points.push(cp_f);
            points.push(text_side);
        }
    }

    let mut fill_tris = Vec::new();
    if let Some(text) = LeaderText::stored(ml, document).map(|text| text.placed()) {
        let z = text.insertion[2];
        snap_pts.push(node(text.insertion));
        for ts in &text.layout.strokes {
            let ox = ts.origin[0];
            let oy = ts.origin[1];
            let (strokes, fills) = ts.outlines();
            for stroke in strokes.iter() {
                if stroke.len() < 2 {
                    continue;
                }
                points.push(nan);
                for &[x, y] in stroke {
                    points.push([ox + x as f64, oy + y as f64, z]);
                }
            }
            for &[x, y] in fills.iter() {
                fill_tris.push([ox + x as f64, oy + y as f64, z]);
            }
        }
    }

    if points.is_empty() {
        return None;
    }

    Some(RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Lines(points),
        snap_pts,
        tangent_geoms: tangents,
        key_vertices: key_verts,
        fill_tris,
    })
}

// ── Grips ──────────────────────────────────────────────────────────────────
//
// Leader vertices come first, followed by optional elbow, text, and width grips.

/// The direction from the text's place to the far edge of its box, half as long
/// for a centred text, and that edge (the wrap-width grip position). The box
/// width is the explicit wrap width when set, else the natural laid-out width.
pub fn text_box_geom(ml: &MultiLeader) -> (DVec3, DVec3) {
    // Flow axis + far-edge grip point of the MText box: along the rotated
    // baseline for horizontal flow, DOWN the column for vertical — matches
    // the render, so the wrap-width grip rides (and drags) the same limit
    // the layout wraps at.
    let ctx = &ml.context;
    let tl = ctx.text_location;
    let vertical = matches!(
        ctx.text_flow_direction,
        document::entities::multileader::FlowDirectionType::Vertical
    );
    let (h_anchor, v_anchor) = attachment_anchors(ctx.text_attachment_point);
    let (dir, k) = crate::entities::text_support::flow_grip_axis(
        reading_angle(ml),
        vertical,
        h_anchor,
        v_anchor,
    );
    let dir = coordinates_of(ml).vector_to_world(dir) * k;
    let height = if ctx.text_height > 0.0 {
        ctx.text_height
    } else {
        ml.text_height * ml.scale_factor
    };
    let extent = if ctx.text_width > 1e-6 {
        ctx.text_width
    } else {
        let style = ResolvedTextStyle {
            font_name: "STANDARD".to_string(),
            width_factor: 1.0,
            oblique_angle: 0.0,
            ..Default::default()
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: &ctx.text_string,
            insertion: [0.0, 0.0, 0.0],
            height: height as f32,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Top,
            line_spacing_factor: ctx.line_spacing_factor as f32,
            exact_line_spacing: matches!(
                ctx.line_spacing_style,
                document::entities::LineSpacingStyle::Exactly
            ),
            rectangle_height: 0.0,
            vertical_text: vertical,
            want_glyph_boxes: false,
            break_long_words: false,
        });
        let lb = layout.local_bounds;
        let nat = if lb[0] <= lb[2] {
            if vertical {
                (lb[3] - lb[1]) as f64
            } else {
                (lb[2] - lb[0]) as f64
            }
        } else {
            height
        };
        nat.max(height)
    };
    (dir, dvec(tl) + dir * extent)
}

/// The direction the text of a multileader reads in, unit length, in the
/// drawing, and the one its lines stand up in.
pub fn reading_axes(ml: &MultiLeader) -> [Vector3; 2] {
    let plane = coordinates_of(ml);
    let stored = dvec(ml.context.text_direction);
    let along = stored - plane.z * stored.dot(plane.z);
    let along = along.try_normalize().unwrap_or_else(|| {
        let (sin, cos) = ml.context.text_rotation.sin_cos();
        plane.x * cos + plane.y * sin
    });
    [vector(along), vector(plane.z.cross(along))]
}

pub fn mleader_landing_geom(ml: &MultiLeader) -> Option<(DVec3, DVec3, f64, f64, f64)> {
    if ml.content_type != LeaderContentType::MText || !ml.enable_landing || !ml.enable_dogleg {
        return None;
    }

    let text = DVec3::new(
        ml.context.text_location.x,
        ml.context.text_location.y,
        ml.context.text_location.z,
    );

    let axis = dvec(reading_axes(ml)[0]);

    let leader_ref = ml
        .context
        .leader_roots
        .first()
        .and_then(|root| root.lines.first())
        .and_then(|line| line.points.last())
        .map(|p| DVec3::new(p.x, p.y, p.z))
        .or_else(|| {
            ml.context.leader_roots.first().map(|root| {
                DVec3::new(
                    root.connection_point.x,
                    root.connection_point.y,
                    root.connection_point.z,
                )
            })
        })
        .unwrap_or(text);

    let sign = if (text - leader_ref).dot(axis) >= 0.0 {
        1.0
    } else {
        -1.0
    };

    let dogleg = ml
        .context
        .leader_roots
        .first()
        .map(|root| root.landing_distance.max(0.0))
        .unwrap_or_else(|| ml.dogleg_length.max(0.0));

    let gap = ml.context.landing_gap.max(0.0);

    if dogleg <= 1.0e-9 {
        return None;
    }

    // The landing starts at the first root's connection point; the text
    // location is the text's corner, off the landing line.
    let elbow = ml
        .context
        .leader_roots
        .first()
        .map(|root| {
            DVec3::new(
                root.connection_point.x,
                root.connection_point.y,
                root.connection_point.z,
            )
        })
        .unwrap_or_else(|| text - axis * (sign * (dogleg + gap)));

    Some((elbow, axis, sign, dogleg, gap))
}

/// Where the text sits off its landing line, across the reading direction.
pub fn text_offset_across(ml: &MultiLeader, elbow: DVec3, axis: DVec3) -> DVec3 {
    let text = DVec3::new(
        ml.context.text_location.x,
        ml.context.text_location.y,
        ml.context.text_location.z,
    );
    let rel = text - elbow;
    rel - axis * rel.dot(axis)
}

/// Add a leader line ending at `arrow` the way MLEADEREDIT does: onto the
/// leader root on the arrow's side of the text, or onto a new root landing on
/// the text's other side. Other contents take the line on the first root.
pub fn add_leader_line(ml: &mut MultiLeader, arrow: document::types::Vector3) {
    let template = ml
        .context
        .leader_roots
        .iter()
        .flat_map(|root| root.lines.first())
        .next()
        .cloned();
    // A new leader line takes the lowest index no line uses. The
    // line count repeats an index once a leader has been removed.
    let used: Vec<i32> = ml
        .context
        .leader_roots
        .iter()
        .flat_map(|root| root.lines.iter().map(|line| line.index))
        .collect();
    let index = (0..).find(|i| !used.contains(i)).unwrap_or(0);
    let mut target = 0usize;
    if ml.content_type == LeaderContentType::MText && !ml.context.leader_roots.is_empty() {
        let tl = ml.context.text_location;
        let [reading, up] = reading_axes(ml);
        let (_, far) = text_box_geom(ml);
        let span = (vector(far) - tl).dot(&reading);
        let side = |p: &document::types::Vector3| {
            let along = (*p - tl).dot(&reading);
            if along >= span * 0.5 {
                1.0
            } else {
                -1.0
            }
        };
        let arrow_side = side(&arrow);
        match ml
            .context
            .leader_roots
            .iter()
            .position(|root| side(&root.connection_point) == arrow_side)
        {
            Some(found) => target = found,
            None => {
                let landing = ml.context.leader_roots[0].landing_distance;
                let reach = landing + ml.context.landing_gap.max(0.0);
                let edge = if arrow_side > 0.0 {
                    span.max(0.0)
                } else {
                    span.min(0.0)
                };
                let along = edge + arrow_side * reach;
                let template_root = ml.context.leader_roots[0].clone();
                // Same height across the text as the first root's landing.
                let across = (template_root.connection_point - tl).dot(&up);
                let root = ml.context.add_leader_root();
                root.connection_point = tl + reading * along + up * across;
                root.direction = reading * -arrow_side;
                root.landing_distance = landing;
                root.text_attachment_direction = template_root.text_attachment_direction;
                target = ml.context.leader_roots.len() - 1;
            }
        }
    }
    if ml.context.leader_roots.is_empty() {
        ml.context.add_leader_root();
    }
    let root = &mut ml.context.leader_roots[target];
    let line = root.create_line(vec![arrow]);
    line.index = index;
    if let Some(template) = template {
        line.path_type = template.path_type;
        line.line_color = template.line_color;
        line.line_type_handle = template.line_type_handle;
        line.line_weight = template.line_weight;
        line.arrowhead_handle = template.arrowhead_handle;
        line.arrowhead_size = template.arrowhead_size;
        line.override_flags = template.override_flags;
    } else {
        line.path_type = ml.path_type;
        line.line_color = ml.line_color;
        line.line_type_handle = ml.line_type_handle;
        line.line_weight = ml.line_weight;
        line.arrowhead_handle = ml.arrowhead_handle;
        line.arrowhead_size = ml.arrowhead_size;
    }
}

pub fn set_mleader_text_location(ml: &mut MultiLeader, location: DVec3) {
    let location = document::types::Vector3::new(location.x, location.y, location.z);
    let shift = location - ml.context.text_location;
    ml.context.text_location = location;
    ml.context.content_base_point = ml.context.content_base_point + shift;
}

/// Move the text to `location` with the landings that hold it; the arrowheads
/// stay where they point.
pub fn move_mleader_text(ml: &mut MultiLeader, location: DVec3) {
    let from = ml.context.text_location;
    set_mleader_text_location(ml, location);
    let shift = ml.context.text_location - from;
    for root in &mut ml.context.leader_roots {
        root.connection_point = root.connection_point + shift;
    }
}

pub fn grips(ml: &MultiLeader) -> Vec<GripDef> {
    let mut result = Vec::new();
    let mut id = 0usize;

    for root in &ml.context.leader_roots {
        for line in &root.lines {
            for p in &line.points {
                result.push(square_grip(id, DVec3::new(p.x, p.y, p.z)));

                id += 1;
            }
        }
    }

    if ml.content_type == LeaderContentType::MText {
        // The landing's start, then its end (a triangle pointing at the
        // text: drag it to lengthen the landing).
        if let Some((elbow, axis, sign, dogleg, _)) = mleader_landing_geom(ml) {
            result.push(square_grip(id, elbow));
            id += 1;
            let mut end = triangle_grip(id, elbow + axis * (sign * dogleg));
            end.dir = Some(axis * sign);
            result.push(end);
            id += 1;
        }

        let tl = &ml.context.text_location;

        result.push(square_grip(id, DVec3::new(tl.x, tl.y, tl.z)));

        id += 1;

        // A wrap width shows its own triangle; text without one has none.
        if ml.context.text_width > 1.0e-9 {
            let (_, far) = text_box_geom(ml);
            result.push(triangle_grip(id, far));
        }
    }

    if ml.content_type == LeaderContentType::Block {
        let at = &ml.context.block_content_location;
        result.push(square_grip(id, DVec3::new(at.x, at.y, at.z)));
    }

    result
}

/// Moves a multileader's block by `shift`: the leader's end goes with it and
/// the arrowheads stay. A single leader changes to the block's other side
/// when the block passes over its arrow.
fn move_block_content(ml: &mut MultiLeader, shift: DVec3) {
    let shift = document::types::Vector3::new(shift.x, shift.y, shift.z);
    let context = &mut ml.context;
    for point in [&mut context.block_content_location, &mut context.content_base_point, &mut context.base_point] {
        *point = *point + shift;
    }
    for root in &mut context.leader_roots {
        root.connection_point = root.connection_point + shift;
    }
    let middle = context.block_content_location;
    let [root] = context.leader_roots.as_mut_slice() else {
        return;
    };
    let Some(arrow) = root.lines.first().and_then(|line| line.points.first()).copied() else {
        return;
    };
    let ahead = |p: document::types::Vector3| (p - middle).dot(&root.direction);
    // Mirrored about the block's middle, which a tag's insertion point is.
    let (end, past) = (ahead(root.connection_point), ahead(arrow));
    let square = root.direction.dot(&root.direction);
    if square > 1e-18 && end < 0.0 && past > -end {
        let connection = root.connection_point - root.direction * (2.0 * end / square);
        context.content_base_point = connection;
        root.connection_point = connection;
        root.direction = root.direction * -1.0;
    }
}

/// Sentinel grip id meaning "translate the whole multileader" — used by the
/// text grip's "Move with Leader" action so the leader follows the text.
pub const MOVE_ALL_GRIP: usize = usize::MAX;

/// Whether a grip changes where the text meets its landing or how its lines
/// break: the ends of the landing and the width.
pub fn grip_moves_the_text(ml: &MultiLeader, grip_id: usize) -> bool {
    let roots = &ml.context.leader_roots;
    let lines = roots.iter().flat_map(|root| &root.lines);
    let vertices: usize = lines.map(|line| line.points.len()).sum();
    let text = vertices + mleader_landing_geom(ml).map_or(0, |_| 2);
    (vertices..=text + 1).contains(&grip_id) && grip_id != text
}

pub fn apply_grip(ml: &mut MultiLeader, grip_id: usize, apply: GripApply) {
    if grip_id == MOVE_ALL_GRIP {
        let (dx, dy, dz) = match apply {
            GripApply::Translate(d) => (d.x, d.y, d.z),

            GripApply::Absolute(a) => (
                a.x - ml.context.text_location.x,
                a.y - ml.context.text_location.y,
                a.z - ml.context.text_location.z,
            ),
        };

        for root in &mut ml.context.leader_roots {
            for line in &mut root.lines {
                for p in &mut line.points {
                    p.x += dx;
                    p.y += dy;
                    p.z += dz;
                }
            }

            root.connection_point.x += dx;
            root.connection_point.y += dy;
            root.connection_point.z += dz;
        }

        set_mleader_text_location(
            ml,
            DVec3::new(
                ml.context.text_location.x + dx,
                ml.context.text_location.y + dy,
                ml.context.text_location.z + dz,
            ),
        );

        return;
    }

    let mut idx = 0usize;

    for root in &mut ml.context.leader_roots {
        for line in &mut root.lines {
            for p in &mut line.points {
                if idx == grip_id {
                    match apply {
                        GripApply::Absolute(a) => {
                            p.x = a.x;
                            p.y = a.y;
                            p.z = a.z;
                        }

                        GripApply::Translate(d) => {
                            p.x += d.x;
                            p.y += d.y;
                            p.z += d.z;
                        }
                    }

                    return;
                }

                idx += 1;
            }
        }
    }

    if ml.content_type == LeaderContentType::Block && grip_id == idx {
        let old = ml.context.block_content_location;
        let shift = match apply {
            GripApply::Absolute(a) => DVec3::new(a.x - old.x, a.y - old.y, a.z - old.z),
            GripApply::Translate(d) => DVec3::new(d.x, d.y, d.z),
        };
        move_block_content(ml, shift);
        return;
    }

    if ml.content_type != LeaderContentType::MText {
        return;
    }

    let landing = mleader_landing_geom(ml);

    if let Some((old_elbow, axis, old_sign, dogleg, gap)) = landing {
        if grip_id == idx {
            let target = match apply {
                GripApply::Absolute(a) => DVec3::new(a.x, a.y, a.z),
                GripApply::Translate(d) => old_elbow + DVec3::new(d.x, d.y, d.z),
            };
            let arrow = ml
                .context
                .leader_roots
                .first()
                .and_then(|root| root.lines.first())
                .and_then(|line| line.points.first())
                .map(|p| DVec3::new(p.x, p.y, p.z))
                .unwrap_or(old_elbow);
            let side_distance = (target - arrow).dot(axis);
            let flip_tol = (dogleg * 0.10).max(1.0e-6);
            let new_sign = if side_distance > flip_tol {
                1.0
            } else if side_distance < -flip_tol {
                -1.0
            } else {
                old_sign
            };
            let across = text_offset_across(ml, old_elbow, axis);
            set_mleader_text_side(ml, new_sign >= 0.0);
            set_mleader_text_location(ml, target + axis * (new_sign * (dogleg + gap)) + across);

            if let Some(root) = ml.context.leader_roots.first_mut() {
                root.connection_point.x = target.x;
                root.connection_point.y = target.y;
                root.connection_point.z = target.z;
                root.direction.x = axis.x * new_sign;
                root.direction.y = axis.y * new_sign;
                root.direction.z = axis.z * new_sign;
            }
            return;
        }

        idx += 1;

        // Landing end: lengthen the landing along its own line; the text
        // keeps its gap past the new end.
        if grip_id == idx {
            let old_end = old_elbow + axis * (old_sign * dogleg);
            let target = match apply {
                GripApply::Absolute(a) => DVec3::new(a.x, a.y, a.z),
                GripApply::Translate(d) => old_end + DVec3::new(d.x, d.y, d.z),
            };
            let new_length = ((target - old_elbow).dot(axis) * old_sign).max(1.0e-6);
            let across = text_offset_across(ml, old_elbow, axis);
            set_mleader_text_location(
                ml,
                old_elbow + axis * (old_sign * (new_length + gap)) + across,
            );
            ml.dogleg_length = new_length;
            for root in &mut ml.context.leader_roots {
                root.landing_distance = new_length;
            }
            return;
        }

        idx += 1;
    }

    // Text: the content moves and its landing follows; the arrowheads stay.
    if grip_id == idx {
        let old_text = DVec3::new(
            ml.context.text_location.x,
            ml.context.text_location.y,
            ml.context.text_location.z,
        );
        let target = match apply {
            GripApply::Absolute(a) => DVec3::new(a.x, a.y, a.z),
            GripApply::Translate(d) => old_text + DVec3::new(d.x, d.y, d.z),
        };
        move_mleader_text(ml, target);
        return;
    }

    idx += 1;

    if grip_id == idx {
        let (dir, far) = text_box_geom(ml);

        let to = match apply {
            GripApply::Absolute(a) => a,

            GripApply::Translate(d) => far + d,
        };

        let from = dvec(ml.context.text_location);

        let proj = (to - from).dot(dir) / dir.length_squared().max(1.0e-12);

        let min_w = drawn_text_height(ml) * 0.5;

        set_text_width(ml, proj.max(min_w));
    }
}

// ── Properties ─────────────────────────────────────────────────────────────

/// The nine horizontal text-attachment options, indexed 1:1 to
/// `TextAttachmentType` values 0–8 (values 9/10 are the vertical set), named
/// as AutoCAD names each stored value. The codec's variant names for 5–8 are
/// one place off: 6 (`BottomOfTopLineUnderlineBottomLine`) is AutoCAD's
/// "Underline top line" and 7 (`BottomOfTopLineUnderlineTopLine`) its
/// "Bottom of top line".
pub const ATTACH_LABELS: [&str; 9] = [
    "Top of top line",
    "Middle of top line",
    "Middle of text",
    "Middle of bottom line",
    "Bottom of bottom line",
    "Underline bottom line",
    "Underline top line",
    "Bottom of top line",
    "Underline all text",
];

pub fn attachment_str(a: &TextAttachmentType) -> &'static str {
    match a {
        TextAttachmentType::TopOfTopLine => ATTACH_LABELS[0],
        TextAttachmentType::MiddleOfTopLine => ATTACH_LABELS[1],
        TextAttachmentType::MiddleOfText => ATTACH_LABELS[2],
        TextAttachmentType::MiddleOfBottomLine => ATTACH_LABELS[3],
        TextAttachmentType::BottomOfBottomLine => ATTACH_LABELS[4],
        TextAttachmentType::BottomLine => ATTACH_LABELS[5],
        TextAttachmentType::BottomOfTopLineUnderlineBottomLine => ATTACH_LABELS[6],
        TextAttachmentType::BottomOfTopLineUnderlineTopLine => ATTACH_LABELS[7],
        TextAttachmentType::BottomOfTopLineUnderlineAll => ATTACH_LABELS[8],
        TextAttachmentType::CenterOfText => "Center of text",
        TextAttachmentType::CenterOfTextOverline => "Center of text (overline)",
    }
}

/// The path a leader line is drawn with. A line's own path type counts only
/// when its override flags say so; otherwise the MultiLeader's applies, so a
/// spline leader whose lines store a stale straight type still curves, and a
/// straight line inside a spline leader keeps its override.
pub fn line_path_type(ml: &MultiLeader, line: &document::entities::LeaderLine) -> MultiLeaderPathType {
    if line
        .override_flags
        .contains(document::entities::LeaderLinePropertyOverrideFlags::PATH_TYPE)
    {
        line.path_type
    } else {
        ml.path_type
    }
}

pub fn leader_type_str(pt: &MultiLeaderPathType) -> &'static str {
    match pt {
        MultiLeaderPathType::Spline => "Spline",
        MultiLeaderPathType::Invisible => "None",
        MultiLeaderPathType::StraightLineSegments => "Straight",
    }
}

pub fn text_align_str(a: &TextAlignmentType) -> &'static str {
    match a {
        TextAlignmentType::Left => "Left",
        TextAlignmentType::Center => "Center",
        TextAlignmentType::Right => "Right",
    }
}

pub fn flow_dir_str(d: &FlowDirectionType) -> &'static str {
    match d {
        FlowDirectionType::Horizontal => "Left to right",
        FlowDirectionType::Vertical => "Top to bottom",
        FlowDirectionType::ByStyle => "By style",
    }
}

pub fn attach_dir_str(d: &TextAttachmentDirectionType) -> &'static str {
    match d {
        TextAttachmentDirectionType::Horizontal => "Horizontal",
        TextAttachmentDirectionType::Vertical => "Vertical",
    }
}

pub fn line_style_str(s: &LineSpacingStyle) -> &'static str {
    match s {
        LineSpacingStyle::Exactly => "Exactly",
        _ => "At least",
    }
}

/// A Yes/No list, as the reference shows its on/off rows.
pub fn bool_toggle(label: &str, field: &'static str, value: bool) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::Choice {
            selected: if value { t!("Yes") } else { t!("No") }.into_owned(),
            options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
        },
    }
}

/// A Yes/No row's pick as the "true" / "false" its field reads.
pub fn yes_no_value(field: &str, value: &str) -> String {
    let flag = matches!(
        field,
        "text_frame"
            | "enable_landing"
            | "enable_dogleg"
            | "extend_leader_to_text"
            | "enable_annotation_scale"
            | "background_mask_fill_on"
    );
    if !flag || value == "toggle" || value == "true" || value == "false" {
        return value.to_string();
    }
    (value.eq_ignore_ascii_case("yes") || value == t!("Yes").as_ref()).to_string()
}

pub fn choice(label: &str, field: &'static str, selected: &str, opts: &[&str]) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::Choice {
            selected: selected.to_string(),
            options: opts.iter().map(|s| s.to_string()).collect(),
        },
    }
}

pub fn hexh(h: Option<document::Handle>) -> String {
    match h {
        Some(h) if !h.is_null() => format!("{:X}", h.value()),
        _ => "(none)".to_string(),
    }
}

/// The height the leader's text draws at: its context's (an annotative
/// leader's current scale), else the style height times the overall scale.
/// Line space distance is measured on it.
pub fn drawn_text_height(ml: &MultiLeader) -> f64 {
    if ml.context.text_height > 0.0 {
        ml.context.text_height
    } else {
        ml.text_height * ml.scale_factor
    }
}

/// A text or arrowhead size as the panel shows and edits it: the drawn size in
/// the context before its scale. A DWG stores no text height on the entity and
/// its arrowhead size may differ from the drawn one, so the entity's own value
/// only stands in for a context that has none.
fn unscaled_size(ml: &MultiLeader, drawn: f64, own: f64) -> f64 {
    let scale = ml.context.scale_factor;
    if drawn > 0.0 && scale > 1.0e-12 {
        drawn / scale
    } else {
        own
    }
}

/// The text height the panel shows.
pub fn panel_text_height(ml: &MultiLeader) -> f64 {
    unscaled_size(ml, ml.context.text_height, ml.text_height)
}

pub fn properties(ml: &MultiLeader) -> Vec<PropSection> {
    let ctx = &ml.context;

    // ── Misc ─────────────────────────────────────────────────────────────
    let misc = PropSection {
        title: t!("Misc").into_owned(),
        props: vec![
            // Overall scale is grayed when annotative (annotation scale drives sizing).
            // An annotative leader shows 0 there (measured).
            // A factor shows as a plain decimal, which the factor reader takes.
            if ml.enable_annotation_scale {
                ro(
                    t!("Overall scale").as_ref(),
                    "scale_factor",
                    crate::entities::common::format_decimal(0.0),
                )
            } else {
                crate::entities::common::edit_factor_prop(
                    t!("Overall scale").as_ref(),
                    "scale_factor",
                    ml.scale_factor,
                )
            },
            // Style name is resolved from style_handle by the panel builder (needs doc).
            ro(
                t!("Multileader style").as_ref(),
                "mleader_style",
                "Standard",
            ),
            bool_toggle(
                t!("Annotative").as_ref(),
                "annotative",
                ml.enable_annotation_scale,
            ),
        ],
    };

    // ── Leaders ──────────────────────────────────────────────────────────
    // Landing rows are folded in here: the standalone "Leader Structure" group
    // is a style-dialog tab, not a palette group.
    let leader_count = ctx
        .leader_roots
        .iter()
        .map(|root| root.lines.len())
        .sum::<usize>();
    let mut leader_props = vec![
        ro(
            t!("Leaders").as_ref(),
            "leader_count",
            leader_count.to_string(),
        ),
        choice(
            t!("Leader type").as_ref(),
            "path_type",
            leader_type_str(&ml.path_type),
            &["Straight", "Spline", "None"],
        ),
        Property {
            label: t!("Leader color").into_owned(),
            field: "line_color",
            value: PropValue::ColorChoice(ml.line_color),
        },
        // Linetype name resolved from line_type_handle by the panel builder.
        ro(
            t!("Leader linetype").as_ref(),
            "line_type_handle",
            "ByBlock",
        ),
        Property {
            label: t!("Leader lineweight").into_owned(),
            field: "line_weight",
            value: PropValue::FieldLwChoice {
                field: "line_weight",
                value: ml.line_weight,
            },
        },
        // Arrowhead block name resolved by the panel builder (default "Closed filled").
        ro(
            t!("Arrowhead").as_ref(),
            "arrowhead_handle",
            "Closed filled",
        ),
        edit(
            t!("Arrowhead Size").as_ref(),
            "arrowhead_size",
            unscaled_size(ml, ctx.arrowhead_size, ml.arrowhead_size),
        ),
        bool_toggle(
            t!("Horizontal Landing").as_ref(),
            "enable_dogleg",
            ml.enable_dogleg,
        ),
        num_row(
            t!("Landing distance").as_ref(),
            "landing_distance",
            if ml.enable_dogleg {
                ml.dogleg_length
            } else {
                0.0
            },
            ml.enable_dogleg,
        ),
    ];
    // The extension is an MText-only landing option. It is absent for block
    // content and whenever the horizontal landing itself is disabled.
    if ml.content_type == LeaderContentType::MText && ml.enable_dogleg {
        leader_props.push(bool_toggle(
            t!("Leader extension").as_ref(),
            "extend_leader_to_text",
            ml.extend_leader_to_text,
        ));
    }
    let leaders = PropSection {
        title: t!("Leaders").into_owned(),
        props: leader_props,
    };

    // ── Text (shown only for MText content) ──────────────────────────────
    let text = PropSection {
        title: t!("Text").into_owned(),
        props: vec![
            Property {
                label: t!("Contents").into_owned(),
                field: "text_string",
                value: PropValue::PlainText(ctx.text_string.clone()),
            },
            // Text-style name resolved from text_style_handle by the panel builder.
            ro(t!("Text style").as_ref(), "text_style_handle", "Standard"),
            choice(
                t!("Justify").as_ref(),
                "text_alignment",
                // The value the lines are drawn with.
                text_align_str(&mleader_justify(ml)),
                &["Left", "Center", "Right"],
            ),
            choice(
                t!("Direction").as_ref(),
                "text_flow_direction",
                flow_dir_str(&ctx.text_flow_direction),
                &["By style", "Left to right", "Top to bottom"],
            ),
            edit(t!("Width").as_ref(), "text_width", ctx.text_width),
            edit(t!("Height").as_ref(), "text_height", panel_text_height(ml)),
            edit_angle(
                t!("Rotation").as_ref(),
                "text_rotation",
                ctx.text_rotation.to_degrees(),
            ),
            crate::entities::common::edit_factor_prop(
                t!("Line space factor").as_ref(),
                "line_spacing",
                ctx.line_spacing_factor,
            ),
            edit(
                t!("Line space distance").as_ref(),
                "line_space_distance",
                drawn_text_height(ml) * 1.666_666_666_666_667 * ctx.line_spacing_factor,
            ),
            choice(
                t!("Line space style").as_ref(),
                "line_space_style",
                line_style_str(&ctx.line_spacing_style),
                &["At least", "Exactly"],
            ),
            bool_toggle(
                t!("Background mask").as_ref(),
                "background_mask_fill_on",
                ctx.background_mask_fill_on,
            ),
            choice(
                t!("Attachment type").as_ref(),
                "text_attachment_direction",
                attach_dir_str(&ml.text_attachment_direction),
                &["Horizontal", "Vertical"],
            ),
            edit(
                t!("Landing gap").as_ref(),
                "landing_gap",
                ctx.landing_gap / ctx.scale_factor.max(1.0e-12),
            ),
            bool_toggle(t!("Text frame").as_ref(), "text_frame", ml.text_frame),
        ],
    };
    let mut text = text;
    let attachment_insert = text.props.len().saturating_sub(2);
    let attachment_rows = match ml.text_attachment_direction {
        TextAttachmentDirectionType::Horizontal => vec![
            choice(
                t!("Left Attachment").as_ref(),
                "text_left_attachment",
                attachment_str(&ml.text_left_attachment),
                &ATTACH_LABELS,
            ),
            choice(
                t!("Right Attachment").as_ref(),
                "text_right_attachment",
                attachment_str(&ml.text_right_attachment),
                &ATTACH_LABELS,
            ),
        ],
        TextAttachmentDirectionType::Vertical => vec![
            choice(
                t!("Top Attachment").as_ref(),
                "text_top_attachment",
                attachment_str(&ml.text_top_attachment),
                &ATTACH_LABELS,
            ),
            choice(
                t!("Bottom Attachment").as_ref(),
                "text_bottom_attachment",
                attachment_str(&ml.text_bottom_attachment),
                &ATTACH_LABELS,
            ),
        ],
    };
    text.props
        .splice(attachment_insert..attachment_insert, attachment_rows);

    // ── Block ────────────────────────────────────────────────────────────
    let block = PropSection {
        title: t!("Block").into_owned(),
        props: vec![
            ro(
                t!("Source block").as_ref(),
                "block_content_handle",
                hexh(ml.block_content_handle),
            ),
            choice(
                t!("Attachment").as_ref(),
                "block_connection_type",
                match ml.block_connection_type {
                    BlockContentConnectionType::BasePoint => "Insertion point",
                    BlockContentConnectionType::BlockExtents => "Extents",
                },
                &["Extents", "Insertion point"],
            ),
            crate::entities::common::edit_factor_prop(
                t!("Scale").as_ref(),
                "block_scale",
                unscaled_size(ml, drawn_block_scale(ml).x.abs(), ml.block_scale.x),
            ),
        ],
    };

    // Text and Block groups are mutually exclusive, keyed on the content type;
    // only one is ever shown (neither for None/Tolerance).
    let mut sections = vec![misc, leaders];
    match ml.content_type {
        LeaderContentType::MText => sections.push(text),
        LeaderContentType::Block => sections.push(block),
        _ => {}
    }
    sections
}

pub fn apply_geom_prop(ml: &mut MultiLeader, field: &str, value: &str) {
    // Each row reads with its kind: a length takes unit names, an angle is in
    // the drawing's angle unit, a factor has no unit.
    let kind = match field {
        "block_rotation" | "text_rotation" => crate::entities::common::PropKind::Angle,
        "background_scale_factor" | "scale_factor" | "block_scale" | "line_spacing" => {
            crate::entities::common::PropKind::Factor
        }
        _ => crate::entities::common::PropKind::Length,
    };
    let f64 = |s: &str| -> Option<f64> { crate::entities::common::parse_prop(s, kind) };
    let value = yes_no_value(field, value);
    let value = value.as_str();

    match field {
        "content_type" => change_content(ml, |ml| {
            ml.content_type = match value {
                "Block" => LeaderContentType::Block,
                "MText" => LeaderContentType::MText,
                "Tolerance" => LeaderContentType::Tolerance,
                _ => LeaderContentType::None,
            };
        }),
        "text_string" => set_text(ml, value.to_string()),
        "text_height" => {
            if let Some(v) = f64(value) {
                ml.text_height = v;
                ml.context.text_height = v * ml.context.scale_factor.max(1.0e-12);
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::TEXT_HEIGHT);
            }
        }
        "text_x" | "text_y" | "text_z" => {
            if let Some(v) = f64(value) {
                let at = ml.context.text_location;
                let to = match field {
                    "text_x" => DVec3::new(v, at.y, at.z),
                    "text_y" => DVec3::new(at.x, v, at.z),
                    _ => DVec3::new(at.x, at.y, v),
                };
                move_mleader_text(ml, to);
            }
        }
        "text_frame" => {
            ml.text_frame = if value == "toggle" {
                !ml.text_frame
            } else {
                value == "true"
            };
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_FRAME);
        }
        "path_type" => {
            ml.path_type = match value {
                "Spline" => MultiLeaderPathType::Spline,
                "None" => MultiLeaderPathType::Invisible,
                _ => MultiLeaderPathType::StraightLineSegments,
            };
            for root in &mut ml.context.leader_roots {
                for line in &mut root.lines {
                    line.path_type = ml.path_type;
                    line.override_flags
                        .insert(document::entities::LeaderLinePropertyOverrideFlags::PATH_TYPE);
                }
            }
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::PATH_TYPE);
        }
        "enable_landing" => {
            ml.enable_landing = if value == "toggle" {
                !ml.enable_landing
            } else {
                value == "true"
            };
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::ENABLE_LANDING);
        }
        "enable_dogleg" => {
            ml.enable_dogleg = if value == "toggle" {
                !ml.enable_dogleg
            } else {
                value == "true"
            };
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::ENABLE_DOGLEG);
        }
        "extend_leader_to_text" => {
            ml.extend_leader_to_text = if value == "toggle" {
                !ml.extend_leader_to_text
            } else {
                value == "true"
            }
        }
        "enable_annotation_scale" => {
            ml.enable_annotation_scale = if value == "toggle" {
                !ml.enable_annotation_scale
            } else {
                value == "true"
            }
        }
        "background_fill_enabled" => {
            ml.context.background_fill_enabled = if value == "toggle" {
                !ml.context.background_fill_enabled
            } else {
                value == "true"
            }
        }
        "background_mask_fill_on" => {
            ml.context.background_mask_fill_on = if value == "toggle" {
                !ml.context.background_mask_fill_on
            } else {
                value == "true"
            };
            // Properties offers only this switch, no fill colour, so a mask
            // switched on there fills with the drawing background. Without a
            // colour of its own the fill would inherit the text colour and
            // hide the text (#2131).
            if ml.context.background_mask_fill_on
                && ml.context.background_fill_color.rgb().is_none()
            {
                ml.context.background_fill_enabled = true;
            }
        }
        "background_scale_factor" => {
            if let Some(v) = f64(value) {
                if v > 0.0 {
                    ml.context.background_scale_factor = v;
                }
            }
        }
        "background_transparency" => {
            if let Ok(v) = value.trim().parse::<i32>() {
                ml.context.background_transparency = v.clamp(0, 90);
            }
        }
        "dogleg_length" => {
            if let Some(v) = f64(value) {
                ml.dogleg_length = v;
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::LANDING_DISTANCE);
            }
        }
        "arrowhead_size" => {
            if let Some(v) = f64(value) {
                ml.arrowhead_size = v;
                ml.context.arrowhead_size = v * ml.context.scale_factor.max(1.0e-12);
                for root in &mut ml.context.leader_roots {
                    for line in &mut root.lines {
                        line.arrowhead_size = v;
                        line.override_flags.insert(
                            document::entities::LeaderLinePropertyOverrideFlags::ARROWHEAD_SIZE,
                        );
                    }
                }
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::ARROWHEAD_SIZE);
            }
        }
        "scale_factor" => {
            if let Some(v) = f64(value) {
                if v > 0.0 {
                    let old = ml.context.scale_factor.max(1.0e-12);
                    let ratio = v / old;
                    let block = drawn_block_scale(ml);
                    ml.scale_factor = v;
                    ml.context.scale_factor = v;
                    ml.context.arrowhead_size *= ratio;
                    ml.context.text_height *= ratio;
                    ml.context.landing_gap *= ratio;
                    ml.context.block_content_scale = block * ratio;
                    if let Some(root) = ml.context.leader_roots.first() {
                        let anchor = root.connection_point;
                        for point in [
                            &mut ml.context.content_base_point,
                            &mut ml.context.text_location,
                            &mut ml.context.block_content_location,
                        ] {
                            point.x = anchor.x + (point.x - anchor.x) * ratio;
                            point.y = anchor.y + (point.y - anchor.y) * ratio;
                            point.z = anchor.z + (point.z - anchor.z) * ratio;
                        }
                    }
                    for root in &mut ml.context.leader_roots {
                        root.landing_distance *= ratio;
                    }
                    ml.property_override_flags
                        .insert(MultiLeaderPropertyOverrideFlags::SCALE_FACTOR);
                }
            }
        }
        "landing_distance" => {
            if let Some(v) = f64(value) {
                ml.dogleg_length = v;
                let display = v * ml.context.scale_factor.max(1.0e-12);
                for root in &mut ml.context.leader_roots {
                    root.landing_distance = display;
                }
                place_content_after_landing(ml);
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::LANDING_DISTANCE);
            }
        }
        "landing_gap" => {
            if let Some(v) = f64(value) {
                ml.context.landing_gap = v * ml.context.scale_factor.max(1.0e-12);
                place_content_after_landing(ml);
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::LANDING_GAP);
            }
        }
        "block_rotation" => {
            if let Some(v) = f64(value) {
                ml.block_rotation = v.to_radians();
                ml.context.block_rotation = ml.block_rotation;
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT_ROTATION);
            }
        }
        "block_scale" => {
            if let Some(v) = f64(value) {
                if v > 0.0 {
                    let was = drawn_block_scale(ml);
                    ml.block_scale = document::types::Vector3::new(v, v, v);
                    let scale = scaled_block(ml);
                    ml.context.block_content_scale = Vector3::new(
                        scale.x.copysign(was.x),
                        scale.y.copysign(was.y),
                        scale.z.copysign(was.z),
                    );
                    ml.property_override_flags
                        .insert(MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT_SCALE);
                }
            }
        }
        "block_connection_type" => {
            ml.block_connection_type = if value == "Insertion point" {
                BlockContentConnectionType::BasePoint
            } else {
                BlockContentConnectionType::BlockExtents
            };
            ml.context.block_connection_type = ml.block_connection_type;
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::BLOCK_CONTENT_CONNECTION);
        }
        "conn_x" => {
            if let (Some(v), Some(root)) = (f64(value), ml.context.leader_roots.first_mut()) {
                root.connection_point.x = v;
            }
        }
        "conn_y" => {
            if let (Some(v), Some(root)) = (f64(value), ml.context.leader_roots.first_mut()) {
                root.connection_point.y = v;
            }
        }
        "conn_z" => {
            if let (Some(v), Some(root)) = (f64(value), ml.context.leader_roots.first_mut()) {
                root.connection_point.z = v;
            }
        }
        "text_left_attachment" => {
            ml.text_left_attachment = parse_attachment(value);
            ml.context.text_left_attachment = parse_attachment(value);
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_LEFT_ATTACHMENT);
        }
        "text_right_attachment" => {
            ml.text_right_attachment = parse_attachment(value);
            ml.context.text_right_attachment = parse_attachment(value);
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_RIGHT_ATTACHMENT);
        }
        "text_top_attachment" => {
            ml.text_top_attachment = parse_attachment(value);
            ml.context.text_top_attachment = parse_attachment(value);
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_TOP_ATTACHMENT);
        }
        "text_bottom_attachment" => {
            ml.text_bottom_attachment = parse_attachment(value);
            ml.context.text_bottom_attachment = parse_attachment(value);
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_BOTTOM_ATTACHMENT);
        }
        "text_alignment" => {
            ml.text_alignment = match value {
                "Center" => TextAlignmentType::Center,
                "Right" => TextAlignmentType::Right,
                _ => TextAlignmentType::Left,
            };
            ml.context.text_alignment = match value {
                "Center" => TextAlignmentType::Center,
                "Right" => TextAlignmentType::Right,
                _ => TextAlignmentType::Left,
            };
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT);
        }
        "text_flow_direction" => {
            ml.context.text_flow_direction = match value {
                "Left to right" => FlowDirectionType::Horizontal,
                "Top to bottom" => FlowDirectionType::Vertical,
                _ => FlowDirectionType::ByStyle,
            };
        }
        "text_attachment_direction" => {
            let was = ml.text_attachment_direction;
            ml.text_attachment_direction = match value {
                "Vertical" => TextAttachmentDirectionType::Vertical,
                _ => TextAttachmentDirectionType::Horizontal,
            };
            if ml.text_attachment_direction == TextAttachmentDirectionType::Vertical {
                ml.enable_dogleg = false;
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::ENABLE_DOGLEG);
            }
            if ml.text_attachment_direction != was {
                stand_as_attached(ml);
            }
            for root in &mut ml.context.leader_roots {
                root.text_attachment_direction = ml.text_attachment_direction;
            }
            ml.property_override_flags
                .insert(MultiLeaderPropertyOverrideFlags::TEXT_ATTACHMENT_DIRECTION);
        }
        "line_space_style" => {
            ml.context.line_spacing_style = match value {
                "Exactly" => LineSpacingStyle::Exactly,
                _ => LineSpacingStyle::AtLeast,
            };
        }
        "text_width" => {
            if let Some(v) = f64(value) {
                set_text_width(ml, v);
            }
        }
        "text_rotation" => {
            if let Some(v) = f64(value) {
                ml.context.text_rotation = v.to_radians();
                let (sin, cos) = ml.context.text_rotation.sin_cos();
                let reading = coordinates_of(ml).vector_to_world(DVec3::new(cos, sin, 0.0));
                ml.context.text_direction = vector(reading);
                ml.property_override_flags
                    .insert(MultiLeaderPropertyOverrideFlags::TEXT_ANGLE);
            }
        }
        "line_spacing" => {
            if let Some(v) = f64(value) {
                if v > 0.0 {
                    ml.context.line_spacing_factor = v;
                }
            }
        }
        "line_space_distance" => {
            if let Some(v) = f64(value) {
                let denom = drawn_text_height(ml) * 1.666_666_666_666_667;
                if v > 0.0 && denom > 0.0 {
                    ml.context.line_spacing_factor = v / denom;
                }
            }
        }
        _ => {}
    }
}

/// Put the content one landing and its gap past the connection point. A text
/// keeps how far off the line of its landing it stands, which goes by its
/// lines; one over or under its leader has no landing to stand past.
pub fn place_content_after_landing(ml: &mut MultiLeader) {
    if meets_top_or_bottom(ml) {
        return;
    }
    let Some(root) = ml.context.leader_roots.first() else {
        return;
    };
    let plane = coordinates_of(ml);
    let along = landing_direction(root).unwrap_or(vector(plane.x));
    let up = vector(plane.z).cross(&along);
    let from = root.connection_point;
    let past = |distance: f64, across: f64| from + along * distance + up * across;
    let landing = root.landing_distance.max(0.0);
    let beyond = landing + ml.context.landing_gap.max(0.0);
    let location = past(beyond, 0.0);
    ml.context.block_content_location = location;
    if ml.content_type == LeaderContentType::MText {
        let across = (ml.context.text_location - from).dot(&up);
        ml.context.text_location = past(beyond, across);
        ml.context.content_base_point = past(landing, 0.0);
    } else {
        ml.context.text_location = location;
        ml.context.content_base_point = location;
    }
}

pub fn parse_attachment(s: &str) -> TextAttachmentType {
    match s {
        "Top of top line" => TextAttachmentType::TopOfTopLine,
        "Middle of top line" => TextAttachmentType::MiddleOfTopLine,
        "Middle of bottom line" => TextAttachmentType::MiddleOfBottomLine,
        "Bottom of bottom line" => TextAttachmentType::BottomOfBottomLine,
        // Values 5–8 by AutoCAD's names; see `ATTACH_LABELS`.
        "Underline bottom line" => TextAttachmentType::BottomLine,
        "Underline top line" => TextAttachmentType::BottomOfTopLineUnderlineBottomLine,
        "Bottom of top line" => TextAttachmentType::BottomOfTopLineUnderlineTopLine,
        "Underline all text" | "Underline all" => TextAttachmentType::BottomOfTopLineUnderlineAll,
        _ => TextAttachmentType::MiddleOfText,
    }
}

// ── Transform ──────────────────────────────────────────────────────────────

pub fn apply_transform(ml: &mut MultiLeader, t: &EntityTransform) {
    let stood = Stood::of(ml);
    let turns_its_plane = match t {
        EntityTransform::Affine(_) | EntityTransform::Rotate { .. } => true,
        EntityTransform::Mirror { working_normal, .. } => {
            let across = working_normal.normalize_or(DVec3::Z);
            own_plane(ml).is_some() || !across.abs_diff_eq(DVec3::Z, 1e-10)
        }
        EntityTransform::Translate(_) | EntityTransform::Scale { .. } => false,
    };
    if turns_its_plane {
        let transform = crate::entities::transform::codec_transform(t);
        document::Entity::apply_transform(ml, &transform);
        return stood.set_right_after(ml, &transform);
    }
    crate::entities::transform::apply_standard_entity_transform(ml, t, |entity, p1, p2| {
        // Reflect every point on the leader (line points, connection points,
        // break-point endpoints) and the leader directions.
        for root in &mut entity.context.leader_roots {
            for line in &mut root.lines {
                for p in &mut line.points {
                    crate::entities::transform::reflect_xy_point(&mut p.x, &mut p.y, p1, p2);
                }
                for bp in &mut line.break_points {
                    crate::entities::transform::reflect_xy_point(
                        &mut bp.start_point.x,
                        &mut bp.start_point.y,
                        p1,
                        p2,
                    );
                    crate::entities::transform::reflect_xy_point(
                        &mut bp.end_point.x,
                        &mut bp.end_point.y,
                        p1,
                        p2,
                    );
                }
            }
            crate::entities::transform::reflect_xy_point(
                &mut root.connection_point.x,
                &mut root.connection_point.y,
                p1,
                p2,
            );
            reflect_xy_direction(&mut root.direction.x, &mut root.direction.y, p1, p2);
            for bp in &mut root.break_points {
                crate::entities::transform::reflect_xy_point(
                    &mut bp.start_point.x,
                    &mut bp.start_point.y,
                    p1,
                    p2,
                );
                crate::entities::transform::reflect_xy_point(
                    &mut bp.end_point.x,
                    &mut bp.end_point.y,
                    p1,
                    p2,
                );
            }
        }
        for point in [
            &mut entity.context.text_location,
            &mut entity.context.content_base_point,
            &mut entity.context.block_content_location,
            &mut entity.context.base_point,
        ] {
            crate::entities::transform::reflect_xy_point(&mut point.x, &mut point.y, p1, p2);
        }
        let turn = entity.context.block_rotation;
        mirror_block(entity, turn, (p2.y - p1.y).atan2(p2.x - p1.x));
        stood.read_on(entity, |[mut x, mut y]| {
            reflect_xy_direction(&mut x, &mut y, p1, p2);
            [x, y]
        });
    });
    stood.set_sizes(ml);
}

/// Block content that was turned by `turn` becomes a true mirror image across an
/// axis at the angle `axis`: X scale negated, rotation `2·axis + 180° − turn`.
/// The entity-level values are style overrides and keep their values.
fn mirror_block(ml: &mut MultiLeader, turn: f64, axis: f64) {
    let content = &mut ml.context;
    content.block_content_scale.x = -content.block_content_scale.x;
    content.block_rotation =
        (2.0 * axis + std::f64::consts::PI - turn).rem_euclid(std::f64::consts::TAU);
}

/// What a transform has to know of how a multileader stood: the plain one of the
/// document takes its text along as if it were geometry.
#[derive(Clone, Copy)]
pub struct Stood {
    base_point: Vector3,
    /// The object coordinates it was in, those of what follows.
    plane: WorkingPlane,
    /// The direction its text reads in, unit length, and that of its plane.
    reading: [f64; 2],
    base: [f64; 2],
    /// Where a text beside its first leader hangs from, seen from the connection
    /// of that leader: along the text and up from it.
    place: Option<[f64; 2]>,
    height: f64,
    /// The turns of its block: the one its context stores and its own.
    block: [f64; 2],
}

impl Stood {
    pub fn of(ml: &MultiLeader) -> Self {
        let (level, plane) = leveled(ml);
        let context = &level.context;
        let along = context.text_direction;
        let length = along.x.hypot(along.y);
        let [x, y] = if length > 1e-9 {
            [along.x / length, along.y / length]
        } else {
            let (sin, cos) = context.text_rotation.sin_cos();
            [cos, sin]
        };
        let beside = context.leader_roots.first().filter(|_| !meets_top_or_bottom(ml));
        let place = beside.map(|root| {
            let (from, to) = (root.connection_point, context.text_location);
            let (dx, dy) = (to.x - from.x, to.y - from.y);
            [dx * x + dy * y, dy * x - dx * y]
        });
        Self {
            base_point: ml.context.base_point,
            plane,
            reading: [x, y],
            base: [context.base_direction.x, context.base_direction.y],
            place,
            height: context.text_height,
            block: [context.block_rotation, ml.block_rotation],
        }
    }

    /// Set right what `transform` of the document made of `ml`. Its places and
    /// directions go along with it; its angles are those of the object
    /// coordinates it comes to.
    pub fn set_right_after(&self, ml: &mut MultiLeader, transform: &document::types::Transform) {
        // The document turns the normal of a text, not that of a block.
        let normal = transform.apply_rotation(ml.context.block_content_normal);
        if normal.length() > 1e-9 {
            ml.context.block_content_normal = normal.normalize();
        }
        // Mirrored, the vectors of its leaders would show the back of their plane.
        let [x, y, z] = [DVec3::X, DVec3::Y, DVec3::Z]
            .map(|axis| dvec(transform.apply_rotation(vector(axis))));
        if x.cross(y).dot(z) < 0.0 {
            ml.context.base_vertical = -ml.context.base_vertical;
        }
        let plane = coordinates_of(ml);
        let turned = |[x, y]: [f64; 2]| {
            let was = self.plane.vector_to_world(DVec3::new(x, y, 0.0));
            let to = plane.vector_to_local(dvec(transform.apply_rotation(vector(was))));
            [to.x, to.y]
        };
        let ([ax, ay], [bx, by]) = (turned([1.0, 0.0]), turned([0.0, 1.0]));
        let mirrored = ax * by - ay * bx < 0.0;
        if !(self.plane.is_identity() && plane.is_identity()) {
            let [x, y] = turned(self.reading);
            ml.context.text_rotation = y.atan2(x);
            let ([block, own], turn) = (self.block, ay.atan2(ax));
            if mirrored {
                mirror_block(ml, block, turn * 0.5);
                ml.block_rotation = own;
            } else {
                [ml.context.block_rotation, ml.block_rotation] = [block + turn, own + turn];
            }
        }
        if mirrored {
            self.read_on(ml, turned);
        }
        self.set_sizes(ml);
    }

    /// One without a plane is left without one, as its text then goes by its
    /// landing, and the columns take the size of the letters.
    fn set_sizes(&self, ml: &mut MultiLeader) {
        let context = &mut ml.context;
        if self.base_point == Vector3::ZERO {
            context.base_point = Vector3::ZERO;
        }
        if self.height > 0.0 && context.text_height != self.height {
            let scale = context.text_height / self.height;
            context.column_width *= scale;
            context.column_gutter *= scale;
            context.column_sizes.iter_mut().for_each(|size| *size *= scale);
        }
    }

    /// After a mirror that takes a direction where `reflect` says: the text is
    /// read as it was, the right way up or upside down. It hangs as far along
    /// its landing and as far up from it as before; when it turned half a turn
    /// against its reflection, its two sides changed places (measured).
    fn read_on(&self, ml: &mut MultiLeader, reflect: impl Fn([f64; 2]) -> [f64; 2]) {
        use document::entities::multileader::TextAttachmentPointType;
        let angle = |[x, y]: [f64; 2]| y.atan2(x);
        let readable = |was: [f64; 2]| {
            let [x, y] = reflect(was);
            let turned = crate::entities::transform::turns_back(angle([x, y]), angle(was));
            let length = if turned { -x.hypot(y) } else { x.hypot(y) };
            ([x / length, y / length], turned)
        };
        let ([x, y], turned) = readable(self.reading);
        let over_or_under = meets_top_or_bottom(ml);
        let plane = coordinates_of(ml);
        let in_the_drawing = |x: f64, y: f64| vector(plane.vector_to_world(DVec3::new(x, y, 0.0)));
        let context = &mut ml.context;
        if over_or_under {
            // The direction says on which side of the leader the text stands.
            for root in &mut context.leader_roots {
                root.direction = root.direction * -1.0;
            }
        }
        if let (Some(place), Some(root)) = (self.place, context.leader_roots.first()) {
            let scale = if self.height > 0.0 {
                context.text_height / self.height
            } else {
                1.0
            };
            let [along, up] = place.map(|v| v * scale);
            let along = if turned { -along } else { along };
            let from = plane.to_local(dvec(root.connection_point));
            let mut at = plane.to_local(dvec(context.text_location));
            at.x = from.x + along * x - up * y;
            at.y = from.y + along * y + up * x;
            context.text_location = vector(plane.to_world(at));
        }
        if context.text_direction.length() > 1e-9 {
            context.text_direction = in_the_drawing(x, y);
        }
        context.text_rotation = angle([x, y]);
        let lies_in_it = |side: &Vector3| {
            side.length() > 1e-9 && plane.vector_to_local(dvec(*side)).z.abs() < 1e-9
        };
        let base = [context.base_direction, context.base_vertical];
        if base.iter().all(lies_in_it) {
            let ([x, y], _) = readable(self.base);
            context.base_direction = in_the_drawing(x, y);
            context.base_vertical = in_the_drawing(-y, x);
        }
        if !turned {
            return;
        }
        // The point's row stays, its column swaps sides.
        let point = context.text_attachment_point;
        let column = attachment_column(point);
        context.text_attachment_point = TextAttachmentPointType::from(
            ((point as i16 - 1) / 3) * 3 + (2 - column as i16) + 1,
        );
        if context.text_alignment != TextAlignmentType::Center {
            context.text_alignment = match column {
                0 => TextAlignmentType::Right,
                2 => TextAlignmentType::Left,
                _ => context.text_alignment,
            };
        }
        ml.property_override_flags |= MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT;
    }
}

/// Column (0 left, 1 center, 2 right) of a text attachment point; the
/// point holds the nine MTEXT positions, numbered row by row.
pub fn attachment_column(
    point: document::entities::multileader::TextAttachmentPointType,
) -> usize {
    (point as usize - 1) % 3
}

/// True when MTEXT content sets a paragraph alignment itself (`\pqc;`,
/// `\pxi1,qr;`, …). Such text keeps its own alignment over the
/// MultiLeader's Justify.
fn mtext_sets_paragraph_align(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'\\' {
            if b[i + 1] == b'p' {
                let body = &b[i + 2..];
                let end = body.iter().position(|&c| c == b';').unwrap_or(body.len());
                if body[..end].contains(&b'q') {
                    return true;
                }
            }
            // Skip the escaped character (`\\` included).
            i += 2;
        } else {
            i += 1;
        }
    }
    false
}

/// The Justify a MultiLeader's lines are drawn with. Only an explicit
/// override (the Properties Justify sets one) departs from the attachment
/// column: exporters leave the stored value at its Left default under a
/// centred or right attachment, and those labels keep reading as attached.
pub fn mleader_justify(ml: &MultiLeader) -> TextAlignmentType {
    if ml
        .property_override_flags
        .contains(MultiLeaderPropertyOverrideFlags::TEXT_ALIGNMENT)
    {
        return ml.context.text_alignment;
    }
    match attachment_column(ml.context.text_attachment_point) {
        0 => TextAlignmentType::Left,
        1 => TextAlignmentType::Center,
        _ => TextAlignmentType::Right,
    }
}

/// The MultiLeader's Justify (Left / Center / Right) aligns each line inside
/// the text block, while the attachment point keeps placing the block. When
/// it differs from the attachment column, returns the text with a leading
/// paragraph alignment code, plus the reading-axis offset to add to the
/// layout insertion when the block has no fixed width (the layout then
/// anchors each line at the insertion, so the insertion moves to the line's
/// anchor inside a block as wide as its longest line): call it with
/// `block_w` from a first layout pass of the unchanged text.
pub fn mleader_justify_text(
    text: &str,
    alignment: &TextAlignmentType,
    h_anchor: f32,
    vertical: bool,
    fixed_width: bool,
    block_w: f32,
) -> Option<(String, f32)> {
    let (code, anchor) = match alignment {
        TextAlignmentType::Left => ('l', 0.0_f32),
        TextAlignmentType::Center => ('c', 0.5),
        TextAlignmentType::Right => ('r', 1.0),
    };
    if vertical || (anchor - h_anchor).abs() < 1e-6 || mtext_sets_paragraph_align(text) {
        return None;
    }
    let shift = if fixed_width {
        0.0
    } else {
        block_w * (anchor - h_anchor)
    };
    Some((format!("\\pxq{code};{text}"), shift))
}

/// Reflect a direction (not position) vector across the mirror line p1→p2.
/// Reflecting a direction is the same as reflecting `p1 + dir` then subtracting
/// the reflection of `p1`, which simplifies to reflecting around the origin.
pub fn reflect_xy_direction(dx: &mut f64, dy: &mut f64, p1: DVec3, p2: DVec3) {
    let zero = DVec3::ZERO;
    let p2_rel = DVec3::new(p2.x - p1.x, p2.y - p1.y, 0.0);
    let mut tip_x = *dx;
    let mut tip_y = *dy;
    crate::entities::transform::reflect_xy_point(&mut tip_x, &mut tip_y, zero, p2_rel);
    *dx = tip_x;
    *dy = tip_y;
}

// ── Trait impls ────────────────────────────────────────────────────────────

impl RenderConvertible for MultiLeader {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        to_render(self, document)
    }
}

impl crate::entities::traits::Grippable for MultiLeader {
    fn grips(&self) -> Vec<GripDef> {
        grips(self)
    }
    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        apply_grip(self, grip_id, apply);
    }
    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};

        let n_vertices: usize = self
            .context
            .leader_roots
            .iter()
            .flat_map(|root| root.lines.iter())
            .map(|line| line.points.len())
            .sum();

        if self.content_type == LeaderContentType::MText {
            let has_elbow = mleader_landing_geom(self).is_some();

            let elbow_id = n_vertices;

            let landing_end_id = elbow_id + 1;

            let landing_id = n_vertices + 2 * usize::from(has_elbow);

            let width_id = landing_id + 1;

            if has_elbow && (grip_id == elbow_id || grip_id == landing_end_id) {
                return vec![GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                }];
            }

            if grip_id == landing_id {
                return vec![GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                }];
            }

            if grip_id == width_id {
                return Vec::new();
            }
        }

        if self.content_type == LeaderContentType::Block && grip_id == n_vertices {
            return vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }];
        }

        vec![
            GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            },
            GripMenuItem {
                label: "Add Leader",
                action: GripMenuAction::AddLeader,
            },
            GripMenuItem {
                label: "Remove Leader",
                action: GripMenuAction::RemoveLeader,
            },
        ]
    }
    fn apply_grip_menu(
        &mut self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) {
        use crate::entities::object::GripMenuAction as A;
        // Locate the (root, line) and vertex position owning this grip id.
        let mut idx = 0usize;
        let mut loc: Option<(usize, usize, document::types::Vector3)> = None;
        'find: for (ri, root) in self.context.leader_roots.iter().enumerate() {
            for (li, line) in root.lines.iter().enumerate() {
                let n = line.points.len();
                if grip_id < idx + n {
                    loc = Some((ri, li, line.points[grip_id - idx]));
                    break 'find;
                }
                idx += n;
            }
        }
        let Some((ri, li, vpos)) = loc else { return };
        match action {
            A::RemoveLeader => {
                let total: usize = self
                    .context
                    .leader_roots
                    .iter()
                    .map(|r| r.lines.len())
                    .sum();
                if total > 1 {
                    self.context.leader_roots[ri].lines.remove(li);
                    if self.context.leader_roots[ri].lines.is_empty()
                        && self.context.leader_roots.len() > 1
                    {
                        self.context.leader_roots.remove(ri);
                    }
                }
            }
            A::AddLeader => {
                // Append to the last root so the new arrow is the last grip id
                // (so the caller can immediately grab it for placement). Seed it
                // below the picked vertex; the user drags it to the final spot.
                let _ = ri;
                let off = drawn_text_height(self) * 4.0;
                let arrow = vpos - vector(coordinates_of(self).y) * off;
                if let Some(root) = self.context.leader_roots.last_mut() {
                    root.create_line(vec![arrow]);
                }
            }
            _ => {}
        }
    }
}

impl crate::entities::traits::PropertyEditable for MultiLeader {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        properties(self)
    }
    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        apply_geom_prop(self, field, value);
    }
}

impl crate::entities::traits::Transformable for MultiLeader {
    fn apply_transform(&mut self, t: &EntityTransform) {
        apply_transform(self, t);
    }
}

/// The block's extents in its own coordinates, without its attribute
/// definitions: each is replaced by its value, so its tag does not count.
pub fn block_content_bounds(
    document: &document::Document,
    record: &document::tables::BlockRecord,
) -> Option<[f64; 4]> {
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for handle in &record.entity_handles {
        if let Some(entity) = document
            .get_entity(*handle)
            .filter(|entity| !matches!(entity, document::EntityType::AttributeDefinition(_)))
        {
            let aabb = crate::entities::bounds::entity_aabb(entity);
            if aabb != crate::display::wire_model::WireModel::UNBOUNDED_AABB {
                bounds[0] = bounds[0].min(aabb[0]);
                bounds[1] = bounds[1].min(aabb[1]);
                bounds[2] = bounds[2].max(aabb[2]);
                bounds[3] = bounds[3].max(aabb[3]);
            }
        }
    }
    (bounds[0] <= bounds[2] && bounds[1] <= bounds[3]).then(|| bounds.map(f64::from))
}

fn block_record_definitions<'a>(
    document: &'a document::Document,
    record: &'a document::tables::BlockRecord,
) -> impl Iterator<Item = &'a document::entities::AttributeDefinition> + 'a {
    record
        .entity_handles
        .iter()
        .filter_map(|handle| match document.get_entity(*handle) {
            Some(document::EntityType::AttributeDefinition(definition)) => Some(definition),
            _ => None,
        })
}

/// The attribute definitions of a block-content leader's block, in the
/// block's order. Empty for any other content.
pub fn block_content_definitions<'a>(
    document: &'a document::Document,
    ml: &MultiLeader,
) -> Vec<&'a document::entities::AttributeDefinition> {
    if ml.content_type != LeaderContentType::Block {
        return Vec::new();
    }
    ml.block_content_handle
        .and_then(|handle| document.block_records.iter().find(|record| record.handle == handle))
        .map(|record| block_record_definitions(document, record).collect())
        .unwrap_or_default()
}

/// The value the leader stores for the `index`-th definition of its block:
/// matched by definition handle, else by position.
fn stored_block_attribute(
    ml: &MultiLeader,
    definition: document::Handle,
    index: usize,
) -> Option<&document::entities::BlockAttribute> {
    ml.block_attributes
        .iter()
        .find(|a| a.attribute_definition_handle == Some(definition))
        .or_else(|| {
            ml.block_attributes
                .iter()
                .find(|a| a.attribute_definition_handle.is_none() && a.index as usize == index)
        })
}

/// The shown value of the `index`-th definition: the stored one, else the
/// definition's default.
pub fn block_attribute_value(
    ml: &MultiLeader,
    definition: &document::entities::AttributeDefinition,
    index: usize,
) -> String {
    stored_block_attribute(ml, definition.common.handle, index)
        .map_or_else(|| definition.default_value.clone(), |a| a.text.clone())
}

/// Write the value of the `index`-th definition of the leader's block, as
/// MLEADER stores it (by definition handle, counted from 1). `false` when
/// it already held that value.
pub fn set_block_attribute_value(
    ml: &mut MultiLeader,
    definition: document::Handle,
    index: usize,
    text: &str,
) -> bool {
    let found = ml
        .block_attributes
        .iter()
        .position(|a| a.attribute_definition_handle == Some(definition))
        .or_else(|| {
            ml.block_attributes
                .iter()
                .position(|a| a.attribute_definition_handle.is_none() && a.index as usize == index)
        });
    match found {
        Some(at) if ml.block_attributes[at].text == text => false,
        Some(at) => {
            ml.block_attributes[at].text = text.to_owned();
            true
        }
        None => {
            ml.block_attributes.push(document::entities::BlockAttribute {
                attribute_definition_handle: Some(definition),
                index: index as i16 + 1,
                width: 0.0,
                text: text.to_owned(),
            });
            true
        }
    }
}

/// The own block scale of `ml` at its overall scale.
pub fn scaled_block(ml: &MultiLeader) -> Vector3 {
    let overall = ml.context.scale_factor;
    ml.block_scale * if overall.abs() > 1.0e-12 { overall } else { 1.0 }
}

/// The scale the block of `ml` is drawn at. The context keeps it (measured: a
/// 0.5 balloon at 1:30 holds 15), and it alone takes a SCALE or a MIRROR; the
/// entity holds the scale of the style.
pub fn drawn_block_scale(ml: &MultiLeader) -> Vector3 {
    let kept = ml.context.block_content_scale;
    // Before it kept the drawn scale, this program wrote the own one there.
    let unscaled = kept == ml.block_scale;
    if unscaled || kept.x * kept.y * kept.z == 0.0 {
        scaled_block(ml)
    } else {
        kept
    }
}

pub fn block_content_insert(
    document: &document::Document,
    ml: &MultiLeader,
) -> Option<document::entities::Insert> {
    if ml.content_type != LeaderContentType::Block || !ml.context.has_block_contents {
        return None;
    }
    let record = ml.block_content_handle.and_then(|handle| {
        document
            .block_records
            .iter()
            .find(|record| record.handle == handle)
    })?;
    // A reference stores its place in the object coordinates of its normal.
    let (level, plane) = leveled(ml);
    let ml = &*level;
    let scale = drawn_block_scale(ml);
    let rotation = ml.context.block_rotation;
    let mut insertion = ml.context.block_content_location;
    if ml.block_connection_type == BlockContentConnectionType::BlockExtents {
        // The block's edge facing the arrow sits at the end of the first
        // root's landing, drawn or not; the gap is for a text (measured).
        // Derived from the root, not the content base point, which is stored at
        // the block's left edge even when the leader comes from the right,
        // while this program stores the landing end (#2640).
        insertion = ml.context.content_base_point;
        let root = ml
            .context
            .leader_roots
            .first()
            .filter(|root| root.direction.x.hypot(root.direction.y) > 1.0e-9);
        let mut from_left = true;
        if let Some(root) = root {
            let toward = toward_the_text(ml, root);
            let end = landing_end(ml, root, 1.0);
            [insertion.x, insertion.y] = [end.x, end.y];
            let to_block = Transform::rotation(-rotation);
            // A mirrored block turns its other side to the arrow.
            from_left = to_block.apply_vector([toward.x, toward.y])[0] * scale.x >= 0.0;
        }
        if let Some(bounds) = block_content_bounds(document, record) {
            let placed_by = |anchor_x: f64| {
                let anchor_y = (bounds[1] + bounds[3]) * 0.5;
                let local_x = (anchor_x - record.base_point.x) * scale.x;
                let local_y = (anchor_y - record.base_point.y) * scale.y;
                let rotated = Transform::rotation(rotation).apply_vector([local_x, local_y]);
                Vector3::new(insertion.x - rotated[0], insertion.y - rotated[1], insertion.z)
            };
            let (near, far) = if from_left {
                (bounds[0], bounds[2])
            } else {
                (bounds[2], bounds[0])
            };
            let (at, across) = (placed_by(near), placed_by(far));
            // A mirrored leader can keep the landing direction it had before, so
            // which side its block is on shows in the stored place of the block
            // (measured, #6096).
            let stored = ml.context.block_content_location;
            let is_across = scale.x * scale.y < 0.0
                && (stored - across).length() < 0.25 * (at - across).length();
            insertion = if is_across { across } else { at };
        }
    }
    let mut insert = document::entities::Insert::new(record.name.clone(), insertion);
    insert.set_x_scale(scale.x);
    insert.set_y_scale(scale.y);
    insert.set_z_scale(scale.z);
    insert.rotation = rotation;
    insert.normal = vector(plane.z);
    insert.common = ml.common.clone();
    // ByBlock content takes the leader's own colour, as its ByBlock leader
    // lines do.
    if ml.block_content_color != document::types::Color::ByBlock {
        insert.common.color = ml.block_content_color;
        insert.common.color_name = None;
        insert.common.color_book_handle = None;
    }
    // Each attribute definition shows the value the leader stores for it,
    // matched by definition handle, else by position.
    let transform = crate::entities::block_ref::insert_transform(document, &insert);
    for (index, definition) in block_record_definitions(document, record).enumerate() {
        let value =
            stored_block_attribute(ml, definition.common.handle, index).map(|a| a.text.clone());
        // A justified definition stores the start of its tag; the value
        // starts elsewhere.
        let mut shown = definition.clone();
        if !matches!(
            (shown.horizontal_alignment, shown.vertical_alignment),
            (
                document::entities::attribute_definition::HorizontalAlignment::Left,
                document::entities::attribute_definition::VerticalAlignment::Baseline
            )
        ) {
            // Without a stored value the attribute shows the default one.
            shown.tag.clone_from(value.as_ref().unwrap_or(&definition.default_value));
            let style =
                crate::entities::text_support::resolve_text_style(&shown.text_style, document);
            shown.insertion_point =
                crate::entities::attribute::definition_text_start_in(&shown, &style);
        }
        let attribute = document::entities::AttributeEntity::from_definition(&shown, value);
        insert.attributes.push(crate::entities::transform::place_readable_attribute(
            document, attribute, &transform,
        ));
    }
    Some(insert)
}

/// How far above its landing the top of a one-line text sits, for the
/// attachment that governs it: the stored text location is the text's
/// top-left corner, the landing meets the attachment line.
pub fn text_top_offset(ml: &MultiLeader) -> f64 {
    let height = drawn_text_height(ml);
    let attach = active_vertical_attachment(ml);
    let lift = if underlined_line(attach, 1).is_some() {
        height * f64::from(MLEADER_UNDERLINE_GAP)
    } else {
        0.0
    };
    lift + match attach {
        TextAttachmentType::TopOfTopLine => 0.0,
        TextAttachmentType::MiddleOfTopLine
        | TextAttachmentType::MiddleOfText
        | TextAttachmentType::MiddleOfBottomLine
        | TextAttachmentType::CenterOfText
        | TextAttachmentType::CenterOfTextOverline => height * 0.5,
        _ => height,
    }
}

/// Put the text on the side of its first leader that its attachment asks for. One
/// that its leader meets at the top or the bottom stands over the point the
/// leader comes up to, or under the one it comes down to; the direction of the
/// root tells which (measured). [`settle`](crate::entities::multileader_text::settle)
/// has to follow.
pub fn stand_as_attached(ml: &mut MultiLeader) {
    use document::entities::multileader::TextAttachmentPointType;
    let [reading, up] = reading_axes(ml);
    let over_or_under = meets_top_or_bottom(ml);
    let Some(root) = ml.context.leader_roots.first_mut() else {
        return;
    };
    let to = root.connection_point;
    let from = root.lines.first().and_then(|line| line.points.last()).copied();
    let step = from.map_or(Vector3::ZERO, |from| to - from);
    let ahead = step.dot(if over_or_under { &up } else { &reading });
    let side = if ahead < 0.0 { -1.0 } else { 1.0 };
    root.direction = reading * side;
    ml.context.text_location = to;
    if over_or_under {
        ml.text_attachment_point = TextAttachmentPointType::TopCenter;
        ml.context.text_attachment_point = TextAttachmentPointType::TopCenter;
        ml.text_alignment = TextAlignmentType::Center;
        ml.context.text_alignment = TextAlignmentType::Center;
    } else {
        set_mleader_text_side(ml, side > 0.0);
    }
}

/// Give a multileader another text. The height stored beside the old one says
/// nothing of it.
pub fn set_text(ml: &mut MultiLeader, text: String) {
    change_content(ml, |ml| ml.context.text_string = text);
    if ml.context.column_type == 0 {
        ml.context.text_boundary_height = 0.0;
    }
}

/// Give the text of a multileader a width to break its lines at, that of its
/// columns when it has any.
pub fn set_text_width(ml: &mut MultiLeader, width: f64) {
    ml.context.text_width = width;
    if ml.context.column_type != 0 {
        ml.context.column_width = width;
    }
}

/// Set right the connection of a new multileader whose leaders were made to end
/// there: they run on along a landing that is not drawn, which starts that much
/// before (measured).
pub fn end_leaders_at_connection(ml: &mut MultiLeader) {
    if meets_top_or_bottom(ml) {
        return stand_as_attached(ml);
    }
    let Some(root) = ml.context.leader_roots.first() else {
        return;
    };
    if draws_landing(ml, root) {
        return;
    }
    let step = root.direction * root.landing_distance.max(0.0) * -1.0;
    let context = &mut ml.context;
    for root in &mut context.leader_roots {
        root.connection_point = root.connection_point + step;
    }
    context.text_location = context.text_location + step;
    context.content_base_point = context.content_base_point + step;
    context.block_content_location = context.block_content_location + step;
}

/// Put the text on the right (`to_right`) or left of its landing: the text
/// block attaches by its near edge, and left- or right-justified text turns
/// to read away from the leader. Centred text stays centred.
pub fn set_mleader_text_side(ml: &mut MultiLeader, to_right: bool) {
    use document::entities::multileader::TextAttachmentPointType;
    let (attachment, alignment) = if to_right {
        (TextAttachmentPointType::TopLeft, TextAlignmentType::Left)
    } else {
        (TextAttachmentPointType::TopRight, TextAlignmentType::Right)
    };
    ml.text_attachment_point = attachment;
    ml.context.text_attachment_point = attachment;
    if ml.context.text_alignment != TextAlignmentType::Center {
        ml.context.text_alignment = alignment;
    }
    if ml.text_alignment != TextAlignmentType::Center {
        ml.text_alignment = alignment;
    }
}

#[cfg(test)]
mod small_unit_size_tests {
    use super::*;
    use crate::entities::object::GripMenuAction;
    use crate::entities::traits::Grippable;
    use document::types::Vector3;

    /// A leader of a drawing in metres: 2.5 mm text at 1:100 is 0.25 high.
    fn leader() -> MultiLeader {
        let mut ml = MultiLeader::new();
        ml.content_type = LeaderContentType::MText;
        ml.context.text_height = 0.25;
        ml.context.text_width = 2.0;
        ml.context.text_attachment_point =
            document::entities::multileader::TextAttachmentPointType::TopLeft;
        ml.context.text_location = Vector3::new(1.0, 1.0, 0.0);
        let root = ml.context.add_leader_root();
        root.create_line(vec![Vector3::new(0.0, 0.0, 0.0)]);
        ml
    }

    #[test]
    fn the_text_width_goes_down_to_half_the_drawn_height() {
        let mut ml = leader();
        let id = grips(&ml).last().unwrap().id;
        apply_grip(&mut ml, id, GripApply::Absolute(DVec3::new(1.3, 1.0, 0.0)));
        assert!((ml.context.text_width - 0.3).abs() < 1e-9, "{}", ml.context.text_width);
        apply_grip(&mut ml, id, GripApply::Absolute(DVec3::new(0.0, 1.0, 0.0)));
        assert!((ml.context.text_width - 0.125).abs() < 1e-9, "{}", ml.context.text_width);
    }

    #[test]
    fn an_added_leader_starts_four_text_heights_away() {
        let mut ml = leader();
        ml.apply_grip_menu(0, GripMenuAction::AddLeader);
        let added = ml.context.leader_roots[0].lines[1].points[0];
        assert!((added.y + 1.0).abs() < 1e-9, "{added:?}");
    }
}
