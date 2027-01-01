// Trim / Extend — ribbon definitions + full command implementations.
//
// TRIM  (TR): Click the segment you want to remove. The command finds all
//             intersections of that entity with every other entity and trims
//             out the clicked interval. Stays active — click more segments,
//             press Enter to finish.
//
// EXTEND (EX): Click near one end of an entity.  The command extends that
//              endpoint to the nearest intersecting boundary. Stays active.

use std::f64::consts::TAU;

use super::geom::{
    arc_parameter as arc_t, ellipse_closest_parameter, lerp as lerp2, normalize_angle as norm,
};

use crate::modules::draw::fence::{crossing_box_preview, FencePick};

use document::entities::{
    Arc as ArcEnt, Circle as CircleEnt, Ellipse as EllipseEnt, Line as LineEnt, LwPolyline,
    LwVertex, Polyline3D, Ray as RayEnt, Spline as SplineEnt, Vertex3DPolyline, XLine as XLineEnt,
};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{
    intersect as kernel_intersect, trim_spans as kernel_trim_spans, Arc as KernelArc, BulgeArc,
    Circle as KernelCircle, Curve, Ellipse as KernelEllipse, EllipseArc as KernelEllipseArc,
    Extent as KernelExtent, Line as KernelLine, NurbsCurve, Ray as KernelRay,
    Tolerance as KernelTolerance, XLine as KernelXLine,
};

use crate::entities::curve::{
    entity_curve_xy, entity_with_lwpolyline_world_xy_owned, light_polyline, lwpolyline_world_xy,
};

use crate::command::{CadCommand, CmdResult};
use crate::modules::draw::modify::spline_ops::{
    is_closed_spline, joined_splines, spline_cut, spline_nearest_t, spline_range, spline_to_nurbs,
    t_to_rel,
};
use crate::modules::IconKind;
use crate::scene::model::wire_model::WireModel;
use crate::t;

use super::entity_index::{modify_aabb, ModifyEntityIndex};

mod hatch_region;
pub use hatch_region::{merge_hatches, MergeError};

// ── Dropdown constants ─────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "trim_extend";

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    (
        "TRIM",
        "Trim",
        IconKind::Svg(include_bytes!("../../../../../../../assets/icons/trim.svg")),
    ),
    (
        "EXTEND",
        "Extend",
        IconKind::Svg(include_bytes!("../../../../../../../assets/icons/extend.svg")),
    ),
];

// ══════════════════════════════════════════════════════════════════════════
// Geometry helpers
// ══════════════════════════════════════════════════════════════════════════

/// An object of the drawing the way the cuts are solved on it: polylines in
/// world XY, and a heavy 2D polyline as the light one it draws.
fn trim_target(entity: EntityType) -> EntityType {
    let light = match &entity {
        EntityType::Polyline2D(heavy) => lwpolyline_world_xy(&light_polyline(heavy)),
        _ => None,
    };
    match light {
        Some(light) => EntityType::LwPolyline(light),
        None => entity_with_lwpolyline_world_xy_owned(entity),
    }
}

// ── Boundary geometry ─────────────────────────────────────────────────────

/// Virtual extent used to represent infinite ends of Ray / XLine.
const TRIM_EXTENT: f64 = 1_000_000.0;

/// Sampling density for the plan-view point lists the fence and preview
/// passes walk. The renderer's own figure, so a preview cut lands where the
/// drawn geometry is rather than a chord away from it.
const SAMPLE_SEGMENTS_PER_RADIAN: f64 = ocs_geom::geom2d::DEFAULT_SEGMENTS_PER_RADIAN;

mod extend_cmd;
mod extrim_cmd;
mod fence;
mod frame;
mod geo;
mod hatch;
mod mode;
mod ops;
mod preview;
mod steps;
#[cfg(test)]
mod tests;
mod trim_cmd;

pub use self::extrim_cmd::*;
pub use self::fence::*;
pub use self::frame::ProjectionFrame;
pub use self::geo::*;
pub use self::hatch::*;
pub use self::mode::*;
pub use self::ops::*;
pub use self::preview::*;

pub use self::extend_cmd::ExtendCommand;
pub use self::extrim_cmd::ExtrimCommand;
pub use self::geo::{is_trim_boundary_entity, TrimAabbIndex};
pub use self::mode::{quick_mode, set_quick_mode};
pub use self::trim_cmd::TrimCommand;
