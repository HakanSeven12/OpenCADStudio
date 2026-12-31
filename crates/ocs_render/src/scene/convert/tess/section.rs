//! The "A-A" mark of a section view.

use super::*;
use crate::scene::convert::tessellate::{
    append_arrow, arrow_from_block, own_colour_arrow_wires, ArrowKind, ArrowPart, DimGeom,
};

/// The section mark's viewing direction (paper-space, unit), derived entirely
/// from the decoded model-documentation view graph:
///
/// 1. `symbol.view_rep_handle` → the parent view's `AcDbViewRep`.
/// 2. The parent's refs name the section view's `AcDbViewRep` (any ref that
///    owns an `AcDbViewRepSectionDefinition`), falling back to the document's
///    section views.
/// 3. Each view's refs include its `AcDbViewBorder` entity, which carries the
///    view's *active* viewport — the entity holding the real camera.
/// 4. The section camera's sight (−view_direction) is projected onto the parent
///    camera's right/up basis (same convention as `camera_from_view`), giving
///    the on-paper arrow direction.
///
/// `None` when any link is missing (DXF files, older DWGs) — the caller then
/// falls back to a geometric heuristic.
fn section_arrow_dir_from_views(
    document: &document::Document,
    s: &document::entities::SectionSymbol,
) -> Option<[f64; 2]> {
    use document::types::Handle as AHandle;
    if s.view_rep_handle.is_null() {
        return None;
    }
    // A view's active viewport, via its border entity among the ViewRep refs.
    let border_vp = |h: &AHandle| -> Option<AHandle> {
        match document.get_entity(*h)? {
            EntityType::ViewBorder(b) if !b.active_viewport.is_null() => Some(b.active_viewport),
            _ => None,
        }
    };
    let parent_vr = s.view_rep_handle;
    let parent_refs = document.view_rep_refs.get(&parent_vr)?;
    let parent_vp_h = parent_refs.iter().find_map(border_vp)?;
    let sect_vr = parent_refs
        .iter()
        .find(|h| **h != parent_vr && document.section_view_reps.contains(h))
        .or_else(|| document.section_view_reps.iter().find(|&&h| h != parent_vr))
        .copied()?;
    let sect_refs = document.view_rep_refs.get(&sect_vr)?;
    let sect_vp_h = sect_refs.iter().find_map(border_vp)?;

    let viewport = |h: &AHandle| {
        document.entities().find_map(|e| match e {
            EntityType::Viewport(v) if v.common.handle == *h => Some(v),
            _ => None,
        })
    };
    let pvp = viewport(&parent_vp_h)?;
    let svp = viewport(&sect_vp_h)?;

    // Section sight: view_direction points target→camera, sight is its inverse.
    let sight = -glam::DVec3::new(
        svp.view_direction.x,
        svp.view_direction.y,
        svp.view_direction.z,
    )
    .try_normalize()?;

    // Parent camera basis — the same yaw/pitch/roll convention the viewport
    // renderer uses (`camera_from_view`), so the arrow lands exactly where the
    // view content does.
    let vd = glam::Vec3::new(
        pvp.view_direction.x as f32,
        pvp.view_direction.y as f32,
        pvp.view_direction.z as f32,
    )
    .normalize_or(glam::Vec3::Z);
    let pitch = vd.z.clamp(-1.0, 1.0).asin();
    let yaw = if vd.x.abs() < 1e-6 && vd.y.abs() < 1e-6 {
        0.0_f32
    } else {
        vd.x.atan2(-vd.y)
    };
    let rotation = view::camera::yaw_pitch_to_quat(yaw, pitch, -(pvp.twist_angle as f32));
    let right = (rotation * glam::Vec3::X).as_dvec3();
    let up = (rotation * glam::Vec3::Y).as_dvec3();

    let d = glam::DVec2::new(sight.dot(right), sight.dot(up));
    let len = d.length();
    (len > 1e-6).then(|| [d.x / len, d.y / len])
}

/// The label of a section end, its baseline starting at `base`.
fn identifier_strokes(label: &str, height: f64, base: [f64; 2]) -> Vec<[f64; 3]> {
    let (strokes, _) = crate::scene::text::lff::tessellate_text_ex(
        [0.0, 0.0],
        height as f32,
        0.0,
        1.0,
        0.0,
        "standard",
        label,
    );
    let mut tp: Vec<[f64; 3]> = Vec::new();
    for stroke in &strokes {
        if stroke.len() < 2 {
            continue;
        }
        if !tp.is_empty() {
            tp.push([f64::NAN; 3]);
        }
        for &[gx, gy] in stroke {
            tp.push([base[0] + gx as f64, base[1] + gy as f64, 0.0]);
        }
    }
    tp
}

/// The lines, fills and coloured arrow members of a section mark.
#[derive(Default)]
struct SectionMark {
    lines: Vec<[f64; 3]>,
    fill: Vec<[f64; 3]>,
    arrow_parts: Vec<ArrowPart>,
}

impl SectionMark {
    /// Arrowhead at the end of a short shaft along the viewing direction `view`,
    /// apex landing `reach` out from the tick tip. The shared `append_arrow`
    /// takes the apex and the tip→base direction.
    fn add_arrow(
        &mut self,
        tip: [f64; 3],
        [vx, vy]: [f64; 2],
        reach: f64,
        arrow_kind: &ArrowKind,
        arrow_size: f64,
    ) {
        let nan = [f64::NAN; 3];
        let apex = [tip[0] + vx * reach, tip[1] + vy * reach, 0.0];
        let mut g = DimGeom::new();
        append_arrow(
            &mut g,
            glam::Vec3::new(apex[0] as f32, apex[1] as f32, 0.0),
            glam::Vec3::new(-vx as f32, -vy as f32, 0.0),
            arrow_kind,
        );
        // Shaft from the tick tip to the arrowhead base.
        let a_len = match *arrow_kind {
            ArrowKind::Triangle { size, size_mul, .. } => (size * size_mul) as f64,
            _ => arrow_size,
        };
        let base = [apex[0] - vx * a_len, apex[1] - vy * a_len, 0.0];
        self.lines.push(nan);
        self.lines.push(tip);
        self.lines.push(base);
        for [p0, p1] in g.dim_lines.as_chunks::<2>().0 {
            self.lines.push(nan);
            self.lines.push([p0[0] as f64, p0[1] as f64, 0.0]);
            self.lines.push([p1[0] as f64, p1[1] as f64, 0.0]);
        }
        self.arrow_parts.extend(g.arrow_parts);
        for t in g.arrow_fill.as_chunks::<3>().0 {
            for p in t {
                self.fill.push([p[0] as f64, p[1] as f64, 0.0]);
            }
        }
    }
}

/// Build the display wires for a decoded `AcDbSectionSymbol` (the "A-A" cut
/// mark on a Model-Documentation view), styled from its `AcDbSectionViewStyle`.
///
/// Everything drawn here is decoded from the file:
/// - Endpoints, end-tick lengths and the identifier come from the symbol.
/// - Whether the full cutting line is drawn (`show_plane_line` — off gives the
///   familiar broken line), the end segments (`show_end_lines`), the arrows
///   (`show_arrows`), and all sizes come from the section-view style's flags.
/// - The arrowhead shape resolves through the style's arrow block handle via
///   the shared dimension/leader arrow table (`arrow_from_block`); a null
///   handle is the standard ClosedFilled default.
/// - The arrow direction comes from the view graph
///   ([`section_arrow_dir_from_views`]); only when that chain is unavailable
///   does it fall back to the 90°-CCW rotation of END-A→END-B.
pub(super) fn section_symbol_wires(
    document: &document::Document,
    s: &document::entities::SectionSymbol,
    style: Option<&document::entities::SectionViewStyle>,
    h: Handle,
    color: [f32; 4],
    sel: bool,
    lw_px: f32,
) -> Vec<WireModel> {
    let nan = [f64::NAN; 3];
    let (ax, ay) = (s.end_a[0], s.end_a[1]);
    let (bx, by) = (s.end_b[0], s.end_b[1]);
    // Unit along the cut, pointing from END-B toward END-A (each end's tick
    // extends *outward*, away from the other end).
    let (dx, dy) = (ax - bx, ay - by);
    let clen = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (ux, uy) = (dx / clen, dy / clen);
    // Viewing direction: from the decoded view graph when the chain resolves,
    // else the 90°-CCW rotation of (END-A → END-B).
    let [vx, vy] = section_arrow_dir_from_views(document, s).unwrap_or_else(|| {
        let (vx0, vy0) = (ay - by, bx - ax);
        let vlen = (vx0 * vx0 + vy0 * vy0).sqrt().max(1e-9);
        [vx0 / vlen, vy0 / vlen]
    });

    let (show_arrows, show_plane_line, show_end_lines, arrow_size, arrow_ext, label_h) = match style
    {
        Some(st) => (
            st.show_arrows,
            st.show_plane_line,
            st.show_end_lines,
            st.arrow_size,
            st.arrow_extension,
            st.label_height,
        ),
        None => {
            let t = s.tick_a.abs().max(s.tick_b.abs());
            (
                true,
                false,
                true,
                (t * 0.66).max(2.5),
                t.max(5.0),
                t.max(2.5),
            )
        }
    };
    // Arrowhead via the shared dimension/leader arrow table: the style's arrow
    // block handle (null → ClosedFilled), sized from the style.
    let arrow_kind = match style {
        Some(st) if st.arrow_start_handle != 0 => arrow_from_block(
            document,
            document::types::Handle::from(st.arrow_start_handle),
            arrow_size as f32,
        ),
        _ => ArrowKind::Triangle {
            size: arrow_size as f32,
            filled: true,
            size_mul: 1.0,
        },
    };

    let mut mark = SectionMark::default();

    // Full cutting-plane line through the view, only when the style asks.
    if show_plane_line {
        mark.lines.push([bx, by, 0.0]);
        mark.lines.push([ax, ay, 0.0]);
    }

    // Each end: (endpoint, tick length, outward sign along the cut).
    for (ex, ey, tick, osign) in [
        (ax, ay, s.tick_a.abs(), 1.0),
        (bx, by, s.tick_b.abs(), -1.0),
    ] {
        let (ox, oy) = (ux * osign, uy * osign); // outward along the cut
        let tip = [ex + ox * tick, ey + oy * tick, 0.0]; // outer tick tip
                                                         // End segment: the short drawn extension past the end (the "broken"
                                                         // section line when show_plane_line is off).
        if show_end_lines && tick > 1e-9 {
            mark.lines.push(nan);
            mark.lines.push([ex, ey, 0.0]);
            mark.lines.push(tip);
        }

        if show_arrows {
            mark.add_arrow(tip, [vx, vy], arrow_ext, &arrow_kind, arrow_size);
        }

        // Identifier glyph outboard of the tick tip, centred on the cut line.
        if !s.label.trim().is_empty() && label_h > 1e-6 {
            let approx_w = label_h * 0.7 * s.label.chars().count().max(1) as f64;
            // Gap past the tip along the outward direction — the style's
            // `identifier_offset` when decoded; for the far (negative-outward)
            // end drop a text height so the glyph clears the tick. Centre the
            // run on the cut line's X.
            let gap = style
                .map(|st| st.label_offset)
                .filter(|v| *v > 1e-9)
                .unwrap_or(label_h * 0.35);
            let drop = if osign < 0.0 { label_h } else { 0.0 };
            let base = [ex - approx_w * 0.5, tip[1] + oy * gap - drop];
            let strokes = identifier_strokes(&s.label, label_h, base);
            mark.lines.push(nan);
            mark.lines.extend(strokes);
        }
    }

    let mut wires = Vec::new();
    // Lines (ticks + shafts + glyphs): a fill-free wire so the strokes render.
    let (lp, lp_low) = convert::tessellate::points_to_ds(mark.lines);
    let mut lw = WireModel::solid(h.value().to_string(), lp, color, sel);
    lw.points_low = lp_low.into();
    lw.line_weight_px = lw_px;
    wires.push(lw);
    // Filled arrowheads: a separate wire carrying only triangles.
    if !mark.fill.is_empty() {
        let (fp, fp_low) = convert::tessellate::points_to_ds(mark.fill);
        let mut fw = WireModel::solid(h.value().to_string(), Vec::new(), color, sel);
        fw.fill_tris = fp;
        fw.fill_tris_low = fp_low;
        fw.line_weight_px = lw_px;
        wires.push(fw);
    }
    wires.extend(own_colour_arrow_wires(
        &mark.arrow_parts,
        &h.value().to_string(),
        sel,
        lw_px,
        color[3],
        &|p| [p[0] as f64, p[1] as f64, 0.0],
    ));
    wires
}
