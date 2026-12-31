// Tessellation — convert document EntityType to GPU-ready WireModel or MeshModel.
//
// Flow:
//   EntityType
//     ↓  acad_to_render::convert()
//   RenderEntity  { object: RenderObject, snap_pts, tangent_geoms, key_vertices }
//     ↓
//   RenderObject::Lines → WireModel
//   RenderObject::Dot   → WireModel (a dot sized in pixels)
//   RenderObject::Text  → WireModel (glyph strokes) + SDF quads
//   RenderObject::Text      → one WireModel per glyph stroke (elevation from entity Z)
//
// Entities not handled by acad_to_render (Viewport, Insert, Hatch, Ole2Frame)
// are tessellated by the FallbackTess fallback_geometry() path.

use crate::scene::convert::leader_tess::LeaderTess;
use document::types::Color as AcadColor;
use document::{Document, EntityType, Handle};
use glam::Vec3;

use crate::display::render_entity::RenderObject;
use crate::scene::convert::media_render::convert;
use crate::display::wire_model::DashClosure;
use crate::display::wire_model::SnapHint;
use crate::display::wire_model::TangentGeom;
use crate::display::wire_model::WireModel;
pub use crate::display::dim_geom::{
    append_arrow, arrow_from_block_name, builtin_arrow_from_block_name, ArrowKind, ArrowPart,
    DimGeom,
};

mod arrow;
mod entity;
mod polyline;
mod text;

pub use arrow::{
    arrow_from_block, arrow_from_block_with_deferred_hatch, own_colour_arrow_wires,
    own_colour_index,
};
use entity::EntityWires;
pub use polyline::polyline_band_width;

/// Split an f64 offset-relative coordinate into the double-single (high, low)
/// f32 pair the renderer consumes. `high + low ≈ value` to ~f64 precision; the
/// RTE shader subtracts the eye's own high/low so vertices stay smooth even at
/// coordinates where a plain f32 cast would quantize to half a metre.
#[inline]
fn split_ds(v: f64) -> (f32, f32) {
    let h = v as f32;
    let l = (v - h as f64) as f32;
    (h, l)
}

#[inline]
pub fn split_ds_xyz(x: f64, y: f64, z: f64) -> ([f32; 3], [f32; 3]) {
    let (xh, xl) = split_ds(x);
    let (yh, yl) = split_ds(y);
    let (zh, zl) = split_ds(z);
    ([xh, yh, zh], [xl, yl, zl])
}

/// Opacity of an MTEXT background mask from its transparency (group 441),
/// packed like other DWG transparencies: 0x02 in the top byte marks an
/// explicit alpha in the low byte (255 opaque). Anything else (0, ByLayer,
/// ByBlock) draws the mask opaque. Like a leader's fill, the mask never
/// drops below 10 % so it stays visible.
pub fn mtext_background_opacity(transparency: i32) -> f32 {
    if (transparency as u32) >> 24 != 0x02 {
        return 1.0;
    }
    ((transparency & 0xff) as f32 / 255.0).clamp(0.1, 1.0)
}

pub fn explicit_mtext_background(entity: &EntityType) -> Option<[f32; 4]> {
    let EntityType::MText(text) = entity else {
        return None;
    };
    if text.background_fill_flags & 0x01 == 0 || text.background_fill_flags & 0x02 != 0 {
        return None;
    }
    text.background_color
        .rgb()
        .map(|_| crate::display::tess_util::aci_to_rgba(&text.background_color))
}

pub fn text_contrast_background(entity: &EntityType, canvas: [f32; 4]) -> [f32; 4] {
    explicit_mtext_background(entity).unwrap_or(canvas)
}

/// Area centroid of a closed polyline, for the Geometric Center snap.
fn geometric_center(entity: &EntityType) -> Option<glam::DVec3> {
    let closed = match entity {
        EntityType::LwPolyline(p) => p.is_closed && p.vertices.len() >= 3,
        EntityType::Polyline2D(p) => p.is_closed() && p.vertices.len() >= 3,
        _ => false,
    };
    if !closed {
        return None;
    }
    let planar = crate::entities::curve::entity_curve(entity)?;
    let center = planar.curve.enclosed_centroid()?;
    Some(glam::DVec3::from_array(planar.plane.point_at(center)))
}

/// Split each absolute f64 source point into double-single (high, low) f32
/// buffers in one pass — the relative-to-eye residual the GPU/CPU reconstruct
/// to f64 precision at UTM-scale coordinates.
///
/// doc(hidden) public only so `benches/wires_rebuild_stages.rs` can time the
/// production double-single split stage in isolation.
#[doc(hidden)]
pub fn points_to_ds(src: impl IntoIterator<Item = [f64; 3]>) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let it = src.into_iter();
    let (lo, hi) = it.size_hint();
    let cap = hi.unwrap_or(lo);
    if cap == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut high = Vec::with_capacity(cap);
    let mut low = Vec::with_capacity(cap);
    for [x, y, z] in it {
        if x.is_nan() {
            // Wire-model NaN-separator: keep both buffers index-paired.
            high.push([f32::NAN; 3]);
            low.push([0.0; 3]);
            continue;
        }
        let (h, l) = split_ds_xyz(x, y, z);
        high.push(h);
        low.push(l);
    }
    (high, low)
}

/// How a dash pattern closes around this entity's wire `points`.
pub fn dash_closure_of(
    entity: &EntityType,
    key_vertices: &[[f64; 3]],
    points: impl Iterator<Item = [f64; 3]>,
) -> DashClosure {
    let closed_polyline = match entity {
        EntityType::Circle(_) => return DashClosure::Curve,
        EntityType::Ellipse(ellipse) if ellipse.is_full() => return DashClosure::Curve,
        // Endless both ways: the pattern starts at the point the line is given
        // by. The ends it is drawn to are not ends to align on.
        EntityType::Ray(_) | EntityType::XLine(_) => {
            let Some(base) = key_vertices.first() else {
                return DashClosure::Open;
            };
            let off = |p: &[f64; 3]| (0..3).map(|i| (p[i] - base[i]).abs()).sum::<f64>();
            let nearest = points
                .enumerate()
                .min_by(|(_, a), (_, b)| off(a).total_cmp(&off(b)));
            return DashClosure::Polyline {
                start: nearest.map_or(0, |(index, _)| index as u32),
            };
        }
        EntityType::LwPolyline(polyline) => polyline.is_closed && polyline.plinegen,
        EntityType::Polyline2D(polyline) => {
            polyline.is_closed()
                && polyline.flags.bits()
                    & document::entities::PolylineFlags::LINETYPE_CONTINUOUS.bits()
                    != 0
        }
        _ => false,
    };
    let Some(second) = key_vertices.get(1).filter(|_| closed_polyline) else {
        return DashClosure::Open;
    };
    points
        .enumerate()
        .skip(1)
        .find(|(_, p)| {
            (p[0] - second[0]).abs() < 1e-4
                && (p[1] - second[1]).abs() < 1e-4
                && (p[2] - second[2]).abs() < 1e-4
        })
        .map_or(DashClosure::Open, |(index, _)| DashClosure::Polyline {
            start: index as u32,
        })
}

fn point_cloud_wires(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    selected: bool,
    color: [f32; 4],
    line_weight_px: f32,
) -> Option<Vec<WireModel>> {
    let EntityType::Extended(extended) = entity else {
        return None;
    };
    let frame_points = crate::entities::extended::point_cloud_frame_lines(extended)?;
    let rendered = convert(entity, document)?;
    let RenderObject::Lines(body_points) = rendered.object else {
        return None;
    };
    // A cloud whose scan file is found draws its points instead of its
    // extents box; the box stays behind, unseen, to pick the cloud, with its
    // faces so a click among the points selects it too.
    let mut shown = true;
    let (mut pick_tris, mut pick_tris_low) = (Vec::new(), Vec::new());
    if let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data {
        // Its box shows too with every point hidden (the reference does),
        // and always with POINTCLOUDBOUNDARY 2 (measured: 1, the default,
        // shows no box, selected or not).
        let pc = crate::scene::model::point_cloud::setting("POINTCLOUDBOUNDARY");
        let always = pc.is_some_and(|s| crate::scene::model::point_cloud::setting_value(document, s) == 2);
        shown = always || crate::scene::model::point_cloud::shows_no_points(document, data);
        let c = document::entities::point_cloud_ex_corners(data).map(|c| [c.x, c.y, c.z]);
        let mut tris = Vec::with_capacity(36);
        for [a, b, d, e] in [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 1, 4, 5],
            [2, 3, 6, 7],
            [0, 2, 4, 6],
            [1, 3, 5, 7],
        ] {
            tris.extend([c[a], c[b], c[e], c[a], c[e], c[d]]);
        }
        (pick_tris, pick_tris_low) = points_to_ds(tris);
    }
    let (points, points_low) = points_to_ds(body_points);
    let mut wires = vec![WireModel {
        display_visible: shown,
        plot_visible: shown,
        name: crate::display::wire_model::WireName::from_handle(handle),
        color,
        selected,
        line_weight_px,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            key_vertices: rendered.key_vertices,
            extras: crate::display::wire_model::WireExtras {
                snap_pts: rendered.snap_pts,
                tangent_geoms: rendered.tangent_geoms,
                pick_tris,
                pick_tris_low,
                ..Default::default()
            }
            .into_optional(),
        }),
        ..Default::default()
    }];
    let mode = crate::scene::frame::mode(document, crate::scene::frame::FrameKind::PointCloudClip, crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME);
    if !frame_points.is_empty() {
        let (points, points_low) = points_to_ds(frame_points);
        let mut frame = WireModel::solid_named(
            crate::display::wire_model::WireName::from_handle(handle),
            points,
            color,
            selected,
        );
        frame.points_low = points_low.into();
        frame.line_weight_px = line_weight_px;
        frame.display_visible = mode != 0;
        frame.plot_visible = mode == 1;
        wires.push(frame);
    }
    Some(wires)
}

/// Lift a WireModel built in a local frame (a fixed f64 origin subtracted) back
/// to absolute world coordinates, re-splitting every position — polyline points
/// and SDF glyph vertices — into double-single so it stays precise at UTM scale.
/// The MLINE complex-linetype path uses this because `apply_along` lays out its
/// dashes and glyphs in f32, which would otherwise quantise fine spacing far
/// from the origin.
pub fn shift_wire_to_world(w: &mut WireModel, origin: [f64; 3]) {
    if !w.points.is_empty() {
        let mut hi = Vec::with_capacity(w.points.len());
        let mut lo = Vec::with_capacity(w.points.len());
        for p in &w.points {
            if p[0].is_nan() {
                hi.push([f32::NAN; 3]);
                lo.push([0.0; 3]);
                continue;
            }
            let (h, l) = split_ds_xyz(
                p[0] as f64 + origin[0],
                p[1] as f64 + origin[1],
                p[2] as f64 + origin[2],
            );
            hi.push(h);
            lo.push(l);
        }
        w.points = hi.into();
        w.points_low = lo.into();
    }
    if !w.text_verts.is_empty() {
        for tv in &mut w.text_verts {
            let (h, l) = split_ds_xyz(
                tv.pos[0] as f64 + tv.pos_low[0] as f64 + origin[0],
                tv.pos[1] as f64 + tv.pos_low[1] as f64 + origin[1],
                tv.pos[2] as f64 + tv.pos_low[2] as f64 + origin[2],
            );
            tv.pos = h;
            tv.pos_low = l;
        }
    }
    if w.aabb != WireModel::UNBOUNDED_AABB {
        w.aabb = [
            w.aabb[0] + origin[0] as f32,
            w.aabb[1] + origin[1] as f32,
            w.aabb[2] + origin[0] as f32,
            w.aabb[3] + origin[1] as f32,
        ];
    }
}

// ── Public entry points ────────────────────────────────────────────────────

/// The style an entity is drawn in, and the view it is drawn for.
#[derive(Clone, Copy)]
pub struct WireDraw {
    pub selected: bool,
    pub color: [f32; 4],
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
    pub anno_scale: f32,
    pub annotation_scale_handle: Option<Handle>,
    pub world_per_pixel: Option<f32>,
    /// Canvas background colour — used for the MTEXT background *mask* fill
    /// (flag 0x02, "use drawing window colour") so the mask erases geometry
    /// behind the text the way a wipeout does.
    pub bg_color: [f32; 4],
    /// When true, TEXT/MTEXT run-groups ALSO emit their glyph outline strokes as
    /// polyline points (not just SDF quads). The in-app MTEXT editor preview
    /// draws those strokes on a 2D canvas that can't run the SDF shader; every
    /// other caller passes false and gets the normal SDF-only text.
    pub force_text_strokes: bool,
    pub display_options: crate::scene::cache::block_cache::DisplayOptions,
}

impl WireDraw {
    /// A continuous line one pixel wide, not selected, at annotation scale 1.
    pub fn new(color: [f32; 4], bg_color: [f32; 4]) -> Self {
        Self {
            selected: false,
            color,
            pattern_length: 0.0,
            pattern: [0.0; 8],
            line_weight_px: 1.0,
            anno_scale: 1.0,
            annotation_scale_handle: None,
            world_per_pixel: None,
            bg_color,
            force_text_strokes: false,
            display_options: Default::default(),
        }
    }
}

/// Tessellate one entity into a WireModel.
/// For Text/MText entities this produces one WireModel with all glyph strokes
/// encoded as NaN-separated segments (wire_gpu skips NaN pairs).
/// For Solid3D entities this returns an empty wire; mesh tessellation lives
/// in `solid3d_tess` and is uploaded via the mesh pipeline instead.
pub fn tessellate(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    draw: WireDraw,
) -> Vec<WireModel> {
    // A paragraph in a plane of its own is laid out in its object coordinates,
    // where it lies level, about its insertion point, and is stood up there.
    if let EntityType::MText(text) = entity {
        if let Some((mut level, plane)) = crate::entities::mtext_plane::leveled(text) {
            level.insertion_point = document::types::Vector3::ZERO;
            let mut wires = tessellate(
                document,
                handle,
                &EntityType::MText(Box::new(level)),
                draw,
            );
            let at = text.insertion_point;
            for wire in &mut wires {
                super::multileader_tess::stand_wire_up(wire, plane);
                super::multileader_tess::lift_wire_to_world(wire, [at.x, at.y, at.z]);
            }
            return wires;
        }
    }
    let mut wires = tessellate_wires(document, handle, entity, draw);
    // A path split over several wires has no one pattern to close.
    let mut drawn = wires.iter_mut().filter(|wire| !wire.points.is_empty());
    if let (Some(wire), None) = (drawn.next(), drawn.next()) {
        let points = wire.points.iter().enumerate().map(|(index, p)| {
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            [
                p[0] as f64 + low[0] as f64,
                p[1] as f64 + low[1] as f64,
                p[2] as f64 + low[2] as f64,
            ]
        });
        let closure = dash_closure_of(entity, &wire.key_vertices, points);
        wire.dash_closure = closure;
    }
    wires
}

/// The wire of a plain point ([`crate::entities::point::is_plain`]), all but
/// its name and colours. Both the entity tessellation and the point table
/// ([`crate::scene::point_table`]) take a point's shape from here, so there is
/// one description of it.
pub fn plain_point_wire(
    location: [f64; 3],
    dot: bool,
    glyph: crate::entities::point::PointGlyph,
    line_weight_px: f32,
    world_per_pixel: Option<f32>,
) -> WireModel {
    let (render, marker) = crate::entities::point::plain_render(location, dot, glyph);
    let points = match render.object {
        RenderObject::Dot(position) => {
            return dot_wire_model(
                Default::default(),
                WireModel::WHITE,
                false,
                position,
                world_per_pixel,
            );
        }
        RenderObject::Lines(points) => points,
        _ => Vec::new(),
    };
    let (points, points_low) = points_to_ds(points);
    WireModel {
        point_marker: marker.map(Box::new),
        line_weight_px,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            extras: crate::display::wire_model::WireExtras {
                snap_pts: render.snap_pts,
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn dot_wire_model(
    name: crate::display::wire_model::WireName,
    color: [f32; 4],
    selected: bool,
    position: [f64; 3],
    world_per_pixel: Option<f32>,
) -> WireModel {
    let [x, y, z] = [position[0] as f32, position[1] as f32, position[2] as f32];
    let [xl, yl, zl] = [
        (position[0] - x as f64) as f32,
        (position[1] - y as f64) as f32,
        (position[2] - z as f64) as f32,
    ];
    let s = world_per_pixel.map(|w| (w * 0.05).max(1e-7)).unwrap_or(0.005);
    WireModel {
        name,
        color,
        selected,
        node_snap_from_dot: true,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: vec![
                [x - s, y, z],
                [x + s, y, z],
                [f32::NAN; 3],
                [x, y - s, z],
                [x, y + s, z],
            ]
            .into(),
            points_low: crate::display::point_residuals::PointResiduals::uniform_dot([xl, yl, zl]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn tessellate_wires(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    draw: WireDraw,
) -> Vec<WireModel> {
    let WireDraw {
        selected,
        color: entity_color,
        pattern_length,
        pattern,
        line_weight_px,
        anno_scale,
        annotation_scale_handle,
        world_per_pixel,
        bg_color,
        force_text_strokes,
        display_options,
    } = draw;
    if let EntityType::Ole2Frame(ole) = entity {
        if crate::entities::ole2frame::hidden(ole, display_options.ole_hide) {
            return Vec::new();
        }
    }
    let color = if selected {
        WireModel::SELECTED
    } else {
        entity_color
    };
    let name = crate::display::wire_model::WireName::from_handle(handle);
    if let EntityType::Point(pt) = entity {
        if crate::entities::point::is_plain(pt) {
            let mut wire = plain_point_wire(
                [pt.location.x, pt.location.y, pt.location.z],
                crate::entities::point::always_dot(pt),
                crate::entities::point::PointGlyph::of(document),
                line_weight_px,
                world_per_pixel,
            );
            wire.name = name;
            wire.color = color;
            wire.selected = selected;
            return vec![wire];
        }
        if let Some(position) = crate::entities::point::dot_location(pt, document) {
            return vec![dot_wire_model(name, color, selected, position, world_per_pixel)];
        }
    }

    // Determine the effective annotation scale for this entity.
    //
    // Only annotative entities are auto-scaled by the current annotation scale;
    // everything else is manually pre-scaled (old convention with $DIMSCALE and
    // oversized text). Annotative-ness is resolved centrally from the entity's
    // per-object context, legacy XDATA, or annotative style (see
    // `scene::annotative::is_annotative`) so the bake and the panel agree.
    let anno_scale = crate::scene::annotative::effective_annotation_scale_for(
        document,
        entity,
        anno_scale,
        annotation_scale_handle,
    );

    // An annotative MTEXT shown at another scale than its default one carries
    // that scale's frame (width, columns, extents) in model units, but it is
    // laid out at its stored (default) height and then scaled by `anno_scale`.
    // Bring the frame back to the stored height first, or it is scaled twice
    // and a 1:20 representation of a 1:50 text wraps at 0.4 × its width.
    let rescaled;
    let entity = match entity {
        EntityType::MText(m) if anno_scale > 1e-9 && (anno_scale - 1.0).abs() > 1e-6 => {
            let k = 1.0 / anno_scale as f64;
            let mut m = m.clone();
            m.rectangle_width *= k;
            m.rectangle_height = m.rectangle_height.map(|h| h * k);
            m.extents_width *= k;
            m.extents_height *= k;
            crate::entities::mtext_columns::scale_columns(&mut m.column_data, k);
            rescaled = EntityType::MText(m);
            &rescaled
        }
        _ => entity,
    };

    let look = EntityWires {
        document,
        handle,
        entity,
        name,
        selected,
        entity_color,
        color,
        pattern_length,
        pattern,
        line_weight_px,
        anno_scale,
        annotation_scale_handle,
        world_per_pixel,
        bg_color,
        force_text_strokes,
        display_options,
    };
    if let EntityType::Hatch(hatch) = entity {
        return look.hatch_snap_wires(hatch);
    }

    // MultiLeader is handled by scene/mod.rs since it emits multiple WireModels
    // (leader, text, frame, fill) with distinct colors.
    if let EntityType::Leader(leader) = entity {
        return leader.tessellate(
            document,
            handle,
            selected,
            entity_color,
            line_weight_px,
            anno_scale,
        );
    }

    if let EntityType::MLine(m) = entity {
        return look.mline_wires(m);
    }

    if let Some(wires) =
        point_cloud_wires(document, handle, entity, selected, color, line_weight_px)
    {
        return wires;
    }

    // ── Try the kernel path first ───────────────────────────────────────────
    if let Some((te, covered)) = look.converted() {
        return look.converted_wires(te, &covered);
    }

    // ── Fallback for Viewport / Insert / Hatch / Ole2Frame ────────────────
    look.fallback_wires()
}

/// Convert a document `Color` to RGBA, falling back to `inherited` for
/// `ByLayer` / `ByBlock` (assumes those are already resolved upstream).
pub fn color_or_inherit(c: &AcadColor, inherited: [f32; 4]) -> [f32; 4] {
    match c.rgb() {
        Some(_) => {
            let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(c);
            [r, g, b, inherited[3]]
        }
        None => inherited,
    }
}

// ── Entity Z helper ───────────────────────────────────────────────────────

/// Extract the Z elevation from a text, mtext or attribute entity.
pub fn entity_z(entity: &EntityType) -> f32 {
    match entity {
        EntityType::Text(t) => t.insertion_point.z as f32,
        EntityType::MText(t) => t.insertion_point.z as f32,
        EntityType::AttributeEntity(a) => a.insertion_point.z as f32,
        EntityType::AttributeDefinition(a) => a.insertion_point.z as f32,
        _ => 0.0,
    }
}

// ── Fallback geometry (Viewport, Insert, Hatch outline, Ole2Frame) ───────
//
// Per-entity blocks have moved to their respective `entities/*.rs` files
// (Viewport, Insert, Hatch, Ole2Frame) via the `FallbackTess` trait. This
// function stays as the dispatcher used by the main `tessellate()` path.

use crate::entities::traits::FallbackTess;
use crate::display::tess_util::FallbackGeometry as Geometry;

fn fallback_geometry(entity: &EntityType) -> Geometry {
    match entity {
        EntityType::Viewport(vp) => vp.fallback_geometry(),
        EntityType::Insert(ins) => ins.fallback_geometry(),
        EntityType::Hatch(h) => h.fallback_geometry(),
        EntityType::Ole2Frame(ole) => ole.fallback_geometry(),
        // Modeler solids render as meshes (solid3d_tess). Their wire path
        // contributes only the pre-computed edge wires (empty for binary SAB)
        // plus an insertion snap — never the placeholder segment below, which
        // would otherwise draw a stray 1-unit line at the origin next to the
        // solid.
        EntityType::Solid3D(_)
        | EntityType::Region(_)
        | EntityType::Body(_)
        | EntityType::Surface(_) => {
            let mut snap = vec![];
            // The stored point only: deriving a deferred one parses the body,
            // which the open path deliberately skips. A deferred point stays
            // at the origin until resolved, so it gets no snap.
            let stored = match entity {
                EntityType::Solid3D(s) if !s.acis_data.reference_point_deferred => {
                    Some(s.point_of_reference)
                }
                EntityType::Region(r) if !r.acis_data.reference_point_deferred => {
                    Some(r.point_of_reference)
                }
                EntityType::Body(b) if !b.acis_data.reference_point_deferred => {
                    Some(b.point_of_reference)
                }
                EntityType::Surface(s) => Some(s.point_of_reference),
                _ => None,
            };
            if let Some(p) = stored {
                snap.push((
                    Vec3::new((p.x) as f32, (p.y) as f32, (p.z) as f32),
                    SnapHint::Insertion,
                ));
            }
            (vec![], snap, vec![], vec![])
        }
        // An object the drawing keeps but no drawable geometry comes from (a
        // proxy, or an application object whose saved display shows nothing)
        // draws nothing, as it shows nothing in the drawing. The placeholder
        // segment below would be a stray 1-unit line at the origin, which
        // ZOOM Extents reaches for.
        EntityType::Extended(_) | EntityType::Unknown(_) => (vec![], vec![], vec![], vec![]),
        _ => {
            let s = 0.5_f64;
            (vec![[-s, 0.0, 0.0], [s, 0.0, 0.0]], vec![], vec![], vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::polyline::{split_mixed_polyline, BandMarks, BandPath, BandPen};
    use super::*;

    #[test]
    fn hatch_osnap_adds_hidden_pattern_strokes_only_when_enabled() {
        use document::entities::hatch::HatchPatternLine;
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
        use document::types::Vector2;

        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "TEST".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 1.0),
            offset: Vector2::new(0.0, 2.0),
            dash_lengths: Vec::new(),
        }];
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0),
                Vector2::new(10.0, 10.0), Vector2::new(0.0, 10.0)],
            true,
        )));
        hatch.paths.push(path);
        let entity = EntityType::Hatch(Box::new(hatch));
        let doc = Document::new();
        let build = |display_options| tessellate(
            &doc,
            Handle::new(123),
            &entity,
            WireDraw { display_options, ..WireDraw::new([1.0; 4], [0.0, 0.0, 0.0, 1.0]) },
        );
        let off = build(Default::default());
        assert!(off.is_empty());
        let wires = build(crate::scene::cache::block_cache::DisplayOptions {
            hatch_osnap: true,
            ..Default::default()
        });
        let [wire] = wires.as_slice() else { panic!("expected a hatch pattern snap wire") };
        assert!(wire.snap_only && !wire.display_visible && !wire.plot_visible);
        assert!(wire.key_vertices.len() > 3);
        assert_eq!(wire.tangent_geoms.len(), wire.key_vertices.split(|point| point[0].is_nan()).count());
        for stroke in wire.key_vertices.split(|point| point[0].is_nan()) {
            let [start, end] = stroke else { panic!("expected a clipped stroke") };
            assert_eq!(start[1], end[1]);
            assert!(start[1] > 0.0 && start[1] < 10.0);
        }

        use crate::snap::{SnapType, Snapper};
        let mut snapper = Snapper::default();
        snapper.enabled = [SnapType::Midpoint].into_iter().collect();
        let a = glam::DVec3::from_array(wire.key_vertices[0]);
        let b = glam::DVec3::from_array(wire.key_vertices[1]);
        let mid = (a + b) * 0.5;
        let snap = |wires: &Vec<WireModel>| {
            snapper.snap(
                crate::snap::SnapView {
                    cursor_world: mid,
                    cursor_screen: iced::Point::new(500.0 + mid.x as f32 * 10.0, 500.0 - mid.y as f32 * 10.0),
                    view_rot: glam::Mat4::from_scale(glam::Vec3::splat(0.02)),
                    eye: glam::DVec3::ZERO,
                    bounds: iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1000.0, 1000.0)),
                },
                wires,
                glam::Vec3::ZERO,
                (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z),
                None,
            )
        };
        assert!(snap(&off).is_none());
        let hit = snap(&wires).expect("pattern stroke midpoint when enabled");
        assert_eq!(hit.snap_type, SnapType::Midpoint);
        assert_eq!(hit.source_handle(), Some(Handle::new(123)));
    }

    #[test]
    fn none_arrow_draws_what_its_block_holds() {
        // A drawing's "_NONE" holding a 0.25 circle, which AutoCAD 2025 draws.
        let mut doc = Document::new();
        let circle =
            document::entities::Circle::from_center_radius(document::types::Vector3::ZERO, 0.25);
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "_NONE",
            document::types::Vector3::ZERO,
            &[EntityType::Circle(circle)],
        );
        let handle = doc.block_records.get("_NONE").unwrap().handle;
        let ArrowKind::Custom { size, lines, .. } = arrow_from_block(&doc, handle, 50.0) else {
            panic!("a non-empty \"_NONE\" draws its contents");
        };
        assert_eq!(size, 50.0);
        let reach = lines
            .iter()
            .map(|p| Vec3::from_array(*p).length())
            .fold(0.0_f32, f32::max);
        assert!((reach - 0.25).abs() < 1e-3, "circle radius {reach}");

        // AutoCAD's own "_None" is empty: no arrow.
        let mut doc = Document::new();
        crate::entities::doc_edit::define_block_raw_doc(&mut doc, "_None", document::types::Vector3::ZERO, &[]);
        let handle = doc.block_records.get("_None").unwrap().handle;
        assert!(matches!(
            arrow_from_block(&doc, handle, 50.0),
            ArrowKind::None
        ));
    }

    #[test]
    fn arrow_name_mapping_covers_preview_kinds() {
        // Pins the shared name→kind contract the dimstyle preview relies on.
        assert!(matches!(
            arrow_from_block_name(Some("OPEN"), 1.0),
            ArrowKind::Open { .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("DOT"), 1.0),
            ArrowKind::Dot { filled: true, .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("ARCHTICK"), 1.0),
            ArrowKind::Tick { .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("OBLIQUE"), 1.0),
            ArrowKind::Tick { width, .. } if width == 0.0
        ));
        assert!(matches!(
            arrow_from_block_name(Some("NONE"), 1.0),
            ArrowKind::None
        ));
        // Unknown / empty names fall back to the standard filled triangle.
        assert!(matches!(
            arrow_from_block_name(Some("NOPE"), 1.0),
            ArrowKind::Triangle { filled: true, .. }
        ));
        assert!(matches!(
            arrow_from_block_name(None, 1.0),
            ArrowKind::Triangle { filled: true, .. }
        ));
    }

    #[test]
    fn arch_tick_is_a_band_as_wide_as_its_block() {
        // AutoCAD 2025's "_ArchTick": an LWPOLYLINE (-0.5,-0.5)→(0.5,0.5) of
        // constant width 0.15, here at DIMASZ 2 × DIMSCALE 100.
        let mut g = DimGeom::new();
        append_arrow(
            &mut g,
            Vec3::ZERO,
            Vec3::X,
            &arrow_from_block_name(Some("ARCHTICK"), 200.0),
        );
        assert_eq!(g.arrow_fill.len(), 6);
        let along = Vec3::new(1.0, 1.0, 0.0).normalize();
        let across = Vec3::new(-1.0, 1.0, 0.0).normalize();
        let (mut half_len, mut half_width) = (0.0_f32, 0.0_f32);
        for p in &g.arrow_fill {
            let p = Vec3::from_array(*p);
            half_len = half_len.max(p.dot(along).abs());
            half_width = half_width.max(p.dot(across).abs());
        }
        assert!((half_len - 100.0 * std::f32::consts::SQRT_2).abs() < 1e-3);
        assert!((half_width - 15.0).abs() < 1e-3, "half width {half_width}");

        // "_Oblique" is a LINE: no band.
        let mut g = DimGeom::new();
        append_arrow(
            &mut g,
            Vec3::ZERO,
            Vec3::X,
            &arrow_from_block_name(Some("OBLIQUE"), 200.0),
        );
        assert!(g.arrow_fill.is_empty());
    }

    #[test]
    fn origin_arrows_draw_their_blocks() {
        // The "_Origin" / "_Origin2" blocks AutoCAD 2025 writes, at unit size:
        //   _Origin:  CIRCLE r=0.5, LINE (0,0)->(-1,0)
        //   _Origin2: CIRCLE r=0.5, CIRCLE r=0.25, LINE (-0.5,0)->(-1,0)
        // Open circles, no fill; the block's -X runs back along the leader.
        let runs = |name: &str| {
            let mut g = DimGeom::new();
            append_arrow(
                &mut g,
                Vec3::ZERO,
                Vec3::X,
                &arrow_from_block_name(Some(name), 100.0),
            );
            assert!(g.arrow_fill.is_empty(), "{name} is not filled");
            g.dim_lines
                .split(|p| p[0].is_nan())
                .map(|run| run.to_vec())
                .collect::<Vec<_>>()
        };
        let is_circle = |run: &[[f32; 3]], r: f32| {
            run.len() > 8 && run.iter().all(|p| ((p[0].hypot(p[1])) - r).abs() < 1.0e-3)
        };
        let is_stroke = |run: &[[f32; 3]], from: f32, to: f32| {
            run.len() == 2
                && (run[0][0] - from).abs() < 1.0e-3
                && (run[1][0] - to).abs() < 1.0e-3
                && run.iter().all(|p| p[1].abs() < 1.0e-3)
        };

        let origin = runs("_Origin");
        assert_eq!(origin.len(), 2, "_Origin: one circle and one stroke");
        assert!(
            is_circle(&origin[0], 50.0),
            "_Origin circle has radius 0.5 × size"
        );
        assert!(
            is_stroke(&origin[1], 0.0, 100.0),
            "_Origin stroke runs centre → 1.0"
        );

        let origin2 = runs("_Origin2");
        assert_eq!(origin2.len(), 3, "_Origin2: two circles and one stroke");
        assert!(is_circle(&origin2[0], 50.0) && is_circle(&origin2[1], 25.0));
        assert!(
            is_stroke(&origin2[2], 50.0, 100.0),
            "_Origin2 stroke runs 0.5 → 1.0"
        );
    }

    #[test]
    fn split_mixed_polyline_straight_lines_have_taper_widths() {
        let tg_line = TangentGeom::Line {
            p1: [0.0, 0.0, 0.0],
            p2: [10.0, 0.0, 0.0],
        };
        let tg_arc = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tgs = vec![tg_line, tg_arc];
        let kv = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [15.0, 5.0, 0.0]];
        let seg_widths = vec![(0.0f32, 10.0f32), (10.0f32, 20.0f32)];

        let wires = split_mixed_polyline(
            &BandPath {
                tangent_geoms: &tgs,
                key_vertices: &kv,
                seg_widths: &seg_widths,
                world_width: 20.0,
            },
            &BandPen {
                name: "mixed",
                color: [1.0, 1.0, 1.0, 1.0],
                selected: false,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                plinegen: true,
            },
            BandMarks::default(),
        );

        // Arc wire + Line wire
        assert_eq!(wires.len(), 2);
        let arc_wire = &wires[0];
        assert_eq!(arc_wire.taper_widths.first().copied(), Some(10.0));
        assert_eq!(arc_wire.taper_widths.last().copied(), Some(20.0));

        let line_wire = &wires[1];
        assert_eq!(line_wire.taper_widths, vec![0.0, 10.0]);
        assert_eq!(line_wire.world_width, 10.0);
    }

    #[test]
    fn split_mixed_polyline_keeps_exact_line_intersections() {
        let tangents = vec![
            TangentGeom::Line {
                p1: [-10.0, 0.0, 0.0],
                p2: [0.0, 0.0, 0.0],
            },
            TangentGeom::Arc {
                center: [0.0, 4.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: -std::f64::consts::FRAC_PI_2,
                end_angle: std::f64::consts::FRAC_PI_2,
            },
            TangentGeom::Line {
                p1: [0.0, 8.0, 0.0],
                p2: [10.0, 8.0, 0.0],
            },
        ];
        let vertices = vec![
            [-10.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 8.0, 0.0],
            [10.0, 8.0, 0.0],
        ];
        let wires = split_mixed_polyline(
            &BandPath {
                tangent_geoms: &tangents,
                key_vertices: &vertices,
                seg_widths: &[(0.0, 0.0); 3],
                world_width: 0.0,
            },
            &BandPen {
                name: "mixed",
                color: [1.0; 4],
                selected: false,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                plinegen: true,
            },
            BandMarks::default(),
        );
        let line_wire = wires
            .iter()
            .find(|wire| {
                wire.tangent_geoms
                    .iter()
                    .all(|geom| matches!(geom, TangentGeom::Line { .. }))
            })
            .expect("straight-segment wire");
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                extras: crate::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                        center: [5.0, 4.0, 0.0],
                        axis_x: [1.0, 0.0, 0.0],
                        axis_y: [0.0, 1.0, 0.0],
                        radius: 5.0,
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };

        let mut points = crate::snap::exact_curve_intersections(line_wire, &circle)
            .expect("analytical intersections");
        points.sort_by(|left, right| left.x.total_cmp(&right.x));
        assert_eq!(points.len(), 2, "unexpected intersections: {points:?}");
        assert!((points[0] - glam::DVec3::new(2.0, 8.0, 0.0)).length() < 1.0e-9);
        assert!((points[1] - glam::DVec3::new(8.0, 8.0, 0.0)).length() < 1.0e-9);
    }

    #[test]
    fn split_mixed_polyline_zero_width_segments_after_tapered_segment() {
        let tg_line = TangentGeom::Line {
            p1: [0.0, 0.0, 0.0],
            p2: [10.0, 0.0, 0.0],
        };
        let tg_arc1 = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tg_arc2 = TangentGeom::Arc {
            center: [15.0, 10.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tgs = vec![tg_line, tg_arc1, tg_arc2];
        let kv = vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [15.0, 5.0, 0.0],
            [20.0, 10.0, 0.0],
        ];
        // Segment 0 has width (2.0, 0.0), segment 1 and 2 have width (0.0, 0.0)
        let seg_widths = vec![(2.0f32, 0.0f32), (0.0f32, 0.0f32), (0.0f32, 0.0f32)];

        let wires = split_mixed_polyline(
            &BandPath {
                tangent_geoms: &tgs,
                key_vertices: &kv,
                seg_widths: &seg_widths,
                world_width: 2.0,
            },
            &BandPen {
                name: "taper_then_zero",
                color: [1.0, 1.0, 1.0, 1.0],
                selected: false,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                plinegen: true,
            },
            BandMarks::default(),
        );

        // 1 batched arc wire (2 arcs) + 1 line wire = 2 wires
        assert_eq!(wires.len(), 2);
        let arcs = &wires[0];
        let line = &wires[1];

        // Arcs must have world_width = 0.0 and empty taper_widths
        assert_eq!(arcs.world_width, 0.0);
        assert!(arcs.taper_widths.is_empty());

        let insts = crate::scene::pipeline::circle_gpu::extract_circle_instances(arcs, 0.0)
            .expect("batched arc instances");
        assert_eq!(insts.len(), 2);
        for inst in &insts {
            assert_eq!(inst.start_width, 0.0);
            assert_eq!(inst.params[3], 0.0);
        }

        // Straight line must have world_width = 2.0 and taper_widths = [2.0, 0.0]
        assert_eq!(line.world_width, 2.0);
        assert_eq!(line.taper_widths, vec![2.0, 0.0]);
    }

    #[test]
    fn split_mixed_polyline_reversed_arc_aligns_endpoints() {
        // Clockwise arc from (10.0, 0.0) to (15.0, 5.0).
        // bulge_arc_to_tangent inverts angles so start_angle is at (15.0, 5.0) and end_angle at (10.0, 0.0).
        let tg_arc_reversed = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: 0.0, // at (15.0, 5.0) - physical end!
            end_angle: -std::f64::consts::FRAC_PI_2, // at (10.0, 0.0) - physical start!
        };
        let tgs = vec![tg_arc_reversed];
        let kv = vec![[10.0, 0.0, 0.0], [15.0, 5.0, 0.0]];
        let seg_widths = vec![(5.0f32, 25.0f32)]; // sw=5.0 at start, ew=25.0 at end

        let wires = split_mixed_polyline(
            &BandPath {
                tangent_geoms: &tgs,
                key_vertices: &kv,
                seg_widths: &seg_widths,
                world_width: 25.0,
            },
            &BandPen {
                name: "arc_rev",
                color: [1.0, 1.0, 1.0, 1.0],
                selected: false,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                plinegen: true,
            },
            BandMarks::default(),
        );

        assert_eq!(wires.len(), 1);
        let arc_wire = &wires[0];
        // In CCW shader angles, start_angle is at (15.0, 5.0) which is physical end (ew = 25.0).
        // end_angle is at (10.0, 0.0) which is physical start (sw = 5.0).
        assert_eq!(arc_wire.taper_widths.first().copied(), Some(25.0));
        assert_eq!(arc_wire.taper_widths.last().copied(), Some(5.0));

        let inst = crate::scene::pipeline::circle_gpu::extract_circle_instance(arc_wire, 0.0)
            .expect("arc instance extracted");
        // start_width is at start_angle (physical end, 25.0)
        assert_eq!(inst.start_width, 25.0);
        // params.w (end_width) is at end_angle (physical start, 5.0)
        assert_eq!(inst.params[3], 5.0);
    }

    #[test]
    fn split_mixed_polyline_batches_uniform_arcs_and_separates_ultra_flat() {
        let mut tgs = Vec::new();
        for i in 0..50 {
            tgs.push(TangentGeom::Arc {
                center: [i as f64 * 10.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: 0.5,
            });
        }
        // Two ultra-flat arcs (sweep < ANALYTIC_MIN_ARC_SWEEP) should batch
        // into their own fallback WireModel rather than disabling circle_gpu
        // for the 50 normal arcs.
        for _ in 0..2 {
            tgs.push(TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 500_000.0,
                start_angle: 3.141591,
                end_angle: -3.141591,
            });
        }

        let wires = split_mixed_polyline(
            &BandPath {
                tangent_geoms: &tgs,
                key_vertices: &[],
                seg_widths: &[],
                world_width: 0.0,
            },
            &BandPen {
                name: "many_arcs",
                color: [1.0; 4],
                selected: false,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                plinegen: true,
            },
            BandMarks::default(),
        );

        assert_eq!(wires.len(), 2, "expected 1 analytical + 1 fallback arc batch");
        assert!(crate::scene::pipeline::circle_gpu::can_extract_circle_instances(&wires[0]));
        let insts = crate::scene::pipeline::circle_gpu::extract_circle_instances(&wires[0], 0.0)
            .expect("analytical batch extracts");
        assert_eq!(insts.len(), 50);

        assert!(!crate::scene::pipeline::circle_gpu::can_extract_circle_instances(&wires[1]));
        assert_eq!(wires[1].tangent_geoms.len(), 2);
    }

    #[test]
    fn a_dot_point_draws_two_strokes_without_a_diagonal() {
        // Inside a block a dot point is sized in world units (no
        // world-per-pixel), so a strip joining its strokes shows a diagonal.
        let point = document::entities::Point {
            location: document::types::Vector3::new(10.0, 20.0, 0.0),
            ..Default::default()
        };
        let wires = tessellate(
            &document::Document::new(),
            Handle::new(123),
            &EntityType::Point(point),
            WireDraw::new([1.0; 4], [0.0; 4]),
        );
        let [wire] = &wires[..] else {
            panic!("a dot point is one wire");
        };
        let runs: Vec<&[[f32; 3]]> = wire
            .points
            .split(|p| p[0].is_nan())
            .filter(|run| !run.is_empty())
            .collect();
        assert_eq!(runs.len(), 2, "two strokes: {:?}", wire.points);
        assert!(runs.iter().all(|run| run.len() == 2));
        assert_eq!(runs[0][0][1], runs[0][1][1], "the first stroke is level");
        assert_eq!(runs[1][0][0], runs[1][1][0], "the second stroke is upright");
        assert_eq!(wire.points_low.len(), wire.points.len());
    }

    #[test]
    fn mtext_mask_and_frame_draw_on_text_with_run_less_strokes() {
        // An underline or a fraction rule is a run-less stroke, which sends
        // the text down the stroke route; its mask and frame are drawn there
        // too, exactly as for plain text.
        let wires = |value: &str, flags: i32| {
            let mut text = document::entities::MText::with_value(
                value,
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = flags;
            text.background_color = document::types::Color::Index(1);
            tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                WireDraw::new([1.0; 4], [0.0; 4]),
            )
        };
        for value in ["plain", r"\Lunder\l", r"a\S1/2;"] {
            let bare = wires(value, 0);
            let fill = wires(value, 0x01);
            assert_eq!(fill.len(), bare.len() + 1, "{value}: fill");
            assert!(
                fill.iter()
                    .any(|w| !w.fill_tris.is_empty() && w.points.is_empty()),
                "{value}: the fill is a filled wire"
            );
            assert_eq!(wires(value, 0x03).len(), bare.len() + 1, "{value}: mask");
            assert_eq!(wires(value, 0x10).len(), bare.len() + 1, "{value}: frame");
        }
    }

    /// The mask stands the border offset off the text: with a factor of 1.05
    /// it is a tenth taller than the capitals, not as tall as the atlas tiles
    /// the glyphs are drawn from (#5847). Capitals or not, turned or not, the
    /// box reaches from the baseline to the cap height at least.
    #[test]
    fn mtext_mask_is_as_tall_as_its_text_and_the_border_offset() {
        let size = |value: &str, scale: f64, rotation: f64| {
            let mut text = document::entities::MText::with_value(
                value,
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 100.;
            text.rotation = rotation;
            text.background_fill_flags = 0x03;
            text.background_scale = scale;
            let wires = tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                WireDraw::new([1.0; 4], [0.0; 4]),
            );
            let fill = wires
                .iter()
                .find(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
                .expect("a mask");
            let side = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
            // Corners 0, 1, 2 of the first triangle: along the text, then up.
            (side(fill.fill_tris[0], fill.fill_tris[1]), side(fill.fill_tris[1], fill.fill_tris[2]))
        };
        let (width, height) = size("MASK", 1.0, 0.0);
        assert!((height - 100.0).abs() < 1.0, "{height}");
        let (wide, tall) = size("MASK", 1.05, 0.0);
        assert!((tall - height - 10.0).abs() < 0.01 && (wide - width - 10.0).abs() < 0.01);
        let turned = size("MASK", 1.05, 0.7);
        assert!((turned.0 - wide).abs() < 0.1 && (turned.1 - tall).abs() < 0.1, "{turned:?}");
        assert!((size("ace", 1.05, 0.0).1 - tall).abs() < 0.1);
        assert!(size("gyp", 1.05, 0.0).1 > tall + 10.0);
    }

    /// Group 441 carries the mask's own transparency, packed with 0x02 in
    /// the top byte and the alpha in the low byte; the fill takes that
    /// alpha, and a mask with no explicit transparency stays opaque.
    #[test]
    fn mtext_mask_takes_its_transparency() {
        let fill_alpha = |transparency: i32| {
            let mut text = document::entities::MText::with_value(
                "MASK",
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = 0x01;
            text.background_color = document::types::Color::Index(1);
            text.background_transparency = transparency;
            let wires = tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                WireDraw::new([1.0; 4], [0.0, 0.0, 0.0, 1.0]),
            );
            let [fill] = &wires
                .iter()
                .filter(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one fill");
            };
            fill.color[3]
        };
        assert_eq!(fill_alpha(0), 1.0, "no transparency: opaque");
        assert!((fill_alpha(0x0200_0080) - 128.0 / 255.0).abs() < 1e-6, "half");
        assert_eq!(fill_alpha(0x0200_00ff), 1.0, "explicit opaque");
        assert_eq!(fill_alpha(0x0200_0000), 0.1, "never below 10 %");
        assert_eq!(fill_alpha(0x0100_0000), 1.0, "ByBlock: opaque");
    }

    /// The window's colour is a choice of colour, not a mask: bit 0 of the
    /// background setting turns the fill on, and bit 1 only says that the
    /// fill takes the window's colour. A text that keeps the choice with its
    /// mask turned off stores 2 and draws no fill, as the text of a
    /// multileader does with the same two settings (codes 292 and 291).
    #[test]
    fn mtext_with_the_window_colour_chosen_and_its_mask_off_draws_no_fill() {
        let fills = |flags: i32| {
            let mut text = document::entities::MText::with_value(
                "MASK",
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = flags;
            text.background_color = document::types::Color::Index(1);
            tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                WireDraw::new([1.0; 4], [0.0; 4]),
            )
            .into_iter()
            .filter(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
            .collect::<Vec<_>>()
        };
        assert!(fills(0x00).is_empty(), "no background");
        let own = fills(0x01);
        assert_eq!(own.len(), 1, "a fill of its own colour");
        assert!(
            own[0].bg_adapt.is_none(),
            "its own colour is not the canvas"
        );
        let window = fills(0x03);
        assert_eq!(window.len(), 1, "a fill of the window's colour");
        assert!(
            window[0]
                .bg_adapt
                .as_ref()
                .is_some_and(|adapt| adapt.canvas_color),
            "the window's colour follows the canvas"
        );
        assert_eq!(
            fills(0x02).len(),
            0,
            "the window's colour chosen with the mask off must draw no fill"
        );
    }

    #[test]
    fn plain_point_and_line_tessellation_never_allocate_wire_extras() {
        let point = document::entities::Point {
            location: document::types::Vector3::new(10.0, 20.0, 0.0),
            ..Default::default()
        };
        let point_wires = tessellate(
            &document::Document::new(),
            Handle::new(124),
            &EntityType::Point(point),
            WireDraw::new([1.0; 4], [0.0; 4]),
        );
        assert!(!point_wires.is_empty());
        assert!(point_wires.iter().all(|w| w.geom.extras.is_none()));
        assert!(point_wires.iter().all(|w| w.style.is_none()));
        assert!(point_wires.iter().all(|w| w.node_snap_from_dot));
        assert!(point_wires
            .iter()
            .all(|w| w.points_low.allocated_bytes() == 0));

        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 5.0, 0.0),
        );
        let line_wires = tessellate(
            &document::Document::new(),
            Handle::new(125),
            &EntityType::Line(line),
            WireDraw::new([1.0; 4], [0.0; 4]),
        );
        assert!(!line_wires.is_empty());
        assert!(line_wires.iter().all(|w| w.geom.extras.is_none()));
        assert!(line_wires.iter().all(|w| w.style.is_none()));
        assert!(line_wires.iter().all(|w| w.tangent_from_points));
    }
}
