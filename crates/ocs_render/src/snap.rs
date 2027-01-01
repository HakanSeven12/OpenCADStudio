//! OpenCADStudio-style object snap (OSNAP) engine.
//!
//! Implemented modes:
//!   Endpoint, Midpoint, Center, Node, Quadrant, Intersection,
//!   Extension, Insertion, Perpendicular, Nearest, ApparentIntersection, Grid, Tangent

use glam::{DVec3, Mat4, Vec3};
use iced::time::Instant;
use iced::{Point, Rectangle};

use document::types::Handle;
use ocs_geom::geom2d::Curve;

use crate::display::wire_model::{SnapHint, TangentGeom, WireModel};
use crate::snap::wire_source::WireSource;

pub mod deferred;
mod requested;
pub mod wire_source;
mod tracking;
mod evaluate;
mod ranking;
mod live_intersection;
mod curves;
mod screen;
pub use evaluate::SnapView;
pub use tracking::OtrackQuery;
#[cfg(test)]
use tracking::otrack_ray_score;
pub use ranking::*;
pub(crate) use live_intersection::*;
pub use curves::*;
pub use screen::*;
pub use deferred::{
    DeferredCurve, DeferredMode, DeferredPick, LineEnd as DeferredLineEnd,
};

/// Association source with an optional sub-entity marker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimensionAssociationSource {
    pub handle: Handle,
    pub marker: Option<i32>,
    pub parameter: f64,
}

impl DimensionAssociationSource {
    pub const fn inferred(handle: Handle) -> Self {
        Self {
            handle,
            marker: None,
            parameter: 0.0,
        }
    }

    pub const fn explicit(handle: Handle, marker: i32, parameter: f64) -> Self {
        Self {
            handle,
            marker: Some(marker),
            parameter,
        }
    }
}

// ── Tangent object ─────────────────────────────────────────────────────────

/// Geometric representation of a tangent-snap target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TangentObject {
    /// Finite line segment through two world-space endpoints.
    Line { p1: DVec3, p2: DVec3 },
    /// Circle in the world XY plane.
    Circle { center: DVec3, radius: f64 },
    /// Bounded circular arc in its plane; angles sweep CCW from `start_angle`
    /// to `end_angle` measured from `axis_x` toward `axis_y`.
    Arc {
        center: DVec3,
        axis_x: DVec3,
        axis_y: DVec3,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
    },
    /// Full planar ellipse in world space.
    Ellipse {
        center: DVec3,
        major_axis: DVec3,
        normal: DVec3,
        minor_axis_ratio: f64,
    },
    /// Bounded planar elliptical arc in world space; parameters sweep CCW from
    /// `start_param` to `end_param`.
    EllipseArc {
        center: DVec3,
        major_axis: DVec3,
        normal: DVec3,
        minor_axis_ratio: f64,
        start_param: f64,
        end_param: f64,
    },
}

impl TangentObject {
    /// Whether `world_pt` (already on the underlying infinite/closed curve)
    /// lies within the visible finite span of this entity.
    pub fn contains_point(&self, world_pt: DVec3) -> bool {
        match *self {
            TangentObject::Line { p1, p2 } => {
                let d = p2 - p1;
                let len_sq = d.length_squared();
                if len_sq < 1e-18 {
                    return false;
                }
                let len = len_sq.sqrt();
                let tol = 1e-4 / len.max(1.0);
                let t = (world_pt - p1).dot(d) / len_sq;
                t >= -tol && t <= 1.0 + tol
            }
            TangentObject::Circle { .. } | TangentObject::Ellipse { .. } => true,
            TangentObject::Arc {
                center,
                axis_x,
                axis_y,
                start_angle,
                end_angle,
                ..
            } => {
                let u = axis_x.normalize_or_zero();
                let v = axis_y.normalize_or_zero();
                if u.length_squared() < 0.5 || v.length_squared() < 0.5 {
                    return true;
                }
                let d = world_pt - center;
                let angle = d.dot(v).atan2(d.dot(u));
                is_angle_on_ccw_arc(angle, start_angle, end_angle, 1e-4)
            }
            TangentObject::EllipseArc {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let a = major_axis.length();
                let b = a * minor_axis_ratio;
                if a < 1e-9 || b < 1e-9 {
                    return false;
                }
                let u = major_axis / a;
                let n = normal.normalize_or_zero();
                let v = n.cross(u).normalize_or_zero();
                if v.length_squared() < 0.5 {
                    return true;
                }
                let d = world_pt - center;
                let t = (d.dot(v) / b).atan2(d.dot(u) / a);
                is_angle_on_ccw_arc(t, start_param, end_param, 1e-4)
            }
        }
    }
}

fn is_angle_on_ccw_arc(angle: f64, start: f64, end: f64, tol: f64) -> bool {
    use std::f64::consts::TAU;
    let span = end - start;
    if span.abs() < 1e-9 || span.abs() >= TAU - 1e-9 {
        return true;
    }
    let sweep = span.rem_euclid(TAU);
    let along = (angle - start).rem_euclid(TAU);
    along <= sweep + tol || along >= TAU - tol
}

pub const DEFAULT_OSNAP_RADIUS_PX: f32 = 25.0;
/// APERTURE bounds: the object-snap capture radius in screen pixels.
pub const MIN_OSNAP_RADIUS_PX: f32 = 4.0;
pub const MAX_OSNAP_RADIUS_PX: f32 = 40.0;

/// How close to an object the cursor is on it, in screen pixels: such an
/// object offers a snap point that lies outside the aperture. With the whole
/// aperture a click in open space beside a line went to a far end of it.
const ON_OBJECT_RADIUS_PX: f32 = 10.0;

/// Maximum number of acquired object-snap tracking points. Raised from 4 so
/// temporary TT points can coexist with dwell-acquired corners.
pub const MAX_TRACKING_POINTS: usize = 7;

// ── Snap type ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackingKind {
    Generic,
    Extension,
    Perpendicular,
    /// Ortho / polar along the UCS Z axis in a 3D view, up or down.
    PlusZ,
    MinusZ,
}
/// Every OSNAP mode — mirrors the OpenCADStudio list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SnapType {
    Endpoint,
    Midpoint,
    Center,
    /// Area centroid of a closed polyline (#1369).
    GeometricCenter,
    Node,
    Quadrant,
    Intersection,
    Extension,
    Insertion,
    Perpendicular,
    Tangent,
    Nearest,
    ApparentIntersection,
    Parallel,
    Grid,
    /// Object acquisition (domain-object pick, e.g. network structure) — orange marker.
    ObjectPick,
    /// B-rep corner of a 3D solid. Part of the separate 3D object-snap
    /// system (`Snapper::snap3d_enabled` + `enabled3d`): the 2D master toggle
    /// and mode set never catch it.
    Vertex,
    /// Centre of a 3D solid B-rep edge. Same separate 3D system as `Vertex`.
    EdgeMidpoint,
    /// Centre of a 3D solid B-rep face (loop-vertex average; exact for
    /// planar faces). Same separate 3D system.
    FaceCenter,
    /// NURBS knot location on a spline entity. Same separate 3D system.
    Knot,
    /// Foot of the perpendicular from the command base point onto a solid
    /// face. Same separate 3D system.
    FacePerpendicular,
    /// Nearest point on a solid face to the cursor. Same separate 3D system.
    NearestFace,
    /// Point of a point cloud. Same separate 3D system.
    CloudNode,
}

impl SnapType {
    /// True for the separate 3D object-snap system (F4 master + `enabled3d`
    /// set). The single source of truth — every master-gating check must use
    /// this rather than listing variants, so new 3D modes stay independent.
    pub fn is_3d(self) -> bool {
        matches!(
            self,
            SnapType::Vertex
                | SnapType::EdgeMidpoint
                | SnapType::FaceCenter
                | SnapType::Knot
                | SnapType::FacePerpendicular
                | SnapType::NearestFace
                | SnapType::CloudNode
        )
    }
}

/// Ordered list used by the popup and snap engine.
pub const ALL_SNAP_MODES: &[(SnapType, &str, &str)] = &[
    (SnapType::Endpoint, "◻", "Endpoint"),
    (SnapType::Midpoint, "△", "Midpoint"),
    (SnapType::Center, "◯", "Center"),
    (SnapType::GeometricCenter, "⊙", "Geometric Center"),
    (SnapType::Node, "◆", "Node"),
    (SnapType::Quadrant, "◇", "Quadrant"),
    (SnapType::Intersection, "✕", "Intersection"),
    (SnapType::Extension, "—", "Extension"),
    (SnapType::Insertion, "⊾", "Insertion"),
    (SnapType::Perpendicular, "⊥", "Perpendicular"),
    (SnapType::Tangent, "⌒", "Tangent"),
    (SnapType::Nearest, "✧", "Nearest"),
    (SnapType::ApparentIntersection, "✗", "Apparent Intersection"),
    (SnapType::Parallel, "∥", "Parallel"),
    // NOTE: Grid is intentionally NOT an object-snap mode. Grid snap is a
    // separate system (`Snapper::grid_snap_on`) so object snap never catches a
    // grid point; it is toggled on its own and handled directly in `snap()`.
];

/// Letter that picks a snap in the Shift+right-click override menu. That
/// menu lists only [`ALL_SNAP_MODES`], so the 3D modes have no letter and
/// can be given free ones later without clashing.
pub fn override_menu_key(t: SnapType) -> Option<char> {
    Some(match t {
        SnapType::Endpoint => 'E',
        SnapType::Midpoint => 'M',
        SnapType::Center => 'C',
        SnapType::GeometricCenter => 'G',
        SnapType::Perpendicular => 'P',
        SnapType::Parallel => 'L',
        SnapType::Tangent => 'T',
        SnapType::Quadrant => 'Q',
        SnapType::Insertion => 'I',
        SnapType::Node => 'O',
        SnapType::Nearest => 'N',
        SnapType::Intersection => 'R',
        SnapType::ApparentIntersection => 'A',
        SnapType::Extension => 'X',
        _ => return None,
    })
}

/// 3D object-snap modes: solid B-rep features with their own master toggle
/// (`Snapper::snap3d_enabled`, F4) and mode set (`Snapper::enabled3d`),
/// configured on the Drafting Settings "3D Object Snap" tab. Deliberately
/// absent from [`ALL_SNAP_MODES`] so the 2D Select All / Clear All, the snap
/// popup and `$OSMODE` persistence never touch them.
pub const ALL_3D_SNAP_MODES: &[(SnapType, &str, &str)] = &[
    (SnapType::Vertex, "◈", "Vertex"),
    (SnapType::EdgeMidpoint, "▽", "Midpoint on edge"),
    (SnapType::FaceCenter, "◉", "Center of face"),
    (SnapType::Knot, "⬥", "Knot"),
    (SnapType::FacePerpendicular, "⟂", "Perpendicular to face"),
    (SnapType::NearestFace, "✦", "Nearest to face"),
    (SnapType::CloudNode, "⁘", "Point cloud node"),
];

/// Transparent object snap override kind (single-pick override).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapOverrideKind {
    Mode(SnapType),
    None,
}

/// Parses a transparent object snap override keyword (e.g. `MID`, `END`, `CEN`, `NON`).
///
/// Requires at least 3 letters matching a supported snap mode or alias.
/// Leading underscores (e.g. `_MID`) and case variations are permitted.
pub fn parse_snap_override(input: &str) -> Option<SnapOverrideKind> {
    let s = input.trim().trim_start_matches('_').to_ascii_lowercase();
    if s.len() < 3 {
        return None;
    }
    if s.starts_with("end") && "endpoint".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Endpoint));
    }
    if s.starts_with("mid") && "midpoint".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Midpoint));
    }
    if s.starts_with("cen") && ("center".starts_with(&s) || "centre".starts_with(&s)) {
        return Some(SnapOverrideKind::Mode(SnapType::Center));
    }
    if (s.starts_with("gce") && "gcen".starts_with(&s))
        || (s.starts_with("geo")
            && ("geocenter".starts_with(&s) || "geometriccenter".starts_with(&s)))
    {
        return Some(SnapOverrideKind::Mode(SnapType::GeometricCenter));
    }
    if s.starts_with("nod") && "node".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Node));
    }
    if s.starts_with("qua") && "quadrant".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Quadrant));
    }
    if s.starts_with("int") && "intersection".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Intersection));
    }
    if s.starts_with("ext") && "extension".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Extension));
    }
    if s.starts_with("ins") && ("insertion".starts_with(&s) || "insert".starts_with(&s)) {
        return Some(SnapOverrideKind::Mode(SnapType::Insertion));
    }
    if s.starts_with("per") && "perpendicular".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Perpendicular));
    }
    if s.starts_with("tan") && "tangent".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Tangent));
    }
    if s.starts_with("nea") && "nearest".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Nearest));
    }
    if s.starts_with("app")
        && ("apparent".starts_with(&s)
            || "apparentintersection".starts_with(&s)
            || "appint".starts_with(&s))
    {
        return Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection));
    }
    if s.starts_with("par") && "parallel".starts_with(&s) {
        return Some(SnapOverrideKind::Mode(SnapType::Parallel));
    }
    if s.starts_with("non") && "none".starts_with(&s) {
        return Some(SnapOverrideKind::None);
    }
    None
}

// ── Snap result ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct SnapResult {
    pub world: glam::DVec3,
    pub screen: Point,
    pub snap_type: SnapType,
    /// Set when `snap_type == Tangent`; provides entity geometry for TTR/TTT.
    pub tangent_obj: Option<TangentObject>,
    /// Set when a TAN/PER snap was picked with no base point: the real point
    /// depends on the line's other end and is resolved by the pure solver in
    /// [`deferred::resolve_deferred_line`].
    pub deferred: Option<DeferredPick>,
    /// Screen position of the endpoint an Extension snap extends from, so the
    /// overlay can draw the dashed extension guide line back to it. `None` for
    /// every other snap type. (#238)
    pub extension_base: Option<Point>,
    /// Second extension-guide base, set only for an extended intersection
    /// (`snap_type == Intersection` where two extension lines cross): the
    /// overlay draws a dashed guide from each base to the crossing so both
    /// contributing extensions stay visible. `None` otherwise. (#247, #259)
    pub extension_base2: Option<Point>,
    /// Acquired endpoint used by the Extension guide and typed distance.
    pub extension_origin: Option<glam::DVec3>,
    /// Source direction paired with `extension_origin`.
    pub extension_dir: Option<glam::DVec3>,
    /// Layout viewport this snap was seen *through*, when the snap ran against
    /// model geometry displayed by a paper-space viewport. `None` for ordinary
    /// model-space / paper-sheet snaps. Filled by the paper-space viewport snap
    /// query, never by the engine itself.
    pub viewport: Option<Handle>,
    /// Owning entity of the geometry the snap landed on, when the engine could
    /// attribute the feature to a wire. Block sub-entities report the top-level
    /// INSERT handle; the block path is resolved later by
    /// [`crate::scene::viewport_ref::SnapSourceRef::block_path`].
    pub source: Option<DimensionAssociationSource>,
    /// Second real object at an intersection, when both objects are known.
    pub secondary_source: Option<DimensionAssociationSource>,
    /// Original model point when `world` has been projected onto a sheet.
    pub model_point: Option<glam::DVec3>,
}

impl SnapResult {
    /// Handle of the entity the snap landed on, when known.
    pub fn source_handle(&self) -> Option<Handle> {
        self.source.map(|s| s.handle)
    }
}

/// Entity handle carried by a wire (`WireModel::name` is the decimal handle
/// value). Returns `None` for preview / interim wires with a symbolic name.
#[inline]
pub fn wire_source(wire: &WireModel) -> Option<DimensionAssociationSource> {
    wire.name
        .parse::<u64>()
        .ok()
        .map(|v| DimensionAssociationSource::inferred(Handle::new(v)))
}

/// Object-snap-tracking alignment: the cursor projected onto a ray from an
/// acquired tracking point.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct OtrackHit {
    /// Cursor projected onto the tracking ray.
    pub aligned: DVec3,
    /// Unit ray direction toward the cursor side (for typed-distance entry).
    pub dir: DVec3,
    /// The tracking point the ray emanates from.
    pub base: DVec3,
    /// The second ray of an intersection lock, as `(base, outward direction)`.
    /// A crossing is the meeting of two tracking vectors, and the user has to
    /// see both of them to read what the lock means; `base`/`dir` above carry
    /// only the one a typed distance is measured along. `None` for a
    /// single-ray alignment, which has no second vector. (#1313)
    pub cross: Option<(DVec3, DVec3)>,

    pub kind: TrackingKind,
}

// ── Snapper ───────────────────────────────────────────────────────────────

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

/// Which snaps found live on solid meshes are wanted ([`crate::scene::Scene::solid_mesh_snaps`]):
/// the two 3D face modes, and the 2D modes a solid's drawn edges answer.
#[derive(Clone, Copy, Debug, Default)]
pub struct SolidMeshSnapModes {
    pub face_perpendicular: bool,
    pub face_nearest: bool,
    pub edge_perpendicular: bool,
    pub edge_nearest: bool,
    /// The centre of a circular edge, found with the cursor on its rim.
    pub edge_centre: bool,
}

impl SolidMeshSnapModes {
    pub fn any(&self) -> bool {
        self.face_perpendicular || self.face_nearest || self.edge_perpendicular || self.edge_nearest || self.edge_centre
    }
}

/// The paper-space mask of the floating viewport being edited.
#[derive(Clone)]
pub struct ViewportSnapClip {
    pub(crate) center: DVec3,
    pub(crate) size: glam::DVec2,
    pub(crate) boundary: Option<ocs_geom::space::PlanarCurve>,
}

impl ViewportSnapClip {
    pub(crate) fn contains_paper_point(&self, paper: glam::DVec2) -> bool {
        let Some(boundary) = &self.boundary else {
            return false;
        };
        let Some(point) = boundary.plane.project([paper.x, paper.y, self.center.z]) else {
            return false;
        };
        ocs_geom::geom2d::contains(
            std::slice::from_ref(&boundary.curve),
            point,
            ocs_geom::geom2d::Tolerance::new(1e-9),
        )
    }

    pub(crate) fn contains_screen_point(&self, screen: Point, bounds: Rectangle) -> bool {
        if !(screen.x >= 0.0
            && screen.x <= bounds.width
            && screen.y >= 0.0
            && screen.y <= bounds.height)
        {
            return false;
        }
        // The viewport's screen rectangle is an axis-aligned projection of
        // its paper extent. Pane-local pixels undo that projection regardless
        // of the model camera's twist or perspective.
        let uv = glam::DVec2::new(
            f64::from(screen.x) / f64::from(bounds.width) - 0.5,
            0.5 - f64::from(screen.y) / f64::from(bounds.height),
        );
        self.contains_paper_point(self.center.truncate() + uv * self.size)
    }
}

pub struct Snapper {
    viewport_clip: Option<ViewportSnapClip>,
    /// Global snap on/off toggle.  When false, all snapping is bypassed
    /// but the `enabled` set is preserved so it can be restored.
    pub snap_enabled: bool,
    /// Which snap modes are configured (used when `snap_enabled` is true).
    pub enabled: HashSet<SnapType>,
    /// 3D object-snap master toggle (F4). Independent of the 2D master:
    /// when false, solid B-rep snaps never fire but `enabled3d` is kept.
    pub snap3d_enabled: bool,
    /// Which 3D snap modes are configured (used when `snap3d_enabled`).
    pub enabled3d: HashSet<SnapType>,
    /// The classes of the cloud points that `CloudNode` finds; all when empty.
    pub cloud_classes: Vec<u8>,
    /// Grid snap on/off — a system fully separate from object snap. When on,
    /// `snap()` can pick the nearest grid corner; object snap never does.
    pub grid_snap_on: bool,
    /// World-space grid spacing.
    pub grid_spacing: f32,
    /// User-configurable snap spacing (SNAPUNIT X/Y). Used for grid-snap
    /// positions; kept separate from the adaptive `grid_spacing`, which
    /// tracks the visible grid step and drives tolerances.
    pub snap_spacing_x: f32,
    pub snap_spacing_y: f32,
    /// Pixel-radius snap aperture, shared by OSNAP, tracking, polar and
    /// extension so the catch distance is the same everywhere.
    pub osnap_radius_px: f32,
    /// Object Snap Tracking on/off (F11).
    pub otrack_enabled: bool,
    /// Acquired OST points, world space. Tracking is planar: `tracking_dirs_at`
    /// builds every direction from X/Y with Z zeroed, and the rays follow.
    pub tracking_points: Vec<DVec3>,
    /// Edge directions at each acquired point (parallel to `tracking_points`):
    /// the line direction of every wire segment meeting at that corner, so
    /// OTRACK can offer an alignment ray along a segment's extension, not only
    /// the ortho/polar axes. Pulling the cursor along an acquired corner's edge
    /// then locks to that line (#219). Empty for a point that is not a segment
    /// endpoint (e.g. a midpoint or centre acquisition).
    pub tracking_dirs: Vec<Vec<DVec3>>,
    /// Perpendicular directions through each acquired tracking point.
    ///
    /// Kept separate from `tracking_dirs` because those directions are also
    /// consumed by Extension snap and extended-intersection logic. These rays
    /// belong only to OTRACK when Perpendicular OSNAP is enabled. (#695)
    pub tracking_perp_dirs: Vec<Vec<DVec3>>,
    /// Parallel to `tracking_points`: true for points acquired explicitly by
    /// the typed TT modifier. Temporary points survive point commits and are
    /// drawn with a distinct marker until the command ends.
    pub tracking_temp: Vec<bool>,
    /// Oldest point dropped by the 7-point acquisition cap, kept so the
    /// overlay can mark it as evicted.
    pub tracking_evicted: Option<DVec3>,
    /// Perpendicular direction carried from a point placed by typed distance
    /// along an Extension/OTRACK ray. It survives only until the next point
    /// commit, so the source ray can still drive a perpendicular construction
    /// through the newly placed point.
    post_distance_perp_dir: Option<DVec3>,
    /// Last snap world position (for dwell detection).
    pub last_snap_world: Option<DVec3>,
    /// When the cursor first rested near `last_snap_world`.
    pub dwell_since: Option<Instant>,
    /// Whether the current dwell already acquired/removed a point (fire once).
    pub dwell_acquired: bool,
    /// Stable observations of the current dwell candidate.
    dwell_observations: u8,
    /// The point the in-progress command is drawing *from* (the rubber-band
    /// origin), if any. Perpendicular snap drops its foot from here so the new
    /// segment is genuinely perpendicular to the target — without it, perp
    /// would just give the nearest point on the line. Set before each `snap`.
    pub from_point: Option<glam::DVec3>,
    /// Parallel snap: the acquired reference as (unit direction, a point on the
    /// line). When the cursor's direction from the command's start point runs
    /// parallel to this, the point locks onto that parallel line; the point half
    /// marks the reference on screen. Works with only the Parallel object snap
    /// on — independent of OTRACK (#277).
    pub parallel_ref: Option<(DVec3, DVec3)>,
    /// The centre of the circle, arc or ellipse whose curve was last hovered
    /// with the Center snap on, and how far (px) it lay from the cursor then:
    /// marked on screen so the centre can be seen before the cursor is on it,
    /// and dropped once the cursor moves well away from that curve (#311).
    pub centre_cue: Option<(DVec3, f32)>,
    /// Extended Apparent Intersection: the first line hovered with Apparent
    /// Intersection on, as (unit direction, a point on it). Hovering another
    /// line then snaps to where the two would meet if both were extended
    /// (#5311). Dropped when a snap override starts or ends and when the
    /// command ends.
    pub apparent_ref: Option<(DVec3, DVec3)>,
    /// Dwell state for acquiring/removing `parallel_ref`: the candidate line
    /// direction + point under the cursor, when it was first hovered, and
    /// whether this dwell has already fired (so it acquires/toggles once).
    parallel_dwell: Option<(DVec3, DVec3, Instant, bool)>,
    /// One-shot snap override (Shift+RMB menu): the (enabled set, snap on)
    /// pair saved when the override engaged, restored when it is consumed by
    /// the next point pick or cancelled. While `Some`, `enabled` holds only
    /// the override mode and `snap_enabled` is forced on — the override works
    /// even with running osnap off (#337).
    override_saved: Option<(HashSet<SnapType>, bool)>,
    /// OSNAPZ: object snaps land on this plane (a point on it and its
    /// normal: the current UCS at the current elevation) instead of keeping
    /// the snapped object's height. `None` keeps the object's point.
    pub osnap_z_plane: Option<(DVec3, DVec3)>,
    /// Whether Tangent also lands on straight lines. Only the tangent object
    /// pick (TTR, TTT) and a command that takes a touched object as a pick
    /// (CIRCLE 2P, 3P) want a line; elsewhere a running Tangent snap does
    /// not, since a line has no tangent point from a base point.
    pub tangent_lines: bool,
    /// Whether the point step resolves a deferred Tangent / Perpendicular
    /// pick (no base point yet). A step that does not would take the
    /// provisional point under the cursor, so the snap would act as Nearest.
    pub deferred_tangent: bool,
    pub deferred_perpendicular: bool,
    /// The object snaps Tab has stepped past at the cursor. `None` when no
    /// cycle is in progress.
    cycle: Option<SnapCycle>,
}

/// Tab cycling: the snaps the user stepped past, and the pointer position
/// (canvas pixels) where the cycle started. A skipped snap is not offered
/// again until the cycle ends.
#[derive(Debug, Clone)]
struct SnapCycle {
    anchor: Point,
    skipped: Vec<(SnapType, DVec3)>,
}

impl Default for Snapper {
    fn default() -> Self {
        let mut enabled = HashSet::default();
        enabled.insert(SnapType::Endpoint);
        enabled.insert(SnapType::Midpoint);
        enabled.insert(SnapType::Center);
        enabled.insert(SnapType::Node);
        enabled.insert(SnapType::Quadrant);
        enabled.insert(SnapType::Intersection);
        let mut enabled3d = HashSet::default();
        enabled3d.insert(SnapType::Vertex);
        enabled3d.insert(SnapType::EdgeMidpoint);
        enabled3d.insert(SnapType::FaceCenter);
        enabled3d.insert(SnapType::Knot);
        enabled3d.insert(SnapType::FacePerpendicular);
        // Nearest-to-face stays off by default: on dense curved solids it
        // would catch nearly every cursor position, masking the discrete
        // vertex/edge/face snaps. Opt in via the 3D Object Snap tab.
        Self {
            viewport_clip: None,
            snap_enabled: true,
            enabled,
            snap3d_enabled: true,
            enabled3d,
            cloud_classes: Vec::new(),
            grid_snap_on: false,
            grid_spacing: 1.0,
            snap_spacing_x: 10.0,
            snap_spacing_y: 10.0,
            osnap_radius_px: DEFAULT_OSNAP_RADIUS_PX,
            otrack_enabled: false,
            tracking_points: Vec::new(),
            tracking_dirs: Vec::new(),
            tracking_perp_dirs: Vec::new(),
            tracking_temp: Vec::new(),
            tracking_evicted: None,
            post_distance_perp_dir: None,
            last_snap_world: None,
            dwell_since: None,
            dwell_acquired: false,
            dwell_observations: 0,
            from_point: None,
            parallel_ref: None,
            centre_cue: None,
            apparent_ref: None,
            parallel_dwell: None,
            override_saved: None,
            osnap_z_plane: None,
            tangent_lines: false,
            deferred_tangent: false,
            deferred_perpendicular: false,
            cycle: None,
        }
    }
}

/// Inline stack-allocated collection for up to 16 in-range `WireModel` references,
/// falling back to heap if an aperture contains more than 16 wires.
/// Avoids heap allocations entirely on the interactive drafting and cursor hover paths.
struct InRangeWires<'a> {
    stack: [Option<&'a WireModel>; 16],
    heap: Vec<&'a WireModel>,
    count: usize,
}

impl<'a> InRangeWires<'a> {
    #[inline(always)]
    fn new() -> Self {
        Self {
            stack: [None; 16],
            heap: Vec::new(),
            count: 0,
        }
    }

    #[inline(always)]
    fn push(&mut self, wire: &'a WireModel) {
        if self.count < 16 {
            self.stack[self.count] = Some(wire);
        } else {
            if self.heap.is_empty() {
                self.heap.reserve(16);
                for w in self.stack.iter().flatten() {
                    self.heap.push(*w);
                }
            }
            self.heap.push(wire);
        }
        self.count += 1;
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline(always)]
    fn get(&self, idx: usize) -> Option<&'a WireModel> {
        if idx >= self.count {
            None
        } else if self.count <= 16 {
            self.stack[idx]
        } else {
            self.heap.get(idx).copied()
        }
    }

    #[inline(always)]
    fn iter(&self) -> InRangeWiresIter<'a, '_> {
        InRangeWiresIter {
            wires: self,
            index: 0,
        }
    }
}

struct InRangeWiresIter<'a, 'b> {
    wires: &'b InRangeWires<'a>,
    index: usize,
}

impl<'a, 'b> Iterator for InRangeWiresIter<'a, 'b> {
    type Item = &'a WireModel;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        let item = self.wires.get(self.index)?;
        self.index += 1;
        Some(item)
    }

    #[inline(always)]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.wires.count.saturating_sub(self.index);
        (remaining, Some(remaining))
    }
}

impl<'a, 'b> ExactSizeIterator for InRangeWiresIter<'a, 'b> {}

impl Snapper {
    pub fn replace_viewport_clip(
        &mut self,
        clip: Option<ViewportSnapClip>,
    ) -> Option<ViewportSnapClip> {
        std::mem::replace(&mut self.viewport_clip, clip)
    }

    pub fn viewport_clip(&self) -> Option<&ViewportSnapClip> {
        self.viewport_clip.as_ref()
    }

    pub fn snap_visible_in_viewport(&self, screen: Point, bounds: Rectangle) -> bool {
        self.viewport_clip()
            .is_none_or(|clip| clip.contains_screen_point(screen, bounds))
    }

    fn snap_in_bounds(&self, screen: Point, bounds: Rectangle) -> bool {
        screen.x >= 0.0
            && screen.x <= bounds.width
            && screen.y >= 0.0
            && screen.y <= bounds.height
            && self.snap_visible_in_viewport(screen, bounds)
    }

    /// True when snap is globally on AND at least one mode is configured.
    pub fn is_active(&self) -> bool {
        self.snap_enabled && !self.enabled.is_empty()
    }

    /// Whether the live rubber-band pass has any discrete mode to resolve.
    /// Continuous modes are evaluated by the settled/full snap path instead.
    pub fn has_discrete_preview_enabled(&self) -> bool {
        const DISCRETE_2D: [SnapType; 7] = [
            SnapType::Endpoint,
            SnapType::Midpoint,
            SnapType::Center,
            SnapType::GeometricCenter,
            SnapType::Node,
            SnapType::Quadrant,
            SnapType::Insertion,
        ];
        const DISCRETE_3D: [SnapType; 4] = [
            SnapType::Vertex,
            SnapType::EdgeMidpoint,
            SnapType::FaceCenter,
            SnapType::Knot,
        ];

        (self.snap_enabled && DISCRETE_2D.into_iter().any(|snap| self.is_on(snap)))
            || (self.snap3d_enabled && DISCRETE_3D.into_iter().any(|snap| self.is_on_3d(snap)))
    }

    pub fn is_on(&self, t: SnapType) -> bool {
        self.enabled.contains(&t)
    }

    /// Engage a one-shot snap override (Shift+RMB menu): only `t` snaps, even
    /// with running osnap off, until `clear_override` restores the saved
    /// configuration. Re-picking while active replaces the mode but keeps the
    /// original saved state.
    pub fn set_override(&mut self, t: SnapType) {
        if self.override_saved.is_none() {
            self.override_saved = Some((self.enabled.clone(), self.snap_enabled));
        }
        self.enabled = std::iter::once(t).collect();
        self.snap_enabled = true;
        self.apparent_ref = None;
    }

    /// One-shot "None" override (Snap Overrides ▸ None): the next pick takes
    /// the raw cursor point, ignoring every running object snap, after which
    /// `clear_override` restores the saved configuration.
    pub fn set_override_none(&mut self) {
        if self.override_saved.is_none() {
            self.override_saved = Some((self.enabled.clone(), self.snap_enabled));
        }
        self.enabled.clear();
        self.snap_enabled = false;
    }

    /// The one-shot override waiting for the next point: `Some(Some(t))` for
    /// a mode, `Some(None)` for the None override, `None` when none is set.
    pub fn pending_override(&self) -> Option<Option<SnapType>> {
        self.override_saved.as_ref()?;
        Some(if self.snap_enabled {
            self.enabled.iter().next().copied()
        } else {
            None
        })
    }

    /// Restore the pre-override snap configuration. No-op when inactive.
    pub fn clear_override(&mut self) {
        self.apparent_ref = None;
        if let Some((enabled, on)) = self.override_saved.take() {
            self.enabled = enabled;
            self.snap_enabled = on;
        }
    }

    /// Step past `hit` (Tab): the next snap pass offers the next candidate.
    /// `pointer` is in the frame later given to [`Self::keep_cycle_near`].
    pub fn skip_in_cycle(&mut self, hit: &SnapResult, pointer: Point) {
        let cycle = self.cycle.get_or_insert_with(|| SnapCycle {
            anchor: pointer,
            skipped: Vec::new(),
        });
        cycle
            .skipped
            .push((hit.snap_type, hit.model_point.unwrap_or(hit.world)));
    }

    /// Shift+Tab: offer the last snap stepped past again. Returns `false`
    /// when no snap was stepped past.
    pub fn unskip_last_in_cycle(&mut self) -> bool {
        self.cycle
            .as_mut()
            .and_then(|cycle| cycle.skipped.pop())
            .is_some()
    }

    /// The number of snaps skipped in the current cycle.
    pub fn cycle_len(&self) -> usize {
        self.cycle.as_ref().map_or(0, |cycle| cycle.skipped.len())
    }

    /// End the Tab cycle: every snap is offered again.
    pub fn end_cycle(&mut self) {
        self.cycle = None;
    }

    /// End the Tab cycle when the pointer leaves the aperture around the
    /// position where the cycle started.
    pub fn keep_cycle_near(&mut self, pointer: Point) {
        let radius2 = self.osnap_radius_px * self.osnap_radius_px;
        if self
            .cycle
            .as_ref()
            .is_some_and(|cycle| dist2(cycle.anchor, pointer) > radius2)
        {
            self.cycle = None;
        }
    }

    /// How far from an object, in screen pixels, the cursor still counts as on
    /// it. Tab steps through the points of everything in the aperture.
    pub fn hover_reach_px(&self) -> f32 {
        if self.cycle.is_some() {
            self.osnap_radius_px
        } else {
            self.osnap_radius_px.min(ON_OBJECT_RADIUS_PX)
        }
    }

    /// Whether Tab has stepped past this candidate.
    fn skipped_in_cycle(&self, world: DVec3, kind: SnapType) -> bool {
        self.cycle.as_ref().is_some_and(|cycle| {
            cycle
                .skipped
                .iter()
                .any(|&(k, w)| k == kind && (w - world).length_squared() <= 1e-12)
        })
    }

    /// Whether temporary tracking points are being acquired and drawn: OTRACK
    /// on, or the Extension object snap on. Extension tracks a segment's line
    /// only from an acquired endpoint, and works independently of OTRACK's
    /// on/off state (#262).
    pub fn tracking_active(&self) -> bool {
        self.otrack_enabled
            || (self.snap_enabled && self.is_on(SnapType::Extension))
            || self.tracking_temp.iter().any(|t| *t)
    }

    /// Whether an alignment guide may be on screen — tracking (above) OR a
    /// Parallel lock. Used to gate the guide-line projection; Parallel draws its
    /// alignment guide without acquiring tracking points. (#277)
    pub fn alignment_active(&self) -> bool {
        self.tracking_active() || (self.snap_enabled && self.is_on(SnapType::Parallel))
    }

    pub fn toggle_global(&mut self) {
        self.snap_enabled = !self.snap_enabled;
    }

    /// Grid snap on/off — independent of the object-snap master and mode set.
    pub fn grid_snap(&self) -> bool {
        self.grid_snap_on
    }

    pub fn toggle_grid_snap(&mut self) {
        self.grid_snap_on = !self.grid_snap_on;
    }

    /// 3D object snap on/off (F4) — independent of the 2D object-snap master
    /// and mode set. Only gates the solid B-rep snaps (`Vertex`,
    /// `EdgeMidpoint`).
    pub fn snap3d(&self) -> bool {
        self.snap3d_enabled
    }

    pub fn toggle_snap3d(&mut self) {
        self.snap3d_enabled = !self.snap3d_enabled;
    }

    /// Whether 3D snap mode `t` can fire: master on and mode configured.
    pub fn is_on_3d(&self, t: SnapType) -> bool {
        self.snap3d_enabled && self.enabled3d.contains(&t)
    }

    /// The solid mesh snaps the running modes ask for.
    pub fn solid_mesh_modes(&self) -> SolidMeshSnapModes {
        let on = |t| self.snap_enabled && self.is_on(t);
        SolidMeshSnapModes {
            face_perpendicular: self.is_on_3d(SnapType::FacePerpendicular),
            face_nearest: self.is_on_3d(SnapType::NearestFace),
            edge_perpendicular: on(SnapType::Perpendicular),
            edge_nearest: on(SnapType::Nearest),
            edge_centre: on(SnapType::Center),
        }
    }

    pub fn toggle_3d(&mut self, t: SnapType) {
        if !self.enabled3d.remove(&t) {
            self.enabled3d.insert(t);
        }
    }

    pub fn toggle(&mut self, t: SnapType) {
        if !self.enabled.remove(&t) {
            self.enabled.insert(t);
        }
    }

    pub fn all_on(&self) -> bool {
        ALL_SNAP_MODES
            .iter()
            .all(|(t, _, _)| self.enabled.contains(t))
    }
    pub fn none_on(&self) -> bool {
        self.enabled.is_empty()
    }

    pub fn enable_all(&mut self) {
        for &(t, _, _) in ALL_SNAP_MODES {
            self.enabled.insert(t);
        }
    }
    pub fn disable_all(&mut self) {
        self.enabled.clear();
    }

    const TRACKING_DWELL: std::time::Duration = std::time::Duration::from_millis(250);

    /// Only runs Tangent snap — used when a command needs object picks via tangent.
    pub fn snap_tangent_only<W: WireSource + ?Sized>(
        &self,
        cursor_world: Vec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: glam::DVec3,
        bounds: Rectangle,
    ) -> Option<SnapResult> {
        self.snap_with_modes(
            std::iter::once(SnapType::Tangent).collect(),
            cursor_world.as_dvec3(),
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
        )
    }

    /// A pass of its own with only `modes` on and no drawing base.
    #[allow(clippy::too_many_arguments)]
    fn snap_with_modes<W: WireSource + ?Sized>(
        &self,
        modes: HashSet<SnapType>,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Option<SnapResult> {
        let tmp = Snapper {
            viewport_clip: self.viewport_clip.clone(),
            snap_enabled: true,
            enabled: modes,
            grid_snap_on: false,
            grid_spacing: self.grid_spacing,
            snap_spacing_x: self.snap_spacing_x,
            snap_spacing_y: self.snap_spacing_y,
            snap3d_enabled: false,
            enabled3d: HashSet::default(),
            cloud_classes: Vec::new(),
            osnap_radius_px: self.osnap_radius_px,
            otrack_enabled: false,
            tracking_points: Vec::new(),
            tracking_dirs: Vec::new(),
            tracking_perp_dirs: Vec::new(),
            tracking_temp: Vec::new(),
            tracking_evicted: None,
            post_distance_perp_dir: None,
            last_snap_world: None,
            dwell_since: None,
            dwell_acquired: false,
            dwell_observations: 0,
            from_point: None,
            parallel_ref: None,
            centre_cue: None,
            apparent_ref: None,
            parallel_dwell: None,
            override_saved: self.override_saved.clone(),
            osnap_z_plane: None,
            tangent_lines: true,
            deferred_tangent: self.deferred_tangent,
            deferred_perpendicular: self.deferred_perpendicular,
            cycle: self.cycle.clone(),
        };
        // Grid is disabled here, so the grid basis is irrelevant.
        tmp.snap(
            SnapView { cursor_world, cursor_screen, view_rot, eye, bounds },
            wires,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        )
    }

    /// Resolve only discrete, precomputed object-snap features for a live
    /// rubber-band preview. Continuous modes such as Intersection, Nearest,
    /// Perpendicular and Tangent still run in the settled/full snap pass and
    /// on the actual click. Keeping this pass bounded to indexed feature points
    /// lets endpoints and nodes follow the pointer without evaluating every
    /// segment in a dense drawing on each move.
    pub fn snap_discrete_preview<W: WireSource + ?Sized>(
        &self,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Option<SnapResult> {
        self.snap_discrete_preview_stable(cursor_screen, wires, view_rot, eye, bounds, None)
    }

    pub fn has_live_intersection_enabled(&self) -> bool {
        self.snap_enabled && self.is_on(SnapType::Intersection)
    }

    /// Whether the moving pointer has a supported snap to preview.
    pub fn has_live_preview_enabled(&self) -> bool {
        self.has_discrete_preview_enabled()
            || (self.snap_enabled && self.is_on(SnapType::Nearest))
            || self.has_live_intersection_enabled()
            || self.offers_deferred()
    }

    /// Whether TAN and PER may be taken with no drawing base yet. Where a line
    /// starts they are only when asked for that one pick: with the running
    /// modes its first point stays where it was clicked (#6408). Commands that
    /// take tangent objects as picks take the running Tangent too.
    fn takes_deferred(&self) -> bool {
        !self.deferred_perpendicular || self.override_saved.is_some()
    }

    /// Whether a point picked now may be a deferred TAN or PER: the step takes
    /// one, the mode is on and there is no drawing base yet.
    pub fn offers_deferred(&self) -> bool {
        self.snap_enabled
            && self.from_point.is_none()
            && self.takes_deferred()
            && ((self.deferred_tangent && self.is_on(SnapType::Tangent))
                || (self.deferred_perpendicular && self.is_on(SnapType::Perpendicular)))
    }

    /// Live deferred TAN/PER: the marker that follows the cursor along a curve,
    /// as the settled pass finds it among `wires` (the cursor's neighbourhood).
    /// Without it the marker went with every moved pixel and came back when the
    /// cursor rested (#5498).
    pub fn snap_deferred_preview<W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Option<SnapResult> {
        if !self.offers_deferred() {
            return None;
        }
        let modes = [SnapType::Tangent, SnapType::Perpendicular]
            .into_iter()
            .filter(|kind| self.is_on(*kind))
            .collect();
        self.snap_with_modes(modes, cursor_world, cursor_screen, wires, view_rot, eye, bounds)
            .filter(|hit| hit.deferred.is_some())
            .map(|hit| self.on_osnap_z_plane(hit))
    }

    /// Run the same geometric intersection pass as a settled pick, with a
    /// smaller input envelope that bounds the pairwise work during motion.
    /// Drawings without a spatial index get the same budget on their wire set.
    pub fn snap_intersection_preview<W: WireSource + ?Sized>(
        &self,
        view: SnapView,
        wires: &W,
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
        let SnapView { cursor_world, cursor_screen, view_rot, eye, bounds } = view;
        // Bound the fallback scan separately. In a small drawing without a
        // resident index, distant wires do not count against the local budget.
        const MAX_UNINDEXED_WIRES: usize = 512;
        if !self.has_live_intersection_enabled()
            || (wires.segments().is_none() && wires.len() > MAX_UNINDEXED_WIRES)
        {
            return None;
        }

        self.evaluate_snap(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
            &[],
            previous,
            true,
            &mut Vec::new(),
        )
    }

    /// Live Nearest: the closest point on the segments of `wires` (the
    /// cursor's neighbourhood) inside the aperture, as the settled pass finds it.
    pub fn snap_nearest_preview<W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Option<SnapResult> {
        if !(self.snap_enabled && self.is_on(SnapType::Nearest)) {
            return None;
        }
        let radius2 = self.osnap_radius_px * self.osnap_radius_px;
        let mut best: Option<(SnapResult, f32)> = None;
        let mut try_pt = |world: DVec3, src: Option<DimensionAssociationSource>| {
            let screen = world_to_screen(world, view_rot, eye, bounds);
            if !self.snap_in_bounds(screen, bounds) {
                return;
            }
            let d2 = dist2(screen, cursor_screen);
            if d2.partial_cmp(&radius2) != Some(std::cmp::Ordering::Less) || self.skipped_in_cycle(world, SnapType::Nearest) {
                return;
            }
            if best.as_ref().is_some_and(|(_, b)| *b <= d2) {
                return;
            }
            best = Some((
                SnapResult {
                    world,
                    screen,
                    snap_type: SnapType::Nearest,
                    tangent_obj: None,
                    extension_base: None,
                    extension_base2: None,
                    extension_origin: None,
                    extension_dir: None,
                    viewport: None,
                    source: src,
                    secondary_source: None,
                    model_point: None,
                    deferred: None,
                },
                d2,
            ));
        };
        // Curved wires take their exact curve, as the settled pass does (#3700).
        if let Some(segments) = indexed_segments(wires) {
            let mut exact: HashMap<u32, bool> = HashMap::default();
            for seg in segments {
                let wire = wires.source_wire(seg.wire);
                let handled = *exact.entry(seg.wire).or_insert_with(|| {
                    let Some(point) = wire.and_then(|w| exact_nearest(w, cursor_world)) else {
                        return false;
                    };
                    try_pt(point, wire.and_then(wire_source));
                    true
                });
                if !handled {
                    try_pt(nearest_on_segment(cursor_world, seg.a, seg.b), wire.and_then(wire_source));
                }
            }
        } else {
            for wire in wires.iter() {
                let src = wire_source(wire);
                if let Some(point) = exact_nearest(wire, cursor_world) {
                    try_pt(point, src);
                    continue;
                }
                for i in 0..wire.points.len().saturating_sub(1) {
                    try_pt(nearest_on_segment(cursor_world, wp_f64(wire, i), wp_f64(wire, i + 1)), src);
                }
            }
        }
        best.map(|(hit, _)| hit)
    }

    /// Keep [`Self::centre_cue`] current for the cursor: the hovered curve
    /// with a centre marks it, with Center on its centre (circle, arc,
    /// ellipse) and with Geometric Center on the centre of a closed shape
    /// (closed polyline, polygon); with none hovered the last one stays
    /// until the cursor goes half its radius (and a little more) past the
    /// curve.
    #[allow(clippy::too_many_arguments)]
    pub fn update_centre_cue<W: WireSource + ?Sized>(
        &mut self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) {
        let center = self.is_on(SnapType::Center);
        let geometric = self.is_on(SnapType::GeometricCenter);
        if !(self.snap_enabled && (center || geometric)) {
            self.centre_cue = None;
            return;
        }
        let radius2 = self.osnap_radius_px * self.osnap_radius_px;
        let mut hovered: Option<(f32, DVec3)> = None;
        for wire in wires.iter() {
            let Some(centre) = wire
                .snap_pts
                .iter()
                .find(|(_, hint)| match hint {
                    SnapHint::Center => center,
                    SnapHint::GeometricCenter => geometric,
                    _ => false,
                })
                .map(|&(c, _)| c)
            else {
                continue;
            };
            let mut d2 = f32::INFINITY;
            for k in 0..wire.points.len().saturating_sub(1) {
                let foot = nearest_on_segment(cursor_world, wp_f64(wire, k), wp_f64(wire, k + 1));
                d2 = d2.min(dist2(world_to_screen(foot, view_rot, eye, bounds), cursor_screen));
            }
            if d2 < radius2 && hovered.is_none_or(|(best, _)| d2 < best) {
                hovered = Some((d2, centre));
            }
        }
        if let Some((_, centre)) = hovered {
            let screen = world_to_screen(centre, view_rot, eye, bounds);
            self.centre_cue = Some((centre, dist2(screen, cursor_screen).sqrt()));
        } else if let Some((centre, reach)) = self.centre_cue {
            let screen = world_to_screen(centre, view_rot, eye, bounds);
            if dist2(screen, cursor_screen).sqrt() > reach * 1.5 + 40.0 {
                self.centre_cue = None;
            }
        }
    }

    /// Keep an acquired discrete point only while it is independently found
    /// among this frame's *real* candidates. Hysteresis avoids oscillation
    /// between nearly equidistant block vertices without phantom old snaps.
    pub fn snap_discrete_preview_stable<W: WireSource + ?Sized>(
        &self,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
        // An unindexed source can represent the entire drawing. Avoid turning
        // the fast path into another full-scene scan while its spatial index is
        // being prepared; small drawings can still use the direct fallback.
        if wires.key_vertices().is_none() && wires.len() > 512 {
            return None;
        }

        let radius2 = self.osnap_radius_px * self.osnap_radius_px;
        let in_bounds = |s| self.snap_in_bounds(s, bounds);
        let mut best: Option<SnapResult> = None;
        let mut best_rank = u8::MAX;
        let mut best_sub = u8::MAX;
        let mut best_d2 = f32::MAX;
        let mut retained: Option<(SnapResult, f32)> = None;

        let mut try_pt =
            |world: DVec3, snap_type: SnapType, src: Option<DimensionAssociationSource>| {
                let screen = world_to_screen(world, view_rot, eye, bounds);
                if !in_bounds(screen) {
                    return;
                }
                let d2 = dist2(screen, cursor_screen);
                if d2.partial_cmp(&radius2) != Some(std::cmp::Ordering::Less) || self.skipped_in_cycle(world, snap_type) {
                    return;
                }
                let (tier, sub) = (snap_tier(snap_type), snap_priority(snap_type));
                if previous.is_some_and(|old| same_discrete_snap(old, world, snap_type)) {
                    retained = Some((
                        SnapResult {
                            world,
                            screen,
                            snap_type,
                            tangent_obj: None,
                            deferred: None,
                            extension_base: None,
                            extension_base2: None,
                            extension_origin: None,
                            extension_dir: None,
                            viewport: None,
                            source: src,
                            secondary_source: None,
                            model_point: None,
                        },
                        d2,
                    ));
                }
                if snap_better(tier, d2, sub, (best_rank, best_d2, best_sub)) {
                    best_rank = tier;
                    best_sub = sub;
                    best_d2 = d2;
                    best = Some(SnapResult {
                        world,
                        screen,
                        snap_type,
                        tangent_obj: None,
                        deferred: None,
                        extension_base: None,
                        extension_base2: None,
                        extension_origin: None,
                        extension_dir: None,
                        viewport: None,
                        source: src,
                        secondary_source: None,
                        model_point: None,
                    });
                }
            };

        self.for_each_discrete_feature(wires, || wires.iter(), &mut try_pt);
        keep_stable_snap(best, retained, cursor_screen)
    }

    /// The mode a pre-baked hint answers to, when that mode is on.
    ///
    /// 3D hints run on the separate 3D master + mode set; everything else
    /// stays on the 2D master + mode set.
    fn enabled_hint(&self, hint: SnapHint) -> Option<SnapType> {
        let snap_type = match hint {
            SnapHint::Center | SnapHint::ArcCenter => SnapType::Center,
            SnapHint::GeometricCenter => SnapType::GeometricCenter,
            SnapHint::Node => SnapType::Node,
            SnapHint::Quadrant => SnapType::Quadrant,
            SnapHint::Insertion => SnapType::Insertion,
            SnapHint::Midpoint => SnapType::Midpoint,
            SnapHint::Endpoint => SnapType::Endpoint,
            SnapHint::Vertex => SnapType::Vertex,
            SnapHint::EdgeMidpoint => SnapType::EdgeMidpoint,
            SnapHint::FaceCenter => SnapType::FaceCenter,
            SnapHint::Knot => SnapType::Knot,
        };
        let on = if snap_type.is_3d() {
            self.is_on_3d(snap_type)
        } else {
            self.snap_enabled && self.is_on(snap_type)
        };
        // A solid's vertices and edge middles also answer the 2D
        // Endpoint and Midpoint modes (#2153).
        let planar = match hint {
            SnapHint::Vertex => Some(SnapType::Endpoint),
            SnapHint::EdgeMidpoint => Some(SnapType::Midpoint),
            _ => None,
        }
        .filter(|planar| self.snap_enabled && self.is_on(*planar));
        on.then_some(snap_type).or(planar)
    }

    /// Visit every enabled discrete feature of `wires`: pre-baked hints
    /// (Center, Node, Quadrant, Insertion and the 3D features), Endpoint and
    /// Midpoint. Indexed sources answer through their feature lists; otherwise
    /// the wires from `fallback` are walked. Shared by the full snap and the
    /// live discrete preview.
    pub(crate) fn for_each_discrete_feature<'a, W, I>(
        &self,
        wires: &'a W,
        fallback: impl Fn() -> I,
        mut visit: impl FnMut(DVec3, SnapType, Option<DimensionAssociationSource>),
    ) where
        W: WireSource + ?Sized,
        I: Iterator<Item = &'a WireModel>,
    {
        if let Some(points) = wires.snap_points() {
            for point_ref in points {
                let Some(wire) = wires.source_wire(point_ref.wire) else {
                    continue;
                };
                let Some((world, hint)) = wire.snap_point_at(point_ref.index as usize) else {
                    continue;
                };
                if let Some(snap_type) = self.enabled_hint(hint) {
                    visit(world, snap_type, wire_source(wire));
                }
            }
        } else {
            for wire in fallback() {
                let src = wire_source(wire);
                for (world, hint) in wire.iter_snap_points() {
                    if let Some(snap_type) = self.enabled_hint(hint) {
                        visit(world, snap_type, src);
                    }
                }
            }
        }

        // Closed tessellated curves (circles, full ellipses) have no ends, and
        // neither has a wire of several strokes, such as the dashes of a
        // linetype with text: its first and last point belong to two of them.
        let open_ends = |wire: &WireModel| {
            !wire.is_node_marker()
                && !wire.points.iter().any(|p| p[0].is_nan())
                && !wire
                    .snap_pts
                    .iter()
                    .any(|(_, hint)| matches!(hint, SnapHint::Quadrant))
        };
        if self.snap_enabled && self.is_on(SnapType::Endpoint) {
            fn ends(wire: &WireModel) -> impl Iterator<Item = DVec3> + '_ {
                let last = wire.points.len().checked_sub(1).filter(|&last| last > 0);
                let first = (!wire.points.is_empty()).then_some(0);
                first.into_iter().chain(last).map(move |k| wp_f64(wire, k))
            }
            if let Some(vertices) = wires.key_vertices() {
                for vertex_ref in vertices {
                    let Some(wire) = wires.source_wire(vertex_ref.wire) else {
                        continue;
                    };
                    let Some(&point) = wire.key_vertices.get(vertex_ref.index as usize) else {
                        continue;
                    };
                    visit(
                        DVec3::from_array(point),
                        SnapType::Endpoint,
                        wire_source(wire),
                    );
                }
                // Tessellated open curves have no key-vertex set. Their only
                // endpoints are first/last, so testing candidate wires remains
                // O(local wires), independent of tessellation density.
                for wire in wires.iter().filter(|wire| wire.key_vertices.is_empty()) {
                    if open_ends(wire) {
                        let src = wire_source(wire);
                        for point in ends(wire) {
                            visit(point, SnapType::Endpoint, src);
                        }
                    }
                }
            } else {
                for wire in fallback() {
                    let src = wire_source(wire);
                    if !wire.key_vertices.is_empty() {
                        for &point in &wire.key_vertices {
                            visit(DVec3::from_array(point), SnapType::Endpoint, src);
                        }
                    } else if open_ends(wire) {
                        for point in ends(wire) {
                            visit(point, SnapType::Endpoint, src);
                        }
                    }
                }
            }
        }

        // Tessellated curves contribute their pre-baked Midpoint above.
        if self.snap_enabled && self.is_on(SnapType::Midpoint) {
            let mut mid = |a: [f64; 3], b: [f64; 3], src| {
                let (a, b) = (DVec3::from_array(a), DVec3::from_array(b));
                if a.distance_squared(b) > 1e-12 {
                    visit((a + b) * 0.5, SnapType::Midpoint, src);
                }
            };
            if let Some(segments) = wires.key_segments() {
                for segment_ref in segments {
                    let Some(wire) = wires.source_wire(segment_ref.wire) else {
                        continue;
                    };
                    let start = segment_ref.start as usize;
                    let Some((&a, &b)) = wire
                        .key_vertices
                        .get(start)
                        .zip(wire.key_vertices.get(start + 1))
                    else {
                        continue;
                    };
                    mid(a, b, wire_source(wire));
                }
            } else {
                for wire in fallback() {
                    let src = wire_source(wire);
                    for segment in wire.key_vertices.windows(2) {
                        mid(segment[0], segment[1], src);
                    }
                }
            }
        }
    }

    /// Find the best snap candidate near the cursor.
    pub fn snap<W: WireSource + ?Sized>(
        &self,
        view: SnapView,
        wires: &W,
        // Grid origin and live drafting axes, so grid snap lands on the same
        // rotated or isometric grid the user sees.
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(glam::DVec3, glam::DVec3)>,
    ) -> Option<SnapResult> {
        let SnapView { cursor_world, cursor_screen, view_rot, eye, bounds } = view;
        self.snap_stable(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
            grid_origin,
            grid_axes,
            construction_ray,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn snap_stable<W: WireSource + ?Sized>(
        &self,
        cursor_world: glam::DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: glam::DVec3,
        bounds: Rectangle,
        // Grid origin and live drafting axes, so grid snap lands on the same
        // rotated or isometric grid the user sees.
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(glam::DVec3, glam::DVec3)>,
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
        self.snap_with_additional_construction_rays_stable(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
            grid_origin,
            grid_axes,
            construction_ray,
            &[],
            previous,
        )
    }

    /// The snapped point moved onto the OSNAPZ plane along its normal; a grid
    /// point already lies on the drafting plane.
    pub fn on_osnap_z_plane(&self, mut hit: SnapResult) -> SnapResult {
        if let Some((origin, normal)) = self.osnap_z_plane {
            if hit.snap_type != SnapType::Grid {
                hit.world -= normal * (hit.world - origin).dot(normal);
                if let Some(deferred) = hit.deferred.as_mut() {
                    deferred.at -= normal * (deferred.at - origin).dot(normal);
                }
            }
        }
        hit
    }

    /// Find the best snap candidate while also testing extra construction rays
    /// for real-geometry intersections. This keeps OTRACK intersection checks
    /// inside the same candidate evaluation instead of rerunning every snap
    /// mode over the same drawing a second time.
    pub fn snap_with_additional_construction_rays<W: WireSource + ?Sized>(
        &self,
        view: SnapView,
        wires: &W,
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(glam::DVec3, glam::DVec3)>,
        additional_construction_rays: &[(glam::DVec3, glam::DVec3)],
    ) -> Option<SnapResult> {
        let SnapView { cursor_world, cursor_screen, view_rot, eye, bounds } = view;
        self.snap_with_additional_construction_rays_stable(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
            grid_origin,
            grid_axes,
            construction_ray,
            additional_construction_rays,
            None,
        )
    }

    /// The selected feature must still be enumerated in the *current* frame:
    /// a stale preview never captures the mouse merely because it was nearby
    /// on an earlier frame. Continuous modes do not get sticky.
    #[allow(clippy::too_many_arguments)]
    pub fn snap_with_additional_construction_rays_stable<W: WireSource + ?Sized>(
        &self,
        cursor_world: glam::DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: glam::DVec3,
        bounds: Rectangle,
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(glam::DVec3, glam::DVec3)>,
        additional_construction_rays: &[(glam::DVec3, glam::DVec3)],
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
        self.evaluate_snap(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
            grid_origin,
            grid_axes,
            construction_ray,
            additional_construction_rays,
            previous,
            false,
            &mut Vec::new(),
        )
        .map(|hit| self.on_osnap_z_plane(hit))
    }

    /// The two grip passes have the same camera and cursor. Reuse only
    /// the projected curves of the same wire in the same plane. Recompute
    /// every snap and association, including crossings with the old shape.
    #[allow(clippy::too_many_arguments)]
    pub fn snap_grip_pair<'w>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        drawing: &'w dyn WireSource,
        reference: Option<&'w dyn WireSource>,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(DVec3, DVec3)>,
        previous: Option<SnapResult>,
    ) -> (Option<SnapResult>, Option<SnapResult>) {
        let mut prepared = Vec::new();
        let mut pass = |wires: &'w dyn WireSource, ray, keep| {
            self.evaluate_snap(
                cursor_world,
                cursor_screen,
                wires,
                view_rot,
                eye,
                bounds,
                grid_origin,
                grid_axes,
                ray,
                &[],
                keep,
                false,
                &mut prepared,
            )
            .map(|hit| self.on_osnap_z_plane(hit))
        };
        let hit = pass(drawing, construction_ray, previous);
        (hit, reference.and_then(|wires| pass(wires, None, None)))
    }
}

/// The centre of the polyline arc segment a drawn piece `(a, b)` of `wire`
/// belongs to: the one its two ends are equally far from. A piece joining two
/// of the chain's own vertices is a straight segment, which has none.
fn arc_segment_center(wire: &WireModel, (a, b): (DVec3, DVec3)) -> Option<DVec3> {
    let vertex = |p: DVec3| {
        wire.key_vertices.iter().any(|v| {
            DVec3::from_array(*v).distance_squared(p) <= 1e-18 * p.length_squared().max(1.0)
        })
    };
    if vertex(a) && vertex(b) {
        return None;
    }
    wire.snap_pts
        .iter()
        .filter(|(_, hint)| matches!(hint, SnapHint::ArcCenter))
        .map(|&(c, _)| (c, (c.distance(a) - c.distance(b)).abs()))
        // ponytail: a thousandth of the radius absorbs the drawn points' f32
        // rounding far from the origin; two arcs that close would both fit.
        .filter(|(c, gap)| *gap <= 1e-3 * c.distance(a).max(1e-9))
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(c, _)| c)
}

/// Current screen projection and configured aperture for point-feature picking.
#[derive(Clone, Copy)]
pub struct PointPickContext {
    pub view: glam::Mat4,
    pub eye: DVec3,
    pub bounds: iced::Rectangle,
    pub aperture_px: f32,
}

#[cfg(test)]
mod snap_tests;
#[cfg(test)]
mod curve_tests;
