//! How underlays and raster images draw as outlines and frames: the parts
//! of their display that read the referenced file.

use document::entities::{RasterImage, Underlay};
use glam::DVec3;
use crate::display::render_entity::{GlyphRun, RenderEntity, RenderObject, TextShape, TextStroke};
use crate::display::wire_model::SnapHint;
use crate::entities::raster_image::*;
use crate::entities::underlay::*;
use crate::entities::text_support::{resolve_text_style, text_local_bounds};
use crate::entities::traits::EntityTypeOps;

fn underlay_to_render(u: &Underlay, document: &document::Document) -> Option<RenderEntity> {
    let origin = v3(&u.insertion_point);
    let insertion_snap = (
        DVec3::new(
            u.insertion_point.x,
            u.insertion_point.y,
            u.insertion_point.z,
        ),
        SnapHint::Insertion,
    );
    let quad = page_quad(u, document);
    let clip: Vec<[f64; 3]> = if is_clipped(u) {
        clip_polygon_local(u)
            .into_iter()
            .map(|p| local_to_world(u, p))
            .collect()
    } else {
        Vec::new()
    };

    // The outline is the clip boundary when clipped (plus the page frame
    // for an outside clip), else the page frame.
    let mut pts: Vec<[f64; 3]> = Vec::new();
    let ring = |poly: &[[f64; 3]], pts: &mut Vec<[f64; 3]>| {
        if !pts.is_empty() {
            pts.push([f64::NAN; 3]);
        }
        pts.extend_from_slice(poly);
        pts.push(poly[0]);
    };
    if !clip.is_empty() {
        ring(&clip, &mut pts);
        if u.clip_inverted {
            if let Some(q) = quad {
                ring(&q, &mut pts);
            }
        }
    } else if let Some(q) = quad {
        ring(&q, &mut pts);
    }
    if pts.is_empty() {
        return Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(cross_wire(origin, 1.0)),
            snap_pts: vec![insertion_snap],
            tangent_geoms: vec![],
            key_vertices: vec![origin],
            fill_tris: vec![],
        });
    }

    // Picked on its frame only; the page itself selects nothing.
    let key_ring: Vec<[f64; 3]> = if !clip.is_empty() && !u.clip_inverted {
        clip.clone()
    } else {
        quad.map(|q| q.to_vec()).unwrap_or_default()
    };
    let mut snap_pts = vec![insertion_snap];
    snap_pts.extend(crate::scene::model::pdf_vector::underlay_snap_points(
        u, document,
    ));
    Some(RenderEntity {
        pick_tris: vec![],
        object: RenderObject::Lines(pts),
        snap_pts,
        tangent_geoms: vec![],
        key_vertices: key_ring,
        fill_tris: vec![],
    })
}

/// A NaN-separated wire as stroke groups local to `ins`.
fn stroke_groups(pts: &[[f64; 3]], ins: [f64; 2]) -> Vec<Vec<[f32; 2]>> {
    // Boundary → run-less stroke groups (local to `ins`), split on the
    // NaN gaps the wire uses to separate disjoint segments.
    let mut boundary: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut seg: Vec<[f32; 2]> = Vec::new();
    for p in pts {
        if p[0].is_nan() {
            if seg.len() >= 2 {
                boundary.push(std::mem::take(&mut seg));
            } else {
                seg.clear();
            }
        } else {
            seg.push([(p[0] - ins[0]) as f32, (p[1] - ins[1]) as f32]);
        }
    }
    if seg.len() >= 2 {
        boundary.push(seg);
    }
    boundary
}

/// The saved path of an image that cannot be shown, across its frame.
fn path_text(
    path: &str,
    corners: &[[f64; 3]; 4],
    document: &document::Document,
) -> Option<TextStroke> {
    // Place the path text centred in the frame, sized to span ~90% of the
    // frame width (capped so it also fits vertically).
    let c0 = corners[0];
    let c2 = corners[2];
    let uw = [corners[1][0] - c0[0], corners[1][1] - c0[1]];
    let vh = [corners[3][0] - c0[0], corners[3][1] - c0[1]];
    let frame_w = (uw[0] * uw[0] + uw[1] * uw[1]).sqrt();
    let frame_h = (vh[0] * vh[0] + vh[1] * vh[1]).sqrt();
    (frame_w > 1e-9 && frame_h > 1e-9).then(|| {
        let label = literal_text(path);
        let u_hat = [uw[0] / frame_w, uw[1] / frame_w];
        let v_hat = [vh[0] / frame_h, vh[1] / frame_h];
        let rotation = (u_hat[1] as f32).atan2(u_hat[0] as f32);
        let font = resolve_text_style("", document).font_name;
        // advance at height 1.0 → width per unit height.
        let adv = text_local_bounds(&font, &label, 1.0, 1.0, 0.0)
            .map(|b| b.advance)
            .filter(|a| *a > 1e-3)
            .unwrap_or(0.6 * path.chars().count().max(1) as f32);
        let height = ((frame_w as f32 * 0.9) / adv)
            .min(frame_h as f32 * 0.5)
            .max(frame_h as f32 * 0.02);
        let text_w = (adv * height) as f64;
        let center = [(c0[0] + c2[0]) * 0.5, (c0[1] + c2[1]) * 0.5];
        // Shift the baseline-left origin so the run is centred both ways.
        let origin = [
            center[0] - u_hat[0] * text_w * 0.5 - v_hat[0] * height as f64 * 0.35,
            center[1] - u_hat[1] * text_w * 0.5 - v_hat[1] * height as f64 * 0.35,
        ];
        TextStroke {
            origin,
            color: None,
            by_layer: false,
            plane: None,
            shape: TextShape::Run(GlyphRun {
                text: label,
                font,
                height,
                rotation,
                width_factor: 1.0,
                oblique: 0.0,
                tracking: 1.0,
                bold: false,
                aci: None,
            }),
        }
    })
}

fn raster_image_to_render(image: &RasterImage, document: &document::Document) -> Option<RenderEntity> {
    let corners = world_corners(image.corners());

    // Helper: pixel-space → world-space point.
    let ox = image.insertion_point.x;
    let oy = image.insertion_point.y;
    let oz = image.insertion_point.z;
    let px_to_world = |px: f64, py: f64| -> [f64; 3] {
        [
            ox + image.u_vector.x * px + image.v_vector.x * py,
            oy + image.u_vector.y * px + image.v_vector.y * py,
            oz + image.u_vector.z * px + image.v_vector.z * py,
        ]
    };

    // Diagonals are the BROKEN-reference placeholder; a resolvable image
    // draws its pixels inside the frame, so the X would scribble over it.
    // One probe for the whole conversion: the outline below and the
    // placeholder branch further down must agree on a single answer.
    let path = image.file_path.trim();
    let resolvable =
        path.is_empty() || crate::scene::model::image_model::resolve_image(path).is_some();
    // Outline: the clip boundary, or — when it hides its inside — the
    // frame with the boundary as a hole. Must match the raster's own clip
    // triangulation in `ImageModel` so outline and pixels align.
    let pts = match image_clip_polygon(image) {
        Some(poly) => {
            let mut ring: Vec<[f64; 3]> =
                poly.iter().map(|p| px_to_world(p[0], p[1])).collect();
            ring.push(ring[0]);
            if image.clip_boundary.clip_mode == document::entities::ClipMode::Inside {
                let mut frame = image_wire(corners, false);
                frame.push([f64::NAN; 3]);
                frame.extend(ring);
                frame
            } else {
                ring
            }
        }
        None => image_wire(corners, !resolvable),
    };

    // A raster OCS can display renders its pixels (built separately) inside
    // this frame — just draw the frame/clip outline. A reference it cannot
    // resolve (an offline/broken URL, a missing or renamed file) gets the
    // usual broken-reference treatment: the frame plus the saved path drawn
    // as text, so the user sees WHICH reference is unresolved instead of an
    // empty box. `resolve_image` is memoised and shared with the raster
    // loader, so a URL that fetches online is treated as resolvable (no
    // placeholder — the image shows) while an offline one falls back to the
    // path text, and neither is fetched twice. The scene's text-cache
    // classifier runs the same probe, so erasing this placeholder drops its
    // glyphs from the text buffer instead of leaving them on screen.
    if resolvable {
        return Some(RenderEntity {
            // Picked on its frame only (shown or hidden), like the other
            // framed objects: a click inside the picture selects nothing.
            pick_tris: vec![],
            object: RenderObject::Lines(pts),
            snap_pts: vec![],
            tangent_geoms: vec![],
            key_vertices: corners.to_vec(),
            fill_tris: vec![],
        });
    }

    // ── Unresolved reference: frame outline + path text, image colour ──
    let ins = [image.insertion_point.x, image.insertion_point.y];
    let mut groups: Vec<TextStroke> = vec![TextStroke {
        origin: ins,
        color: None,
        by_layer: false,
        plane: None,
        shape: TextShape::Lines(stroke_groups(&pts, ins)),
    }];
    groups.extend(path_text(path, &corners, document));

    Some(RenderEntity {
        pick_tris: vec![],
        object: RenderObject::Text(groups),
        snap_pts: vec![],
        tangent_geoms: vec![],
        key_vertices: corners.to_vec(),
        fill_tris: vec![],
    })
}

/// `path` as text that draws letter by letter: a folder starting with L, O or
/// K after its backslash is no underline, overline or strikethrough code, and
/// `%%` no special character. An unseen mark keeps the pairs apart.
fn literal_text(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        out.push(c);
        if matches!(c, '\\' | '%') {
            out.push(crate::text::ttf_glyph::LRM);
        }
    }
    out
}

/// What `entity` draws as, before tessellation: underlays and raster images
/// here, since they read the file they reference; everything else from the
/// drawing model.
pub fn convert(
    entity: &document::EntityType,
    document: &document::Document,
) -> Option<RenderEntity> {
    match entity {
        document::EntityType::Underlay(u) => underlay_to_render(u, document),
        document::EntityType::RasterImage(image) => raster_image_to_render(image, document),
        _ => entity.to_render_entity(document),
    }
}

#[cfg(test)]
mod literal_path_tests {
    use super::*;
    use crate::text::lff;

    /// `\Locations` in the path of a missing picture lost its `\L` and was
    /// underlined.
    #[test]
    fn a_missing_pictures_path_is_drawn_as_written() {
        let path = r"C:\Plans\Locations\old\Kept\100%%d.png";
        let shown: String = lff::tokenize_run(&literal_text(path))
            .into_iter()
            .map(|tok| match tok {
                lff::Tok::Glyph(c) => c,
                lff::Tok::Space => ' ',
                lff::Tok::Deco(..) => '_',
            })
            .collect();
        assert_eq!(shown, path);

        let image = RasterImage {
            file_path: path.to_string(),
            size: document::types::Vector2::new(100.0, 50.0),
            u_vector: document::types::Vector3::new(1.0, 0.0, 0.0),
            v_vector: document::types::Vector3::new(0.0, 1.0, 0.0),
            ..Default::default()
        };
        let document = document::Document::new();
        let Some(RenderObject::Text(groups)) =
            raster_image_to_render(&image, &document).map(|entity| entity.object)
        else {
            panic!("a missing picture draws its path");
        };
        let run = groups.iter().find_map(|group| group.run()).unwrap();
        assert_eq!(run.text, literal_text(path));
    }
}
