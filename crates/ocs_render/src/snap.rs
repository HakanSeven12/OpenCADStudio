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

    /// The frame loop can finish a stationary acquisition without polling
    /// the geometry on every frame. A return visit can also release a point.
    pub fn tracking_dwell_deadline(&self) -> Option<Instant> {
        if self.dwell_acquired || self.last_snap_world.is_none() || !self.tracking_active() {
            return None;
        }
        Some(self.dwell_since? + Self::TRACKING_DWELL)
    }

    /// Update dwell tracking from the current snap result.
    pub fn update_otrack_dwell<W: WireSource + ?Sized>(
        &mut self,
        snap: Option<SnapResult>,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        // Extension uses acquired points even when OTRACK is off. (#262)
        if !self.tracking_active() {
            self.last_snap_world = None;
            self.dwell_since = None;
            self.dwell_acquired = false;
            self.dwell_observations = 0;
            return;
        }
        // Acquire only stable geometric snap points for OTRACK. (#716)
        let snap_world = snap.and_then(|hit| {
            matches!(
                hit.snap_type,
                SnapType::Endpoint
                    | SnapType::Midpoint
                    | SnapType::Center
                    | SnapType::Node
                    | SnapType::Quadrant
                    | SnapType::Intersection
                    | SnapType::Insertion
                    | SnapType::ApparentIntersection
            )
            .then_some(hit.world)
        });
        // With OTRACK off, acquisition is Extension-driven, and Extension tracks
        // a line only from a real segment endpoint — so acquire endpoints only.
        // This stops a paused cursor on an extension foot (or a midpoint/centre)
        // from being acquired and evicting, through the 4-point cap, the very
        // endpoint the user acquired — the reason the marker vanished after a
        // few pauses (#262). OTRACK keeps acquiring any snap point.
        let endpoints_only = !self.otrack_enabled;
        // The cursor must rest near a snap point for this long before it is
        // acquired, so that brushing past snap points while moving the mouse
        // does not create accidental tracking points.
        const DWELL_MS: u128 = Snapper::TRACKING_DWELL.as_millis();
        const DWELL_PX: f32 = 8.0;
        const MIN_OBSERVATIONS: u8 = 1;

        match snap_world {
            None => {
                // Leaving all geometry: capture the point we were dwelling on if
                // it qualified, before the reset loses it.
                self.acquire_on_leave(now, DWELL_MS, MIN_OBSERVATIONS, wires, endpoints_only);
                self.last_snap_world = None;
                self.dwell_since = None;
                self.dwell_acquired = false;
                self.dwell_observations = 0;
            }
            Some(p) => {
                // Convert to screen to measure pixel distance.
                let is_same = if let Some(prev) = self.last_snap_world {
                    let dp = world_to_screen(p, view_rot, eye, bounds);
                    let dp2 = world_to_screen(prev, view_rot, eye, bounds);
                    let dx = dp.x - dp2.x;
                    let dy = dp.y - dp2.y;
                    (dx * dx + dy * dy).sqrt() < DWELL_PX
                } else {
                    false
                };
                if is_same {
                    self.dwell_observations = self.dwell_observations.saturating_add(1);
                    let elapsed = self
                        .dwell_since
                        .map_or(0, |t| now.duration_since(t).as_millis());
                    if !self.dwell_acquired
                        && self.dwell_observations >= MIN_OBSERVATIONS
                        && elapsed >= DWELL_MS
                    {
                        self.dwell_acquired = true;
                        // Coming back to an acquired point and pausing on it
                        // releases it; otherwise the pause acquires it. Staying
                        // on the point (jitter inside the aperture) does
                        // neither, as `dwell_acquired` latches until the cursor
                        // leaves.
                        let existing = self
                            .tracking_points
                            .iter()
                            .position(|t| (*t - p).length() <= tracking_point_tolerance(p));
                        match existing {
                            Some(index) => self.release_tracking_point(index),
                            None => self.acquire_tracking_point(p, wires, endpoints_only),
                        }
                    }
                } else {
                    // Moved to a different snap point: capture the previous one
                    // first if it was dwelt on long enough, so a pause-then-drag
                    // gesture reliably acquires it even without in-place events.
                    self.acquire_on_leave(now, DWELL_MS, MIN_OBSERVATIONS, wires, endpoints_only);
                    self.last_snap_world = Some(p);
                    self.dwell_since = Some(now);
                    self.dwell_acquired = false;
                    self.dwell_observations = 1;
                }
            }
        }
    }
    /// A pointer move the snap pass did not sample: when the cursor is
    /// farther than the snap aperture from the point it was dwelling on, that
    /// dwell ends as a sampled move off the point would end it, so coming back
    /// and pausing again acquires or releases afresh. Smaller moves keep it.
    pub fn note_unsampled_move<W: WireSource + ?Sized>(
        &mut self,
        cursor: iced::Point,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        let Some(point) = self.last_snap_world else {
            return;
        };
        let screen = world_to_screen(point, view_rot, eye, bounds);
        let (dx, dy) = (screen.x - cursor.x, screen.y - cursor.y);
        if dx * dx + dy * dy <= self.osnap_radius_px.powi(2) {
            return;
        }
        self.update_otrack_dwell(None, wires, view_rot, eye, bounds, now);
    }

    /// Return whether this acquisition point has already been captured.
    /// Used when the fast cursor preview needs to preserve dwell state without
    /// repeatedly scanning geometric directions for an already acquired point.
    pub fn has_tracking_point(&self, point: DVec3) -> bool {
        self.tracking_points
            .iter()
            .any(|p| (*p - point).length() <= tracking_point_tolerance(point))
    }

    /// Immediately acquire the explicitly engaged grip as a tracking point.
    ///
    /// A grip was deliberately selected by the user, so unlike ordinary cursor
    /// acquisition it should not require dwell before OTRACK/Extension can use
    /// its original position and incident edge directions.
    ///
    /// `wires` must be the frozen pre-drag geometry. It is used only here to
    /// capture directions; it is never added to normal OSNAP candidates.
    pub fn acquire_grip_tracking_point<W: WireSource + ?Sized>(&mut self, p: DVec3, wires: &W) {
        if !self.tracking_active() {
            return;
        }

        // With OTRACK disabled, Extension remains endpoint-only.
        let endpoints_only = !self.otrack_enabled;

        self.acquire_tracking_point(p, wires, endpoints_only);
    }
    /// Drop the tracking point at `index` with its edge directions.
    fn release_tracking_point(&mut self, index: usize) {
        self.tracking_points.remove(index);
        if index < self.tracking_dirs.len() {
            self.tracking_dirs.remove(index);
        }
        if index < self.tracking_perp_dirs.len() {
            self.tracking_perp_dirs.remove(index);
        }
        if index < self.tracking_temp.len() {
            self.tracking_temp.remove(index);
        }
    }

    /// Remove only dwell-acquired points, keeping explicitly acquired TT
    /// points across a point commit.
    pub fn clear_acquired_tracking_points(&mut self) {
        // Walk backwards so removing an earlier index cannot shift the flags
        // of the points still to be examined.
        let mut i = self.tracking_points.len();
        while i > 0 {
            i -= 1;
            if !self.tracking_temp.get(i).copied().unwrap_or(false) {
                self.release_tracking_point(i);
            }
        }
    }

    /// Acquire a temporary tracking point from the typed TT modifier. This
    /// bypasses dwell and the endpoint-only filter: the user asked for this
    /// exact point. It follows the same 7-point cap and reports the evicted
    /// point so the overlay can mark it.
    pub fn acquire_temporary_tracking_point(&mut self, p: DVec3) {
        if !p.is_finite() {
            return;
        }
        if self
            .tracking_points
            .iter()
            .any(|t| (*t - p).length() <= tracking_point_tolerance(p))
        {
            return;
        }
        self.evict_oldest_tracking_point();
        self.tracking_points.push(p);
        self.tracking_dirs.push(Vec::new());
        self.tracking_perp_dirs.push(Vec::new());
        self.tracking_temp.push(true);
    }

    fn evict_oldest_tracking_point(&mut self) {
        if self.tracking_points.len() < MAX_TRACKING_POINTS {
            return;
        }
        self.tracking_evicted = self.tracking_points.first().copied();
        self.release_tracking_point(0);
    }

    /// Add `p` as a tracking point (capturing its corner edge directions) unless
    /// it is already tracked; drops the oldest when the 7-point cap is reached.
    /// Edge directions are scanned once here, at acquisition, so OTRACK can align
    /// to a segment's extension without rescanning geometry per move (#219).
    fn acquire_tracking_point<W: WireSource + ?Sized>(
        &mut self,
        p: DVec3,
        wires: &W,
        endpoints_only: bool,
    ) {
        if self
            .tracking_points
            .iter()
            .any(|t| (*t - p).length() <= tracking_point_tolerance(p))
        {
            return;
        }
        // Edge directions double as an endpoint test: a point with no incident
        // segment — a midpoint, centre, intersection or extension foot — has
        // none. Extension-driven acquisition (#262) keeps only endpoints.
        let (dirs, perp_dirs) = tracking_dirs_at(p, wires);
        if endpoints_only && dirs.is_empty() {
            return;
        }
        self.evict_oldest_tracking_point();
        self.tracking_points.push(p);
        self.tracking_dirs.push(dirs);
        self.tracking_perp_dirs.push(perp_dirs);
        self.tracking_temp.push(false);
    }

    /// If the cursor dwelt on a snap point long enough but the in-place check
    /// never fired (a perfectly still cursor emits no move events, so the timer
    /// is only re-examined once the cursor moves off), acquire it now as the
    /// cursor leaves. This makes "pause on a corner, then drag along its edge"
    /// reliably capture the corner (#219).
    fn acquire_on_leave<W: WireSource + ?Sized>(
        &mut self,
        now: Instant,
        dwell_ms: u128,
        min_observations: u8,
        wires: &W,
        endpoints_only: bool,
    ) {
        if self.dwell_acquired || self.dwell_observations < min_observations {
            return; // already handled by the in-place branch
        }
        let Some(prev) = self.last_snap_world else {
            return;
        };
        let elapsed = self
            .dwell_since
            .map_or(0, |t| now.duration_since(t).as_millis());
        if elapsed >= dwell_ms {
            self.acquire_tracking_point(prev, wires, endpoints_only);
        }
    }

    /// Project the cursor onto acquired tracking rays and eligible crossings.
    pub fn otrack_snap(
        &self,
        cursor_world: DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        polar_step_deg: Option<f32>,
        last_point: Option<DVec3>,
        required_crossing_ray: Option<(DVec3, DVec3)>,
        // Ortho on: the axis from `last_point` is a hard lock. Only crossings of
        // an acquired ray with that axis lock; single tracking rays are
        // suppressed so the cursor can't leave the ortho axis. (#218)
        ortho: bool,
        // UCS axes in world space: tracking rays follow the active UCS while
        // their world geometry stays in f64.
        ucs_x: DVec3,
        ucs_y: DVec3,
    ) -> Option<OtrackHit> {
        self.otrack_snap_stable(
            cursor_world,
            view_rot,
            eye,
            bounds,
            polar_step_deg,
            last_point,
            required_crossing_ray,
            ortho,
            ucs_x,
            ucs_y,
            None,
        )
    }

    pub fn otrack_snap_stable(
        &self,
        cursor_world: DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        polar_step_deg: Option<f32>,
        last_point: Option<DVec3>,
        required_crossing_ray: Option<(DVec3, DVec3)>,
        // Ortho on: the axis from `last_point` is a hard lock. Only crossings of
        // an acquired ray with that axis lock; single tracking rays are
        // suppressed so the cursor can't leave the ortho axis. (#218)
        ortho: bool,
        // UCS axes in world space: tracking rays follow the active UCS while
        // their world geometry stays in f64.
        ucs_x: DVec3,
        ucs_y: DVec3,
        previous_ray: Option<(DVec3, DVec3)>,
    ) -> Option<OtrackHit> {
        // A point created by typed distance along Extension/OTRACK carries
        // that source direction for exactly one following point. Perpendicular
        // OSNAP may use it even when F11 tracking itself is off.
        let carried_perp = if self.is_on(SnapType::Perpendicular) {
            self.post_distance_perp_dir.zip(last_point)
        } else {
            None
        };

        let has_temporary = self.tracking_temp.iter().any(|t| *t);
        if ((!self.otrack_enabled && !has_temporary) || self.tracking_points.is_empty())
            && carried_perp.is_none()
        {
            return None;
        }

        // Prefer the same acquired reference when two currently valid
        // tracking rays lie within four screen pixels of each other.
        // The point is always recomputed on a live ray: no stale guide.
        let rank_ray = |base: DVec3, dir: DVec3, distance_px: f32| {
            otrack_ray_score(previous_ray, base, dir, distance_px)
        };

        let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
        // Use the same aperture as OSNAP so the catch distance is uniform.
        let r = self.osnap_radius_px;
        let screen_dist = |w: DVec3| {
            let s = world_to_screen(w, view_rot, eye, bounds);
            ((s.x - cursor_screen.x).powi(2) + (s.y - cursor_screen.y).powi(2)).sqrt()
        };

        // Only rays near the cursor direction can fall inside the aperture.
        // Quantize that direction and keep its two neighbours; enumerating all
        // 180 rays at a 1° polar increment multiplied every tracking-point and
        // ray-intersection check for no observable benefit.
        let ray_angles = |origin: DVec3| -> Vec<f64> {
            let Some(step) = polar_step_deg.filter(|s| *s > 1e-3) else {
                return vec![0.0, 90.0];
            };
            let d = cursor_world - origin;
            let ux = d.dot(ucs_x);
            let uy = d.dot(ucs_y);
            if ux * ux + uy * uy < 1e-24 {
                return vec![0.0];
            }
            let step = step as f64;
            let angle = uy.atan2(ux).to_degrees().rem_euclid(180.0);
            let nearest = (angle / step).round() * step;
            let mut out = vec![
                (nearest - step).rem_euclid(180.0),
                nearest.rem_euclid(180.0),
                (nearest + step).rem_euclid(180.0),
            ];
            out.sort_by(f64::total_cmp);
            out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            out
        };

        // Build candidate rays tagged by origin group so two rays sharing an
        // origin (a parallel pencil that only meets at that origin) are never
        // intersected with each other.
        struct Ray {
            origin: DVec3,
            dir: DVec3,
            group: usize,
            kind: TrackingKind,
        }
        let mut rays: Vec<Ray> = Vec::new();
        for (gi, &tp) in self.tracking_points.iter().enumerate() {
            for adeg in ray_angles(tp) {
                let ar = adeg.to_radians();
                rays.push(Ray {
                    origin: tp,
                    dir: ucs_x * ar.cos() + ucs_y * ar.sin(),
                    group: gi,
                    kind: TrackingKind::Generic,
                });
            }
            // Tracking along the corner's own supporting lines (both
            // outward extension and the segment interior). Directions are
            // stored in world space and are orientation-independent here.
            if let Some(edirs) = self.tracking_dirs.get(gi) {
                for &d in edirs {
                    rays.push(Ray {
                        origin: tp,
                        dir: d,
                        group: gi,
                        kind: TrackingKind::Extension,
                    });
                }
            }
            // Perpendicular tracking ray through the acquired point.
            //
            // This is intentionally OTRACK-only. `tracking_dirs` continues to contain
            // only real edge directions so Extension and extended intersections are not
            // polluted by synthetic perpendicular rays. (#695)
            if self.is_on(SnapType::Perpendicular) {
                if let Some(pdirs) = self.tracking_perp_dirs.get(gi) {
                    for &d in pdirs {
                        rays.push(Ray {
                            origin: tp,
                            dir: d,
                            group: gi,
                            kind: TrackingKind::Perpendicular,
                        });
                    }
                }
            }
            // Ray from the command's base point toward this acquired corner:
            // once the first point is placed, the cursor can lock onto the line
            // joining that base point and an existing corner — the direction
            // *between* them, not only the ortho/polar axes or the corner's own
            // edges. Grouped with the corner so it never self-intersects with
            // that corner's other rays (they meet only at the corner).
            if let Some(bp) = last_point {
                let d = tp - bp;
                let len2 = d.x * d.x + d.y * d.y;
                if len2 > 1e-24 {
                    let inv = 1.0 / len2.sqrt();
                    rays.push(Ray {
                        origin: bp,
                        dir: DVec3::new(d.x * inv, d.y * inv, 0.0),
                        group: gi,
                        kind: TrackingKind::Generic,
                    });
                }
            }
        }
        // Typed distance along an Extension/OTRACK ray creates a new point
        // that still knows the direction it came from. Offer exactly one
        // perpendicular ray through that new point for the following pick.
        if let Some((dir, origin)) = carried_perp {
            rays.push(Ray {
                origin,
                dir,
                group: self.tracking_points.len(),
                kind: TrackingKind::Perpendicular,
            });
        }

        // OTRACK rays come first; the auxiliary rays appended below (polar from
        // last_point, ortho axis from last_point) only participate in
        // intersection locking, never in single-ray fallback.
        let otrack_ray_count = rays.len();
        const POLAR_GROUP: usize = usize::MAX;
        const ORTHO_GROUP: usize = usize::MAX - 1;
        if let (Some(_), Some(lp)) = (polar_step_deg.filter(|s| *s > 1e-3), last_point) {
            for angle in ray_angles(lp) {
                let ar = angle.to_radians();
                rays.push(Ray {
                    origin: lp,
                    dir: ucs_x * ar.cos() + ucs_y * ar.sin(),
                    group: POLAR_GROUP,
                    kind: TrackingKind::Generic,
                });
            }
        }
        // Ortho axis rays from `last_point`, so a tracking ray crossing the
        // ortho axis locks on-axis (the useful corner-finding case). (#218)
        let ortho_lock = ortho && last_point.is_some();
        if let (true, Some(lp)) = (ortho_lock, last_point) {
            for &adeg in &[0.0_f64, 90.0] {
                let ar = adeg.to_radians();
                rays.push(Ray {
                    origin: lp,
                    dir: ucs_x * ar.cos() + ucs_y * ar.sin(),
                    group: ORTHO_GROUP,
                    kind: TrackingKind::Generic,
                });
            }
        }

        // ── Intersection lock — crossing of two vectors from distinct origins.
        let mut best_x: Option<(f32, OtrackHit)> = None;
        for i in 0..rays.len() {
            for j in (i + 1)..rays.len() {
                if rays[i].group == rays[j].group {
                    continue;
                }
                if required_crossing_ray.is_some_and(|(origin, dir)| {
                    !((rays[i].origin == origin && rays[i].dir == dir)
                        || (rays[j].origin == origin && rays[j].dir == dir))
                }) {
                    continue;
                }
                // Under an ortho lock only crossings that involve the ortho axis
                // are valid — every other crossing lies off it. (#218)
                if ortho_lock && rays[i].group != ORTHO_GROUP && rays[j].group != ORTHO_GROUP {
                    continue;
                }
                let Some(x) =
                    line_intersect_xy(rays[i].origin, rays[i].dir, rays[j].origin, rays[j].dir)
                else {
                    continue;
                };
                if required_crossing_ray.is_some_and(|(origin, dir)| {
                    let len2 = dir.x * dir.x + dir.y * dir.y;
                    let t = ((x.x - origin.x) * dir.x + (x.y - origin.y) * dir.y) / len2;
                    t < 0.05
                }) {
                    continue;
                }
                let sd = screen_dist(x);
                if sd < r {
                    let ranking_ray =
                        if rays[i].group != POLAR_GROUP && rays[i].group != ORTHO_GROUP {
                            &rays[i]
                        } else {
                            &rays[j]
                        };
                    let score = rank_ray(ranking_ray.origin, ranking_ray.dir, sd);
                    if !best_x.as_ref().is_none_or(|(bd, _)| score < *bd) {
                        continue;
                    }
                    // Report an acquired tracking ray (not an auxiliary
                    // last_point ray) as base/dir for typed-distance entry.
                    let (ot, other) =
                        if rays[i].group != POLAR_GROUP && rays[i].group != ORTHO_GROUP {
                            (&rays[i], &rays[j])
                        } else {
                            (&rays[j], &rays[i])
                        };
                    // Point each ray the way the crossing lies from its own
                    // origin, so the guide drawn for it runs through the lock
                    // rather than away from it.
                    let outward = |ray: &Ray| {
                        let t = (x.x - ray.origin.x) * ray.dir.x + (x.y - ray.origin.y) * ray.dir.y;
                        if t >= 0.0 {
                            ray.dir
                        } else {
                            -ray.dir
                        }
                    };
                    let dir_out = outward(ot);
                    best_x = Some((
                        score,
                        OtrackHit {
                            aligned: x,
                            dir: dir_out,
                            base: ot.origin,
                            // The vector the reported one crosses. Both are
                            // drawn, so the intersection reads as one. (#1313)
                            cross: Some((other.origin, outward(other))),
                            kind: ot.kind,
                        },
                    ));
                }
            }
        }
        if let Some((_, h)) = best_x {
            return Some(h);
        }
        if required_crossing_ray.is_some() {
            return None;
        }

        // With Ortho on and a base point, the axis is a hard lock: no single
        // tracking ray may pull the cursor off it. Only crossings with the
        // ortho axis (handled above) lock; otherwise defer to the caller's
        // ortho constraint. (#218)
        if ortho_lock {
            return None;
        }

        // ── Single-ray alignment (OTRACK rays only) ──
        let mut best: Option<(f32, OtrackHit)> = None;
        for ray in rays.iter().take(otrack_ray_count) {
            let t = (cursor_world.x - ray.origin.x) * ray.dir.x
                + (cursor_world.y - ray.origin.y) * ray.dir.y;
            let aligned = DVec3::new(
                ray.origin.x + ray.dir.x * t,
                ray.origin.y + ray.dir.y * t,
                ray.origin.z,
            );
            let sd = screen_dist(aligned);
            let score = rank_ray(ray.origin, ray.dir, sd);
            if sd < r && best.as_ref().is_none_or(|(bd, _)| score < *bd) {
                let dir_out = if t >= 0.0 { ray.dir } else { -ray.dir };
                best = Some((
                    score,
                    OtrackHit {
                        aligned,
                        dir: dir_out,
                        base: ray.origin,
                        // A single-ray alignment has no second vector.
                        cross: None,
                        kind: ray.kind,
                    },
                ));
            }
        }
        best.map(|(_, h)| h)
    }

    /// Carry the direction of a reference ray used by typed-distance entry
    /// into the next point, as its perpendicular construction direction.
    pub fn remember_distance_reference(&mut self, dir: DVec3) {
        let planar = DVec3::new(dir.x, dir.y, 0.0);
        self.post_distance_perp_dir = planar
            .try_normalize()
            .map(|unit| DVec3::new(-unit.y, unit.x, 0.0));
    }

    /// Clear all acquired tracking points (e.g. when command ends).
    pub fn clear_tracking(&mut self) {
        self.tracking_points.clear();
        self.tracking_dirs.clear();
        self.tracking_perp_dirs.clear();
        self.tracking_temp.clear();
        self.tracking_evicted = None;
        self.post_distance_perp_dir = None;
        self.parallel_ref = None;
        self.parallel_dwell = None;
        self.apparent_ref = None;
        self.last_snap_world = None;
        self.dwell_since = None;
        self.dwell_acquired = false;
        self.dwell_observations = 0;
        self.centre_cue = None;
    }

    /// Parallel snap acquisition. When the Parallel object snap is on, hovering
    /// a line (or polyline segment) for a short dwell acquires it as the parallel
    /// reference (its direction + a point on it, which marks it on screen); the
    /// reference persists once the cursor moves off so the user can then draw
    /// parallel to it. Dwelling on the SAME reference line again removes it
    /// (toggle). Curves (circle/arc/ellipse) are ignored — "parallel to a curve"
    /// is undefined. Call on every viewport move. (#277)
    pub fn update_parallel<W: WireSource + ?Sized>(
        &mut self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        now: Instant,
    ) {
        if !(self.snap_enabled && self.is_on(SnapType::Parallel)) {
            self.parallel_ref = None;
            self.parallel_dwell = None;
            return;
        }
        const PAR_DWELL_MS: u128 = 150;
        let parallel = |a: DVec3, b: DVec3| (a.x * b.x + a.y * b.y).abs() > 0.9998;
        let Some((dir, pt)) = nearest_segment(
            cursor_world,
            wires,
            view_rot,
            eye,
            bounds,
            self.osnap_radius_px,
        ) else {
            // Off all lines: drop the in-progress candidate, keep the reference.
            self.parallel_dwell = None;
            return;
        };
        // Restart the dwell when the hovered line changes (different direction,
        // or a parallel line far from the candidate's point on screen).
        let same_candidate = self.parallel_dwell.is_some_and(|(cd, cp, _, _)| {
            parallel(cd, dir)
                && screen_perp_dist(pt, cp, cd, view_rot, eye, bounds) < self.osnap_radius_px
        });
        match self.parallel_dwell {
            Some((cd, cp, since, fired)) if same_candidate => {
                if !fired && now.duration_since(since).as_millis() >= PAR_DWELL_MS {
                    // Dwelt long enough: acquire this line, or remove it if it is
                    // already the reference (hovering it a second time toggles).
                    let is_ref = self.parallel_ref.is_some_and(|(rd, rp)| {
                        parallel(rd, dir)
                            && screen_perp_dist(pt, rp, rd, view_rot, eye, bounds)
                                < self.osnap_radius_px
                    });
                    self.parallel_ref = if is_ref { None } else { Some((dir, pt)) };
                    self.parallel_dwell = Some((cd, cp, since, true));
                }
            }
            _ => self.parallel_dwell = Some((dir, pt, now, false)),
        }
    }

    /// Extended Apparent Intersection acquisition: with Apparent
    /// Intersection on, the first line the cursor passes over becomes
    /// [`Self::apparent_ref`]. Call on every viewport move. (#5311)
    pub fn update_apparent_ref<W: WireSource + ?Sized>(
        &mut self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) {
        if !(self.snap_enabled && self.is_on(SnapType::ApparentIntersection)) {
            self.apparent_ref = None;
            return;
        }
        if self.apparent_ref.is_none() {
            self.apparent_ref = nearest_segment(
                cursor_world,
                wires,
                view_rot,
                eye,
                bounds,
                self.osnap_radius_px,
            );
        }
    }

    /// Extended Apparent Intersection: with the cursor on a line other than
    /// [`Self::apparent_ref`], the point where the two lines would cross on
    /// screen if both were extended, taken on the hovered line. (#5311)
    pub fn extended_apparent_snap<W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        wires: &W,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<SnapResult> {
        if !(self.snap_enabled && self.is_on(SnapType::ApparentIntersection)) {
            return None;
        }
        let (ref_dir, ref_pt) = self.apparent_ref?;
        let (dir, pt) = nearest_segment(
            cursor_world,
            wires,
            view_rot,
            eye,
            bounds,
            self.osnap_radius_px,
        )?;
        // Both lines as the view shows them, in f64 so the snapped point is
        // exact: the view's screen axes are the first two rows of its matrix
        // (a perspective view's divide is left out, as it bends no line).
        let m = view_rot.as_dmat4();
        let (rx, ry) = (m.row(0).truncate(), m.row(1).truncate());
        let flat = |v: DVec3| glam::DVec2::new(rx.dot(v), ry.dot(v));
        let (a0, ad) = (flat(ref_pt), flat(ref_dir));
        let (b0, bd) = (flat(pt), flat(dir));
        let denom = bd.perp_dot(ad);
        // Parallel on screen, the same line under the cursor again, or a
        // line seen end-on.
        if !(denom.abs() > 1e-6 * ad.length() * bd.length()) {
            return None;
        }
        let world = pt + dir * ((a0 - b0).perp_dot(ad) / denom);
        let screen = world_to_screen(world, view_rot, eye, bounds);
        if !self.snap_in_bounds(screen, bounds) {
            return None;
        }
        Some(SnapResult {
            world,
            screen,
            snap_type: SnapType::ApparentIntersection,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        })
    }

    /// Parallel lock: if the cursor's direction from `base` runs parallel to the
    /// acquired reference, snap the point onto the line through `base` parallel
    /// to the reference (locking when the cursor sits within the snap aperture
    /// of that line). Independent of OTRACK. (#277)
    pub fn parallel_snap(
        &self,
        cursor_world: DVec3,
        base: Option<DVec3>,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> Option<SnapResult> {
        if !(self.snap_enabled && self.is_on(SnapType::Parallel)) {
            return None;
        }
        let (dir, _) = self.parallel_ref?;
        let base = base?;
        let d = cursor_world - base;
        // Need a bit of travel from the base, and the cursor must be pulling
        // roughly along the reference (not backward-only noise near the base).
        if (d.x * d.x + d.y * d.y).sqrt() < self.grid_spacing as f64 * 0.01 {
            return None;
        }
        let t = d.x * dir.x + d.y * dir.y;
        let locked = base + dir * t;
        let sl = world_to_screen(locked, view_rot, eye, bounds);
        let sc = world_to_screen(cursor_world, view_rot, eye, bounds);
        if dist2(sl, sc) > self.osnap_radius_px * self.osnap_radius_px {
            return None; // cursor not near the parallel line — don't lock
        }
        Some(SnapResult {
            world: locked,
            screen: sl,
            snap_type: SnapType::Parallel,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        })
    }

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
            override_saved: None,
            osnap_z_plane: None,
            tangent_lines: true,
            deferred_tangent: self.deferred_tangent,
            deferred_perpendicular: self.deferred_perpendicular,
            cycle: self.cycle.clone(),
        };
        // Grid is disabled here, so the grid basis is irrelevant.
        tmp.snap(
            cursor_world,
            cursor_screen,
            wires,
            view_rot,
            eye,
            bounds,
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

    /// Whether a point picked now may be a deferred TAN or PER: the step takes
    /// one, the mode is on and there is no drawing base yet. LINE also supports
    /// a fixed first point through running Nearest, so with Nearest on an
    /// ordinary click there is not turned into a deferred constraint. A
    /// one-shot TAN/PER override disables Nearest for that pick, and commands
    /// that explicitly consume tangent references keep their behavior.
    pub fn offers_deferred(&self) -> bool {
        self.snap_enabled
            && self.from_point.is_none()
            && !(self.deferred_perpendicular && self.is_on(SnapType::Nearest))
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
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        previous: Option<SnapResult>,
    ) -> Option<SnapResult> {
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
            if !(d2 < radius2) || self.skipped_in_cycle(world, SnapType::Nearest) {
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
                if !(d2 < radius2) || self.skipped_in_cycle(world, snap_type) {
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
        // 3D hints run on the separate 3D master + mode set; everything else
        // stays on the 2D master + mode set.
        let hint_on = |hint: SnapHint| {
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
        };
        if let Some(points) = wires.snap_points() {
            for point_ref in points {
                let Some(wire) = wires.source_wire(point_ref.wire) else {
                    continue;
                };
                let Some((world, hint)) = wire.snap_point_at(point_ref.index as usize) else {
                    continue;
                };
                if let Some(snap_type) = hint_on(hint) {
                    visit(world, snap_type, wire_source(wire));
                }
            }
        } else {
            for wire in fallback() {
                let src = wire_source(wire);
                for (world, hint) in wire.iter_snap_points() {
                    if let Some(snap_type) = hint_on(hint) {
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
    ) -> Option<SnapResult> {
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

    #[allow(clippy::too_many_arguments)]
    fn evaluate_snap<'w, W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &'w W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(DVec3, DVec3)>,
        additional_construction_rays: &[(DVec3, DVec3)],
        previous: Option<SnapResult>,
        intersection_only: bool,
        prepared: &mut Vec<Option<PreparedPlanCurves<'w>>>,
    ) -> Option<SnapResult> {
        // A Perpendicular asked for by name (`PER` typed or picked from the
        // snap menu) answers for the object under the cursor; see
        // `requested`. Every other case evaluates exactly as before.
        if !intersection_only {
            if let Some(hit) = self.requested_perpendicular(
                cursor_world,
                cursor_screen,
                wires,
                view_rot,
                eye,
                bounds,
                previous,
            ) {
                return Some(hit);
            }
        }
        // Object-snap selection is priority-then-distance, NOT nearest-wins.
        // "Continuous" snaps (Nearest, Perpendicular, …) sit on the geometry
        // and are therefore almost always closer to the cursor than a discrete
        // Endpoint/Midpoint/Center, so a pure-distance pick would let them mask
        // every other enabled snap. Instead a higher-priority snap inside the
        // snap circle wins even when a lower-priority one is closer; distance
        // only breaks ties within the same priority. See #118.
        let radius2 = self.osnap_radius_px * self.osnap_radius_px;
        let mut best: Option<SnapResult> = None;
        let mut best_rank = u8::MAX;
        let mut best_sub = u8::MAX;
        let mut best_d2 = f32::MAX;

        // Reject candidates projecting outside the pane rectangle. The GPU
        // scissors viewport content to exactly `bounds`, but the hit-test wire
        // set reaches past it (the cull keeps a margin and lines run beyond the
        // rect), so without this a snap could land on geometry clipped out of
        // the viewport. `bounds` is the full canvas in model space, so this is a
        // no-op there.
        let in_bounds = |s| self.snap_in_bounds(s, bounds);

        // ── Grid snap — a SEPARATE system from object snap ───────────────────
        // Grid snap has its own toggle (`grid_snap_on`) and is independent of
        // the object-snap master (`snap_enabled`) and the object-snap mode set.
        // Object snaps therefore NEVER catch grid points; only when grid snap is
        // on can a grid corner be picked. It is evaluated first and at the
        // lowest priority, so any object snap inside the aperture overrides it.
        // Unlike object snap, grid snap LOCKS: like AutoCAD SNAP, every point
        // rounds to the grid — it is not gated by the aperture. (Gating it
        // would break as soon as the fixed SNAPUNIT spacing differs from the
        // adaptive visible-grid step on screen.)
        if !intersection_only && self.grid_snap_on {
            let sx = self.snap_spacing_x as f64;
            let sy = self.snap_spacing_y as f64;
            // Z has no independent spacing in the dialog; follow X.
            let sz = sx;
            if sx.abs() > 1e-9 && sy.abs() > 1e-9 && sz.abs() > 1e-9 {
                // Round in the UCS grid frame, then map back to world.
                let (ax, ay, az) = grid_axes;
                let ax = ax.normalize_or(Vec3::X).as_dvec3();
                let ay = ay.normalize_or(Vec3::Y).as_dvec3();
                let az = az.normalize_or(Vec3::Z).as_dvec3();
                let origin = grid_origin.as_dvec3();
                let rel = cursor_world - origin;
                // The isometric pairs are oblique, so dot products alone are
                // not coordinates. Invert their 2×2 Gram matrix before rounding.
                let aa = ax.dot(ax);
                let ab = ax.dot(ay);
                let bb = ay.dot(ay);
                let det = aa * bb - ab * ab;
                let (ux, uy) = if det.abs() > 1e-9 {
                    let ra = rel.dot(ax);
                    let rb = rel.dot(ay);
                    ((ra * bb - rb * ab) / det, (rb * aa - ra * ab) / det)
                } else {
                    (rel.dot(ax), rel.dot(ay))
                };
                let ux = (ux / sx).round() * sx;
                let uy = (uy / sy).round() * sy;
                let uz = (rel.dot(az) / sz).round() * sz;
                let gp = origin + ax * ux + ay * uy + az * uz;
                let screen = world_to_screen(gp, view_rot, eye, bounds);
                let d2 = dist2(screen, cursor_screen);
                // Lock, don't magnet: any in-pane grid point stands, so the
                // cursor jumps grid-to-grid even when the SNAPUNIT spacing
                // is far from the adaptive visible-grid step.
                if in_bounds(screen) {
                    best = Some(SnapResult {
                        world: gp,
                        screen,
                        snap_type: SnapType::Grid,
                        tangent_obj: None,
                        deferred: None,
                        extension_base: None,
                        extension_base2: None,
                        extension_origin: None,
                        extension_dir: None,
                        viewport: None,
                        source: None,
                        secondary_source: None,
                        model_point: None,
                    });
                    best_rank = snap_tier(SnapType::Grid);
                    best_sub = snap_priority(SnapType::Grid);
                    best_d2 = d2;
                }
            }
        }

        // The 2D object-snap master gates the 2D passes below. With it off,
        // the grid result (if any) and the independent 3D system still stand.
        // (`try_pt` drops 2D candidates itself when the master is off.)
        if !self.snap_enabled && !self.snap3d_enabled {
            return best;
        }

        // World-space snap radius — derived from the view scale so wires whose
        // entire extent is clearly outside the snap circle can be skipped cheaply
        // before projecting any of their vertices to screen space.
        // Each XY column gives the screen-space length of one world axis.
        // Use both screen components so twisted plan views keep the same aperture.
        let world_snap_r = {
            let x_scale = (view_rot.x_axis.x * bounds.width)
                .hypot(view_rot.x_axis.y * bounds.height) * 0.5;
            let y_scale = (view_rot.y_axis.x * bounds.width)
                .hypot(view_rot.y_axis.y * bounds.height) * 0.5;
            let scale = x_scale.min(y_scale);
            if scale > 1e-6 {
                self.osnap_radius_px / scale
            } else {
                f32::MAX
            }
        };
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;

        // Returns false when the wire's AABB does not overlap the snap circle —
        // safe to skip all vertex work for this wire.
        // UNBOUNDED_AABB (±infinity) passes through automatically without a
        // special-case branch because the arithmetic is exact for infinities.
        let wire_in_range = |wire: &WireModel| -> bool {
            // In a tilted or perspective view `cursor_world` lies on the active
            // construction plane, while the visible vertex may be anywhere on
            // the same view ray. A world-XY AABB comparison can therefore reject
            // a 3-D solid corner that is directly under the cursor. The scene's
            // screen-space interaction index already performs the broad phase
            // for those views; small unindexed drawings are cheap enough to let
            // the exact screen-aperture checks below decide.
            if !flat_ortho {
                return true;
            }
            // The AABB is stored in f32, so at UTM-scale coordinates each bound
            // is quantized by up to ~1 ulp (≈ coord × 2⁻²³ ≈ 0.7 m at 5.7e6).
            // When zoomed in hard the snap radius shrinks below that, so the
            // raw f32 bound can wrongly exclude a wire the cursor is on. Pad the
            // test by the bound's own quantization so the cull never rejects a
            // genuinely in-range wire (it only ever over-includes, which the
            // per-vertex screen test below then rejects precisely).
            let mag = wire.aabb.iter().fold(0.0f32, |m, c| m.max(c.abs()));
            let pad = (mag * f32::EPSILON * 2.0) as f64;
            let r = world_snap_r as f64 + pad;
            cursor_world.x + r >= wire.aabb[0] as f64
                && cursor_world.x - r <= wire.aabb[2] as f64
                && cursor_world.y + r >= wire.aabb[1] as f64
                && cursor_world.y - r <= wire.aabb[3] as f64
        };

        // The per-wire snaps below skip out-of-aperture wires via `wire_in_range`,
        // so they stay O(n) and snap at any zoom. Intersection / ApparentIntersection
        // instead compare pairs of in-range segments — O(k²) — which hangs when the
        // aperture spans the whole drawing. Count the in-range wires once and gate
        // only those pairwise passes; the single-wire snaps always run.
        // Intersection / ApparentIntersection compare every in-range segment
        // against every other — O(total in-range segments²). Gate on the
        // in-range *point* (≈ segment) count, not the wire count: a handful of
        // curved wires, each hundreds of tessellated points, blows the
        // quadratic up even though the wire count looks modest. (A dense survey
        // cursor cell held ~1k wires / ~240k points → 15 s pre-gate.)
        const MAX_PAIRWISE_POINTS: usize = 3_000;
        let mut in_range_pts = 0usize;
        let mut in_range_wires = InRangeWires::new();
        // The wires the pairwise passes compare: only drawn segments or
        // analytic curves can cross another wire. A fill-only or snap-carrier
        // wire has no finite box, so it is in range everywhere; hundreds of
        // thousands of them made those passes quadratic and froze (#1952).
        let can_cross = |w: &WireModel| w.points.len() >= 2 || !w.tangent_geoms.is_empty();
        // A circle's box holds its centre, so a huge circle whose curve runs far
        // outside the aperture is still "in range". It cannot cross anything
        // here, and its thousands of tessellated points closed the pairwise
        // gate below for every other wire in the drawing (#3858).
        let curve_far_from_cursor = |w: &WireModel| {
            flat_ortho
                && !w.tangent_geoms.is_empty()
                && w.tangent_geoms.iter().all(|geom| {
                    let (center, radius) = match *geom {
                        TangentGeom::Circle { center, radius } => {
                            (DVec3::from(center.map(f64::from)), radius as f64)
                        }
                        TangentGeom::PlanarCircle {
                            center,
                            axis_x,
                            axis_y,
                            radius,
                        }
                        | TangentGeom::Arc {
                            center,
                            axis_x,
                            axis_y,
                            radius,
                            ..
                        } => {
                            let normal = DVec3::from(axis_x).cross(DVec3::from(axis_y));
                            if normal.x.abs() > 1e-9 || normal.y.abs() > 1e-9 {
                                return false;
                            }
                            (DVec3::from(center), radius)
                        }
                        _ => return false,
                    };
                    let ring = (cursor_world.truncate().distance(center.truncate()) - radius.abs())
                        .abs();
                    let pad = (center.x.abs().max(center.y.abs()) + radius.abs()) * 1e-9;
                    ring.is_finite() && ring > 2.0 * world_snap_r as f64 + pad
                })
        };
        let mut pairwise_wires: Vec<&WireModel> = Vec::new();
        // POINT wires offer only their Node; their glyph strokes stay out of
        // every geometric snap below.
        let mut in_range_nodes: Vec<&WireModel> = Vec::new();
        let unindexed = wires.segments().is_none();
        if unindexed {
            for w in wires.iter() {
                if w.is_node_marker() {
                    if wire_in_range(w) {
                        in_range_nodes.push(w);
                    }
                } else if !w.is_display_only() && wire_in_range(w) {
                    if can_cross(w) && !curve_far_from_cursor(w) {
                        // At least one unit each: a pair costs work even
                        // when neither wire carries points.
                        in_range_pts += w.points.len().max(1);
                        pairwise_wires.push(w);
                    }
                    in_range_wires.push(w);
                }
            }
        }
        if intersection_only {
            let within_budget = if let Some(segments) = wires.segments() {
                wires.len() <= LIVE_INTERSECTION_MAX_WIRES
                    && live_intersection_fits(wires.iter(), Some(segments.len()))
            } else {
                pairwise_wires.len() <= LIVE_INTERSECTION_MAX_WIRES
                    && live_intersection_fits(pairwise_wires.iter().copied(), None)
            };
            if !within_budget {
                return None;
            }
        }
        let allow_unindexed_pairwise = in_range_pts <= MAX_PAIRWISE_POINTS;
        let local_segments = indexed_segments(wires);

        // Early out: if no unindexed wires overlap the cursor aperture and
        // no persistent tracking points exist, discrete/continuous object snaps
        // cannot hit anything. Avoid running all subsequent pass setups and loops.
        if unindexed
            && in_range_wires.is_empty()
            && in_range_nodes.is_empty()
            && self.tracking_points.is_empty()
        {
            return best;
        }

        // A sweep that has already projected a candidate (for its aperture
        // gate) stashes that bit-identical `screen` here so `try_pt` reuses it
        // instead of recomputing `world_to_screen`. The slot is consumed by
        // every `try_pt` call, so it can never go stale.
        let pre_screen = std::cell::Cell::new(None::<Point>);
        // A candidate counts as retained only after passing this frame's
        // bounds, enabled-mode and snap-aperture tests.
        let retained = std::cell::Cell::new(None::<(SnapResult, f32)>);

        let mut try_pt = |world: glam::DVec3,
                          snap_type: SnapType,
                          src: Option<DimensionAssociationSource>,
                          secondary: Option<DimensionAssociationSource>| {
            let cached = pre_screen.take();
            // Masters are per-system: 2D candidates need the 2D master, 3D
            // solid candidates answer only to the F4 master.
            if !snap_type.is_3d() && !self.snap_enabled {
                return;
            }
            let screen = match cached {
                Some(s) => s,
                None => world_to_screen(world, view_rot, eye, bounds),
            };
            if !in_bounds(screen) {
                return;
            }
            let d2 = dist2(screen, cursor_screen);
            // `!(d2 < radius2)` (not `d2 >= radius2`) so a NaN distance from
            // degenerate geometry is rejected: with priority selection a NaN
            // would otherwise pass the gate and be chosen on rank alone,
            // feeding a NaN snap point to the renderer. (#118)
            if !(d2 < radius2) || self.skipped_in_cycle(world, snap_type) {
                return;
            }
            let (tier, sub) = (snap_tier(snap_type), snap_priority(snap_type));
            // The sheet's corner has no object to name: it does not take the
            // place of an object's point that lies on it.
            if previous.is_some_and(|old| same_discrete_snap(old, world, snap_type))
                && (src.is_some() || retained.get().is_none())
            {
                retained.set(Some((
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
                        secondary_source: secondary,
                        model_point: None,
                    },
                    d2,
                )));
            }
            // Coincident 3D features share pixels (top and bottom face
            // centres coincide in plan view): break exact ties by eye depth
            // so the nearer one wins instead of whichever was evaluated
            // first. 2D geometry is coplanar, so this never triggers there.
            let depth_tie = snap_type.is_3d()
                && tier == best_rank
                && (d2 - best_d2).abs() <= 1e-4
                && sub == best_sub
                && best.is_some_and(|prev| {
                    (world - eye).length_squared() < (prev.world - eye).length_squared()
                });
            if depth_tie || snap_better(tier, d2, sub, (best_rank, best_d2, best_sub)) {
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
                    secondary_source: secondary,
                    model_point: None,
                });
            }
        };

        // ── Pre-baked hints, Endpoint, Midpoint ────────────────────────────
        if !intersection_only {
            self.for_each_discrete_feature(
                wires,
                || in_range_wires.iter().chain(in_range_nodes.iter().copied()),
                |world, snap_type, src| try_pt(world, snap_type, src, None),
            );
        }

        // ── Nearest — closest point on any segment (clamped) ──────────────
        // A curved wire's point comes from its exact geometry, not from the
        // chord under the cursor, which sits inside a wide arc (#3700).
        if !intersection_only && self.is_on(SnapType::Nearest) {
            if let Some(segments) = &local_segments {
                let mut exact: HashMap<u32, bool> = HashMap::default();
                for seg in segments {
                    let wire = wires.source_wire(seg.wire);
                    let handled = *exact.entry(seg.wire).or_insert_with(|| {
                        let Some(point) = wire.and_then(|w| exact_nearest(w, cursor_world))
                        else {
                            return false;
                        };
                        try_pt(point, SnapType::Nearest, wire.and_then(wire_source), None);
                        true
                    });
                    if handled {
                        continue;
                    }
                    try_pt(
                        nearest_on_segment(cursor_world, seg.a, seg.b),
                        SnapType::Nearest,
                        wire.and_then(wire_source),
                        None,
                    );
                }
            } else {
                for wire in in_range_wires.iter() {
                    let src = wire_source(wire);
                    if let Some(point) = exact_nearest(wire, cursor_world) {
                        try_pt(point, SnapType::Nearest, src, None);
                        continue;
                    }
                    for i in 0..wire.points.len().saturating_sub(1) {
                        let p =
                            nearest_on_segment(cursor_world, wp_f64(wire, i), wp_f64(wire, i + 1));
                        try_pt(p, SnapType::Nearest, src, None);
                    }
                }
            }
        }

        // ── Perpendicular — foot of perpendicular from the drawing base ──
        // Perpendicular requires a drawing base: no base, no feet. (#716)
        if !intersection_only && self.is_on(SnapType::Perpendicular) {
            if let Some(q) = self.from_point {
                if let Some(segments) = &local_segments {
                    // A curved wire's feet come from its exact geometry once,
                    // not from each chord of the tessellation. (#1495)
                    let mut exact: HashMap<u32, bool> = HashMap::default();
                    for seg in segments {
                        let wire = wires.source_wire(seg.wire);
                        let handled = *exact.entry(seg.wire).or_insert_with(|| {
                            let Some(feet) = wire.and_then(|w| exact_perpendicular_feet(w, q))
                            else {
                                return false;
                            };
                            for foot in feet {
                                try_pt(
                                    foot,
                                    SnapType::Perpendicular,
                                    wire.and_then(wire_source),
                                    None,
                                );
                            }
                            true
                        });
                        if handled {
                            continue;
                        }
                        if let Some(foot) = perp_foot(q, seg.a, seg.b) {
                            try_pt(
                                foot,
                                SnapType::Perpendicular,
                                wires.source_wire(seg.wire).and_then(wire_source),
                                None,
                            );
                        }
                    }
                } else {
                    for wire in in_range_wires.iter() {
                        let src = wire_source(wire);
                        if let Some(feet) = exact_perpendicular_feet(wire, q) {
                            for foot in feet {
                                try_pt(foot, SnapType::Perpendicular, src, None);
                            }
                            continue;
                        }
                        for i in 0..wire.points.len().saturating_sub(1) {
                            if let Some(foot) = perp_foot(q, wp_f64(wire, i), wp_f64(wire, i + 1)) {
                                try_pt(foot, SnapType::Perpendicular, src, None);
                            }
                        }
                    }
                }
            }
        }

        let mut try_ray_intersections = |origin: glam::DVec3, through: glam::DVec3| {
            if (through - origin).length_squared() <= 1e-18 {
                return;
            }
            // A curved wire meets the ray where its exact curve does, not
            // where a chord of its tessellation does (#4847); `None` leaves a
            // straight wire to its segments, which are exact already.
            let exact_ray = |wire: &WireModel| {
                let points = exact_ray_intersections(wire, origin, through)?;
                Some(
                    points
                        .into_iter()
                        .filter(|point| (*point - origin).length_squared() > 1e-18)
                        .collect::<Vec<_>>(),
                )
            };
            if let Some(segments) = &local_segments {
                let mut solved: HashMap<usize, bool> = HashMap::default();
                for segment in segments {
                    if let Some(wire) = wires.source_wire(segment.wire) {
                        let key = wire as *const WireModel as usize;
                        let exact = match solved.get(&key) {
                            Some(&exact) => exact,
                            None => {
                                let points = exact_ray(wire);
                                let exact = points.is_some();
                                for point in points.into_iter().flatten() {
                                    try_pt(point, SnapType::Intersection, wire_source(wire), None);
                                }
                                solved.insert(key, exact);
                                exact
                            }
                        };
                        if exact {
                            continue;
                        }
                    }
                    if let Some(point) =
                        ray_segment_intersect_3d(origin, through, segment.a, segment.b)
                    {
                        if (point - origin).length_squared() > 1e-18 {
                            try_pt(
                                point,
                                SnapType::Intersection,
                                wires.source_wire(segment.wire).and_then(wire_source),
                                None,
                            );
                        }
                    }
                }
            } else {
                for wire in in_range_wires.iter() {
                    if let Some(points) = exact_ray(wire) {
                        for point in points {
                            try_pt(point, SnapType::Intersection, wire_source(wire), None);
                        }
                        continue;
                    }
                    let src = wire_source(wire);
                    for index in 0..wire.points.len().saturating_sub(1) {
                        if let Some(point) = ray_segment_intersect_3d(
                            origin,
                            through,
                            wp_f64(wire, index),
                            wp_f64(wire, index + 1),
                        ) {
                            if (point - origin).length_squared() > 1e-18 {
                                try_pt(point, SnapType::Intersection, src, None);
                            }
                        }
                    }
                }
            }
        };
        // Check engaged extension tracking rays against nearby real geometry.
        // OTRACK can align the cursor to an acquired segment extension even when
        // Extension OSNAP itself is not the current snap result. Allow Intersection
        // to stop that active extension ray where it crosses drawing geometry.
        if !intersection_only && self.is_on(SnapType::Intersection) && self.otrack_enabled {
            for (&origin, dirs) in self.tracking_points.iter().zip(&self.tracking_dirs) {
                for &dir in dirs {
                    // Only test the extension ray while the cursor is actually
                    // engaged with it, so Intersection does not become Nearest.
                    if extension_snap(
                        cursor_world,
                        origin,
                        dir,
                        view_rot,
                        eye,
                        bounds,
                        self.osnap_radius_px,
                    )
                    .is_some()
                    {
                        try_ray_intersections(origin, origin + dir);
                    }
                }
            }
        }
        if !intersection_only && self.is_on(SnapType::Intersection) {
            if let Some((origin, through)) = construction_ray {
                try_ray_intersections(origin, through);
            }
            for &(origin, through) in additional_construction_rays {
                try_ray_intersections(origin, through);
            }
        }

        // Check engaged perpendicular tracking rays against nearby geometry.
        if !intersection_only
            && self.is_on(SnapType::Intersection)
            && self.otrack_enabled
            && self.is_on(SnapType::Perpendicular)
        {
            for (gi, &origin) in self.tracking_points.iter().enumerate() {
                let Some(perp_dirs) = self.tracking_perp_dirs.get(gi) else {
                    continue;
                };

                for &dir in perp_dirs {
                    let rel = cursor_world - origin;
                    let t = rel.x * dir.x + rel.y * dir.y;
                    let aligned =
                        glam::DVec3::new(origin.x + dir.x * t, origin.y + dir.y * t, origin.z);
                    let aligned_screen = world_to_screen(aligned, view_rot, eye, bounds);
                    if dist2(aligned_screen, cursor_screen) > radius2 {
                        continue;
                    }
                    let dir_to_cursor = if t >= 0.0 { dir } else { -dir };
                    try_ray_intersections(origin, origin + dir_to_cursor);
                }
            }
        }
        drop(try_ray_intersections);

        // ── Intersection — segment-segment intersections (pairwise, gated) ──
        if self.is_on(SnapType::Intersection) {
            // A whole-wire query (e.g. the grip reference plus the drawing)
            // can include entire survey contours for a tiny cursor aperture.
            // Above the pairwise limit, feed just the local segments to the
            // bounded sweep. Keep the original sources for both associations.
            let aperture = if unindexed && allow_unindexed_pairwise {
                None
            } else {
                plan_intersection_radius(
                    view_rot, eye, bounds, cursor_world, cursor_screen, self.osnap_radius_px,
                )
            };
            let fallback = if allow_unindexed_pairwise {
                None
            } else {
                aperture.and_then(|radius| {
                    plan_intersection_segments(
                        &pairwise_wires, cursor_world, radius, MAX_PAIRWISE_POINTS,
                    )
                })
            };
            // Unindexed fallback: also test non-adjacent segments belonging to the
            // same wire. A polyline is one entity but its own segments may cross.
            if unindexed && allow_unindexed_pairwise {
                for &wire in &pairwise_wires {
                    let src = wire_source(wire);
                    let segment_count = wire.points.len().saturating_sub(1);

                    for ai in 0..segment_count {
                        let a0 = wp_f64(wire, ai);
                        let a1 = wp_f64(wire, ai + 1);

                        let a_min_x = a0.x.min(a1.x);
                        let a_max_x = a0.x.max(a1.x);
                        let a_min_y = a0.y.min(a1.y);
                        let a_max_y = a0.y.max(a1.y);

                        for bi in (ai + 1)..segment_count {
                            let b0 = wp_f64(wire, bi);
                            let b1 = wp_f64(wire, bi + 1);

                            // Consecutive polyline segments meet at a normal vertex.
                            // That is already an Endpoint snap, not a self-intersection.
                            if segments_share_endpoint(a0, a1, b0, b1) {
                                continue;
                            }

                            // Cheap AABB rejection before the exact 3-D intersection.
                            if a_max_x < b0.x.min(b1.x)
                                || a_min_x > b0.x.max(b1.x)
                                || a_max_y < b0.y.min(b1.y)
                                || a_min_y > b0.y.max(b1.y)
                            {
                                continue;
                            }

                            if let Some(pt) = seg_intersect_3d(a0, a1, b0, b1) {
                                try_pt(pt, SnapType::Intersection, src, None);
                            }
                        }
                    }
                }
            }
            let segments = local_segments
                .as_ref()
                .or_else(|| fallback.as_ref().map(|(_, segs)| segs));
            if let Some(segments) = segments {
                let local_wires = match &fallback {
                    Some((near, _)) => near.as_slice(),
                    None => &wires
                        .iter()
                        .filter(|wire| {
                            can_cross(wire) && wire_in_range(wire) && !curve_far_from_cursor(wire)
                        })
                        .collect::<Vec<_>>(),
                };
                let source = |slot: u32| match &fallback {
                    Some((near, _)) => near.get(slot as usize).copied(),
                    None => wires.source_wire(slot),
                };
                // The indexed segment sweep below already handles line-line
                // intersections. Exact curve solving is needed only when at
                // least one wire carries analytic curved geometry; testing
                // every pair here made a large, mostly-linear drawing pay
                // O(n²) curve-conversion work on every snap evaluation.
                let aabbs_overlap = |a: &WireModel, b: &WireModel| {
                    // Bounds are stored as f32 while exact curve evaluation
                    // uses f64. Expand by their quantization error so a pair
                    // at large drawing coordinates is never rejected merely
                    // because its bounds rounded inward.
                    let magnitude = a
                        .aabb
                        .iter()
                        .chain(b.aabb.iter())
                        .fold(0.0f32, |m, bound| m.max(bound.abs()));
                    let pad = (magnitude * f32::EPSILON * 2.0) as f64;
                    a.aabb[0] as f64 <= b.aabb[2] as f64 + pad
                        && a.aabb[2] as f64 + pad >= b.aabb[0] as f64
                        && a.aabb[1] as f64 <= b.aabb[3] as f64 + pad
                        && a.aabb[3] as f64 + pad >= b.aabb[1] as f64
                };
                let mut resolved_pairs = rustc_hash::FxHashSet::default();
                let pair_key = |a: &WireModel, b: &WireModel| {
                    let a = a as *const WireModel as usize;
                    let b = b as *const WireModel as usize;
                    (a.min(b), a.max(b))
                };
                let mut curve_work = 0usize;
                // A long survey polyline can carry a line descriptor for
                // every edge. Inspect those once, not once per curved neighbour.
                let curved: Vec<_> = local_wires.iter().map(|w| has_exact_curve(w)).collect();
                'exact_curves: for (idx, &wire_i) in local_wires.iter().enumerate() {
                    if !curved[idx] {
                        continue;
                    }
                    let plan = aperture.and_then(|radius| {
                        let plane = wire_plane(wire_i)?;
                        if plane.normal.abs() != DVec3::Z {
                            return None;
                        }
                        prepared.resize_with(local_wires.len(), || None);
                        let frame = WirePlane {
                            origin: cursor_world.with_z(plane.origin.z),
                            axis_x: DVec3::X,
                            axis_y: DVec3::Y,
                            normal: DVec3::Z,
                        };
                        Some((frame, radius))
                    });
                    for (other_idx, &wire_j) in local_wires.iter().enumerate() {
                        // A curved wire is compared against every later wire,
                        // plus earlier straight wires. Curved/curved pairs are
                        // handled by their earlier member and are not repeated.
                        if other_idx == idx
                            || (other_idx < idx && curved[other_idx])
                            || !aabbs_overlap(wire_i, wire_j)
                        {
                            continue;
                        }
                        curve_work += 1;
                        if curve_work > MAX_INDEXED_PAIRWISE_WORK {
                            break 'exact_curves;
                        }
                        let crossings = if let Some((frame, radius)) = &plan {
                            for (slot, wire) in [(idx, wire_i), (other_idx, wire_j)] {
                                prepare_plan_curves(&mut prepared[slot], wire, frame, *radius);
                            }
                            let curves = |index: usize| prepared[index].as_ref()?.curves.as_deref();
                            curves(idx).zip(curves(other_idx)).map(|(a, b)| {
                                intersect_curves_in_frame(frame, a, b)
                            })
                        } else {
                            exact_curve_intersections(wire_i, wire_j)
                        };
                        if let Some(points) = crossings {
                            // Two wires meet here; attribute the feature to the
                            // first. Association resolution requires both source paths.
                            let src = wire_source(wire_i);
                            for point in points {
                                try_pt(point, SnapType::Intersection, src, wire_source(wire_j));
                            }
                            resolved_pairs.insert(pair_key(wire_i, wire_j));
                        }
                    }
                }

                // Exact cursor-local sweep: never discard a valid intersection
                // in dense geometry. Min-X ordering plus Y overlap avoids
                // comparing segment pairs whose bounds cannot meet. The
                // pairwise-work budget is counted inside this same pass: hits
                // are buffered and replayed only when the sweep finishes
                // within budget, so exceeding the cap contributes nothing
                // while an in-budget sweep no longer pays for a duplicate
                // counting iteration. (A cursor within float tolerance of a
                // segment breaks out before the cap and keeps its hits.)
                let mut local: Vec<&IndexedSegment> = segments.iter().collect();
                local.sort_by(|a, b| a.min_x().total_cmp(&b.min_x()));
                SWEEP_PENDING.with(|cell| {
                    let mut pending = cell.borrow_mut();
                    pending.clear();
                    let mut work = 0usize;
                    let mut within_budget = true;
                    'intersection_sweep: for i in 0..local.len() {
                        let a = local[i];
                        for &b in local.iter().skip(i + 1) {
                            if b.min_x() > a.max_x() {
                                break;
                            }
                            work += 1;
                            if work > MAX_INDEXED_PAIRWISE_WORK {
                                within_budget = false;
                                break 'intersection_sweep;
                            }
                            let same_wire_neighbours =
                                a.wire == b.wire && segments_share_endpoint(a.a, a.b, b.a, b.b);

                            if same_wire_neighbours
                                || a.max_y() < b.min_y()
                                || a.min_y() > b.max_y()
                            {
                                continue;
                            }
                            if source(a.wire)
                                .zip(source(b.wire))
                                .is_some_and(|(wa, wb)| resolved_pairs.contains(&pair_key(wa, wb)))
                            {
                                continue;
                            }
                            if let Some(pt) = seg_intersect_3d(a.a, a.b, b.a, b.b) {
                                // One projection serves the aperture gate, the
                                // exact-cursor exit below, and the buffered
                                // replay: its values are bit-identical to what
                                // `try_pt` would compute, so the replay accepts
                                // exactly the hits a direct call would have
                                // evaluated and skips the duplicate projection.
                                let screen = world_to_screen(pt, view_rot, eye, bounds);
                                let d2 = dist2(screen, cursor_screen);
                                if in_bounds(screen) && d2 < radius2 {
                                    pending.push((pt, screen, a.wire, b.wire));
                                }
                                if d2 <= f32::EPSILON {
                                    break 'intersection_sweep;
                                }
                            }
                        }
                    }
                    if within_budget {
                        for (pt, screen, wire_a, wire_b) in pending.drain(..) {
                            let primary = source(wire_a).and_then(wire_source);

                            let secondary = if wire_a == wire_b {
                                None
                            } else {
                                source(wire_b).and_then(wire_source)
                            };

                            pre_screen.set(Some(screen));
                            try_pt(pt, SnapType::Intersection, primary, secondary);
                        }
                    }
                });
            } else if allow_unindexed_pairwise && pairwise_wires.len() >= 2 {
                for (i, &wire_i) in pairwise_wires.iter().enumerate() {
                    for &wire_j in &pairwise_wires[i + 1..] {
                        // Curved pairs are solved exactly (bug #1052); see
                        // `exact_curve_intersections`'s doc comment.
                        if let Some(pts) = exact_curve_intersections(wire_i, wire_j) {
                            let src = wire_source(wire_i);
                            for pt in pts {
                                try_pt(pt, SnapType::Intersection, src, wire_source(wire_j));
                            }
                            continue;
                        }
                        for ai in 0..wire_i.points.len().saturating_sub(1) {
                            // S: pre-convert outside inner loop
                            let a0 = wp_f64(wire_i, ai);
                            let a1 = wp_f64(wire_i, ai + 1);
                            let a_min_x = a0.x.min(a1.x);
                            let a_max_x = a0.x.max(a1.x);
                            let a_min_y = a0.y.min(a1.y);
                            let a_max_y = a0.y.max(a1.y);
                            for bi in 0..wire_j.points.len().saturating_sub(1) {
                                let b0 = wp_f64(wire_j, bi);
                                let b1 = wp_f64(wire_j, bi + 1);
                                // O: tight per-segment AABB overlap cull
                                if a_max_x < b0.x.min(b1.x)
                                    || a_min_x > b0.x.max(b1.x)
                                    || a_max_y < b0.y.min(b1.y)
                                    || a_min_y > b0.y.max(b1.y)
                                {
                                    continue;
                                }
                                if let Some(pt) = seg_intersect_3d(a0, a1, b0, b1) {
                                    try_pt(
                                        pt,
                                        SnapType::Intersection,
                                        wire_source(wire_i),
                                        wire_source(wire_j),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        if intersection_only {
            return keep_stable_snap(best, retained.get(), cursor_screen);
        }

        // ── Extension — persistent full support lines captured at endpoint acquisition ──
        // The source geometry may be far outside the cursor's spatial query by
        // the time its extension is used. Keep the outward incident directions
        // captured with each tracking point instead of rescanning either the
        // whole drawing or only the now-local candidates.
        if self.is_on(SnapType::Extension) && !self.tracking_points.is_empty() {
            for (&origin, dirs) in self.tracking_points.iter().zip(&self.tracking_dirs) {
                for &dir in dirs {
                    if let Some(ext) = extension_snap(
                        cursor_world,
                        origin,
                        dir,
                        view_rot,
                        eye,
                        bounds,
                        self.osnap_radius_px,
                    ) {
                        try_pt(ext, SnapType::Extension, None, None);
                    }
                }
            }

            // Extended intersection: intersect both directions of acquired edges whose infinite
            // lines pass near the cursor. At most four acquired points × six
            // directions participate, independent of drawing density.
            let filter2 = (self.osnap_radius_px * 2.0).powi(2);
            let mut cand: Vec<(glam::DVec3, glam::DVec3)> = Vec::new();
            for (&origin, dirs) in self.tracking_points.iter().zip(&self.tracking_dirs) {
                for &dir in dirs {
                    let s0 = world_to_screen(origin, view_rot, eye, bounds);
                    let s1 = world_to_screen(origin + dir, view_rot, eye, bounds);
                    let ex = s1.x - s0.x;
                    let ey = s1.y - s0.y;
                    let l2 = ex * ex + ey * ey;
                    if l2 < 1e-6 {
                        continue;
                    }
                    // Perpendicular screen distance² from the cursor to the line.
                    let cross = ex * (cursor_screen.y - s0.y) - ey * (cursor_screen.x - s0.x);
                    if cross * cross / l2 <= filter2 {
                        cand.push((origin, dir));
                    }
                }
            }
            for i in 0..cand.len() {
                let (a0, d1) = cand[i];
                for &(b0, d2) in cand.iter().skip(i + 1) {
                    if (a0 - b0).length_squared() < 1e-18 {
                        continue;
                    }
                    let denom = d1.x * d2.y - d1.y * d2.x;
                    if denom.abs() < 1e-12 {
                        continue; // parallel
                    }
                    let t1 = ((b0.x - a0.x) * d2.y - (b0.y - a0.y) * d2.x) / denom;
                    let t2 = ((b0.x - a0.x) * d1.y - (b0.y - a0.y) * d1.x) / denom;
                    if t1.abs() < 0.05 || t2.abs() < 0.05 {
                        continue;
                    }
                    // Emit as an Intersection, not an Extension: the crossing is
                    // a distinct point and must outrank the per-segment extension
                    // feet (which sit closer to the cursor on their own lines),
                    // or the cursor would snap to a line instead of the crossing.
                    let pt = glam::DVec3::new(a0.x + t1 * d1.x, a0.y + t1 * d1.y, a0.z);
                    try_pt(pt, SnapType::Intersection, None, None);
                }
            }
        }

        // ── Apparent Intersection — screen-space intersections (pairwise, gated) ──
        // L: pre-project each in-range wire's points to screen once, not once per segment pair.
        if self.is_on(SnapType::ApparentIntersection)
            && (local_segments.is_some() || allow_unindexed_pairwise)
        {
            // A coplanar pair with a curve is solved exactly by Intersection;
            // where their chords cross off the true curve there is nothing to
            // snap to, so such a pair offers no apparent crossing (#3858).
            let mut exactly_solved = rustc_hash::FxHashMap::default();
            let mut solved_exactly = |a: &WireModel, b: &WireModel| {
                let key = (a as *const WireModel as usize, b as *const WireModel as usize);
                *exactly_solved
                    .entry((key.0.min(key.1), key.0.max(key.1)))
                    .or_insert_with(|| exact_curve_pair(a, b).is_some())
            };
            if let Some(segments) = &local_segments {
                // Project once, then run an exact screen-AABB sweep. Unlike the
                // previous 512-item cap this cannot drop the true apparent
                // intersection in a dense aperture.
                let mut projected: Vec<(&IndexedSegment, Point, Point, [f32; 4])> = segments
                    .iter()
                    .map(|seg| {
                        let a = world_to_screen(seg.a, view_rot, eye, bounds);
                        let b = world_to_screen(seg.b, view_rot, eye, bounds);
                        (
                            seg,
                            a,
                            b,
                            [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)],
                        )
                    })
                    .collect();
                projected.sort_by(|a, b| a.3[0].total_cmp(&b.3[0]));
                // Budget fused into this same pass — see the world-space
                // sweep above for the buffering rationale. Hits are pre-gated
                // with the exact `try_pt` conditions and their bit-identical
                // projected screen is carried alongside, so the buffered
                // replay accepts exactly the hits a direct in-loop call would
                // have evaluated, in the same order, without projecting twice.
                SWEEP_PENDING.with(|cell| {
                    let mut pending = cell.borrow_mut();
                    pending.clear();
                    let mut work = 0usize;
                    let mut within_budget = true;
                    'apparent_sweep: for i in 0..projected.len() {
                        let (segment_a, screen_a0, screen_a1, aabb_a) = projected[i];
                        for &(segment_b, screen_b0, screen_b1, aabb_b) in
                            projected.iter().skip(i + 1)
                        {
                            if aabb_b[0] > aabb_a[2] {
                                break;
                            }
                            work += 1;
                            if work > MAX_INDEXED_PAIRWISE_WORK {
                                within_budget = false;
                                break 'apparent_sweep;
                            }
                            if segment_a.wire == segment_b.wire
                                || aabb_a[3] < aabb_b[1]
                                || aabb_a[1] > aabb_b[3]
                            {
                                continue;
                            }
                            if let Some((ta, _)) =
                                seg_intersect_2d(screen_a0, screen_a1, screen_b0, screen_b1)
                            {
                                if wires
                                    .source_wire(segment_a.wire)
                                    .zip(wires.source_wire(segment_b.wire))
                                    .is_some_and(|(wa, wb)| solved_exactly(wa, wb))
                                {
                                    continue;
                                }
                                let world_pt =
                                    segment_a.a + ta as f64 * (segment_a.b - segment_a.a);
                                let apparent_screen = Point::new(
                                    screen_a0.x + ta * (screen_a1.x - screen_a0.x),
                                    screen_a0.y + ta * (screen_a1.y - screen_a0.y),
                                );
                                let screen = world_to_screen(world_pt, view_rot, eye, bounds);
                                if in_bounds(screen) && dist2(screen, cursor_screen) < radius2 {
                                    pending.push((
                                        world_pt,
                                        screen,
                                        segment_a.wire,
                                        segment_b.wire,
                                    ));
                                }
                                if dist2(apparent_screen, cursor_screen) <= f32::EPSILON {
                                    break 'apparent_sweep;
                                }
                            }
                        }
                    }
                    if within_budget {
                        for (pt, screen, wire_a, wire_b) in pending.drain(..) {
                            pre_screen.set(Some(screen));
                            try_pt(
                                pt,
                                SnapType::ApparentIntersection,
                                wires.source_wire(wire_a).and_then(wire_source),
                                wires.source_wire(wire_b).and_then(wire_source),
                            );
                        }
                    }
                });
            } else if pairwise_wires.len() >= 2 {
                let screen_pts: Vec<Vec<Point>> = pairwise_wires
                    .iter()
                    .map(|w| {
                        (0..w.points.len())
                            .map(|i| world_to_screen(wp_f64(w, i), view_rot, eye, bounds))
                            .collect()
                    })
                    .collect();

                for (i, &wire_i) in pairwise_wires.iter().enumerate() {
                    let si = &screen_pts[i];
                    for (j, &wire_j) in pairwise_wires.iter().enumerate().skip(i + 1) {
                        if solved_exactly(wire_i, wire_j) {
                            continue;
                        }
                        let sj = &screen_pts[j];
                        for ai in 0..wire_i.points.len().saturating_sub(1) {
                            let sa0 = si[ai];
                            let sa1 = si[ai + 1];
                            for bi in 0..wire_j.points.len().saturating_sub(1) {
                                let sb0 = sj[bi];
                                let sb1 = sj[bi + 1];
                                if let Some((ta, _)) = seg_intersect_2d(sa0, sa1, sb0, sb1) {
                                    let wa0 = wp_f64(wire_i, ai);
                                    let wa1 = wp_f64(wire_i, ai + 1);
                                    try_pt(
                                        wa0 + ta as f64 * (wa1 - wa0),
                                        SnapType::ApparentIntersection,
                                        wire_source(wire_i),
                                        wire_source(wire_j),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // ── Tangent ────────────────────────────────────────────────────────
        // Operates directly on tangent_geoms geometry — independent of the
        // wire.points rendering structure so polyline segments work correctly.
        // 2D master applies (the shared `try_pt` gate does not cover this
        // direct-evaluation pass).
        if self.snap_enabled && self.is_on(SnapType::Tangent) {
            // Commands that accept tangent-to-lines (`ARC`, `ARC_3P`,
            // `ARC_CONT`, `CIRCLE_2P`, `CIRCLE_3P`) solve curved tangency
            // from the picked object and cursor-side hint rather than drawing
            // a straight line from `from_point`. Jumping `world_pt` to the
            // straight-line tangent point from `from_point` places the snap
            // marker on the wrong side of circles/ellipses and makes hover
            // preview (`pulling_snap` -> cursor) disagree with click
            // (`snap_hit.world` -> straight-line tangent).
            let line_tan_from = if self.tangent_lines {
                None
            } else {
                self.from_point
            };
            let mut eval_tangent = |wire: &WireModel| {
                let mut line_cursor = 0usize;
                let implicit = wire.implicit_line_tangent();
                for tg in wire.tangent_geoms.iter().chain(implicit.iter()) {
                    // A tangent point computed from the rubber-band base.
                    let mut exact = false;
                    let (world_pt, mut d2) = match tg {
                        TangentGeom::Line { p1, p2 } => {
                            let (lp1, lp2) =
                                tangent_line_endpoints(wire, *p1, *p2, &mut line_cursor);
                            if !self.tangent_lines {
                                continue;
                            }
                            let sp0 = world_to_screen(lp1, view_rot, eye, bounds);
                            let sp1 = world_to_screen(lp2, view_rot, eye, bounds);
                            let d2 = dist2_to_segment(cursor_screen, sp0, sp1);
                            let t = t_on_segment(cursor_screen, sp0, sp1) as f64;
                            let w = lp1 + t * (lp2 - lp1);
                            (w, d2)
                        }
                        TangentGeom::Circle { center, radius } => {
                            let cv = Vec3::from(*center);
                            let r = *radius;
                            let sc = world_to_screen(cv.as_dvec3(), view_rot, eye, bounds);
                            let rim = world_to_screen(
                                glam::DVec3::new((cv.x + r) as f64, cv.y as f64, cv.z as f64),
                                view_rot,
                                eye,
                                bounds,
                            );
                            let sr = dist2(sc, rim).sqrt();
                            let dc = dist2(cursor_screen, sc).sqrt();
                            let edge_d = (dc - sr).abs();
                            let w = if let Some(from) = line_tan_from {
                                if let Some((t0, t1)) = circle_tangent_points(from.as_vec3(), cv, r)
                                {
                                    let s0 = world_to_screen(t0.as_dvec3(), view_rot, eye, bounds);
                                    let s1 = world_to_screen(t1.as_dvec3(), view_rot, eye, bounds);
                                    exact = true;
                                    if dist2(s0, cursor_screen) <= dist2(s1, cursor_screen) {
                                        t0
                                    } else {
                                        t1
                                    }
                                } else {
                                    // From-point lies inside or on the circle: no
                                    // straight-line tangent exists (do not snap like Nearest).
                                    continue;
                                }
                            } else {
                                let dx = cursor_screen.x - sc.x;
                                let dy = cursor_screen.y - sc.y;
                                let dl = (dx * dx + dy * dy).sqrt();
                                let (nx, ny) = if dl > 1e-6 {
                                    (dx / dl, -dy / dl)
                                } else {
                                    (1.0, 0.0)
                                };
                                Vec3::new(cv.x + r * nx, cv.y + r * ny, cv.z)
                            };
                            (w.as_dvec3(), edge_d * edge_d)
                        }
                        TangentGeom::Arc {
                            center,
                            axis_x,
                            axis_y,
                            radius,
                            start_angle,
                            end_angle,
                        } => {
                            let candidate = line_tan_from.and_then(|from| {
                                arc_tangent_points(
                                    from,
                                    *center,
                                    *axis_x,
                                    *axis_y,
                                    *radius,
                                    *start_angle,
                                    *end_angle,
                                )
                                .into_iter()
                                .min_by(|a, b| {
                                    let sa = world_to_screen(*a, view_rot, eye, bounds);
                                    let sb = world_to_screen(*b, view_rot, eye, bounds);
                                    dist2(sa, cursor_screen).total_cmp(&dist2(sb, cursor_screen))
                                })
                            });
                            let fallback = || {
                                (0..wire.points.len())
                                    .map(|index| wp_f64(wire, index))
                                    .filter(|point| point.is_finite())
                                    .min_by(|a, b| {
                                        let sa = world_to_screen(*a, view_rot, eye, bounds);
                                        let sb = world_to_screen(*b, view_rot, eye, bounds);
                                        dist2(sa, cursor_screen)
                                            .total_cmp(&dist2(sb, cursor_screen))
                                    })
                                    .unwrap_or_else(|| DVec3::from_array(*center))
                            };
                            exact = candidate.is_some();
                            if line_tan_from.is_some() && candidate.is_none() {
                                continue;
                            }
                            let world = candidate.unwrap_or_else(fallback);
                            let edge_d2 = wire
                                .points
                                .windows(2)
                                .enumerate()
                                .filter_map(|(index, _)| {
                                    let a = wp_f64(wire, index);
                                    let b = wp_f64(wire, index + 1);
                                    (a.is_finite() && b.is_finite()).then(|| {
                                        dist2_to_segment(
                                            cursor_screen,
                                            world_to_screen(a, view_rot, eye, bounds),
                                            world_to_screen(b, view_rot, eye, bounds),
                                        )
                                    })
                                })
                                .fold(f32::INFINITY, f32::min);
                            (world, edge_d2)
                        }
                        TangentGeom::PlanarCircle {
                            center,
                            axis_x,
                            axis_y,
                            radius,
                        } => {
                            let cv = DVec3::from_array(*center);
                            let candidate = line_tan_from.and_then(|from| {
                                planar_circle_tangent_points(
                                    from, *center, *axis_x, *axis_y, *radius,
                                )
                                .into_iter()
                                .min_by(|a, b| {
                                    let sa = world_to_screen(*a, view_rot, eye, bounds);
                                    let sb = world_to_screen(*b, view_rot, eye, bounds);
                                    dist2(sa, cursor_screen).total_cmp(&dist2(sb, cursor_screen))
                                })
                            });
                            let fallback = || {
                                (0..wire.points.len())
                                    .map(|index| wp_f64(wire, index))
                                    .filter(|point| point.is_finite())
                                    .min_by(|a, b| {
                                        let sa = world_to_screen(*a, view_rot, eye, bounds);
                                        let sb = world_to_screen(*b, view_rot, eye, bounds);
                                        dist2(sa, cursor_screen)
                                            .total_cmp(&dist2(sb, cursor_screen))
                                    })
                                    .unwrap_or(cv)
                            };
                            exact = candidate.is_some();
                            if line_tan_from.is_some() && candidate.is_none() {
                                continue;
                            }
                            let world = candidate.unwrap_or_else(fallback);
                            let edge_d2 = wire
                                .points
                                .windows(2)
                                .enumerate()
                                .filter_map(|(index, _)| {
                                    let a = wp_f64(wire, index);
                                    let b = wp_f64(wire, index + 1);
                                    (a.is_finite() && b.is_finite()).then(|| {
                                        dist2_to_segment(
                                            cursor_screen,
                                            world_to_screen(a, view_rot, eye, bounds),
                                            world_to_screen(b, view_rot, eye, bounds),
                                        )
                                    })
                                })
                                .fold(f32::INFINITY, f32::min);
                            (world, edge_d2)
                        }
                        TangentGeom::PlanarEllipse {
                            center,
                            major_axis,
                            normal,
                            minor_axis_ratio,
                            start_param,
                            end_param,
                        } => {
                            let c = DVec3::from_array(*center);
                            let u_vec = DVec3::from_array(*major_axis);
                            let a = u_vec.length();
                            if a > 1e-9 {
                                let u_hat = u_vec / a;
                                let n_hat = DVec3::from_array(*normal).normalize_or_zero();
                                let v_hat = n_hat.cross(u_hat).normalize_or_zero();
                                let b = (a * minor_axis_ratio).max(1e-9);

                                let candidate = line_tan_from.and_then(|from| {
                                    planar_ellipse_tangent_points(
                                        from,
                                        c,
                                        u_vec,
                                        n_hat,
                                        *minor_axis_ratio,
                                        *start_param,
                                        *end_param,
                                    )
                                    .into_iter()
                                    .min_by(|pt_a, pt_b| {
                                        let sa = world_to_screen(*pt_a, view_rot, eye, bounds);
                                        let sb = world_to_screen(*pt_b, view_rot, eye, bounds);
                                        dist2(sa, cursor_screen)
                                            .total_cmp(&dist2(sb, cursor_screen))
                                    })
                                });

                                let d_vec = cursor_world - c;
                                let u_proj = d_vec.dot(u_hat);
                                let v_proj = d_vec.dot(v_hat);
                                let t_radial = (v_proj / b).atan2(u_proj / a);
                                let mut t = t_radial;
                                let a2_b2 = a * a - b * b;
                                for _ in 0..4 {
                                    let (st, ct) = t.sin_cos();
                                    let g = 0.5 * a2_b2 * (2.0 * t).sin() - a * u_proj * st
                                        + b * v_proj * ct;
                                    let gp = a2_b2 * (2.0 * t).cos()
                                        - a * u_proj * ct
                                        - b * v_proj * st;
                                    if gp >= -1e-12 {
                                        break;
                                    }
                                    let step = g / gp;
                                    t -= step;
                                    if step.abs() < 1e-10 {
                                        break;
                                    }
                                }
                                let radial_pt =
                                    c + u_hat * (a * t_radial.cos()) + v_hat * (b * t_radial.sin());
                                let refined_pt =
                                    c + u_hat * (a * t.cos()) + v_hat * (b * t.sin());
                                let t_best = if (refined_pt - cursor_world).length_squared()
                                    <= (radial_pt - cursor_world).length_squared()
                                {
                                    t
                                } else {
                                    t_radial
                                };

                                let fallback =
                                    if is_ellipse_param_on_arc(t_best, *start_param, *end_param) {
                                        c + u_hat * (a * t_best.cos()) + v_hat * (b * t_best.sin())
                                    } else {
                                        let p_start = c
                                            + u_hat * (a * start_param.cos())
                                            + v_hat * (b * start_param.sin());
                                        let p_end = c
                                            + u_hat * (a * end_param.cos())
                                            + v_hat * (b * end_param.sin());
                                        let sa = world_to_screen(p_start, view_rot, eye, bounds);
                                        let sb = world_to_screen(p_end, view_rot, eye, bounds);
                                        if dist2(sa, cursor_screen) <= dist2(sb, cursor_screen) {
                                            p_start
                                        } else {
                                            p_end
                                        }
                                    };

                                exact = candidate.is_some();
                                if line_tan_from.is_some() && candidate.is_none() {
                                    continue;
                                }
                                let world = candidate.unwrap_or(fallback);
                                let edge_d2 = if wire.points.len() >= 2 {
                                    wire.points
                                        .windows(2)
                                        .enumerate()
                                        .filter_map(|(index, _)| {
                                            let p0 = wp_f64(wire, index);
                                            let p1 = wp_f64(wire, index + 1);
                                            (p0.is_finite() && p1.is_finite()).then(|| {
                                                dist2_to_segment(
                                                    cursor_screen,
                                                    world_to_screen(p0, view_rot, eye, bounds),
                                                    world_to_screen(p1, view_rot, eye, bounds),
                                                )
                                            })
                                        })
                                        .fold(f32::INFINITY, f32::min)
                                } else {
                                    let screen_pt = world_to_screen(world, view_rot, eye, bounds);
                                    dist2(screen_pt, cursor_screen)
                                };
                                (world, edge_d2)
                            } else {
                                (c, f32::INFINITY)
                            }
                        }
                    };
                    let screen_pt = world_to_screen(world_pt, view_rot, eye, bounds);
                    // Near the computed tangent point it is a point snap like
                    // the others, so the rim-hover Center no longer masks it.
                    let point_d2 = dist2(screen_pt, cursor_screen);
                    let tier = if exact && point_d2 < radius2 {
                        d2 = point_d2;
                        0
                    } else {
                        snap_tier(SnapType::Tangent)
                    };
                    let sub = snap_priority(SnapType::Tangent);
                    if d2 < radius2
                        && in_bounds(screen_pt)
                        && !self.skipped_in_cycle(world_pt, SnapType::Tangent)
                        && snap_better(tier, d2, sub, (best_rank, best_d2, best_sub))
                    {
                        best_rank = tier;
                        best_sub = sub;
                        best_d2 = d2;
                        let tangent_obj = match tg {
                            TangentGeom::Line { p1, p2 } => {
                                let mut cursor = 0usize;
                                let (lp1, lp2) =
                                    tangent_line_endpoints(wire, *p1, *p2, &mut cursor);
                                TangentObject::Line { p1: lp1, p2: lp2 }
                            }
                            TangentGeom::Circle { center, radius } => TangentObject::Circle {
                                center: glam::DVec3::new(
                                    center[0] as f64,
                                    center[1] as f64,
                                    center[2] as f64,
                                ),
                                radius: *radius as f64,
                            },
                            TangentGeom::Arc {
                                center,
                                axis_x,
                                axis_y,
                                radius,
                                start_angle,
                                end_angle,
                            } => TangentObject::Arc {
                                center: glam::DVec3::from_array(*center),
                                axis_x: glam::DVec3::from_array(*axis_x),
                                axis_y: glam::DVec3::from_array(*axis_y),
                                radius: *radius,
                                start_angle: *start_angle,
                                end_angle: *end_angle,
                            },
                            TangentGeom::PlanarCircle { center, radius, .. } => {
                                TangentObject::Circle {
                                    center: glam::DVec3::from_array(*center),
                                    radius: *radius,
                                }
                            }
                            TangentGeom::PlanarEllipse {
                                center,
                                major_axis,
                                normal,
                                minor_axis_ratio,
                                start_param,
                                end_param,
                            } => {
                                let span = (*end_param - *start_param).abs();
                                if span < 1e-9 || span >= std::f64::consts::TAU - 1e-9 {
                                    TangentObject::Ellipse {
                                        center: glam::DVec3::from_array(*center),
                                        major_axis: glam::DVec3::from_array(*major_axis),
                                        normal: glam::DVec3::from_array(*normal),
                                        minor_axis_ratio: *minor_axis_ratio,
                                    }
                                } else {
                                    TangentObject::EllipseArc {
                                        center: glam::DVec3::from_array(*center),
                                        major_axis: glam::DVec3::from_array(*major_axis),
                                        normal: glam::DVec3::from_array(*normal),
                                        minor_axis_ratio: *minor_axis_ratio,
                                        start_param: *start_param,
                                        end_param: *end_param,
                                    }
                                }
                            }
                        };
                        best = Some(SnapResult {
                            world: world_pt,
                            screen: screen_pt,
                            snap_type: SnapType::Tangent,
                            tangent_obj: Some(tangent_obj),
                            deferred: None,
                            extension_base: None,
                            extension_base2: None,
                            extension_origin: None,
                            extension_dir: None,
                            viewport: None,
                            source: wire_source(wire),
                            secondary_source: None,
                            model_point: None,
                        });
                    }
                }
            };

            if unindexed {
                for wire in in_range_wires.iter() {
                    eval_tangent(wire);
                }
            } else {
                for wire in wires.iter() {
                    if wire_in_range(wire) {
                        eval_tangent(wire);
                    }
                }
            }
        }

        // ── Center via curve proximity ─────────────────────────────────────
        // A circle/arc/ellipse's centre is offset from its curve — for an arc
        // it usually sits in empty space well off the geometry — so gating the
        // Center snap purely on the cursor's distance to the centre *point*
        // (the pre-baked pass above) means hovering the curve, the natural
        // gesture, never offers it. Mirror running-osnap behaviour: when the
        // cursor is near such a curve, offer its centre, ranked by how close
        // the cursor is to the curve. Runs here, after `try_pt`'s borrow ends,
        // so it can update the candidate state directly. (#152)
        // 2D master applies (this direct-evaluation pass bypasses `try_pt`).
        // With Nearest on, the point under the cursor on the curve wins, as the
        // nearer snap; the centre is then taken at the centre itself.
        if self.snap_enabled && self.is_on(SnapType::Center) && !self.is_on(SnapType::Nearest) {
            // A polyline drawn piece by piece keeps its arc centres on one of
            // its wires: the one with the same name that carries them.
            let carries = |w: &WireModel| {
                w.snap_pts
                    .iter()
                    .any(|(_, hint)| matches!(hint, SnapHint::ArcCenter))
            };
            // First carrier per name, gathered once: looking it up by scanning
            // every candidate for every segment was quadratic, and all wires
            // of one block copy share a name (#1891).
            let mut carriers: HashMap<&str, &WireModel> = HashMap::default();
            for wire in wires.iter() {
                if !wire.name.is_empty() && carries(wire) {
                    carriers.entry(wire.name.as_str()).or_insert(wire);
                }
            }
            let arc_centre = |wire: &WireModel, on: (DVec3, DVec3)| -> Option<DVec3> {
                if carries(wire) {
                    return arc_segment_center(wire, on);
                }
                arc_segment_center(carriers.get(wire.name.as_str())?, on)
            };
            let has_centre = |wire: &WireModel| {
                wire.snap_pts
                    .iter()
                    .any(|(_, hint)| matches!(hint, SnapHint::Center))
                    || carries(wire)
                    || carriers.contains_key(wire.name.as_str())
            };
            // `on`: the piece of the wire under the cursor, which picks out
            // the arc segment of a polyline whose centre is offered.
            let mut offer = |wire: &WireModel, curve_d2: f32, on: Option<(DVec3, DVec3)>| {
                let Some(center) = wire
                    .snap_pts
                    .iter()
                    .find(|(_, hint)| matches!(hint, SnapHint::Center))
                    .map(|&(c, _)| c)
                    .or_else(|| arc_centre(wire, on?))
                else {
                    return;
                };
                let screen = world_to_screen(center, view_rot, eye, bounds);
                // Rim-hover Center: the cursor is on the CURVE, not near the
                // centre, so its distance metric (curve_d2 ≈ 0 anywhere on the
                // rim) must not compete inside the discrete tier — it would
                // mask the circle's own Quadrants at every rim position
                // (#420). Tier 1 sits below every discrete point snap and
                // above the continuous ones; the pre-baked Center point (true
                // cursor-to-centre distance) stays in tier 0.
                let (tier, sub) = (1u8, snap_priority(SnapType::Center));
                if curve_d2 < radius2
                    && in_bounds(screen)
                    && !self.skipped_in_cycle(center, SnapType::Center)
                    && snap_better(tier, curve_d2, sub, (best_rank, best_d2, best_sub))
                {
                    best_rank = tier;
                    best_sub = sub;
                    best_d2 = curve_d2;
                    best = Some(SnapResult {
                        world: center,
                        screen,
                        snap_type: SnapType::Center,
                        tangent_obj: None,
                        deferred: None,
                        extension_base: None,
                        extension_base2: None,
                        extension_origin: None,
                        extension_dir: None,
                        viewport: None,
                        source: wire_source(wire),
                        secondary_source: None,
                        model_point: None,
                    });
                }
            };
            if let Some(segments) = &local_segments {
                let mut distances: HashMap<u32, (f32, (DVec3, DVec3))> = HashMap::default();
                for segment in segments {
                    let Some(wire) = wires.source_wire(segment.wire) else {
                        continue;
                    };
                    if !has_centre(wire) {
                        continue;
                    }
                    let nearest = nearest_on_segment(cursor_world, segment.a, segment.b);
                    let distance = dist2(
                        world_to_screen(nearest, view_rot, eye, bounds),
                        cursor_screen,
                    );
                    let piece = (segment.a, segment.b);
                    distances
                        .entry(segment.wire)
                        .and_modify(|best| {
                            if distance < best.0 {
                                *best = (distance, piece);
                            }
                        })
                        .or_insert((distance, piece));
                }
                for (wire_idx, (distance, piece)) in distances {
                    if let Some(wire) = wires.source_wire(wire_idx) {
                        offer(wire, distance, Some(piece));
                    }
                }
            } else {
                for wire in in_range_wires.iter() {
                    let mut curve_d2 = f32::INFINITY;
                    let mut piece = None;
                    for index in 0..wire.points.len().saturating_sub(1) {
                        let (a, b) = (wp_f64(wire, index), wp_f64(wire, index + 1));
                        let nearest = nearest_on_segment(cursor_world, a, b);
                        let distance = dist2(
                            world_to_screen(nearest, view_rot, eye, bounds),
                            cursor_screen,
                        );
                        if distance < curve_d2 {
                            curve_d2 = distance;
                            piece = Some((a, b));
                        }
                    }
                    offer(wire, curve_d2, piece);
                }
            }
        }

        // Perpendicular to a line whose foot from the base lies past its ends:
        // hovering the line offers the foot on its extension, the way a hovered
        // circle offers its centre, so a line can be drawn square to one it
        // never reaches (#4878). Feet on the line itself come from the pass
        // above; with Nearest on, the point under the cursor stands.
        if self.snap_enabled
            && !intersection_only
            && self.is_on(SnapType::Perpendicular)
            && !self.is_on(SnapType::Nearest)
        {
            if let Some(base) = self.from_point {
                let mut hovered: Vec<&WireModel> = match &local_segments {
                    Some(segments) => {
                        let mut seen: Vec<u32> = Vec::new();
                        segments
                            .iter()
                            .filter(|segment| {
                                !seen.contains(&segment.wire) && {
                                    seen.push(segment.wire);
                                    true
                                }
                            })
                            .filter_map(|segment| wires.source_wire(segment.wire))
                            .collect()
                    }
                    None => in_range_wires.iter().collect(),
                };
                hovered.retain(|wire| !wire.is_node_marker() && !wire.is_display_only());
                for wire in hovered {
                    // The straight pieces of the wire: a LINE, or the straight
                    // spans of a polyline (never the chords of its arcs).
                    let pieces: Vec<(DVec3, DVec3)> = if wire.tangent_geoms.is_empty() {
                        if wire.points.len() == 2 {
                            vec![(wp_f64(wire, 0), wp_f64(wire, 1))]
                        } else {
                            Vec::new()
                        }
                    } else {
                        let mut cursor = 0usize;
                        wire.tangent_geoms
                            .iter()
                            .filter_map(|geom| match geom {
                                TangentGeom::Line { p1, p2 } => {
                                    Some(tangent_line_endpoints(wire, *p1, *p2, &mut cursor))
                                }
                                _ => None,
                            })
                            .collect()
                    };
                    let Some((curve_d2, (a, b))) = pieces
                        .into_iter()
                        .map(|(a, b)| {
                            let on = nearest_on_segment(cursor_world, a, b);
                            (dist2(world_to_screen(on, view_rot, eye, bounds), cursor_screen), (a, b))
                        })
                        .min_by(|x, y| x.0.total_cmp(&y.0))
                    else {
                        continue;
                    };
                    let d = b - a;
                    let len2 = d.x * d.x + d.y * d.y;
                    if !(curve_d2 < radius2) || len2 < 1e-12 {
                        continue;
                    }
                    let t = ((base.x - a.x) * d.x + (base.y - a.y) * d.y) / len2;
                    if (0.0..=1.0).contains(&t) {
                        continue;
                    }
                    let foot = a + d * t;
                    let screen = world_to_screen(foot, view_rot, eye, bounds);
                    let (tier, sub) = (1u8, snap_priority(SnapType::Perpendicular));
                    if in_bounds(screen)
                        && !self.skipped_in_cycle(foot, SnapType::Perpendicular)
                        && snap_better(tier, curve_d2, sub, (best_rank, best_d2, best_sub))
                    {
                        best_rank = tier;
                        best_sub = sub;
                        best_d2 = curve_d2;
                        best = Some(SnapResult {
                            world: foot,
                            screen,
                            snap_type: SnapType::Perpendicular,
                            tangent_obj: None,
                            deferred: None,
                            extension_base: None,
                            extension_base2: None,
                            extension_origin: None,
                            extension_dir: None,
                            viewport: None,
                            source: wire_source(wire),
                            secondary_source: None,
                            model_point: None,
                        });
                    }
                }
            }
        }

        // Nothing caught in the aperture: the object under the cursor offers
        // its nearest enabled discrete point, so an endpoint or a midpoint
        // need not be hunted for (#1914). With Nearest on, the point on the
        // curve is always nearer and stands.
        if self.snap_enabled
            && matches!(
                best.as_ref().map(|b| b.snap_type),
                None | Some(SnapType::Grid)
            )
        {
            let reach = self.hover_reach_px();
            let near_cursor = |a: DVec3, b: DVec3| {
                let foot = nearest_on_segment(cursor_world, a, b);
                dist2(world_to_screen(foot, view_rot, eye, bounds), cursor_screen) < reach * reach
            };
            let mut hovered: Vec<&WireModel> = Vec::new();
            if let Some(segments) = &local_segments {
                for segment in segments {
                    let Some(wire) = wires.source_wire(segment.wire) else {
                        continue;
                    };
                    if !hovered.iter().any(|known| std::ptr::eq(*known, wire))
                        && near_cursor(segment.a, segment.b)
                    {
                        hovered.push(wire);
                    }
                }
            } else {
                hovered.extend(in_range_wires.iter().filter(|wire| {
                    (0..wire.points.len().saturating_sub(1))
                        .any(|i| near_cursor(wp_f64(wire, i), wp_f64(wire, i + 1)))
                }));
            }
            let mut nearest: Option<(f32, SnapResult)> = None;
            // A polyline offers the points of the segment under the cursor,
            // not a vertex of another segment that happens to sit nearer
            // (#3834); a wire with no straight segment under the cursor (an
            // arc piece, a curve) offers all of its points. Once Shift+Tab
            // has stepped past those, the object's other points follow.
            for restrict in [true, false] {
                for &wire in &hovered {
                    let pieces: Vec<(Point, Point)> = wire
                        .key_vertices
                        .windows(2)
                        .map(|pair| (DVec3::from_array(pair[0]), DVec3::from_array(pair[1])))
                        .filter(|&(a, b)| near_cursor(a, b))
                        .map(|(a, b)| {
                            (
                                world_to_screen(a, view_rot, eye, bounds),
                                world_to_screen(b, view_rot, eye, bounds),
                            )
                        })
                        .collect();
                    self.for_each_discrete_feature(
                        std::slice::from_ref(wire),
                        || std::iter::once(wire),
                        |world, snap_type, source| {
                            let screen = world_to_screen(world, view_rot, eye, bounds);
                            let d2 = dist2(screen, cursor_screen);
                            let on_piece = !restrict
                                || pieces.is_empty()
                                || pieces
                                    .iter()
                                    .any(|&(a, b)| dist2_to_segment(screen, a, b) <= 1.0);
                            if on_piece
                                && in_bounds(screen)
                                && !self.skipped_in_cycle(world, snap_type)
                                && nearest.as_ref().is_none_or(|(n, _)| d2 < *n)
                            {
                                nearest = Some((
                                    d2,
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
                                        source,
                                        secondary_source: None,
                                        model_point: None,
                                    },
                                ));
                            }
                        },
                    );
                }
                if nearest.is_some() {
                    break;
                }
            }
            if let Some((_, found)) = nearest {
                best = Some(found);
            }
        }

        // ── Deferred TAN/PER — only with no drawing base yet ──────────────
        // The point under the cursor is provisional: LINE resolves the real
        // contact point once the other end is known.
        if self.offers_deferred() && best_rank >= snap_tier(SnapType::Nearest) {
            let deferred_wires: Box<dyn Iterator<Item = &WireModel>> = if unindexed {
                Box::new(in_range_wires.iter())
            } else {
                Box::new(wires.iter().filter(|w| wire_in_range(w)))
            };
            for wire in deferred_wires {
                let implicit = wire.implicit_line_tangent();
                let mut vertex_cursor = 0;
                let mut curved_hint = None;
                for tg in wire.tangent_geoms.iter().chain(implicit.iter()) {
                    if matches!(tg, TangentGeom::Line { .. })
                        && !(self.deferred_perpendicular && self.is_on(SnapType::Perpendicular))
                    {
                        continue;
                    }
                    let Some((curve, at)) = deferred_curve_at(
                        tg,
                        wire,
                        cursor_world,
                        cursor_screen,
                        view_rot,
                        eye,
                        bounds,
                        &mut vertex_cursor,
                        &mut curved_hint,
                    ) else {
                        continue;
                    };
                    for (mode, kind) in [
                        (DeferredMode::Tangent, SnapType::Tangent),
                        (DeferredMode::Perpendicular, SnapType::Perpendicular),
                    ] {
                        let offered = match mode {
                            DeferredMode::Tangent => self.deferred_tangent,
                            DeferredMode::Perpendicular => self.deferred_perpendicular,
                        };
                        if !offered
                            || !self.is_on(kind)
                            || (mode == DeferredMode::Tangent
                                && matches!(curve, DeferredCurve::Line { .. }))
                        {
                            continue;
                        }
                        let screen = world_to_screen(at, view_rot, eye, bounds);
                        let d2 = dist2(screen, cursor_screen);
                        let (tier, sub) = (
                            snap_tier(SnapType::Nearest),
                            snap_priority(SnapType::Parallel),
                        );
                        if d2 < radius2
                            && in_bounds(screen)
                            && !self.skipped_in_cycle(at, kind)
                            && snap_better(tier, d2, sub, (best_rank, best_d2, best_sub))
                        {
                            best_rank = tier;
                            best_sub = sub;
                            best_d2 = d2;
                            best = Some(SnapResult {
                                world: at,
                                screen,
                                snap_type: kind,
                                tangent_obj: if mode == DeferredMode::Tangent {
                                    deferred::tangent_object_from_curve(&curve, at)
                                } else {
                                    None
                                },
                                deferred: Some(DeferredPick { mode, curve, at }),
                                extension_base: None,
                                extension_base2: None,
                                extension_origin: None,
                                extension_dir: None,
                                viewport: None,
                                source: wire_source(wire),
                                secondary_source: None,
                                model_point: None,
                            });
                        }
                    }
                }
            }
        }

        // Only an observed, valid discrete candidate may be held across
        // frames; never keep a previous location absent from this frame.
        best = keep_stable_snap(best, retained.get(), cursor_screen);

        // If an Extension snap or an extended intersection won, re-find the
        // endpoint(s) whose ray(s) it lies on so the overlay can draw the dashed
        // guide line(s) back to them. An Extension yields one base; an extended
        // intersection yields both crossing extensions. A genuine on-segment
        // intersection yields none, so its guides simply don't draw. (#238, #247, #259)
        if let Some(b) = best.as_mut() {
            if matches!(b.snap_type, SnapType::Extension | SnapType::Intersection) {
                let (b1, b2, ray) = extension_bases_screen(
                    b.world,
                    &self.tracking_points,
                    &self.tracking_dirs,
                    view_rot,
                    eye,
                    bounds,
                );
                b.extension_base = b1;
                b.extension_base2 = b2;
                b.extension_origin = ray.map(|(origin, _)| origin);
                b.extension_dir = ray.map(|(_, dir)| dir);
            }
        }

        best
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

// ── Object-snap priority ───────────────────────────────────────────────────

/// Selection priority for an object snap — lower wins. Discrete snaps that
/// land on a specific feature (Endpoint, Midpoint, Center, …) outrank the
/// "continuous" snaps (Tangent, Nearest, Extension) that can sit anywhere
/// along the geometry, so enabling a continuous snap can't suppress the
/// discrete ones the user also turned on. Mirrors the usual CAD running-osnap
/// precedence. See #118.
/// Priority TIER for candidate selection. All discrete point snaps
/// (Endpoint … Insertion) share one tier so the cursor's nearest feature wins
/// among them — a circle's Center must not mask its Quadrants just by rank
/// (#420). Continuous snaps keep their individual lower tiers, preserving the
/// #118 guarantee that they never suppress a discrete snap in the aperture.
///
/// Perpendicular is a point snap too: it is only offered from a base point,
/// as the feet seen from it, so it ranks by distance with the others. In the
/// continuous tiers the rim-hover Center (tier 1) hid a foot sitting right
/// under the cursor on any circle or arc (#1914), as it once did Tangent.
pub fn snap_tier(t: SnapType) -> u8 {
    match t {
        SnapType::Endpoint
        | SnapType::Perpendicular
        | SnapType::Intersection
        | SnapType::ApparentIntersection
        | SnapType::Midpoint
        | SnapType::Center
        | SnapType::GeometricCenter
        | SnapType::Node
        | SnapType::Quadrant
        | SnapType::Insertion
        // Solid B-rep snaps are discrete like the 2D ones above.
        | SnapType::Vertex
        | SnapType::EdgeMidpoint
        | SnapType::FaceCenter
        | SnapType::Knot => 0,
        // The face-continuous modes slot alongside their 2D analogues —
        // without these arms the sub-priority fallback would rank them
        // below Grid.
        SnapType::FacePerpendicular => 9,
        // A cloud has points nearly everywhere: like Nearest, they give way to
        // the points of objects.
        SnapType::NearestFace | SnapType::CloudNode => 13,
        other => snap_priority(other),
    }
}

/// World-coordinate precision for identifying the same physical point.
/// Never use the view's grid spacing: at a coarse zoom it can treat two
/// distinct vertices several metres apart as a single OTRACK reference.
fn tracking_point_tolerance(p: DVec3) -> f64 {
    1e-8_f64.max(2e-12 * p.x.abs().max(p.y.abs()))
}

/// Rank only tracking rays which were calculated from acquired points in
/// this exact frame. A small bias toward the same origin/axis prevents guide
/// lines from swapping at nearly identical cursor distances.
fn otrack_ray_score(
    previous: Option<(DVec3, DVec3)>,
    base: DVec3,
    dir: DVec3,
    distance_px: f32,
) -> f32 {
    let retained = previous.is_some_and(|(old_base, old_dir)| {
        (old_base - base).length_squared() < 1e-12 && old_dir.dot(dir).abs() > 0.9999
    });
    distance_px - if retained { 4.0 } else { 0.0 }
}

/// Maximum distance advantage (screen pixels) a competing point may have
/// while the user's currently acquired, still-valid point remains selected.
/// This is *not* an additional capture radius and introduces no dwell delay.
const SNAP_HOLD_MARGIN_PX: f32 = 5.0;

/// The old point must be rediscovered from this frame's actual geometry.
/// In particular, a Nearest/Extension (cursor-dependent) point cannot be held.
fn same_discrete_snap(old: SnapResult, world: DVec3, kind: SnapType) -> bool {
    snap_tier(kind) == 0
        && !kind.is_3d()
        && old.snap_type == kind
        && (old.world - world).length_squared() <= 1e-12
}

fn keep_stable_snap(
    best: Option<SnapResult>,
    retained: Option<(SnapResult, f32)>,
    cursor: Point,
) -> Option<SnapResult> {
    let (Some(challenger), Some((incumbent, distance2))) = (best, retained) else {
        return best;
    };
    // Higher-priority modes (e.g. any discrete point over Nearest) always
    // win immediately. A prior point must remain within the normal aperture;
    // it is never artificially extended by the hold margin.
    if snap_tier(challenger.snap_type) != snap_tier(incumbent.snap_type) {
        return Some(challenger);
    }
    let challenger_d2 = dist2(challenger.screen, cursor);
    if distance2.sqrt() <= challenger_d2.sqrt() + SNAP_HOLD_MARGIN_PX {
        Some(incumbent)
    } else {
        Some(challenger)
    }
}

/// The snap that moves the drawn point. A marker farther than the aperture
/// (the hovered object's nearest point, #1914) is only shown: the rubber band
/// stays on the cursor until the cursor comes near it, and a click still takes
/// it (#2882). Grid snap always moves the point. `cursor` and the marker must
/// share one pixel frame.
pub fn pulling_snap(
    snap: Option<SnapResult>,
    cursor: Point,
    radius_px: f32,
) -> Option<SnapResult> {
    snap.filter(|hit| {
        hit.snap_type == SnapType::Grid || dist2(hit.screen, cursor) <= radius_px * radius_px
    })
}

/// A fixed point that only the settled pass finds: the live pass never
/// evaluates these kinds, and the point does not follow the cursor (a deferred
/// pick's does, so it is left out).
fn settled_only(hit: &SnapResult) -> bool {
    hit.deferred.is_none()
        && matches!(
            hit.snap_type,
            SnapType::ApparentIntersection | SnapType::Perpendicular | SnapType::Tangent
        )
}

/// A discrete point offered from beyond the aperture by the object under the
/// cursor (#1914): only the settled pass makes that offer.
fn hover_offer(hit: &SnapResult, cursor: Point, radius_px: f32) -> bool {
    matches!(
        hit.snap_type,
        SnapType::Endpoint
            | SnapType::Midpoint
            | SnapType::Center
            | SnapType::GeometricCenter
            | SnapType::Node
            | SnapType::Quadrant
            | SnapType::Insertion
            | SnapType::Vertex
            | SnapType::EdgeMidpoint
            | SnapType::FaceCenter
            | SnapType::Knot
    ) && dist2(hit.screen, cursor) >= radius_px * radius_px
}

/// The live pass's snap, keeping a settled pass's marker the live pass cannot
/// produce: an Apparent Intersection, PER or TAN while it stays in the
/// aperture, and the hovered object's offer while `still_hovered` says the
/// cursor is still on that object. Dropping them, every moved pixel blanked
/// the marker until the cursor rested again, and it blinked. The two then
/// rank as in a full pick. `previous` and `cursor` share one frame.
pub fn keep_settled_only(
    live: Option<SnapResult>,
    previous: Option<SnapResult>,
    cursor: Point,
    radius_px: f32,
    still_hovered: impl FnOnce(&SnapResult) -> bool,
) -> Option<SnapResult> {
    let kept = previous.filter(|hit| {
        if settled_only(hit) {
            dist2(hit.screen, cursor) <= radius_px * radius_px
        } else {
            hover_offer(hit, cursor, radius_px) && still_hovered(hit)
        }
    });
    merge_snap(live, kept, cursor)
}

/// Whether the cursor is still on the object `hit` came from, judged as the
/// settled pass judges a hovered object (#1914): within `reach_px`, the
/// snapper's [`Snapper::hover_reach_px`].
#[allow(clippy::too_many_arguments)]
pub fn hovers_source<W: WireSource + ?Sized>(
    hit: &SnapResult,
    wires: &W,
    cursor_world: DVec3,
    cursor_screen: Point,
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
    reach_px: f32,
) -> bool {
    let Some(handle) = hit.source.map(|source| source.handle) else {
        return false;
    };
    wires
        .iter()
        .filter(|wire| wire_source(wire).is_some_and(|source| source.handle == handle))
        .any(|wire| {
            (1..wire.points.len()).any(|i| {
                let foot = nearest_on_segment(cursor_world, wp_f64(wire, i - 1), wp_f64(wire, i));
                dist2(world_to_screen(foot, view_rot, eye, bounds), cursor_screen) < reach_px * reach_px
            })
        })
}

/// The live snap with a deferred TAN/PER beside it, ranked as the full pass
/// ranks one: behind every fixed point, before Nearest on the same spot.
pub fn merge_deferred(
    live: Option<SnapResult>,
    deferred: Option<SnapResult>,
    cursor: Point,
) -> Option<SnapResult> {
    let (Some(hit), Some(offer)) = (live, deferred) else {
        return live.or(deferred);
    };
    let rank = (snap_tier(hit.snap_type), dist2(hit.screen, cursor), snap_priority(hit.snap_type));
    let wins = snap_better(
        snap_tier(SnapType::Nearest),
        dist2(offer.screen, cursor),
        snap_priority(SnapType::Parallel),
        rank,
    );
    Some(if wins { offer } else { hit })
}

/// Merge two live feature passes while retaining a snap confirmed by either
/// pass under the same hysteresis rule used by a full pick.
pub fn merge_stable_preview(
    a: Option<SnapResult>,
    b: Option<SnapResult>,
    cursor: Point,
    previous: Option<SnapResult>,
) -> Option<SnapResult> {
    let best = merge_snap(a, b, cursor);
    let retained = previous.and_then(|old| {
        [a, b]
            .into_iter()
            .flatten()
            .find(|hit| same_discrete_snap(old, hit.world, hit.snap_type))
            .map(|hit| (hit, dist2(hit.screen, cursor)))
    });
    keep_stable_snap(best, retained, cursor)
}

/// Merge paper and viewport snaps using the engine's ordering.
/// Both screen positions must use canvas pixels.
pub fn merge_snap(
    a: Option<SnapResult>,
    b: Option<SnapResult>,
    cursor: Point,
) -> Option<SnapResult> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (at, asub) = (snap_tier(a.snap_type), snap_priority(a.snap_type));
            let (bt, bsub) = (snap_tier(b.snap_type), snap_priority(b.snap_type));
            let bd2 = dist2(b.screen, cursor);
            let ad2 = dist2(a.screen, cursor);
            if snap_better(bt, bd2, bsub, (at, ad2, asub)) {
                Some(b)
            } else {
                Some(a)
            }
        }
        (some, None) | (None, some) => some,
    }
}

/// Candidate ordering: tier first, then cursor distance, and only when two
/// candidates are effectively equidistant (coincident features) the classic
/// sub-priority — so an Endpoint still beats an Intersection sitting on the
/// exact same point. Distances are screen-px²; 4.0 ≈ a 2 px coincidence band.
pub fn snap_better(tier: u8, d2: f32, sub: u8, best: (u8, f32, u8)) -> bool {
    let (bt, bd2, bsub) = best;
    if tier != bt {
        return tier < bt;
    }
    // Two endpoints have the same priority. In the coincidence band an
    // exact endpoint must not lose to a neighbour just because the spatial
    // index happened to visit that neighbour first.
    if (d2 - bd2).abs() > 4.0 || (sub == bsub && sub == snap_priority(SnapType::Endpoint)) {
        return d2 < bd2;
    }
    sub < bsub
}

pub fn snap_priority(t: SnapType) -> u8 {
    match t {
        SnapType::Endpoint => 0,
        SnapType::Intersection => 1,
        SnapType::ApparentIntersection => 2,
        SnapType::Midpoint => 3,
        SnapType::Center | SnapType::GeometricCenter => 4,
        SnapType::Node => 5,
        SnapType::Quadrant => 6,
        SnapType::Insertion => 7,
        SnapType::ObjectPick => 8,
        SnapType::Perpendicular => 9,
        SnapType::Tangent => 10,
        SnapType::Parallel => 11,
        SnapType::Extension => 12,
        SnapType::Nearest => 13,
        SnapType::Grid => 14,
        // 3D discretes sort after the 2D ones so a coincident 2D feature wins
        // the tie-break; distance still decides first (`snap_better`). The
        // face-continuous modes slot alongside their 2D analogues.
        SnapType::Vertex => 15,
        SnapType::EdgeMidpoint => 16,
        SnapType::FaceCenter => 17,
        SnapType::Knot => 18,
        SnapType::FacePerpendicular => 19,
        SnapType::NearestFace => 20,
        SnapType::CloudNode => 21,
    }
}

// ── Geometric helpers ─────────────────────────────────────────────────────

/// Tracking directions through `p`, in one pass: the alignment ray along each
/// segment that ENDS at `p`, and the perpendicular of each segment that PASSES
/// THROUGH it.
///
/// The two ask different questions of the same segments, and the scan is the
/// expensive part — asking separately would walk the whole drawing twice for
/// every acquisition. Both are deduped by near-parallelism and capped.
///
/// Edge rays let the cursor track a segment's extension rather than only the
/// ortho/polar axes (#219); their sign is kept, because Extension needs to know
/// which way the segment left the corner, so two opposite collinear edges stay
/// distinct. Perpendicular rays are OTRACK's alone and describe an infinite
/// line, so one direction covers both sides (#695).
///
/// Scanned once, at acquisition — not per move. The edge list is empty when `p`
/// is not a segment endpoint (midpoint / centre / node), which is what makes it
/// double as the endpoint test.
fn tracking_dirs_at<W: WireSource + ?Sized>(p: DVec3, wires: &W) -> (Vec<DVec3>, Vec<DVec3>) {
    // Acquired points and reconstructed wire vertices are both f64. Keep a
    // small scale-aware window for double-single reconstruction residuals
    // without allowing unrelated UTM-scale vertices to match.
    let tol = 1e-8_f64.max(2e-12 * p.x.abs().max(p.y.abs()));
    let tol2 = tol * tol;
    let mut edges: Vec<DVec3> = Vec::new();
    let mut perps: Vec<DVec3> = Vec::new();
    let mut consider = |a: DVec3, b: DVec3| {
        if !a.x.is_finite() || !b.x.is_finite() {
            return false;
        }
        let seg_len = {
            let seg = b - a;
            (seg.x * seg.x + seg.y * seg.y).sqrt()
        };
        if seg_len < 1e-9 {
            return false;
        }
        let at_a = (a - p).length_squared() < tol2;
        let at_b = (b - p).length_squared() < tol2;

        if at_a || at_b {
            // Store the outward ray from the acquired endpoint.
            let seg = if at_a { a - b } else { b - a };
            let d = DVec3::new(seg.x / seg_len, seg.y / seg_len, 0.0);
            if !edges.iter().any(|e| e.x * d.x + e.y * d.y > 0.99996) {
                edges.push(d);
            }
        }

        // A perpendicular needs only that `p` lie on the segment — the whole
        // point of #695 is tracking away from a point partway along a line, not
        // just from its ends.
        if at_a || at_b || (nearest_on_segment(p, a, b) - p).length_squared() <= tol2 {
            let seg = b - a;
            let perp = DVec3::new(-seg.y / seg_len, seg.x / seg_len, 0.0);
            // Opposite perpendiculars describe the same infinite tracking line.
            let known = |list: &[DVec3]| {
                list.iter()
                    .any(|d| (d.x * perp.x + d.y * perp.y).abs() > 0.99996)
            };
            // Also skip a perpendicular that lands on a direction the edge rays
            // already cover: at a square corner one segment's perpendicular is
            // the other's own ray, and two rays down the same line are two
            // things for the cursor to choose between that look identical.
            if !known(&perps) && !known(&edges) {
                perps.push(perp);
            }
        }

        edges.len() >= 6 && perps.len() >= 6
    };
    // A chain (polyline) keeps its straight segments even when an arc
    // segment gives it quadrants.
    let is_round = |wire: &WireModel| {
        wire.key_vertices.is_empty()
            && wire
                .snap_pts
                .iter()
                .any(|(_, hint)| matches!(hint, SnapHint::Quadrant | SnapHint::Center))
    };
    if let Some(segments) = indexed_segments(wires) {
        for segment in segments {
            if wires.source_wire(segment.wire).is_some_and(&is_round) {
                continue;
            }
            if consider(segment.a, segment.b) {
                break;
            }
        }
        return (edges, perps);
    }
    'outer: for wire in wires.iter() {
        if is_round(wire) {
            continue;
        }
        let n = wire.points.len();
        if n < 2 {
            continue;
        }
        for i in 0..n - 1 {
            let a = wp_f64(wire, i);
            let b = wp_f64(wire, i + 1);
            if consider(a, b) {
                break 'outer;
            }
        }
    }
    (edges, perps)
}

#[derive(Clone, Copy)]
struct IndexedSegment {
    wire: u32,
    a: DVec3,
    b: DVec3,
}

impl IndexedSegment {
    fn min_x(self) -> f64 {
        self.a.x.min(self.b.x)
    }

    fn max_x(self) -> f64 {
        self.a.x.max(self.b.x)
    }

    fn min_y(self) -> f64 {
        self.a.y.min(self.b.y)
    }

    fn max_y(self) -> f64 {
        self.a.y.max(self.b.y)
    }
}

pub(crate) const LIVE_INTERSECTION_MAX_WIRES: usize = 48;

fn live_intersection_fits<'a>(
    wires: impl Iterator<Item = &'a WireModel>,
    indexed_segments: Option<usize>,
) -> bool {
    const MAX_SEGMENTS: usize = 64;
    const MAX_TANGENT_GEOMETRIES: usize = 48;
    const MAX_KEY_VERTICES: usize = 256;
    let mut segments = indexed_segments.unwrap_or(0);
    let mut tangent_geometries = 0;
    let mut key_vertices = 0;
    for wire in wires {
        if indexed_segments.is_none() {
            segments += wire.points.len().saturating_sub(1);
        }
        tangent_geometries += wire.tangent_geoms.len().max(usize::from(wire.tangent_from_points));
        key_vertices += wire.key_vertices.len();
        if segments > MAX_SEGMENTS
            || tangent_geometries > MAX_TANGENT_GEOMETRIES
            || key_vertices > MAX_KEY_VERTICES
        {
            return false;
        }
    }
    segments <= MAX_SEGMENTS
}

const MAX_INDEXED_PAIRWISE_WORK: usize = 500_000;

thread_local! {
    // The fused sweeps buffer their accepted hits so an over-budget sweep can
    // discard them wholesale (matching the old counting pass's bail). Keeping
    // the buffer alive across `snap` calls — rather than allocating per call —
    // leaves its pages mapped and avoids recurring page-fault stalls. The
    // initializer is already wrapped in `const {}`; the allow silences a
    // `missing_const_for_thread_local` false positive on this shape.
    #[allow(clippy::missing_const_for_thread_local)]
    static SWEEP_PENDING: std::cell::RefCell<Vec<(DVec3, Point, u32, u32)>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

fn has_exact_curve(wire: &WireModel) -> bool {
    wire.tangent_geoms
        .iter()
        .any(|geom| !matches!(geom, TangentGeom::Line { .. }))
}

/// Temporary plan-view candidates for an unindexed source. A wire can
/// contribute to an exact curve pair even if none of its chords are close.
fn plan_intersection_segments<'a>(
    wires: &[&'a WireModel],
    cursor: DVec3,
    radius: f64,
    limit: usize,
) -> Option<(Vec<&'a WireModel>, Vec<IndexedSegment>)> {
    let mut near = Vec::new();
    let mut segments = Vec::new();
    for &wire in wires {
        let start = segments.len();
        for i in 1..wire.points.len() {
            let a = wp_f64(wire, i - 1);
            let b = wp_f64(wire, i);
            if !a.is_finite()
                || !b.is_finite()
                || a.x.min(b.x) > cursor.x + radius
                || a.x.max(b.x) < cursor.x - radius
                || a.y.min(b.y) > cursor.y + radius
                || a.y.max(b.y) < cursor.y - radius
            {
                continue;
            }
            if segments.len() == limit {
                return None;
            }
            segments.push(IndexedSegment {
                wire: near.len() as u32,
                a,
                b,
            });
        }
        if segments.len() != start || has_exact_curve(wire) {
            if near.len() == limit {
                return None;
            }
            near.push(wire);
        }
    }
    Some((near, segments))
}

fn indexed_segments<W: WireSource + ?Sized>(wires: &W) -> Option<Vec<IndexedSegment>> {
    let refs = wires.segments()?;
    Some(
        refs.iter()
            .filter_map(|seg| {
                let wire = wires.source_wire(seg.wire)?;
                let start = seg.start as usize;
                // A POINT's glyph is picked, never snapped: it offers a Node only.
                if start + 1 >= wire.points.len() || wire.is_node_marker() {
                    return None;
                }
                let a = wp_f64(wire, start);
                let b = wp_f64(wire, start + 1);
                (a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite())
                    .then_some(IndexedSegment {
                        wire: seg.wire,
                        a,
                        b,
                    })
            })
            .collect(),
    )
}

/// Reconstruct the absolute f64 position of wire vertex `i` from its
/// double-single high/low pair. At UTM-scale coordinates the `points` (high)
/// f32 alone is ~0.5 m off; adding the low residual restores f64 precision so
/// computed snaps (nearest/perp/intersection/extension) land on the geometry.
#[inline]
fn wp_f64(wire: &WireModel, i: usize) -> glam::DVec3 {
    let h = wire.points[i];
    let l = wire.points_low.get(i).unwrap_or([0.0; 3]);
    glam::DVec3::new(
        h[0] as f64 + l[0] as f64,
        h[1] as f64 + l[1] as f64,
        h[2] as f64 + l[2] as f64,
    )
}

/// Closest point on segment [p0, p1] to `query`.
fn nearest_on_segment(query: glam::DVec3, p0: glam::DVec3, p1: glam::DVec3) -> glam::DVec3 {
    let d = p1 - p0;
    let len2 = d.x * d.x + d.y * d.y;
    if len2 < 1e-12 {
        return p0;
    }
    let t = ((query.x - p0.x) * d.x + (query.y - p0.y) * d.y) / len2;
    let t = t.clamp(0.0, 1.0);
    glam::DVec3::new(p0.x + t * d.x, p0.y + t * d.y, p0.z + t * d.z)
}

/// Foot of perpendicular from `query` to the line through [p0, p1] (XY plane, unclamped).
/// Returns `None` if the segment is degenerate.
fn perp_foot(query: glam::DVec3, p0: glam::DVec3, p1: glam::DVec3) -> Option<glam::DVec3> {
    let d = p1 - p0;
    let len2 = d.x * d.x + d.y * d.y;
    if len2 < 1e-12 {
        return None;
    }
    let t = ((query.x - p0.x) * d.x + (query.y - p0.y) * d.y) / len2;
    // Reject if the foot is far outside the segment (more than 2× segment length).
    if t < -1.0 || t > 2.0 {
        return None;
    }
    Some(glam::DVec3::new(
        p0.x + t * d.x,
        p0.y + t * d.y,
        p0.z + t * d.z,
    ))
}

/// True 3D intersection of a forward ray and a finite segment.
fn ray_segment_intersect_3d(
    ray_origin: glam::DVec3,
    ray_through: glam::DVec3,
    b0: glam::DVec3,
    b1: glam::DVec3,
) -> Option<glam::DVec3> {
    let d1x = ray_through.x - ray_origin.x;
    let d1y = ray_through.y - ray_origin.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;

    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-9 {
        return None;
    }

    let ex = b0.x - ray_origin.x;
    let ey = b0.y - ray_origin.y;

    let t = (ex * d2y - ey * d2x) / cross;
    let s = on_segment_param((ex * d1y - ey * d1x) / cross)?;

    if t < -SEGMENT_PARAM_EPS {
        return None;
    }
    let t = t.max(0.0);

    let za = ray_origin.z + t * (ray_through.z - ray_origin.z);
    let zb = b0.z + s * (b1.z - b0.z);
    let tol = 1e-6_f64.max(1e-9 * za.abs().max(zb.abs()));

    if (za - zb).abs() > tol {
        return None;
    }

    Some(glam::DVec3::new(
        ray_origin.x + t * d1x,
        ray_origin.y + t * d1y,
        0.5 * (za + zb),
    ))
}

// Coordinates for adapting wire geometry to the kernel intersection solver.
struct WirePlane {
    origin: DVec3,
    axis_x: DVec3,
    axis_y: DVec3,
    normal: DVec3,
}

impl WirePlane {
    fn to_2d(&self, p: DVec3) -> [f64; 2] {
        let rel = p - self.origin;
        [rel.dot(self.axis_x), rel.dot(self.axis_y)]
    }

    /// Projects a *direction*, not a location — for re-expressing another
    /// coplanar curve's own axis vector in this plane's 2D basis.
    fn dir_to_2d(&self, d: DVec3) -> [f64; 2] {
        [d.dot(self.axis_x), d.dot(self.axis_y)]
    }

    fn to_3d(&self, p: [f64; 2]) -> DVec3 {
        self.origin + self.axis_x * p[0] + self.axis_y * p[1]
    }

    fn contains(&self, p: DVec3, tol: f64) -> bool {
        (p - self.origin).dot(self.normal).abs() <= tol
    }
}

fn wire_plane(wire: &WireModel) -> Option<WirePlane> {
    for geom in &wire.tangent_geoms {
        let plane_axes = match geom {
            TangentGeom::Circle { center, .. } => Some((
                DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64),
                DVec3::X,
                DVec3::Y,
            )),
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                ..
            }
            | TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                ..
            } => Some((
                DVec3::new(center[0], center[1], center[2]),
                DVec3::new(axis_x[0], axis_x[1], axis_x[2]),
                DVec3::new(axis_y[0], axis_y[1], axis_y[2]),
            )),
            TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                ..
            } => {
                let origin = DVec3::new(center[0], center[1], center[2]);
                let n = DVec3::new(normal[0], normal[1], normal[2]).normalize();
                let major = DVec3::new(major_axis[0], major_axis[1], major_axis[2]);
                if major.length() <= 1e-12 {
                    None
                } else {
                    Some((origin, major.normalize(), n.cross(major.normalize())))
                }
            }
            TangentGeom::Line { .. } => None,
        };
        if let Some((origin, axis_x, axis_y)) = plane_axes {
            return Some(WirePlane {
                origin,
                axis_x,
                axis_y,
                normal: axis_x.cross(axis_y).normalize(),
            });
        }
    }
    None
}

/// Resolve a `TangentGeom::Line`'s f32 endpoints to the wire's f64
/// `key_vertices`. The two lists are not index-aligned in general — a split
/// polyline keeps every vertex but only its straight geoms, a center mark
/// stores two vertices per segment, a block entry appends per entity — so the
/// vertices are found by value. `cursor` carries the slot of the previous
/// match: the geoms come in vertex order, so the next pair sits at or just
/// after it and the scan is amortised linear over the wire rather than
/// quadratic (a dense contour polyline is checked against every curved wire
/// in the aperture on each cursor move).
fn tangent_line_endpoints(
    wire: &WireModel,
    p1: [f32; 3],
    p2: [f32; 3],
    cursor: &mut usize,
) -> (DVec3, DVec3) {
    if wire.points.len() == 2 && (wire.tangent_from_points || wire.tangent_geoms.len() == 1) {
        return (wp_f64(wire, 0), wp_f64(wire, 1));
    }

    let matches = |vertex: [f64; 3], point: [f32; 3]| {
        (vertex[0] as f32 - point[0]).abs() < 1e-3
            && (vertex[1] as f32 - point[1]).abs() < 1e-3
            && (vertex[2] as f32 - point[2]).abs() < 1e-3
    };
    let count = wire.key_vertices.len();
    if count >= 2 {
        for step in 0..count {
            let start = (*cursor + step) % count;
            let end = (start + 1) % count;
            if matches(wire.key_vertices[start], p1) && matches(wire.key_vertices[end], p2) {
                *cursor = end;
                return (
                    DVec3::from_array(wire.key_vertices[start]),
                    DVec3::from_array(wire.key_vertices[end]),
                );
            }
        }
    }

    (
        Vec3::from_array(p1).as_dvec3(),
        Vec3::from_array(p2).as_dvec3(),
    )
}

fn curves_in_frame(wire: &WireModel, frame: &WirePlane, tol: f64) -> Option<Vec<Curve>> {
    use ocs_geom::geom2d::{
        Arc as KArc, Circle as KCircle, Ellipse as KEllipse, EllipseArc as KEllipseArc,
        Line as KLine,
    };

    let mut curves = Vec::new();

    if wire.tangent_geoms.is_empty() {
        if wire.points.len() != 2 {
            return None;
        }
        let (p0, p1) = (wp_f64(wire, 0), wp_f64(wire, 1));
        if !frame.contains(p0, tol) || !frame.contains(p1, tol) {
            return None;
        }
        return Some(vec![Curve::Line(KLine {
            start: frame.to_2d(p0),
            end: frame.to_2d(p1),
        })]);
    }

    let angle_in_frame = |world_point: DVec3, centre: DVec3| {
        let (p2, c2) = (frame.to_2d(world_point), frame.to_2d(centre));
        (p2[1] - c2[1]).atan2(p2[0] - c2[0])
    };

    let mut vertex_cursor = 0usize;
    for geom in &wire.tangent_geoms {
        match geom {
            TangentGeom::Line { p1, p2 } => {
                let (p1, p2) = tangent_line_endpoints(wire, *p1, *p2, &mut vertex_cursor);
                if !frame.contains(p1, tol) || !frame.contains(p2, tol) {
                    return None;
                }
                curves.push(Curve::Line(KLine {
                    start: frame.to_2d(p1),
                    end: frame.to_2d(p2),
                }));
            }
            TangentGeom::Circle { center, radius } => {
                let c = DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64);
                if DVec3::Z.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                curves.push(Curve::Circle(KCircle {
                    centre: frame.to_2d(c),
                    radius: *radius as f64,
                }));
            }
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                radius,
            } => {
                let c = DVec3::new(center[0], center[1], center[2]);
                let n = DVec3::new(axis_x[0], axis_x[1], axis_x[2])
                    .cross(DVec3::new(axis_y[0], axis_y[1], axis_y[2]))
                    .normalize();
                if n.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                curves.push(Curve::Circle(KCircle {
                    centre: frame.to_2d(c),
                    radius: *radius,
                }));
            }
            TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => {
                let c = DVec3::new(center[0], center[1], center[2]);
                let (ax, ay) = (
                    DVec3::new(axis_x[0], axis_x[1], axis_x[2]),
                    DVec3::new(axis_y[0], axis_y[1], axis_y[2]),
                );
                let n = ax.cross(ay).normalize();
                if n.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                let arc = KArc {
                    centre: frame.to_2d(c),
                    radius: *radius,
                    start_angle: *start_angle,
                    end_angle: *end_angle,
                };
                let sweep = arc.sweep();
                if (sweep - std::f64::consts::TAU).abs() <= 1e-12 {
                    curves.push(Curve::Circle(KCircle {
                        centre: arc.centre,
                        radius: *radius,
                    }));
                } else {
                    let boundary = if n.dot(frame.normal) < 0.0 {
                        *end_angle
                    } else {
                        *start_angle
                    };
                    let start_angle = angle_in_frame(
                        c + *radius * (boundary.cos() * ax + boundary.sin() * ay),
                        c,
                    );
                    curves.push(Curve::Arc(KArc {
                        start_angle,
                        end_angle: start_angle + sweep,
                        ..arc
                    }));
                }
            }
            TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let c = DVec3::new(center[0], center[1], center[2]);
                let ell_normal = DVec3::new(normal[0], normal[1], normal[2]).normalize();
                if ell_normal.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                let major = DVec3::new(major_axis[0], major_axis[1], major_axis[2]);
                let major_radius = major.length();
                if major_radius <= 1e-12 {
                    return None;
                }
                let minor_radius = major_radius * *minor_axis_ratio;
                let dir2d = frame.dir_to_2d(major / major_radius);
                let len = (dir2d[0] * dir2d[0] + dir2d[1] * dir2d[1]).sqrt();
                if len <= 1e-12 {
                    return None;
                }
                let major_axis_2d = [dir2d[0] / len, dir2d[1] / len];
                let (start_parameter, end_parameter) = if ell_normal.dot(frame.normal) < 0.0 {
                    (-*end_param, -*start_param)
                } else {
                    (*start_param, *end_param)
                };
                curves.push(Curve::Ellipse(KEllipseArc {
                    ellipse: KEllipse {
                        centre: frame.to_2d(c),
                        major_radius,
                        minor_radius,
                        major_axis: major_axis_2d,
                    },
                    start_parameter,
                    end_parameter,
                }));
            }
        }
    }

    Some(curves)
}

/// Perpendicular feet from `from` onto a wire's exact curves, or `None` when
/// the wire has no curved geometry and its segments are already exact.
/// The point on a curved wire's exact geometry nearest `to`, or `None` when
/// the wire has no curved geometry and its segments are already exact.
fn exact_nearest(wire: &WireModel, to: DVec3) -> Option<DVec3> {
    if wire.tangent_geoms.is_empty() {
        return None;
    }
    let frame = wire_plane(wire)?;
    let curves = curves_in_frame(wire, &frame, 1e-7)?;
    let to2 = frame.to_2d(to);
    let best = curves
        .iter()
        .map(|curve| ocs_geom::geom2d::nearest_to(curve, to2).point)
        .min_by(|a, b| {
            let da = (a[0] - to2[0]).powi(2) + (a[1] - to2[1]).powi(2);
            let db = (b[0] - to2[0]).powi(2) + (b[1] - to2[1]).powi(2);
            da.total_cmp(&db)
        })?;
    Some(frame.to_3d(best))
}

/// Exact curve description plus the point under the cursor, for a deferred
/// TAN/PER pick. `at` is only a hint for choosing among solver solutions.
fn deferred_curve_at(
    tg: &TangentGeom,
    wire: &WireModel,
    cursor_world: DVec3,
    cursor_screen: Point,
    view_rot: Mat4,
    eye: DVec3,
    bounds: Rectangle,
    vertex_cursor: &mut usize,
    curved_hint: &mut Option<DVec3>,
) -> Option<(DeferredCurve, DVec3)> {
    let curve = match *tg {
        TangentGeom::Line { p1, p2 } => {
            let (a, b) = tangent_line_endpoints(wire, p1, p2, vertex_cursor);
            DeferredCurve::Line { p1: a, p2: b }
        }
        TangentGeom::Circle { center, radius } => DeferredCurve::Circle {
            center: DVec3::from_array(center.map(f64::from)),
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            radius: radius as f64,
        },
        TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            radius,
        } => DeferredCurve::Circle {
            center: DVec3::from_array(center),
            axis_x: DVec3::from_array(axis_x),
            axis_y: DVec3::from_array(axis_y),
            radius,
        },
        TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => DeferredCurve::Arc {
            center: DVec3::from_array(center),
            axis_x: DVec3::from_array(axis_x),
            axis_y: DVec3::from_array(axis_y),
            radius,
            start: start_angle,
            end: end_angle,
        },
        TangentGeom::PlanarEllipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            start_param,
            end_param,
        } => DeferredCurve::Ellipse {
            center: DVec3::from_array(center),
            major_axis: DVec3::from_array(major_axis),
            normal: DVec3::from_array(normal),
            minor_axis_ratio,
            start: start_param,
            end: end_param,
        },
    };
    let at = if let DeferredCurve::Line { p1, p2 } = curve {
        nearest_on_segment(cursor_world, p1, p2)
    } else {
        *curved_hint.get_or_insert_with(|| {
            wire.points
            .iter()
            .map(|_| ())
            .enumerate()
            .filter_map(|(i, _)| {
                let p = wp_f64(wire, i);
                p.is_finite().then_some(p)
            })
            .min_by(|a, b| {
                let sa = world_to_screen(*a, view_rot, eye, bounds);
                let sb = world_to_screen(*b, view_rot, eye, bounds);
                dist2(sa, cursor_screen)
                    .total_cmp(&dist2(sb, cursor_screen))
            })
            .unwrap_or(cursor_world)
        })
    };
    at.is_finite().then_some((curve, at))
}

/// Where a forward ray from `origin` through `through` crosses a wire's
/// exact curves. `None` when the wire has no curve (its segments are exact),
/// or the ray leaves the wire's plane.
fn exact_ray_intersections(wire: &WireModel, origin: DVec3, through: DVec3) -> Option<Vec<DVec3>> {
    const PLANE_TOL: f64 = 1e-7;
    let frame = wire_plane(wire)?;
    if !frame.contains(origin, PLANE_TOL) || !frame.contains(through, PLANE_TOL) {
        return None;
    }
    let curves = curves_in_frame(wire, &frame, PLANE_TOL)?;
    if curves.iter().all(|c| matches!(c, Curve::Line(_))) {
        return None;
    }
    let dir = (through - origin).normalize_or_zero();
    if dir == DVec3::ZERO {
        return None;
    }
    // A segment that runs well past every point of the wire stands in for
    // the ray (a preview wire's bounds are unbounded, so not those).
    let reach = (0..wire.points.len())
        .map(|i| wp_f64(wire, i))
        .filter(|p| p.is_finite())
        .map(|p| (p - origin).length())
        .fold(0.0, f64::max)
        * 2.0
        + 1.0;
    let ray = Curve::Line(ocs_geom::geom2d::Line {
        start: frame.to_2d(origin),
        end: frame.to_2d(origin + dir * reach),
    });
    let tolerance = ocs_geom::geom2d::Tolerance::new(1e-9_f64.max(PLANE_TOL));
    Some(
        curves
            .iter()
            .flat_map(|curve| ocs_geom::geom2d::intersect(&ray, curve, tolerance))
            .map(|crossing| frame.to_3d(crossing.point))
            .collect(),
    )
}

fn exact_perpendicular_feet(wire: &WireModel, from: DVec3) -> Option<Vec<DVec3>> {
    let frame = wire_plane(wire)?;
    let curves = curves_in_frame(wire, &frame, 1e-7)?;
    let from = frame.to_2d(from);
    Some(
        curves
            .iter()
            .flat_map(|curve| ocs_geom::geom2d::perpendicular_from(curve, from))
            .map(|foot| frame.to_3d(foot.point))
            .collect(),
    )
}

// Bound the inverse of the orthographic XY map, including a rotated or
// non-square view. The extra pixels cover rounding at the aperture boundary.
fn plan_intersection_radius(
    view: Mat4, eye: DVec3, bounds: Rectangle, cursor: DVec3, screen: Point, radius: f32,
) -> Option<f64> {
    if view.row(3) != glam::Vec4::W || view.z_axis.x != 0.0 || view.z_axis.y != 0.0 {
        return None;
    }
    let a = (view.x_axis.x * bounds.width) as f64 * 0.5;
    let b = (view.y_axis.x * bounds.width) as f64 * 0.5;
    let c = (view.x_axis.y * bounds.height) as f64 * 0.5;
    let d = (view.y_axis.y * bounds.height) as f64 * 0.5;
    let det = (a * d - b * c).abs();
    let norm2 = a*a + b*b + c*c + d*d;
    if det <= 1e-6 * norm2 {
        return None;
    }
    let offset = dist2(world_to_screen(cursor, view, eye, bounds), screen).sqrt();
    let r = (radius + offset + 2.0) as f64 * norm2.sqrt() / det;
    let pad = (cursor - eye).truncate().length() * f32::EPSILON as f64 * 8.0;
    let r = r + pad + 1e-5;
    r.is_finite().then_some(r)
}

// A slot lives only for one cursor sample. The reference pass can reorder
// wires or add new ones, so an ordinal alone cannot identify its geometry.
struct PreparedPlanCurves<'w> {
    wire: &'w WireModel,
    origin: DVec3,
    radius: f64,
    // None means the wire is not representable in this plane. A valid
    // empty list must still suppress spurious chord crossings.
    curves: Option<Vec<Curve>>,
}

fn prepare_plan_curves<'w>(
    slot: &mut Option<PreparedPlanCurves<'w>>,
    wire: &'w WireModel,
    frame: &WirePlane,
    radius: f64,
) {
    if slot.as_ref().is_some_and(|cached| {
        std::ptr::eq(cached.wire, wire)
            && cached.origin == frame.origin
            && cached.radius == radius
    }) {
        return;
    }
    let mut curves = curves_in_frame(wire, frame, INTERSECTION_PLANE_TOL);
    if let Some(curves) = &mut curves {
        // Validate the entire wire and recover its f64 vertices before filtering.
        // Keep full rings for arcs so a crossing outside the display chords survives.
        let near_ring = |centre: [f64; 2], r: f64| {
            let distance = centre[0].hypot(centre[1]);
            (distance - r.abs()).abs() <= radius + r.abs() * 1e-9
        };
        curves.retain(|curve| match curve {
            Curve::Line(line) => (0..2).all(|k| {
                line.start[k].min(line.end[k]) <= radius && line.start[k].max(line.end[k]) >= -radius
            }),
            Curve::Arc(arc) => near_ring(arc.centre, arc.radius),
            Curve::Circle(circle) => near_ring(circle.centre, circle.radius),
            _ => true,
        });
    }
    *slot = Some(PreparedPlanCurves {
        wire,
        origin: frame.origin,
        radius,
        curves,
    });
}

const INTERSECTION_PLANE_TOL: f64 = 1e-7;

fn exact_curve_pair(
    wire_a: &WireModel,
    wire_b: &WireModel,
) -> Option<(WirePlane, Vec<Curve>, Vec<Curve>)> {
    let frame = wire_plane(wire_a).or_else(|| wire_plane(wire_b))?;

    let curves_a = curves_in_frame(wire_a, &frame, INTERSECTION_PLANE_TOL)?;
    let curves_b = curves_in_frame(wire_b, &frame, INTERSECTION_PLANE_TOL)?;

    // Two lines have nothing this path can improve on (the segment sweep is
    // already exact for a straight pair); avoid the extra work.
    let a_all_lines = curves_a.iter().all(|c| matches!(c, Curve::Line(_)));
    let b_all_lines = curves_b.iter().all(|c| matches!(c, Curve::Line(_)));
    if a_all_lines && b_all_lines {
        return None;
    }

    Some((frame, curves_a, curves_b))
}

pub fn exact_curve_intersections(
    wire_a: &WireModel,
    wire_b: &WireModel,
) -> Option<Vec<DVec3>> {
    let (frame, a, b) = exact_curve_pair(wire_a, wire_b)?;
    Some(intersect_curves_in_frame(&frame, &a, &b))
}

fn intersect_curves_in_frame(frame: &WirePlane, curves_a: &[Curve], curves_b: &[Curve]) -> Vec<DVec3> {
    let tolerance = ocs_geom::geom2d::Tolerance::new(INTERSECTION_PLANE_TOL);
    let mut points: Vec<DVec3> = Vec::new();
    for ca in curves_a {
        for cb in curves_b {
            let crossings = ocs_geom::geom2d::intersect(ca, cb, tolerance);
            for c in crossings {
                let pt = frame.to_3d(c.point);
                if !points
                    .iter()
                    .any(|existing| existing.distance_squared(pt) <= 1e-12)
                {
                    points.push(pt);
                }
            }
        }
    }
    points
}

/// How far outside `[0, 1]` a segment parameter may fall from rounding alone.
/// A line drawn to end on another one (a T junction) meets it at exactly 0 or
/// 1, but the division can land a few ulps outside and reject the crossing.
const SEGMENT_PARAM_EPS: f64 = 1e-9;

/// A segment parameter inside `[0, 1]` up to rounding, clamped onto the
/// segment; `None` when it is truly off it.
fn on_segment_param(t: f64) -> Option<f64> {
    (-SEGMENT_PARAM_EPS..=1.0 + SEGMENT_PARAM_EPS)
        .contains(&t)
        .then(|| t.clamp(0.0, 1.0))
}

/// Two segments of the same polyline that merely meet at a shared endpoint
/// are neighbours, not a self-intersection.
///
/// Non-adjacent segments are allowed to intersect even when they belong to
/// the same WireModel.
fn segments_share_endpoint(a0: DVec3, a1: DVec3, b0: DVec3, b1: DVec3) -> bool {
    const EPS2: f64 = 1.0e-18;

    a0.distance_squared(b0) <= EPS2
        || a0.distance_squared(b1) <= EPS2
        || a1.distance_squared(b0) <= EPS2
        || a1.distance_squared(b1) <= EPS2
}
/// XY-plane segment-segment intersection.  Returns `None` if parallel or outside.
/// True 3D intersection of two segments: the point where their plan (XY)
/// projections cross **and** both segments are at the same height there. Returns
/// `None` when parallel in plan, out of range, or the segments only *appear* to
/// cross in plan because they sit at different Z — a real Intersection requires
/// the objects to actually meet, so that case is left to Apparent Intersection
/// (the view-space crossing). (#335)
fn seg_intersect_3d(
    a0: glam::DVec3,
    a1: glam::DVec3,
    b0: glam::DVec3,
    b1: glam::DVec3,
) -> Option<glam::DVec3> {
    let d1x = a1.x - a0.x;
    let d1y = a1.y - a0.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;
    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-9 {
        return None;
    } // parallel in plan
    let ex = b0.x - a0.x;
    let ey = b0.y - a0.y;
    let t = on_segment_param((ex * d2y - ey * d2x) / cross)?;
    let s = on_segment_param((ex * d1y - ey * d1x) / cross)?;
    // The plans cross; the segments truly meet only if they are at the same
    // height at that crossing. Different Z ⇒ they merely overlap in plan, which
    // is an apparent (view-dependent) intersection, not a real one.
    let za = a0.z + t * (a1.z - a0.z);
    let zb = b0.z + s * (b1.z - b0.z);
    let tol = 1e-6_f64.max(1e-9 * za.abs().max(zb.abs()));
    if (za - zb).abs() > tol {
        return None;
    }
    Some(glam::DVec3::new(
        a0.x + t * d1x,
        a0.y + t * d1y,
        0.5 * (za + zb),
    ))
}

/// Intersection of two infinite lines in the XY plane, each given by an origin
/// and a direction. Returns `None` when the lines are parallel.
fn line_intersect_xy(o1: DVec3, d1: DVec3, o2: DVec3, d2: DVec3) -> Option<DVec3> {
    let cross = d1.x * d2.y - d1.y * d2.x;
    if cross.abs() < 1e-15 {
        return None;
    }
    let ex = o2.x - o1.x;
    let ey = o2.y - o1.y;
    let t = (ex * d2.y - ey * d2.x) / cross;
    Some(DVec3::new(o1.x + d1.x * t, o1.y + d1.y * t, o1.z))
}

/// Screen-space 2D segment intersection.  Returns `(t, s)` parameters if found.
fn seg_intersect_2d(a0: Point, a1: Point, b0: Point, b1: Point) -> Option<(f32, f32)> {
    let d1x = a1.x - a0.x;
    let d1y = a1.y - a0.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;
    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-6 {
        return None;
    }
    let ex = b0.x - a0.x;
    let ey = b0.y - a0.y;
    let t = (ex * d2y - ey * d2x) / cross;
    let s = (ex * d1y - ey * d1x) / cross;
    if t < 0.0 || t > 1.0 || s < 0.0 || s > 1.0 {
        return None;
    }
    Some((t, s))
}

/// Returns the two external tangent points on an XY circle.
fn circle_tangent_points(p: Vec3, center: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
    let curve = ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle {
        centre: [center.x as f64, center.y as f64],
        radius: radius as f64,
    });
    let points = ocs_geom::geom2d::tangent_from(&curve, [p.x as f64, p.y as f64]);
    let [first, second] = points.as_slice() else {
        return None;
    };
    Some((
        Vec3::new(first.point[0] as f32, first.point[1] as f32, center.z),
        Vec3::new(second.point[0] as f32, second.point[1] as f32, center.z),
    ))
}

fn planar_circle_tangent_points(
    from: DVec3,
    center: [f64; 3],
    axis_x: [f64; 3],
    axis_y: [f64; 3],
    radius: f64,
) -> Vec<DVec3> {
    let plane = ocs_geom::space::Plane::from_axes(center, axis_x, axis_y);
    let Some(from) = plane.project(from.to_array()) else {
        return Vec::new();
    };
    let curve = ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle {
        centre: [0.0, 0.0],
        radius,
    });
    ocs_geom::geom2d::tangent_from(&curve, from)
        .into_iter()
        .map(|point| DVec3::from_array(plane.point_at(point.point)))
        .collect()
}

fn arc_tangent_points(
    from: DVec3,
    center: [f64; 3],
    axis_x: [f64; 3],
    axis_y: [f64; 3],
    radius: f64,
    start_angle: f64,
    end_angle: f64,
) -> Vec<DVec3> {
    let plane = ocs_geom::space::Plane::from_axes(center, axis_x, axis_y);
    let Some(from) = plane.project(from.to_array()) else {
        return Vec::new();
    };
    let curve = ocs_geom::geom2d::Curve::Arc(ocs_geom::geom2d::Arc {
        centre: [0.0, 0.0],
        radius,
        start_angle,
        end_angle,
    });
    ocs_geom::geom2d::tangent_from(&curve, from)
        .into_iter()
        .map(|point| DVec3::from_array(plane.point_at(point.point)))
        .collect()
}

/// Whether ellipse parameter `t` lies on the arc running counter-clockwise
/// from `start_param` to `end_param`. A zero or full-turn span is the whole
/// ellipse.
fn is_ellipse_param_on_arc(t: f64, start_param: f64, end_param: f64) -> bool {
    use std::f64::consts::TAU;
    let span = end_param - start_param;
    if span.abs() < 1e-9 || span.abs() >= TAU - 1e-9 {
        return true;
    }
    let sweep = span.rem_euclid(TAU);
    let along = (t - start_param).rem_euclid(TAU);
    along <= sweep + 1e-6 || along >= TAU - 1e-6
}

fn planar_ellipse_tangent_points(
    from: DVec3,
    center: DVec3,
    major_axis: DVec3,
    normal: DVec3,
    minor_axis_ratio: f64,
    start_param: f64,
    end_param: f64,
) -> Vec<DVec3> {
    let a = major_axis.length();
    let b = a * minor_axis_ratio;
    if a < 1e-9 || b < 1e-9 {
        return Vec::new();
    }
    let u_dir = major_axis / a;
    let n_hat = normal.normalize_or_zero();
    let v_dir = n_hat.cross(u_dir).normalize_or_zero();

    let d = from - center;
    let u0 = d.dot(u_dir);
    let v0 = d.dot(v_dir);
    let u_norm = u0 / a;
    let v_norm = v0 / b;
    let dist = (u_norm * u_norm + v_norm * v_norm).sqrt();
    if dist <= 1.0 + 1e-9 {
        return Vec::new();
    }

    let theta0 = v_norm.atan2(u_norm);
    let delta = (1.0 / dist).acos();
    let t0 = theta0 + delta;
    let t1 = theta0 - delta;

    let mut points = Vec::new();
    if is_ellipse_param_on_arc(t0, start_param, end_param) {
        points.push(center + u_dir * (a * t0.cos()) + v_dir * (b * t0.sin()));
    }
    if is_ellipse_param_on_arc(t1, start_param, end_param) {
        points.push(center + u_dir * (a * t1.cos()) + v_dir * (b * t1.sin()));
    }
    points
}

/// Snap to the extension of a ray beyond `origin` in `dir` direction.
/// Returns `None` if the cursor is not near the extension line.
fn extension_snap(
    cursor_world: glam::DVec3,
    origin: glam::DVec3,
    dir: glam::DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    radius_px: f32,
) -> Option<glam::DVec3> {
    let len2 = dir.x * dir.x + dir.y * dir.y;
    if len2 < 1e-12 {
        return None;
    }
    let t = ((cursor_world.x - origin.x) * dir.x + (cursor_world.y - origin.y) * dir.y) / len2;
    if t.abs() < 0.05 {
        return None;
    } // Skip only the immediate endpoint itself; allow both directions
    let world_pt = glam::DVec3::new(origin.x + t * dir.x, origin.y + t * dir.y, origin.z);
    let screen_pt = world_to_screen(world_pt, view_rot, eye, bounds);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
    if dist2(screen_pt, cursor_screen) > radius_px * radius_px {
        return None;
    }
    Some(world_pt)
}

/// Find acquired endpoint(s) whose full support line contains `snapped`, returning
/// their screen positions for Extension guides. The captured ray set persists
/// after its source geometry leaves the cursor-local spatial query.
fn extension_bases_screen(
    snapped: glam::DVec3,
    tracking_points: &[glam::DVec3],
    tracking_dirs: &[Vec<glam::DVec3>],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> (
    Option<Point>,
    Option<Point>,
    Option<(glam::DVec3, glam::DVec3)>,
) {
    let snapped_screen = world_to_screen(snapped, view_rot, eye, bounds);
    // Collect qualifying endpoints, off-ray distance measured in screen space so
    // the tolerance stays scale-independent at UTM coordinates (a world² test
    // would reject the crossing base once coordinates reach ~1e7).
    let mut found: Vec<(f32, glam::DVec3, glam::DVec3, Point)> = Vec::new();
    for (&origin, dirs) in tracking_points.iter().zip(tracking_dirs) {
        for &dir in dirs {
            let len2 = dir.x * dir.x + dir.y * dir.y;
            if len2 < 1e-12 {
                continue;
            }
            let t = ((snapped.x - origin.x) * dir.x + (snapped.y - origin.y) * dir.y) / len2;
            if t.abs() < 0.05 {
                continue;
            }
            let on = glam::DVec3::new(origin.x + t * dir.x, origin.y + t * dir.y, origin.z);
            let off = dist2(world_to_screen(on, view_rot, eye, bounds), snapped_screen);
            if off <= 4.0 {
                let base = world_to_screen(origin, view_rot, eye, bounds);
                found.push((off, origin, dir, base));
            }
        }
    }
    // Nearest-fit first, then keep up to two with distinct origins (collinear
    // segments sharing an endpoint must not draw the same guide twice).
    found.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut bases: [Option<Point>; 2] = [None, None];
    let mut origins: Vec<glam::DVec3> = Vec::new();
    let mut directions: Vec<glam::DVec3> = Vec::new();
    for (_, origin, dir, base) in found {
        if origins
            .iter()
            .any(|o| (*o - origin).length_squared() < 1e-12)
        {
            continue;
        }
        origins.push(origin);
        directions.push(dir);
        if bases[0].is_none() {
            bases[0] = Some(base);
        } else {
            bases[1] = Some(base);
            break;
        }
    }
    // `origins` is sorted nearest-fit first, so its head is the endpoint the
    // primary guide is drawn from — the one a typed distance measures along.
    (
        bases[0],
        bases[1],
        origins.first().copied().zip(directions.first().copied()),
    )
}

// ── Projection helpers ────────────────────────────────────────────────────

/// Project a world point to screen relative-to-eye: subtract the f64 eye first
/// so the result is precise at UTM-scale absolute coordinates (a full
/// view-projection with a ~1e7 translation cancels catastrophically in f32).
/// `view_rot` is the rotation-only view-projection (Camera::view_proj_rte).
fn world_to_screen(
    world: glam::DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Point {
    let rel = (world - eye).as_vec3();
    let ndc = view_rot.project_point3(rel);
    Point::new(
        (ndc.x + 1.0) * 0.5 * bounds.width,
        (1.0 - ndc.y) * 0.5 * bounds.height,
    )
}

#[inline]
fn dist2(a: Point, b: Point) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

/// Closest point on the 2D triangle (a, b, c) to `p`: the point, its squared
/// distance, and its barycentric weights for (a, b, c) so callers can lift
/// the result back to 3D. Used to land Nearest-to-face on a projected mesh
/// triangle.
pub fn closest_point_on_tri_2d(
    p: [f32; 2],
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
) -> ([f32; 2], f32, [f32; 3]) {
    let close = |q: [f32; 2], w: [f32; 3]| {
        let dx = p[0] - q[0];
        let dy = p[1] - q[1];
        (q, dx * dx + dy * dy, w)
    };
    // Barycentric region tests (Real-Time Collision Detection §5.1.5).
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ac = [c[0] - a[0], c[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let d1 = ab[0] * ap[0] + ab[1] * ap[1];
    let d2 = ac[0] * ap[0] + ac[1] * ap[1];
    if d1 <= 0.0 && d2 <= 0.0 {
        return close(a, [1.0, 0.0, 0.0]);
    }
    let bp = [p[0] - b[0], p[1] - b[1]];
    let d3 = ab[0] * bp[0] + ab[1] * bp[1];
    let d4 = ac[0] * bp[0] + ac[1] * bp[1];
    if d3 >= 0.0 && d4 <= d3 {
        return close(b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return close([a[0] + v * ab[0], a[1] + v * ab[1]], [1.0 - v, v, 0.0]);
    }
    let cp = [p[0] - c[0], p[1] - c[1]];
    let d5 = ab[0] * cp[0] + ab[1] * cp[1];
    let d6 = ac[0] * cp[0] + ac[1] * cp[1];
    if d6 >= 0.0 && d5 <= d6 {
        return close(c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return close([a[0] + w * ac[0], a[1] + w * ac[1]], [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return close(
            [b[0] + w * (c[0] - b[0]), b[1] + w * (c[1] - b[1])],
            [0.0, 1.0 - w, w],
        );
    }
    // Inside: barycentric interpolation.
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    close(
        [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w],
        [1.0 - v - w, v, w],
    )
}

/// Foot of the perpendicular from `base` onto the triangle (a, b, c):
/// `None` for degenerate triangles, a base already in the face plane
/// (perpendicular undefined), or a foot landing outside the triangle.
pub fn foot_on_triangle(
    base: glam::DVec3,
    a: glam::DVec3,
    b: glam::DVec3,
    c: glam::DVec3,
) -> Option<glam::DVec3> {
    let ab = b - a;
    let ac = c - a;
    let n = ab.cross(ac);
    let n2 = n.length_squared();
    if !(n2 > 1e-24) {
        return None;
    }
    let dist = (base - a).dot(n) / n2.sqrt();
    if dist.abs() <= 1e-9 {
        return None;
    }
    let foot = base - n * ((base - a).dot(n) / n2);
    // Inside test via barycentric areas (tolerant sliver at the rim).
    let v0 = c - a;
    let v1 = b - a;
    let v2 = foot - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= 1e-24 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / denom;
    let w = (d00 * d21 - d01 * d20) / denom;
    if v >= -1e-9 && w >= -1e-9 && v + w <= 1.0 + 1e-9 {
        Some(foot)
    } else {
        None
    }
}

/// The nearest line / polyline segment under the cursor as (unit direction,
/// world point on it), within `aperture_px` in screen space, or None.
/// Tessellated curves (circle / arc / ellipse) are skipped — they carry a
/// Center snap hint and "parallel to a curve" is meaningless. Used to acquire
/// the Parallel-snap reference. (#277)
fn nearest_segment<W: WireSource + ?Sized>(
    cursor_world: DVec3,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> Option<(DVec3, DVec3)> {
    let cs = world_to_screen(cursor_world, view_rot, eye, bounds);
    let mut best_d2 = aperture_px * aperture_px;
    let mut best: Option<(DVec3, DVec3)> = None;
    if let Some(segments) = indexed_segments(wires) {
        for segment in segments {
            let Some(wire) = wires.source_wire(segment.wire) else {
                continue;
            };
            if wire
                .snap_pts
                .iter()
                .any(|(_, h)| matches!(h, SnapHint::Center))
            {
                continue;
            }
            let sa = world_to_screen(segment.a, view_rot, eye, bounds);
            let sb = world_to_screen(segment.b, view_rot, eye, bounds);
            let d2 = dist2_to_segment(cs, sa, sb);
            if d2 < best_d2 {
                let dx = segment.b.x - segment.a.x;
                let dy = segment.b.y - segment.a.y;
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-9 {
                    best_d2 = d2;
                    let dir = DVec3::new(dx / l, dy / l, 0.0);
                    let np = nearest_on_segment(cursor_world, segment.a, segment.b);
                    best = Some((dir, np));
                }
            }
        }
        return best;
    }
    for wire in wires.iter() {
        if wire
            .snap_pts
            .iter()
            .any(|(_, h)| matches!(h, SnapHint::Center))
        {
            continue; // circle / arc / ellipse — no meaningful parallel
        }
        for i in 0..wire.points.len().saturating_sub(1) {
            let a = wp_f64(wire, i);
            let b = wp_f64(wire, i + 1);
            if !a.x.is_finite() || !b.x.is_finite() {
                continue;
            }
            let sa = world_to_screen(a, view_rot, eye, bounds);
            let sb = world_to_screen(b, view_rot, eye, bounds);
            let d2 = dist2_to_segment(cs, sa, sb);
            if d2 < best_d2 {
                let dx = b.x - a.x;
                let dy = b.y - a.y;
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-9 {
                    best_d2 = d2;
                    let dir = DVec3::new(dx / l, dy / l, 0.0);
                    let np = nearest_on_segment(cursor_world, a, b);
                    best = Some((dir, np));
                }
            }
        }
    }
    best
}

/// Perpendicular screen-space distance (px) from world point `q` to the infinite
/// line through `line_pt` along `line_dir`. Used to tell whether a hovered line
/// is the acquired parallel reference (same line) regardless of zoom. (#277)
fn screen_perp_dist(
    q: DVec3,
    line_pt: DVec3,
    line_dir: DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> f32 {
    let sq = world_to_screen(q, view_rot, eye, bounds);
    let s0 = world_to_screen(line_pt, view_rot, eye, bounds);
    let s1 = world_to_screen(line_pt + line_dir, view_rot, eye, bounds);
    let ex = s1.x - s0.x;
    let ey = s1.y - s0.y;
    let l = (ex * ex + ey * ey).sqrt();
    if l < 1e-6 {
        return dist2(sq, s0).sqrt();
    }
    (ex * (sq.y - s0.y) - ey * (sq.x - s0.x)).abs() / l
}

/// Squared distance from point p to line segment [a, b] in screen space.
fn dist2_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        let ex = p.x - a.x;
        let ey = p.y - a.y;
        return ex * ex + ey * ey;
    }
    let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
    let t = t.clamp(0.0, 1.0);
    let nx = a.x + t * dx - p.x;
    let ny = a.y + t * dy - p.y;
    nx * nx + ny * ny
}

/// Parameter t ∈ [0,1] of the closest point on segment [a,b] to p.
fn t_on_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return 0.0;
    }
    (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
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
mod ext_tests {
    use super::*;

    #[test]
    fn closest_point_on_triangle_2d_handles_inside_edge_and_vertex() {
        let (a, b, c) = ([0.0f32, 0.0], [10.0, 0.0], [0.0, 10.0]);
        // Interior → itself, with barycentric weights for (a, b, c).
        let (q, d2, w) = closest_point_on_tri_2d([2.0, 2.0], a, b, c);
        assert!((q[0] - 2.0).abs() < 1e-6 && (q[1] - 2.0).abs() < 1e-6);
        assert!(d2 < 1e-12);
        assert!(
            (w[0] - 0.6).abs() < 1e-6 && (w[1] - 0.2).abs() < 1e-6 && (w[2] - 0.2).abs() < 1e-6
        );
        // Outside near an edge → foot on the edge.
        let (q, d2, w) = closest_point_on_tri_2d([5.0, -3.0], a, b, c);
        assert!((q[0] - 5.0).abs() < 1e-6 && q[1].abs() < 1e-6);
        assert!((d2 - 9.0).abs() < 1e-6);
        assert!(w[2].abs() < 1e-6, "edge AB carries no C weight: {w:?}");
        // Outside near a vertex → the vertex.
        let (q, d2, _) = closest_point_on_tri_2d([-4.0, -3.0], a, b, c);
        assert!(q[0].abs() < 1e-6 && q[1].abs() < 1e-6);
        assert!((d2 - 25.0).abs() < 1e-6);
    }

    #[test]
    fn foot_on_triangle_needs_off_plane_base_and_inside_landing() {
        let (a, b, c) = (
            DVec3::new(0.0, 0.0, 5.0),
            DVec3::new(10.0, 0.0, 5.0),
            DVec3::new(0.0, 10.0, 5.0),
        );
        // Base below the face interior → foot straight above it.
        let foot = foot_on_triangle(DVec3::new(2.0, 3.0, 0.0), a, b, c).expect("interior foot");
        assert!((foot - DVec3::new(2.0, 3.0, 5.0)).length() < 1e-9);
        // Base outside the triangle's span → the foot misses it.
        assert!(foot_on_triangle(DVec3::new(9.0, 9.0, 0.0), a, b, c).is_none());
        // Base already in the face plane → perpendicular undefined.
        assert!(foot_on_triangle(DVec3::new(2.0, 3.0, 5.0), a, b, c).is_none());
    }

    #[test]
    fn snap3d_master_and_set_gate_independently_of_2d() {
        let mut s = Snapper::default();
        // Defaults: master on; every 3D mode configured except
        // Nearest-to-face, which would mask the discrete snaps.
        assert!(s.is_on_3d(SnapType::Vertex));
        assert!(s.is_on_3d(SnapType::EdgeMidpoint));
        assert!(!s.is_on_3d(SnapType::NearestFace));
        // The 2D master has no say over 3D modes.
        s.snap_enabled = false;
        assert!(s.is_on_3d(SnapType::Vertex));
        // Per-mode toggle.
        s.toggle_3d(SnapType::Vertex);
        assert!(!s.is_on_3d(SnapType::Vertex));
        assert!(s.is_on_3d(SnapType::EdgeMidpoint));
        // Master toggle gates the whole 3D system, keeping the set.
        s.toggle_snap3d();
        assert!(!s.is_on_3d(SnapType::EdgeMidpoint));
        assert!(s.enabled3d.contains(&SnapType::EdgeMidpoint));
        s.toggle_snap3d();
        assert!(s.is_on_3d(SnapType::EdgeMidpoint));
        // 3D modes never leak into the 2D set.
        assert!(!s.is_on(SnapType::Vertex));
        assert!(!s.is_on(SnapType::EdgeMidpoint));
    }

    #[test]
    fn otrack_ray_hysteresis_keeps_a_same_origin_axis_only_within_four_pixels() {
        let prev = Some((DVec3::ZERO, DVec3::X));
        assert_eq!(otrack_ray_score(prev, DVec3::ZERO, DVec3::X, 8.0), 4.0);
        assert_eq!(otrack_ray_score(prev, DVec3::ZERO, -DVec3::X, 8.0), 4.0);
        assert_eq!(otrack_ray_score(prev, DVec3::Y, DVec3::X, 8.0), 8.0);
        assert_eq!(otrack_ray_score(prev, DVec3::ZERO, DVec3::Y, 8.0), 8.0);
    }

    #[test]
    fn snap_hysteresis_retains_only_verified_discrete_features() {
        let make = |x: f64, kind| SnapResult {
            world: DVec3::new(x, 0.0, 0.0),
            screen: Point::new(x as f32, 0.0),
            snap_type: kind,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        };
        let previous = make(8.0, SnapType::Endpoint);
        assert!(same_discrete_snap(
            previous,
            previous.world,
            SnapType::Endpoint
        ));
        assert!(!same_discrete_snap(
            previous,
            previous.world + DVec3::X,
            SnapType::Endpoint
        ));
        assert!(!same_discrete_snap(
            previous,
            previous.world,
            SnapType::Midpoint
        ));
        assert!(!same_discrete_snap(
            make(8.0, SnapType::Nearest),
            previous.world,
            SnapType::Nearest
        ));

        let challenger = make(10.0, SnapType::Midpoint);
        let held = keep_stable_snap(
            Some(challenger),
            Some((previous, 8.0 * 8.0)),
            Point::new(0.0, 0.0),
        );
        assert_eq!(held.unwrap().snap_type, SnapType::Endpoint);
        let released = keep_stable_snap(
            Some(challenger),
            Some((previous, 20.0 * 20.0)),
            Point::new(0.0, 0.0),
        );
        assert_eq!(released.unwrap().snap_type, SnapType::Midpoint);
        assert_eq!(
            keep_stable_snap(Some(challenger), None, Point::new(0.0, 0.0))
                .unwrap()
                .snap_type,
            SnapType::Midpoint,
        );
    }

    #[test]
    fn tracking_active_covers_otrack_and_extension() {
        let mut s = Snapper::default();
        // OTRACK off, Extension not enabled → no acquisition.
        s.snap_enabled = true;
        s.otrack_enabled = false;
        assert!(!s.tracking_active());
        // Extension on with the snap master on → acquire, independent of OTRACK.
        s.enabled.insert(SnapType::Extension);
        assert!(s.tracking_active());
        // Extension is gated by the snap master.
        s.snap_enabled = false;
        assert!(!s.tracking_active());
        // OTRACK acquires regardless of the object-snap master.
        s.enabled.remove(&SnapType::Extension);
        s.otrack_enabled = true;
        assert!(s.tracking_active());
    }

    #[test]
    fn hovering_an_acquired_point_twice_never_discards_its_tracking_source() {
        let mut snapper = Snapper::default();
        snapper.otrack_enabled = true;
        // The view/grid spacing must not merge two real vertices 10m apart.
        snapper.grid_spacing = 1000.0;
        let wire = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]].into(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = [wire];
        let view = Mat4::from_scale(Vec3::splat(0.01));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let make_hit = |x: f64| SnapResult {
            world: DVec3::new(x, 0.0, 0.0),
            screen: world_to_screen(DVec3::new(x, 0.0, 0.0), view, DVec3::ZERO, bounds),
            snap_type: SnapType::Endpoint,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        };
        let start = Instant::now();
        let dt = |millis| start + std::time::Duration::from_millis(millis);
        snapper.update_otrack_dwell(
            Some(make_hit(0.0)),
            &wires,
            view,
            DVec3::ZERO,
            bounds,
            dt(0),
        );
        snapper.update_otrack_dwell(
            Some(make_hit(0.0)),
            &wires,
            view,
            DVec3::ZERO,
            bounds,
            dt(300),
        );
        assert_eq!(snapper.tracking_points.len(), 1);
        snapper.update_otrack_dwell(
            Some(make_hit(0.0)),
            &wires,
            view,
            DVec3::ZERO,
            bounds,
            dt(650),
        );
        assert_eq!(
            snapper.tracking_points.len(),
            1,
            "repeated dwell must not toggle off a source"
        );
        snapper.update_otrack_dwell(
            Some(make_hit(10.0)),
            &wires,
            view,
            DVec3::ZERO,
            bounds,
            dt(700),
        );
        snapper.update_otrack_dwell(
            Some(make_hit(10.0)),
            &wires,
            view,
            DVec3::ZERO,
            bounds,
            dt(1000),
        );
        assert_eq!(
            snapper.tracking_points.len(),
            2,
            "both crossing origins remain acquired"
        );
        assert!(snapper.has_tracking_point(DVec3::new(0.0, 0.0, 0.0)));
        assert!(snapper.has_tracking_point(DVec3::new(10.0, 0.0, 0.0)));
    }

    #[test]
    fn extension_allows_inward_and_outward_from_an_acquired_endpoint() {
        let view = Mat4::from_scale(Vec3::splat(0.01));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let origin = DVec3::ZERO;
        let outward = -DVec3::X;
        let inward = DVec3::new(4.0, 0.0, 0.0);
        let beyond = DVec3::new(-4.0, 0.0, 0.0);
        assert_eq!(
            extension_snap(inward, origin, outward, view, DVec3::ZERO, bounds, 25.0),
            Some(inward)
        );
        assert_eq!(
            extension_snap(beyond, origin, outward, view, DVec3::ZERO, bounds, 25.0),
            Some(beyond)
        );
        assert!(extension_snap(origin, origin, outward, view, DVec3::ZERO, bounds, 25.0).is_none());
    }

    #[test]
    fn two_acquired_support_lines_can_cross_inside_a_segment() {
        let mut snapper = Snapper::default();
        snapper.otrack_enabled = true;
        snapper.osnap_radius_px = 25.0;
        snapper.tracking_points = vec![DVec3::ZERO, DVec3::new(5.0, 5.0, 0.0)];
        snapper.tracking_dirs = vec![vec![-DVec3::X], vec![DVec3::Y]];
        let view = Mat4::from_scale(Vec3::splat(0.01));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let cursor = DVec3::new(5.01, 0.02, 0.0);
        let hit = snapper
            .otrack_snap(
                cursor,
                view,
                DVec3::ZERO,
                bounds,
                None,
                None,
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .expect("acquired lines must intersect even behind the stored outward directions");
        assert!(hit.cross.is_some());
        assert!((hit.aligned - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-7);
    }

    #[test]
    fn extension_acquisition_keeps_only_endpoints() {
        let mut s = Snapper::default();
        // A single line segment (0,0)-(10,0): its endpoints are vertices, its
        // midpoint and any extension foot are not.
        let wire = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]].into(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = [wire];

        // Extension-driven acquisition (endpoints_only): a midpoint — like an
        // extension foot the cursor paused on — is ignored, so it can't fill the
        // buffer and evict the real endpoint (#262).
        s.acquire_tracking_point(DVec3::new(5.0, 0.0, 0.0), &wires, true);
        assert!(s.tracking_points.is_empty());
        // The genuine endpoint is acquired.
        s.acquire_tracking_point(DVec3::new(10.0, 0.0, 0.0), &wires, true);
        assert_eq!(s.tracking_points.len(), 1);
        // OTRACK (endpoints_only = false) still acquires any snap point.
        s.acquire_tracking_point(DVec3::new(5.0, 0.0, 0.0), &wires, false);
        assert_eq!(s.tracking_points.len(), 2);
    }

    #[test]
    fn base_to_corner_direction_is_tracked() {
        let mut s = Snapper::default();
        s.otrack_enabled = true;
        s.osnap_radius_px = 10.0;
        // An acquired corner of an existing line, and the base point (first
        // point) of the line currently being drawn.
        let corner = DVec3::new(8_000.0, 6_000.0, 0.0);
        s.tracking_points.push(corner);
        s.tracking_dirs.push(Vec::new());
        let base = DVec3::new(0.0, 0.0, 0.0);

        // A plain orthographic camera: world * 0.0001 → NDC.
        let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
        let eye = glam::DVec3::ZERO;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Cursor 5000 units along the base→corner ray (3-4-5 direction), nudged
        // a hair off it. The OTRACK result must retain that exact distance.
        let dir = (corner - base).normalize();
        let perp = DVec3::new(-dir.y, dir.x, 0.0);
        let cursor = base + dir * 5_000.0 + perp * 0.05;

        let hit = s
            .otrack_snap(
                cursor,
                view_rot,
                eye,
                bounds,
                None,
                Some(base),
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .expect("base→corner alignment should lock");
        // The aligned point lies on the base→corner line, and the reported base
        // is the command's base point (so typed-distance runs from there).
        let off = hit.aligned - base;
        let cross = off.x * dir.y - off.y * dir.x;
        assert!((off.length() - 5_000.0).abs() < 1e-10);
        assert!(
            cross.abs() < 1e-12,
            "aligned point off the base→corner line: {:?}",
            hit.aligned
        );
        assert!(
            (hit.base - base).length() < 1e-12,
            "ray base is not the command base"
        );

        // Without a base point the alignment does not exist (nothing to join).
        let none = s.otrack_snap(
            cursor,
            view_rot,
            eye,
            bounds,
            None,
            None,
            None,
            false,
            DVec3::X,
            DVec3::Y,
        );
        assert!(none.is_none(), "no base point → no base→corner alignment");
    }

    /// #1313: an intersection lock must report both of the vectors it is the
    /// crossing of, so the overlay can draw both. Reporting only the one a
    /// typed distance runs along leaves the user with a single guide and no
    /// sign of what the point actually is.
    #[test]
    fn intersection_lock_reports_both_crossing_vectors() {
        let mut s = Snapper::default();
        s.otrack_enabled = true;
        s.osnap_radius_px = 10.0;
        // Two acquired corners. With no polar step each offers a horizontal and
        // a vertical ray, so their rays cross at (10, 0) and at (0, 5).
        let first = DVec3::new(0.0, 0.0, 0.0);
        let second = DVec3::new(10.0, 5.0, 0.0);
        for corner in [first, second] {
            s.tracking_points.push(corner);
            s.tracking_dirs.push(Vec::new());
        }

        let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
        let eye = glam::DVec3::ZERO;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Cursor a hair off the crossing of the first corner's horizontal ray
        // and the second corner's vertical one.
        let crossing = DVec3::new(10.0, 0.0, 0.0);
        let hit = s
            .otrack_snap(
                crossing + DVec3::new(0.02, 0.02, 0.0),
                view_rot,
                eye,
                bounds,
                None,
                None,
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .expect("the two rays cross inside the aperture");
        assert!(
            (hit.aligned - crossing).length() < 1e-9,
            "locked off the crossing: {:?}",
            hit.aligned
        );

        let (cross_base, cross_dir) = hit.cross.expect("a crossing reports its second vector");
        let bases = [hit.base, cross_base];
        for corner in [first, second] {
            assert!(
                bases.iter().any(|b| (*b - corner).length() < 1e-9),
                "{corner:?} is not one of the two reported vectors: {bases:?}"
            );
        }

        // Each vector runs from its own corner through the crossing, pointing
        // at it — the guides are drawn along these.
        for (base, dir) in [(hit.base, hit.dir), (cross_base, cross_dir)] {
            let off = crossing - base;
            assert!(
                (off.x * dir.y - off.y * dir.x).abs() < 1e-9,
                "the crossing is off the vector from {base:?} along {dir:?}"
            );
            assert!(
                off.dot(dir) > 0.0,
                "vector from {base:?} points away from the crossing"
            );
        }
    }

    /// The second vector belongs to a crossing alone: a plain single-ray
    /// alignment has nothing to cross, and must not draw a second guide.
    #[test]
    fn single_ray_alignment_reports_no_crossing_vector() {
        let mut s = Snapper::default();
        s.otrack_enabled = true;
        s.osnap_radius_px = 10.0;
        let corner = DVec3::new(10.0, 5.0, 0.0);
        s.tracking_points.push(corner);
        s.tracking_dirs.push(Vec::new());

        let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
        let eye = glam::DVec3::ZERO;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        let hit = s
            .otrack_snap(
                DVec3::new(60.0, 5.02, 0.0),
                view_rot,
                eye,
                bounds,
                None,
                None,
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .expect("the corner's horizontal ray catches the cursor");
        assert!(
            hit.cross.is_none(),
            "a single-ray alignment reported a crossing vector: {:?}",
            hit.cross
        );
    }

    #[test]
    fn typed_distance_reference_offers_perpendicular_for_next_point() {
        let mut s = Snapper::default();
        s.enabled.insert(SnapType::Perpendicular);
        // This must not depend on F11: the carried construction belongs to
        // Perpendicular OSNAP itself.
        s.otrack_enabled = false;
        s.osnap_radius_px = 10.0;

        // The first point was placed along a horizontal Extension ray.
        s.remember_distance_reference(DVec3::X);
        let base = DVec3::new(2_000.0, 3_000.0, 0.0);

        let view_rot = Mat4::from_scale(Vec3::splat(0.0001));
        let eye = DVec3::ZERO;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Pull almost vertically from the newly placed point. The preserved
        // horizontal reference must produce a vertical perpendicular guide.
        let cursor = base + DVec3::Y * 5_000.0 + DVec3::X * 0.05;
        let hit = s
            .otrack_snap(
                cursor,
                view_rot,
                eye,
                bounds,
                None,
                Some(base),
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .expect("carried Extension direction should offer perpendicular");

        assert_eq!(hit.kind, TrackingKind::Perpendicular);
        assert!((hit.base - base).length() < 1e-12);
        assert!((hit.aligned.x - base.x).abs() < 1e-12);
        assert!((hit.aligned.y - (base.y + 5_000.0)).abs() < 1e-9);

        // It is deliberately one-step state: the next accepted point clears it.
        s.clear_tracking();
        assert!(s
            .otrack_snap(
                cursor,
                view_rot,
                eye,
                bounds,
                None,
                Some(base),
                None,
                false,
                DVec3::X,
                DVec3::Y,
            )
            .is_none());
    }

    #[test]
    fn tangent_points_are_perpendicular_to_the_radius() {
        let c = Vec3::new(0.0, 0.0, 0.0);
        let p = Vec3::new(10.0, 0.0, 0.0);
        let (t0, t1) = circle_tangent_points(p, c, 5.0).expect("external tangents exist");
        for t in [t0, t1] {
            // On the circle...
            assert!(((t - c).length() - 5.0).abs() < 1e-3, "{t:?} off circle");
            // ...and the radius C→T is perpendicular to the line P→T — the
            // defining property of a tangent (not just the nearest point).
            let ct = t - c;
            let pt = t - p;
            assert!(
                (ct.x * pt.x + ct.y * pt.y).abs() < 1e-3,
                "radius not perpendicular to the line at {t:?}"
            );
        }
        // Known geometry: acos(5/10) = 60°, so the tangents are at (2.5, ±4.330).
        assert!((t0.x - 2.5).abs() < 1e-2 && (t0.y.abs() - 4.330).abs() < 1e-2);
        // A point inside the circle has no external tangent.
        assert!(circle_tangent_points(Vec3::new(1.0, 0.0, 0.0), c, 5.0).is_none());
    }

    #[test]
    fn intersection_requires_matching_z_not_just_plan_crossing() {
        use glam::DVec3;
        // Two segments whose plans cross at the origin, both at z = 0: a real
        // 3D intersection.
        let hit = seg_intersect_3d(
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(0.0, -1.0, 0.0),
            DVec3::new(0.0, 1.0, 0.0),
        )
        .expect("coplanar crossing is a real intersection");
        assert!(hit.x.abs() < 1e-9 && hit.y.abs() < 1e-9 && hit.z.abs() < 1e-9);

        // Same plan crossing, but the second segment sits at z = 5: the lines
        // only *appear* to cross in top view — not a real intersection (#335).
        assert!(
            seg_intersect_3d(
                DVec3::new(-1.0, 0.0, 0.0),
                DVec3::new(1.0, 0.0, 0.0),
                DVec3::new(0.0, -1.0, 5.0),
                DVec3::new(0.0, 1.0, 5.0),
            )
            .is_none(),
            "different-Z plan crossing must not be a real Intersection"
        );

        // A real 3D crossing above the ground plane: both segments pass through
        // (0,0,5), so it snaps there at the true height.
        let hi = seg_intersect_3d(
            DVec3::new(-1.0, 0.0, 5.0),
            DVec3::new(1.0, 0.0, 5.0),
            DVec3::new(0.0, -1.0, 5.0),
            DVec3::new(0.0, 1.0, 5.0),
        )
        .expect("coplanar crossing at z=5");
        assert!(
            (hi.z - 5.0).abs() < 1e-9,
            "z should be the true height, got {}",
            hi.z
        );
    }

    #[test]
    fn a_line_ending_on_another_meets_it_despite_rounding() {
        use glam::DVec3;
        // From a user's drawing: the stem was drawn to end on the bar, but the
        // division puts that end at -5.5e-16 along the stem, just off it.
        let end = DVec3::new(157.54754873438347, 132.08415947461552, 0.0);
        let stem = (end, DVec3::new(172.74547468328393, 200.61662721025945, 0.0));
        let bar = (
            DVec3::new(214.81979311756214, 119.38332791517972, 0.0),
            DVec3::new(53.475566542064456, 155.16341418371616, 0.0),
        );
        for (a, b) in [(stem, bar), (bar, stem)] {
            let hit =
                seg_intersect_3d(a.0, a.1, b.0, b.1).expect("a T junction is an Intersection");
            assert!(hit.distance(end) < 1e-9, "snapped to {hit:?}, not the stem's end");
        }
        // A ray along the bar (an XLINE over it) meets the stem's end too.
        let hit = ray_segment_intersect_3d(bar.0, bar.1, stem.0, stem.1)
            .expect("the ray meets the stem at its end");
        assert!(hit.distance(end) < 1e-9);
    }

    #[test]
    fn segments_that_stop_short_do_not_meet() {
        use glam::DVec3;
        // A gap of a millionth of the length is real, not rounding.
        let bar = (DVec3::new(-1.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0));
        let stem = (DVec3::new(0.0, 1e-6, 0.0), DVec3::new(0.0, 1.0, 0.0));
        assert!(seg_intersect_3d(stem.0, stem.1, bar.0, bar.1).is_none());
        assert!(seg_intersect_3d(bar.0, bar.1, stem.0, stem.1).is_none());
        // Nor does a ray along the bar (an XLINE over it) meet the stem.
        assert!(ray_segment_intersect_3d(bar.0, bar.1, stem.0, stem.1).is_none());
        assert_eq!(on_segment_param(-1e-12), Some(0.0));
        assert_eq!(on_segment_param(1.0 + 1e-12), Some(1.0));
        assert_eq!(on_segment_param(0.5), Some(0.5));
        assert_eq!(on_segment_param(-1e-6), None);
        assert_eq!(on_segment_param(1.0 + 1e-6), None);
    }

    #[test]
    fn live_intersection_defers_over_budget_to_the_full_solver() {
        let horizontal = WireModel {
            aabb: [-10.0, 0.0, 10.0, 0.0],
            ..plain_line([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0])
        };
        let vertical = WireModel {
            aabb: [0.0, -10.0, 0.0, 10.0],
            ..plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0])
        };
        let snapper = Snapper {
            enabled: [SnapType::Intersection].into_iter().collect(),
            ..Snapper::default()
        };
        let bounds = Rectangle::with_size(iced::Size::new(800.0, 600.0));
        let cursor = Point::new(400.0, 300.0);
        let mut wires = vec![horizontal, vertical];
        let preview = |wires: &[WireModel], view| {
            snapper.snap_intersection_preview(
                DVec3::ZERO, cursor, wires, view, DVec3::ZERO, bounds, None,
            )
        };
        assert_eq!(preview(&wires, Mat4::IDENTITY).unwrap().world, DVec3::ZERO);
        let distant = WireModel {
            aabb: [50.0, 50.0, 60.0, 50.0],
            ..plain_line([50.0, 50.0, 0.0], [60.0, 50.0, 0.0])
        };
        wires.extend(std::iter::repeat_n(distant, 100));
        for view in [Mat4::IDENTITY, Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)] {
            assert_eq!(preview(&wires, view).unwrap().world, DVec3::ZERO);
        }
        let local = wires[0].clone();
        wires.extend(std::iter::repeat_n(local, 48));
        assert!(preview(&wires, Mat4::IDENTITY).is_none());
        let full = snapper.snap_with_additional_construction_rays_stable(
            DVec3::ZERO, cursor, &wires, Mat4::IDENTITY, DVec3::ZERO, bounds,
            Vec3::ZERO, (Vec3::X, Vec3::Y, Vec3::Z), None, &[], None,
        );
        let crossing = full.unwrap();
        assert_eq!(crossing.world, DVec3::ZERO);
        let endpoint = SnapResult {
            world: DVec3::X,
            screen: Point::new(cursor.x + 4.0, cursor.y),
            snap_type: SnapType::Endpoint,
            ..crossing
        };
        let between = Point::new(cursor.x + 3.0, cursor.y);
        assert_eq!(
            merge_snap(Some(endpoint), Some(crossing), between).unwrap().snap_type,
            SnapType::Endpoint,
        );
        let stable = merge_stable_preview(
            Some(endpoint), Some(crossing), between, Some(crossing),
        );
        assert_eq!(stable.unwrap().snap_type, SnapType::Intersection);
    }

    #[test]
    fn a_settled_only_marker_survives_the_live_pass_in_the_aperture() {
        let hit = |x: f32, snap_type| SnapResult {
            world: DVec3::new(x as f64, 0.0, 0.0),
            screen: Point::new(x, 0.0),
            snap_type,
            tangent_obj: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
            deferred: None,
        };
        let kind = |snap: Option<SnapResult>| snap.map(|s| s.snap_type);
        let cursor = Point::new(1.0, 0.0);
        // The live pass finds nothing: Apparent, PER and TAN stay.
        for settled in [
            SnapType::ApparentIntersection,
            SnapType::Perpendicular,
            SnapType::Tangent,
        ] {
            let kept = keep_settled_only(None, Some(hit(0.0, settled)), cursor, 25.0, |_| false);
            assert_eq!(kind(kept), Some(settled));
        }
        // Out of the aperture it goes.
        let far = Point::new(40.0, 0.0);
        let apparent = hit(0.0, SnapType::ApparentIntersection);
        assert!(keep_settled_only(None, Some(apparent), far, 25.0, |_| true).is_none());
        // Kinds the live pass evaluates, or that follow the cursor, are its own call.
        for live_kind in [SnapType::Endpoint, SnapType::Intersection, SnapType::Extension] {
            assert!(keep_settled_only(None, Some(hit(0.0, live_kind)), cursor, 25.0, |_| true).is_none());
        }
        // A live point still ranks against it as in a full pick: an Endpoint
        // on the same spot outranks it, a Nearest does not.
        let endpoint = Some(hit(0.0, SnapType::Endpoint));
        let kept = keep_settled_only(endpoint, Some(apparent), cursor, 25.0, |_| false);
        assert_eq!(kind(kept), Some(SnapType::Endpoint));
        let nearest = Some(hit(1.0, SnapType::Nearest));
        let kept = keep_settled_only(nearest, Some(apparent), cursor, 25.0, |_| false);
        assert_eq!(kind(kept), Some(SnapType::ApparentIntersection));
        // The hovered object's offer from beyond the aperture (#1914) stays
        // while the cursor is still on that object, and goes once it is not.
        let offer = Some(hit(60.0, SnapType::Endpoint));
        assert_eq!(kind(keep_settled_only(None, offer, cursor, 25.0, |_| true)), Some(SnapType::Endpoint));
        assert!(keep_settled_only(None, offer, cursor, 25.0, |_| false).is_none());
        // A point the live pass finds in the aperture beats it, as at rest.
        let midpoint = Some(hit(5.0, SnapType::Midpoint));
        let kept = keep_settled_only(midpoint, offer, cursor, 25.0, |_| true);
        assert_eq!(kind(kept), Some(SnapType::Midpoint));
    }

    #[test]
    fn exact_curve_intersections_matches_the_3_4_5_report() {
        let c1 = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let c2 = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [3.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 5.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts =
            exact_curve_intersections(&c1, &c2).expect("two overlapping circles must intersect");
        assert_eq!(pts.len(), 2, "two distinct circles crossing at two points");
        let upper = pts
            .iter()
            .copied()
            .find(|p| p.y > 0.0)
            .expect("an upper intersection");
        assert!(
            (upper - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9,
            "expected exactly (0,4,0), got {upper:?}"
        );
        for p in &pts {
            assert!(
                ((*p - DVec3::ZERO).length() - 4.0).abs() < 1e-9,
                "must be exactly radius 4 from c1's centre, got {p:?}"
            );
            assert!(
                ((*p - DVec3::new(3.0, 0.0, 0.0)).length() - 5.0).abs() < 1e-9,
                "must be exactly radius 5 from c2's centre, got {p:?}"
            );
        }
    }

    #[test]
    fn exact_curve_intersections_respects_an_arcs_own_sweep() {
        let arc = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [3.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 5.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        // Full-circle math gives (0,4,0) [on the 0..90° arc] and (0,-4,0)
        // [not on it].
        let pts = exact_curve_intersections(&arc, &circle).expect("the circles still cross");
        assert_eq!(pts.len(), 1, "only the point on the arc's own sweep");
        assert!((pts[0] - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn exact_curve_intersections_is_none_for_non_coplanar_circles() {
        let flat = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let tilted = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 0.0, 1.0],
                    radius: 4.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        assert!(
            exact_curve_intersections(&flat, &tilted).is_none(),
            "a genuinely-3D pair must fall back to the ordinary sweep, not guess a plane"
        );
    }

    #[test]
    fn exact_curve_intersections_resolves_disjoint_circles() {
        let near = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 1.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let far = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [100.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 1.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        assert!(exact_curve_intersections(&near, &far).unwrap().is_empty());
    }

    #[test]
    fn exact_curve_intersections_handles_two_arcs_in_differently_rotated_frames() {
        // Arc A: quarter circle 0..90°, axis_x along world +X.
        let arc_a = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let arc_b = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [3.0, 0.0, 0.0],
                    axis_x: [0.0, 1.0, 0.0],
                    axis_y: [-1.0, 0.0, 0.0],
                    radius: 5.0,
                    start_angle: std::f64::consts::FRAC_PI_2,
                    end_angle: 3.0 * std::f64::consts::FRAC_PI_2,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        assert!(exact_curve_intersections(&arc_a, &arc_b)
            .unwrap()
            .is_empty());

        // Flip A to cover the lower-right quadrant (270..360°) instead: now
        // (0,-4,0) is on both A's and B's own sweep, independently checked
        // in each one's own (differently rotated) frame.
        let arc_a_lower = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: 3.0 * std::f64::consts::FRAC_PI_2,
                    end_angle: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts =
            exact_curve_intersections(&arc_a_lower, &arc_b).expect("both sweeps cover (0,-4,0)");
        assert_eq!(pts.len(), 1);
        assert!(
            (pts[0] - DVec3::new(0.0, -4.0, 0.0)).length() < 1e-9,
            "got {:?}",
            pts[0]
        );
    }

    fn plain_line(a: [f64; 3], b: [f64; 3]) -> WireModel {
        WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![
                    [a[0] as f32, a[1] as f32, a[2] as f32],
                    [b[0] as f32, b[1] as f32, b[2] as f32],
                ].into(),
                points_low: Default::default(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn exact_curve_intersections_handles_a_line_against_a_circle() {
        let line = plain_line([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 5.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts = exact_curve_intersections(&line, &circle)
            .expect("a diameter line crosses its circle twice");
        assert_eq!(pts.len(), 2);
        let mut xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
        xs.sort_by(f64::total_cmp);
        assert!(
            (xs[0] - -5.0).abs() < 1e-9 && (xs[1] - 5.0).abs() < 1e-9,
            "expected x = -5 and +5, got {xs:?}"
        );
        for p in &pts {
            assert!(p.y.abs() < 1e-9);
        }
    }

    #[test]
    fn exact_curve_intersections_handles_a_line_against_an_arcs_own_sweep() {
        let arc = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 4.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let line = plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0]);
        let pts =
            exact_curve_intersections(&arc, &line).expect("the line crosses the arc's own sweep");
        assert_eq!(pts.len(), 1);
        assert!((pts[0] - DVec3::new(0.0, 4.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn a_tracking_ray_meets_an_arc_on_the_curve_not_on_a_chord() {
        // #4847: the ray from (-10, 2) along +X crosses the quarter arc of
        // radius 4 at x = sqrt(12); a chord of the tessellation would stop
        // short of it.
        let arc = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                // A coarse tessellation: its one chord meets y = 2 at x = 2.
                points: vec![[4.0, 0.0, 0.0], [0.0, 4.0, 0.0]].into(),
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                        center: [0.0, 0.0, 0.0],
                        axis_x: [1.0, 0.0, 0.0],
                        axis_y: [0.0, 1.0, 0.0],
                        radius: 4.0,
                        start_angle: 0.0,
                        end_angle: std::f64::consts::FRAC_PI_2,
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let origin = DVec3::new(-10.0, 2.0, 0.0);
        let pts = exact_ray_intersections(&arc, origin, origin + DVec3::X)
            .expect("an arc is solved exactly");
        assert_eq!(pts.len(), 1);
        assert!((pts[0] - DVec3::new(12f64.sqrt(), 2.0, 0.0)).length() < 1e-9);
        // Backwards along the ray there is nothing.
        let behind = exact_ray_intersections(&arc, origin, origin - DVec3::X).unwrap();
        assert!(behind.is_empty());
        // A straight wire is left to its segments.
        let line = plain_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!(exact_ray_intersections(&line, origin, origin + DVec3::Y).is_none());
    }

    #[test]
    fn exact_curve_intersections_handles_a_line_against_an_ellipse() {
        // x^2/16 + y^2/4 = 1 -- a vertical line at x=0 crosses it exactly at
        // y = +-2.
        let ellipse = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [0.0, 0.0, 0.0],
                    major_axis: [4.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    minor_axis_ratio: 0.5,
                    start_param: 0.0,
                    end_param: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let line = plain_line([0.0, -10.0, 0.0], [0.0, 10.0, 0.0]);
        let pts = exact_curve_intersections(&ellipse, &line).expect("the line crosses the ellipse");
        assert_eq!(pts.len(), 2);
        for p in &pts {
            assert!(p.x.abs() < 1e-9);
            assert!(
                (p.y.abs() - 2.0).abs() < 1e-9,
                "expected y = +-2, got {p:?}"
            );
        }
    }

    #[test]
    fn exact_curve_intersections_handles_a_circle_against_a_full_ellipse() {
        // x^2/25 + y^2/9 = 1 against a radius-3 circle at (6,0,0): computed
        // independently (not via this module's own math) as crossing at
        // exactly x = 3.75, y = +-sqrt(63)/4.
        let ellipse = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [0.0, 0.0, 0.0],
                    major_axis: [5.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    minor_axis_ratio: 0.6,
                    start_param: 0.0,
                    end_param: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [6.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 3.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts =
            exact_curve_intersections(&ellipse, &circle).expect("the circle crosses the ellipse");
        assert_eq!(pts.len(), 2);
        let expected_y = (63.0_f64).sqrt() / 4.0;
        for p in &pts {
            assert!((p.x - 3.75).abs() < 1e-6, "expected x=3.75, got {p:?}");
            assert!(
                (p.y.abs() - expected_y).abs() < 1e-6,
                "expected y=+-{expected_y}, got {p:?}"
            );
        }
    }

    #[test]
    fn exact_curve_intersections_ellipse_arc_respects_normal_direction() {
        // Full ellipse x^2/25 + y^2/9 = 1, and a radius-3 "ellipse" (ratio
        // 1.0, i.e. a circle) at (6,0,0) — same pair as the full-ellipse
        // test above, crossing at (3.75, +-1.9843...).
        let ellipse = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [0.0, 0.0, 0.0],
                    major_axis: [5.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    minor_axis_ratio: 0.6,
                    start_param: 0.0,
                    end_param: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let deg = std::f64::consts::PI / 180.0;
        let make_arc = |normal_z: f64| WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [6.0, 0.0, 0.0],
                    major_axis: [3.0, 0.0, 0.0],
                    normal: [0.0, 0.0, normal_z],
                    minor_axis_ratio: 1.0,
                    start_param: 100.0 * deg,
                    end_param: 170.0 * deg,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };

        // normal=+Z: independently computed, param range [100,170]deg holds
        // only the UPPER crossing's own angle (~138.59deg under +Z).
        let plus = exact_curve_intersections(&ellipse, &make_arc(1.0))
            .expect("normal=+Z arc crosses the ellipse");
        assert_eq!(plus.len(), 1);
        assert!(
            plus[0].y > 0.0,
            "expected the upper point, got {:?}",
            plus[0]
        );
        assert!((plus[0] - DVec3::new(3.75, (63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);

        // normal=-Z, SAME numeric [100,170]deg range: independently computed
        // to hold only the LOWER crossing's own angle under this flipped
        // convention (~138.59deg under -Z maps to the lower world point).
        let minus = exact_curve_intersections(&ellipse, &make_arc(-1.0))
            .expect("normal=-Z arc crosses the ellipse");
        assert_eq!(minus.len(), 1);
        assert!(minus[0].y < 0.0, "expected the lower point (normal flip must change which physical arc this is), got {:?}", minus[0]);
        assert!((minus[0] - DVec3::new(3.75, -(63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn exact_curve_intersections_arc_respects_normal_direction_against_an_ellipse_frame() {
        let ellipse = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [0.0, 0.0, 0.0],
                    major_axis: [5.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    minor_axis_ratio: 0.6,
                    start_param: 0.0,
                    end_param: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let deg = std::f64::consts::PI / 180.0;
        // normal=-Z arc: axis_x/axis_y chosen so axis_x x axis_y = (0,0,-1),
        // mirroring the ellipse test's make_arc(-1.0) exactly.
        let arc_minus_z = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [6.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, -1.0, 0.0],
                    radius: 3.0,
                    start_angle: 100.0 * deg,
                    end_angle: 170.0 * deg,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts =
            exact_curve_intersections(&ellipse, &arc_minus_z).expect("the arc crosses the ellipse");
        assert_eq!(pts.len(), 1);
        assert!(pts[0].y < 0.0, "expected the lower point (normal flip must change which physical arc this is), got {:?}", pts[0]);
        assert!((pts[0] - DVec3::new(3.75, -(63.0_f64).sqrt() / 4.0, 0.0)).length() < 1e-6);
    }
    #[test]
    fn coincident_endpoint_choice_is_independent_of_candidate_order() {
        let endpoint = snap_priority(SnapType::Endpoint);
        let intersection = snap_priority(SnapType::Intersection);
        assert!(snap_better(0, 0.0, endpoint, (0, 1.25 * 1.25, endpoint)));
        assert!(!snap_better(0, 1.25 * 1.25, endpoint, (0, 0.0, endpoint)));
        assert!(!snap_better(0, 0.0, intersection, (0, 1.25 * 1.25, endpoint)));
    }

    #[test]
    fn plan_intersections_keep_precise_local_crossings_and_revalidate_height() {
        let p = DVec3::new(6_451_424.125, 6_548_576.0625, 0.0);
        let mut frame = WirePlane {
            origin: p,
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            normal: DVec3::Z,
        };
        let circle = xy_circle(p.x + 1.0, p.y, 1.0);
        let mut contour = WireModel::default();
        let vertices: Vec<_> = (-100..=100)
            .map(|k| [p.x + k as f64 + 0.5, p.y, 0.0])
            .collect();
        contour.tangent_geoms = vertices.windows(2).map(|w| line_geom(w[0], w[1])).collect();
        contour.key_vertices = vertices;
        let (mut a, mut b) = (None, None);
        prepare_plan_curves(&mut a, &circle, &frame, 0.02);
        prepare_plan_curves(&mut b, &contour, &frame, 0.02);
        let ca = a.as_ref().unwrap().curves.as_ref().unwrap();
        let cb = b.as_ref().unwrap().curves.as_ref().unwrap();
        assert_eq!(cb.len(), 1);
        let hits = intersect_curves_in_frame(&frame, ca, cb);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].distance(p) < 1e-9);
        assert_eq!(exact_curve_intersections(&circle, &contour).unwrap().len(), 2);
        // A second pass may have a different wire in the same slot.
        let original = cb.as_ptr();
        prepare_plan_curves(&mut b, &contour, &frame, 0.02);
        assert_eq!(b.as_ref().unwrap().curves.as_ref().unwrap().as_ptr(), original);
        prepare_plan_curves(&mut b, &circle, &frame, 0.02);
        assert!(matches!(
            b.as_ref().unwrap().curves.as_deref(),
            Some([Curve::Circle(_)])
        ));
        prepare_plan_curves(&mut b, &contour, &frame, 1.5);
        assert!(b.as_ref().unwrap().curves.as_ref().unwrap().len() > 1);
        frame.origin.z = 10.0;
        prepare_plan_curves(&mut b, &contour, &frame, 1.5);
        assert!(b.unwrap().curves.is_none());
    }

    #[test]
    fn indexed_intersection_uses_true_curves_even_when_chords_miss_the_aperture() {
        use crate::scene::pick::interaction_index::InteractionIndex;
        use std::sync::Arc;
        let circle = |name: &str, x: f64, radius: f64| {
            let points = (0..=48)
                .map(|i| {
                    let angle =
                        i as f64 * std::f64::consts::TAU / 48.0 + if x == 0.0 { 0.03 } else { 0.0 };
                    [
                        (x + radius * angle.cos()) as f32,
                        (radius * angle.sin()) as f32,
                        0.0,
                    ]
                })
                .collect();
            let mut wire = WireModel::solid(name.to_owned(), points, [1.0; 4], false);
            wire.aabb = [
                (x - radius) as f32,
                -radius as f32,
                (x + radius) as f32,
                radius as f32,
            ];
            wire.tangent_geoms = vec![TangentGeom::PlanarCircle {
                center: [x, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius,
            }];
            wire
        };
        let wires = Arc::new(vec![circle("1", 0.0, 4.0), circle("2", 3.0, 5.0)]);
        let index = InteractionIndex::build(&wires);
        let candidates = index.query_xy(Arc::clone(&wires), [-0.0001, 3.9999, 0.0001, 4.0001]);
        assert_eq!(candidates.len(), 2);
        assert!(candidates
            .segments()
            .unwrap()
            .iter()
            .all(|segment| segment.wire == 1));
        let point = DVec3::new(0.0, 4.0, 0.0);
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Intersection].into_iter().collect();
        let result = snapper
            .snap(
                point,
                Point::new(500.0, 500.0),
                &candidates,
                Mat4::from_scale(Vec3::splat(100.0)),
                point,
                Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 1000.0,
                    height: 1000.0,
                },
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("the true intersection remains available at high zoom");
        assert!((result.world - point).length() < 1e-9);
    }

    #[test]
    fn additional_construction_ray_finds_intersection_in_primary_snap_pass() {
        let wire = WireModel::solid(
            "crossing".to_owned(),
            vec![[0.0, -5.0, 0.0], [0.0, 5.0, 0.0]],
            [1.0; 4],
            false,
        );
        let wires = [wire];
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Intersection].into_iter().collect();
        snapper.osnap_radius_px = 10.0;
        let view = Mat4::from_scale(Vec3::splat(0.1));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let cursor = DVec3::new(0.0, 0.01, 0.0);
        let result = snapper
            .snap_with_additional_construction_rays(
                cursor,
                world_to_screen(cursor, view, DVec3::ZERO, bounds),
                &wires[..],
                view,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
                &[(DVec3::new(-1.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0))],
            )
            .expect("the additional tracking ray crosses the wire under the cursor");

        assert_eq!(result.snap_type, SnapType::Intersection);
        assert!((result.world - DVec3::ZERO).length() < 1e-9);
    }

    #[test]
    fn line_circle_intersection_retains_low_coordinate_bits() {
        let origin = 1_000_000_000.0;
        let a = [origin - 10.0, origin, 0.0];
        let b = [origin + 10.0, origin, 0.0];
        let points = [a, b].map(|point| point.map(|value| value as f32));
        let low: Vec<_> = [a, b]
            .into_iter()
            .zip(points)
            .map(|(point, high)| {
                std::array::from_fn(|axis| (point[axis] - high[axis] as f64) as f32)
            })
            .collect();
        let line = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.to_vec().into(),
                points_low: low.into(),
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Line {
                    p1: points[0],
                    p2: points[1],
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [origin, origin, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 3.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let points = exact_curve_intersections(&line, &circle).unwrap();
        assert_eq!(points.len(), 2);
        assert!(points
            .iter()
            .all(|point| (point.x - origin).abs() == 3.0 && point.y == origin));
    }

    #[test]
    fn unindexed_snap_endpoint_and_midpoint_accuracy() {
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Endpoint, SnapType::Midpoint]
            .into_iter()
            .collect();

        let mut line = WireModel {
            aabb: [0.0, 0.0, 100.0, 100.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
                key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Line {
                    p1: [0.0, 0.0, 0.0],
                    p2: [100.0, 100.0, 0.0],
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        line.compact_resident_geometry();
        assert!(line.implicit_line_tangent().is_some());
        let wires = vec![line];

        let view_rot = Mat4::IDENTITY;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Test Endpoint snap near (0, 0) with eye at (0, 0, 500)
        let eye_origin = DVec3::new(0.0, 0.0, 500.0);
        let cursor_world = DVec3::new(0.01, 0.01, 0.0);
        let cursor_screen = world_to_screen(cursor_world, view_rot, eye_origin, bounds);
        let res = snapper
            .snap(
                cursor_world,
                cursor_screen,
                wires.as_slice(),
                view_rot,
                eye_origin,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("should snap to endpoint");
        assert_eq!(res.snap_type, SnapType::Endpoint);
        assert_eq!(res.world, DVec3::new(0.0, 0.0, 0.0));

        // Test Midpoint snap near (50, 50) with eye at (50, 50, 500)
        let eye_mid = DVec3::new(50.0, 50.0, 500.0);
        let cursor_world = DVec3::new(50.01, 50.01, 0.0);
        let cursor_screen = world_to_screen(cursor_world, view_rot, eye_mid, bounds);
        let res = snapper
            .snap(
                cursor_world,
                cursor_screen,
                wires.as_slice(),
                view_rot,
                eye_mid,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("should snap to midpoint");
        assert_eq!(res.snap_type, SnapType::Midpoint);
        assert_eq!(res.world, DVec3::new(50.0, 50.0, 0.0));
    }

    #[test]
    fn discrete_preview_keeps_endpoint_and_node_snaps_live() {
        let mut snapper = Snapper::default();
        snapper.enabled = [SnapType::Endpoint, SnapType::Node, SnapType::Nearest]
            .into_iter()
            .collect();
        let line = WireModel {
            aabb: [0.0, 0.0, 100.0, 100.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
                key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let node = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    snap_pts: vec![(DVec3::new(50.0, 50.0, 0.0), SnapHint::Node)],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![line, node];
        let view = Mat4::IDENTITY;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        let endpoint_cursor = DVec3::new(0.01, 0.01, 0.0);
        let endpoint_screen =
            world_to_screen(endpoint_cursor, view, DVec3::new(0.0, 0.0, 500.0), bounds);
        let endpoint = snapper
            .snap_discrete_preview(
                endpoint_screen,
                wires.as_slice(),
                view,
                DVec3::new(0.0, 0.0, 500.0),
                bounds,
            )
            .expect("endpoint should remain available during fast pointer movement");
        assert_eq!(endpoint.snap_type, SnapType::Endpoint);
        assert_eq!(endpoint.world, DVec3::ZERO);

        let node_cursor = DVec3::new(50.01, 50.01, 0.0);
        let eye = DVec3::new(50.0, 50.0, 500.0);
        let node_screen = world_to_screen(node_cursor, view, eye, bounds);
        let node = snapper
            .snap_discrete_preview(node_screen, wires.as_slice(), view, eye, bounds)
            .expect("node should remain available during fast pointer movement");
        assert_eq!(node.snap_type, SnapType::Node);
        assert_eq!(node.world, DVec3::new(50.0, 50.0, 0.0));
    }

    #[test]
    fn unindexed_snap_empty_space_early_out() {
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enable_all();

        let line = WireModel {
            aabb: [0.0, 0.0, 10.0, 10.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]].into(),
                key_vertices: vec![[0.0, 0.0, 0.0], [10.0, 10.0, 0.0]],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![line];

        let view_rot = Mat4::IDENTITY;
        let eye = DVec3::new(500.0, 500.0, 500.0);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Cursor in far whitespace (5000, 5000)
        let cursor_world = DVec3::new(5000.0, 5000.0, 0.0);
        let cursor_screen = Point::new(500.0, 500.0);
        let res = snapper.snap(
            cursor_world,
            cursor_screen,
            wires.as_slice(),
            view_rot,
            eye,
            bounds,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(res.is_none(), "whitespace cursor must return None");
    }

    #[test]
    fn unindexed_snap_intersection_pair() {
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Intersection].into_iter().collect();

        let line1 = WireModel {
            aabb: [0.0, 0.0, 100.0, 100.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into(),
                key_vertices: vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let line2 = WireModel {
            aabb: [0.0, 0.0, 100.0, 100.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 100.0, 0.0], [100.0, 0.0, 0.0]].into(),
                key_vertices: vec![[0.0, 100.0, 0.0], [100.0, 0.0, 0.0]],
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![line1, line2];

        let view_rot = Mat4::IDENTITY;
        let eye = DVec3::new(50.0, 50.0, 500.0);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Cursor near intersection (50, 50)
        let cursor_world = DVec3::new(50.01, 50.01, 0.0);
        let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
        let res = snapper
            .snap(
                cursor_world,
                cursor_screen,
                wires.as_slice(),
                view_rot,
                eye,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("should snap to intersection");
        assert_eq!(res.snap_type, SnapType::Intersection);
        assert!((res.world - DVec3::new(50.0, 50.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn long_unindexed_survey_contours_keep_local_intersections() {
        let centre = DVec3::new(6_517_637.1566, 6_568_363.3497, 0.);
        let make_wire = |offsets: &[[f64; 2]]| {
            let world = offsets.iter().map(|&[x, y]| centre + DVec3::new(x, y, 0.));
            WireModel {
                geom: std::sync::Arc::new(crate::scene::WireGeom {
                    points: world
                        .clone()
                        .map(|p| p.as_vec3().to_array())
                        .collect::<Vec<_>>()
                        .into(),
                    points_low: world
                        .map(|p| (p - p.as_vec3().as_dvec3()).as_vec3().to_array())
                        .collect::<Vec<_>>()
                        .into(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        };
        let mut contour: Vec<_> = (0..4096).map(|i| [i as f64 - 2048., 10.]).collect();
        contour.extend([[0., 0.30], [0., -0.15]]);
        let horizontal = make_wire(&[[-0.17, 0.], [0.39, 0.]]);
        let vertical = make_wire(&contour);
        let snapper = Snapper {
            enabled: [SnapType::Intersection].into_iter().collect(),
            ..Snapper::default()
        };
        let bounds = Rectangle::with_size(iced::Size::new(600., 600.));
        let cursor = centre + DVec3::new(0.010, 0.0075, 0.);
        let eye = centre + DVec3::Z;
        let screen = world_to_screen(cursor, Mat4::IDENTITY, eye, bounds);
        let snap = |wires: &[WireModel]| {
            snapper.snap(
                cursor,
                screen,
                wires,
                Mat4::IDENTITY,
                eye,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
        };
        let hit = snap(&[vertical, horizontal.clone()]).expect("crossing on long contour");
        assert_eq!(hit.snap_type, SnapType::Intersection);
        assert!(hit.world.distance(centre) < 1e-7);
        // A genuinely crowded aperture still has a bounded fallback.
        let dense = vec![horizontal; 3100];
        assert!(snap(&dense).is_none());
    }

    #[test]
    fn unindexed_snap_dense_cluster_fallback() {
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Endpoint].into_iter().collect();

        // Generate 25 lines passing through (0, 0) to force > 16 wires in aperture
        let mut wires = Vec::new();
        for i in 0..25 {
            let angle = (i as f64) * 0.1;
            let p1 = [0.0f32, 0.0, 0.0];
            let p2 = [
                (angle.cos() * 50.0) as f32,
                (angle.sin() * 50.0) as f32,
                0.0,
            ];
            let p1_f64 = [0.0f64, 0.0, 0.0];
            let p2_f64 = [angle.cos() * 50.0, angle.sin() * 50.0, 0.0];
            wires.push(WireModel {
                aabb: [
                    p1[0].min(p2[0]),
                    p1[1].min(p2[1]),
                    p1[0].max(p2[0]),
                    p1[1].max(p2[1]),
                ],
                geom: std::sync::Arc::new(crate::scene::WireGeom {
                    points: vec![p1, p2].into(),
                    key_vertices: vec![p1_f64, p2_f64],
                    ..crate::scene::WireGeom::default()
                }),
                ..Default::default()
            });
        }

        let view_rot = Mat4::IDENTITY;
        let eye = DVec3::new(0.0, 0.0, 500.0);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        let cursor_world = DVec3::new(0.01, 0.01, 0.0);
        let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
        let res = snapper
            .snap(
                cursor_world,
                cursor_screen,
                wires.as_slice(),
                view_rot,
                eye,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("should snap to endpoint even with > 16 wires in aperture");
        assert_eq!(res.snap_type, SnapType::Endpoint);
        assert_eq!(res.world, DVec3::ZERO);
    }

    #[test]
    fn grid_snap_locks_beyond_aperture_with_independent_xy() {
        let mut s = Snapper::default();
        s.grid_snap_on = true;
        s.snap_enabled = false; // grid only
        s.snap_spacing_x = 1.0;
        s.snap_spacing_y = 0.5;
        s.osnap_radius_px = 15.0;

        let view_rot = Mat4::IDENTITY;
        let eye = DVec3::new(0.0, 0.0, 500.0);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let wires: Vec<WireModel> = Vec::new();

        // 500 px per world unit: the cursor sits ~160 px from the nearest
        // grid corner — far outside the 15 px aperture — yet SNAP must still
        // lock like AutoCAD instead of magnetizing only when near a point.
        let cursor_world = DVec3::new(0.32, 0.47, 500.0);
        let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
        let res = s
            .snap(
                cursor_world,
                cursor_screen,
                &wires,
                view_rot,
                eye,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("grid snap must lock even outside the aperture");
        assert_eq!(res.snap_type, SnapType::Grid);
        assert!(
            (res.world.x - 0.0).abs() < 1e-9,
            "x rounds to 0: {:?}",
            res.world
        );
        assert!(
            (res.world.y - 0.5).abs() < 1e-9,
            "y rounds to 0.5: {:?}",
            res.world
        );
    }

    #[test]
    fn exact_curve_intersections_handles_multisegment_polyline_against_circle_at_vertex() {
        let polyline = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                key_vertices: vec![[-10.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 10.0, 0.0]],
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![
                    TangentGeom::Line {
                        p1: [-10.0, 0.0, 0.0],
                        p2: [0.0, 0.0, 0.0],
                    },
                    TangentGeom::Line {
                        p1: [0.0, 0.0, 0.0],
                        p2: [0.0, 10.0, 0.0],
                    },
                ],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 5.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 5.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts = exact_curve_intersections(&polyline, &circle)
            .expect("polyline must analytically intersect circle");
        assert_eq!(
            pts.len(),
            2,
            "expected intersections at (0,0) and (0,10), got {pts:?}"
        );
        let mut ys: Vec<f64> = pts.iter().map(|p| p.y).collect();
        ys.sort_by(f64::total_cmp);
        assert!(
            (ys[0] - 0.0).abs() < 1e-9,
            "expected corner intersection at y=0, got {}",
            ys[0]
        );
        assert!(
            (ys[1] - 10.0).abs() < 1e-9,
            "expected endpoint intersection at y=10, got {}",
            ys[1]
        );
        for p in &pts {
            assert!(p.x.abs() < 1e-9, "expected x=0, got {}", p.x);
            assert!(p.z.abs() < 1e-9, "expected z=0, got {}", p.z);
        }
    }

    #[test]
    fn exact_curve_intersections_handles_polyline_with_bulge_arc_against_circle() {
        let polyline = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![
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
                ],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 5.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let pts = exact_curve_intersections(&polyline, &circle)
            .expect("polyline with arc must intersect circle");
        assert!(!pts.is_empty());
        let line_pt = pts
            .iter()
            .find(|p| (p.x - -5.0).abs() < 1e-9 && p.y.abs() < 1e-9);
        assert!(
            line_pt.is_some(),
            "expected line crossing at (-5, 0, 0), got {pts:?}"
        );
    }

    fn xy_circle(cx: f64, cy: f64, radius: f64) -> WireModel {
        WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                    center: [cx, cy, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        }
    }

    fn line_geom(a: [f64; 3], b: [f64; 3]) -> TangentGeom {
        TangentGeom::Line {
            p1: [a[0] as f32, a[1] as f32, a[2] as f32],
            p2: [b[0] as f32, b[1] as f32, b[2] as f32],
        }
    }

    #[test]
    fn running_nearest_fixes_line_start_but_per_override_still_defers() {
        let mut wire = WireModel::solid_f64(
            "line".into(),
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            WireModel::WHITE,
            false,
        );
        wire.aabb = [0.0, 0.0, 10.0, 0.0];
        wire.key_vertices = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        wire.tangent_geoms = vec![line_geom([0.0, 0.0, 0.0], [10.0, 0.0, 0.0])];
        wire.compact_resident_geometry();
        let wires = [wire];
        let mut snapper = Snapper::default();
        snapper.enabled.extend([SnapType::Perpendicular, SnapType::Nearest]);
        snapper.deferred_perpendicular = true;
        snapper.deferred_tangent = true;
        let cursor = DVec3::new(3.0, 0.0, 0.0);
        let eye = DVec3::new(3.0, 0.0, 500.0);
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: 1000.0 };
        let at = world_to_screen(cursor, Mat4::IDENTITY, eye, bounds);
        let pick = |snapper: &Snapper| {
            snapper.snap(cursor, at, wires.as_slice(), Mat4::IDENTITY, eye, bounds,
                Vec3::ZERO, (Vec3::X, Vec3::Y, Vec3::Z), None)
                .expect("the cursor is on the line")
        };

        let fixed = pick(&snapper);
        assert_eq!(fixed.snap_type, SnapType::Nearest);
        assert_eq!(fixed.world, cursor);
        assert!(fixed.deferred.is_none());

        snapper.set_override(SnapType::Perpendicular);
        let deferred = pick(&snapper);
        assert_eq!(deferred.snap_type, SnapType::Perpendicular);
        let start = deferred.deferred.expect("explicit PER remains deferred");
        let end = DVec3::new(8.0, 4.0, 0.0);
        let (foot, _) = deferred::resolve_deferred_line(
            DeferredLineEnd::Deferred(start), DeferredLineEnd::Point(end),
        ).unwrap();
        assert_eq!(foot, DVec3::new(8.0, 0.0, 0.0));
        snapper.clear_override();
        assert!(pick(&snapper).deferred.is_none());
    }

    #[test]
    fn compact_resident_line_keeps_precise_deferred_perpendicular_geometry() {
        let start = [1_000_000.01, 2_000_000.02, 0.0];
        let end = [1_000_010.03, 2_000_010.04, 0.0];
        let mut wire = WireModel::solid_f64("line".into(), vec![start, end], WireModel::WHITE, false);
        wire.key_vertices = vec![start, end];
        wire.tangent_geoms = vec![line_geom(start, end)];

        let eye = DVec3::new(start[0], start[1], 500.0);
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: 1000.0 };
        let cursor = DVec3::from(start).lerp(DVec3::from(end), 0.4);
        let cursor_screen = world_to_screen(cursor, Mat4::IDENTITY, eye, bounds);
        let solve = |wire: &WireModel, tangent: &TangentGeom| {
            let (curve, at) = deferred_curve_at(
                tangent, wire, cursor, cursor_screen, Mat4::IDENTITY, eye, bounds,
                &mut 0, &mut None,
            )
            .unwrap();
            let DeferredCurve::Line { p1, p2 } = curve else {
                panic!("expected a straight deferred candidate");
            };
            (p1, p2, at)
        };
        let before = solve(&wire, &wire.tangent_geoms[0]);

        wire.compact_resident_geometry();
        assert_eq!(wire.tangent_geoms.capacity(), 0);
        let implicit = wire.implicit_line_tangent().expect("compact straight tangent");
        assert_eq!(solve(&wire, &implicit), before);
        assert!((before.0 - DVec3::from(start)).length() < 1e-8);
        assert!((before.1 - DVec3::from(end)).length() < 1e-8);

        wire.clear_tangent_geometry();
        assert!(wire.implicit_line_tangent().is_none());
    }

    /// A center mark (`entities/line.rs`) stores two `key_vertices` per
    /// segment plus the centre, so index `i` of `tangent_geoms` does not name
    /// vertex `i`; the endpoints must be found by value.
    #[test]
    fn exact_curve_intersections_handles_center_mark_vertex_layout() {
        let segments: [([f64; 3], [f64; 3]); 4] = [
            ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([0.0, -1.0, 0.0], [0.0, 1.0, 0.0]),
            ([2.0, 0.0, 0.0], [7.0, 0.0, 0.0]),
            ([0.0, 2.0, 0.0], [0.0, 7.0, 0.0]),
        ];
        let mut mark = WireModel::default();
        for (a, b) in segments {
            mark.key_vertices.push(a);
            mark.key_vertices.push(b);
            mark.tangent_geoms.push(line_geom(a, b));
        }
        mark.key_vertices.push([0.0, 0.0, 0.0]);

        let mut pts = exact_curve_intersections(&mark, &xy_circle(0.0, 0.0, 5.0))
            .expect("the extension lines cross the circle");
        pts.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(
            pts.len(),
            2,
            "only the two extension lines reach r=5: {pts:?}"
        );
        assert!(
            (pts[0] - DVec3::new(0.0, 5.0, 0.0)).length() < 1e-9,
            "{pts:?}"
        );
        assert!(
            (pts[1] - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9,
            "{pts:?}"
        );
    }

    /// A block entry (`cache/block_cache.rs`) appends each entity's
    /// `key_vertices` and `tangent_geoms` in turn; the seam between two
    /// entities must not be read as a segment.
    #[test]
    fn exact_curve_intersections_handles_block_entry_vertex_layout() {
        let (a0, a1) = ([-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]);
        let (b0, b1) = ([20.0, -10.0, 0.0], [20.0, 10.0, 0.0]);
        let block = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                key_vertices: vec![a0, a1, b0, b1],
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![
                    line_geom(a0, a1),
                    line_geom(b0, b1),
                    TangentGeom::PlanarCircle {
                        center: [30.0, 0.0, 0.0],
                        axis_x: [1.0, 0.0, 0.0],
                        axis_y: [0.0, 1.0, 0.0],
                        radius: 1.0,
                    },
                ],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };

        let mut pts = exact_curve_intersections(&block, &xy_circle(0.0, 0.0, 5.0))
            .expect("the first line crosses the circle");
        pts.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(pts.len(), 2, "the seam a1->b0 is not a segment: {pts:?}");
        assert!(
            (pts[0] - DVec3::new(-5.0, 0.0, 0.0)).length() < 1e-9,
            "{pts:?}"
        );
        assert!(
            (pts[1] - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9,
            "{pts:?}"
        );
    }

    /// The closing segment of a closed polyline runs from the last vertex
    /// back to the first; it must still resolve to f64 vertices rather than
    /// the f32 geom endpoints, which drift by centimetres at UTM scale.
    #[test]
    fn exact_curve_intersections_closing_segment_keeps_f64_vertices() {
        let (ox, oy) = (500_000.123456, 4_000_000.654321);
        let v = [
            [ox + 10.0, oy, 0.0],
            [ox + 10.0, oy + 10.0, 0.0],
            [ox, oy + 10.0, 0.0],
            [ox, oy, 0.0],
        ];
        let square = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                key_vertices: v.to_vec(),
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: (0..4).map(|i| line_geom(v[i], v[(i + 1) % 4])).collect(),
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };

        // Centred on the closing edge x = ox, so both crossings sit on it.
        let pts = exact_curve_intersections(&square, &xy_circle(ox, oy + 5.0, 1.0))
            .expect("the circle crosses the closing edge");
        assert_eq!(pts.len(), 2, "{pts:?}");
        for p in &pts {
            assert!(
                (p.x - ox).abs() < 1e-9,
                "closing edge fell back to f32 endpoints: {p:?}"
            );
        }
    }

    /// The by-value vertex lookup must stay linear over the wire: each geom's
    /// pair is expected at the cursor left by the previous match.
    #[test]
    fn tangent_line_endpoints_cursor_walks_the_wire_once() {
        let n = 64;
        let verts: Vec<[f64; 3]> = (0..=n).map(|i| [i as f64, (i % 3) as f64, 0.0]).collect();
        let wire = WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                key_vertices: verts.clone(),
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: (0..n).map(|i| line_geom(verts[i], verts[i + 1])).collect(),
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let mut cursor = 0usize;
        let mut deferred_cursor = 0usize;
        let mut curved_hint = None;
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
        for (i, geom) in wire.tangent_geoms.iter().enumerate() {
            let TangentGeom::Line { p1, p2 } = geom else {
                unreachable!()
            };
            let (a, b) = tangent_line_endpoints(&wire, *p1, *p2, &mut cursor);
            assert_eq!(a, DVec3::from_array(verts[i]));
            assert_eq!(b, DVec3::from_array(verts[i + 1]));
            assert_eq!(
                cursor,
                i + 1,
                "cursor must land on the segment's end vertex"
            );
            let (curve, _) = deferred_curve_at(
                geom, &wire, DVec3::ZERO, Point::ORIGIN, Mat4::IDENTITY, DVec3::ZERO,
                bounds, &mut deferred_cursor, &mut curved_hint,
            ).unwrap();
            assert_eq!(curve, DeferredCurve::Line { p1: a, p2: b });
            assert_eq!(deferred_cursor, i + 1);
        }
    }

    #[test]
    fn test_is_ellipse_param_on_arc() {
        use std::f64::consts::{PI, TAU};
        // Full ellipse
        assert!(is_ellipse_param_on_arc(0.0, 0.0, TAU));
        assert!(is_ellipse_param_on_arc(PI, 0.0, TAU));
        assert!(is_ellipse_param_on_arc(PI, 0.0, 0.0));
        assert!(is_ellipse_param_on_arc(0.5, -PI, PI));

        // Upper half: 0 to PI
        assert!(is_ellipse_param_on_arc(0.0, 0.0, PI));
        assert!(is_ellipse_param_on_arc(PI / 2.0, 0.0, PI));
        assert!(is_ellipse_param_on_arc(PI, 0.0, PI));
        // Over the break
        assert!(!is_ellipse_param_on_arc(3.0 * PI / 2.0, 0.0, PI));
        assert!(!is_ellipse_param_on_arc(7.0 * PI / 4.0, 0.0, PI));

        // Wrapping arc: 3*PI/2 to PI/2
        let start = 3.0 * PI / 2.0;
        let end = PI / 2.0;
        assert!(is_ellipse_param_on_arc(start, start, end));
        assert!(is_ellipse_param_on_arc(0.0, start, end));
        assert!(is_ellipse_param_on_arc(end, start, end));
        // Over the break (e.g. at PI)
        assert!(!is_ellipse_param_on_arc(PI, start, end));
        assert!(!is_ellipse_param_on_arc(3.0 * PI / 4.0, start, end));
    }

    #[test]
    fn test_planar_ellipse_tangent_points() {
        use std::f64::consts::{PI, TAU};
        let center = DVec3::ZERO;
        let major = DVec3::new(10.0, 0.0, 0.0);
        let normal = DVec3::Z;
        let ratio = 0.5; // a = 10, b = 5

        // Point outside at (10, 10, 0)
        let from = DVec3::new(10.0, 10.0, 0.0);

        // Full ellipse should have 2 tangent points
        let full_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 0.0, TAU);
        assert_eq!(full_pts.len(), 2);

        // Ellipse arc only spanning 0..PI (upper half)
        // Tangent points from (10, 10): one is near (10, 0), one near (0, 5)
        // Upper half includes [0, PI], so any tangent with t in [0, PI] is kept.
        let arc_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 0.0, PI);
        for pt in &arc_pts {
            let t = (pt.y / 5.0).atan2(pt.x / 10.0);
            assert!(is_ellipse_param_on_arc(t, 0.0, PI));
        }

        // Ellipse arc spanning 4.0..5.0 (third quadrant, far away from tangents)
        let empty_pts = planar_ellipse_tangent_points(from, center, major, normal, ratio, 4.0, 5.0);
        assert!(empty_pts.is_empty());
    }

    /// Hovering a shape's edge marks its centre (#311): a circle's with
    /// Center on, a closed polyline's with Geometric Center on, and neither
    /// when its snap mode is off.
    #[test]
    fn hovering_a_shape_marks_its_centre_for_the_snap_modes_on() {
        let square = |hint| WireModel {
            aabb: [-50.0, -50.0, 50.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![
                    [-50.0, -50.0, 0.0],
                    [50.0, -50.0, 0.0],
                    [50.0, 50.0, 0.0],
                    [-50.0, 50.0, 0.0],
                    [-50.0, -50.0, 0.0],
                ]
                .into_iter()
                .collect(),
                extras: ocs_model::display::wire_model::WireExtras {
                    snap_pts: vec![(DVec3::new(0.0, 0.0, 0.0), hint)],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let on_edge = DVec3::new(50.0, 10.0, 0.0);
        let cursor = world_to_screen(on_edge, view_rot, DVec3::ZERO, bounds);
        let cue = |modes: &[SnapType], hint| {
            let mut snapper = Snapper::default();
            snapper.snap_enabled = true;
            snapper.enabled = modes.iter().copied().collect();
            let wires = vec![square(hint)];
            snapper.update_centre_cue(on_edge, cursor, wires.as_slice(), view_rot, DVec3::ZERO, bounds);
            snapper.centre_cue.map(|(c, _)| c)
        };
        assert_eq!(cue(&[SnapType::Center], SnapHint::Center), Some(DVec3::ZERO));
        assert_eq!(
            cue(&[SnapType::GeometricCenter], SnapHint::GeometricCenter),
            Some(DVec3::ZERO),
            "a closed shape's geometric centre"
        );
        assert_eq!(cue(&[SnapType::Center], SnapHint::GeometricCenter), None, "GCEN off");
        assert_eq!(cue(&[SnapType::GeometricCenter], SnapHint::Center), None, "CEN off");
    }

    #[test]
    fn tangent_point_beats_rim_center() {
        // TAN and CEN on, the cursor on the circle at the tangent point seen
        // from the base: Tangent wins, not the rim-hover Center (#1768).
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Tangent, SnapType::Center].into_iter().collect();
        snapper.from_point = Some(DVec3::new(100.0, 0.0, 0.0));
        let points = (0..=64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::TAU;
                [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
            })
            .collect();
        let circle = WireModel {
            aabb: [-50.0, -50.0, 50.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    snap_pts: vec![(DVec3::ZERO, SnapHint::Center)],
                    tangent_geoms: vec![TangentGeom::Circle {
                    center: [0.0, 0.0, 0.0],
                    radius: 50.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![circle];
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let tangent = DVec3::new(25.0, 50.0 * 0.75f64.sqrt(), 0.0);
        let cursor = world_to_screen(tangent, view_rot, DVec3::ZERO, bounds);
        let snap = snapper
            .snap(
                tangent,
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("a snap on the rim");
        assert_eq!(snap.snap_type, SnapType::Tangent);
        assert!((snap.world - tangent).length() < 1e-3);
    }

    #[test]
    fn curved_tangent_snap_stays_on_cursor_side_of_ellipse() {
        // When `tangent_lines` is true (ARC / CIRCLE_2P / CIRCLE_3P), Tangent
        // snap must land on the curve under the cursor rather than jumping to
        // the straight-line tangent from `from_point` on the opposite side.
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Tangent].into_iter().collect();
        snapper.from_point = Some(DVec3::new(100.0, 0.0, 0.0));
        snapper.tangent_lines = true;

        let points = (0..=64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::TAU;
                [50.0 * a.cos(), 25.0 * a.sin(), 0.0]
            })
            .collect();
        let ellipse = WireModel {
            aabb: [-50.0, -25.0, 50.0, 25.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center: [0.0, 0.0, 0.0],
                    major_axis: [50.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    minor_axis_ratio: 0.5,
                    start_param: 0.0,
                    end_param: std::f64::consts::TAU,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![ellipse];
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };

        // Hover on the LEFT (far) side of the ellipse, opposite from `from_point`.
        let left_rim = DVec3::new(-50.0, 0.0, 0.0);
        let cursor = world_to_screen(left_rim, view_rot, DVec3::ZERO, bounds);
        let hit = snapper
            .snap(
                left_rim,
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("curved tangent snap on left rim");
        assert_eq!(hit.snap_type, SnapType::Tangent);
        assert!(
            (hit.world - left_rim).length() < 1e-3,
            "expected snap at left rim (-50, 0), got {:?}",
            hit.world
        );
        assert!(
            pulling_snap(Some(hit), cursor, snapper.osnap_radius_px).is_some(),
            "curved tangent snap must pull under cursor so hover preview and click match"
        );

        // With `tangent_lines = false` (LINE), it still computes the straight-line
        // tangent from `from_point` (at x = +25 on the right half).
        snapper.tangent_lines = false;
        let line_hit = snapper
            .snap(
                left_rim,
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("line tangent snap");
        assert_eq!(line_hit.snap_type, SnapType::Tangent);
        assert!(
            line_hit.world.x > 20.0,
            "straight-line tangent from (100,0) should land on right half, got {:?}",
            line_hit.world
        );
    }

    #[test]
    fn line_tangent_from_inside_arc_or_circle_does_not_snap() {
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Tangent].into_iter().collect();
        // Start point inside the arc's circle (at center) -> no straight-line tangent exists.
        snapper.from_point = Some(DVec3::new(0.0, 0.0, 0.0));
        snapper.tangent_lines = false;

        let points = (0..=32)
            .map(|i| {
                let a = i as f32 / 32.0 * std::f32::consts::PI;
                [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
            })
            .collect();
        let arc_wire = WireModel {
            aabb: [-50.0, 0.0, 50.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Arc {
                    center: [0.0, 0.0, 0.0],
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius: 50.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::PI,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![arc_wire];
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let top = DVec3::new(0.0, 50.0, 0.0);
        let cursor = world_to_screen(top, view_rot, DVec3::ZERO, bounds);
        let hit = snapper.snap(
            top,
            cursor,
            wires.as_slice(),
            view_rot,
            DVec3::ZERO,
            bounds,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(
            hit.is_none(),
            "LINE tangent from inside an arc must not snap like Nearest, got {hit:?}"
        );
    }

    #[test]
    fn a_skipped_snap_gives_way_to_the_next_one() {
        // TAN and CEN on, the cursor at the tangent point of a circle seen
        // from (100, 0): Tangent, then the rim-hover Center, then nothing.
        let mut snapper = Snapper {
            enabled: [SnapType::Tangent, SnapType::Center].into_iter().collect(),
            from_point: Some(DVec3::new(100.0, 0.0, 0.0)),
            ..Snapper::default()
        };
        let points = (0..=64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::TAU;
                [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
            })
            .collect();
        let wires = vec![WireModel {
            aabb: [-50.0, -50.0, 50.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    snap_pts: vec![(DVec3::ZERO, SnapHint::Center)],
                    tangent_geoms: vec![TangentGeom::Circle {
                    center: [0.0, 0.0, 0.0],
                    radius: 50.0,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        }];
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let tangent = DVec3::new(25.0, 50.0 * 0.75f64.sqrt(), 0.0);
        let cursor = world_to_screen(tangent, view_rot, DVec3::ZERO, bounds);
        let snap = |snapper: &Snapper| {
            snapper.snap(
                tangent,
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
        };

        let first = snap(&snapper).expect("Tangent");
        assert_eq!(first.snap_type, SnapType::Tangent);
        snapper.skip_in_cycle(&first, cursor);
        let second = snap(&snapper).expect("the rim-hover Center");
        assert_eq!(second.snap_type, SnapType::Center);
        assert!(second.world.length() < 1e-9);
        // The Center is not offered again as a point of the hovered circle.
        snapper.skip_in_cycle(&second, cursor);
        assert!(snap(&snapper).is_none());
        assert_eq!(snapper.cycle_len(), 2);

        snapper.end_cycle();
        assert_eq!(snap(&snapper).unwrap().snap_type, SnapType::Tangent);
    }

    #[test]
    fn a_skipped_tangent_gives_way_to_the_other_object() {
        // A tangent object pick (TTR) over two circles that cross at the
        // cursor: Tab moves from the first circle to the second.
        let circle = |center: DVec3, radius: f64| {
            let points = (0..=256)
                .map(|i| {
                    let a = i as f64 / 256.0 * std::f64::consts::TAU;
                    let p = center + radius * DVec3::new(a.cos(), a.sin(), 0.0);
                    [p.x as f32, p.y as f32, 0.0]
                })
                .collect();
            WireModel {
                aabb: [
                    (center.x - radius) as f32,
                    (center.y - radius) as f32,
                    (center.x + radius) as f32,
                    (center.y + radius) as f32,
                ],
                geom: std::sync::Arc::new(crate::scene::WireGeom {
                    points,
                    extras: ocs_model::display::wire_model::WireExtras {
                        tangent_geoms: vec![TangentGeom::Circle {
                        center: [center.x as f32, center.y as f32, 0.0],
                        radius: radius as f32,
                    }],
                        ..Default::default()
                    }.into_optional(),
                    ..crate::scene::WireGeom::default()
                }),
                ..Default::default()
            }
        };
        let crossing = DVec3::new(50.0 * 0.6f64.cos(), 50.0 * 0.6f64.sin(), 0.0);
        let second = crossing + 40.0 * DVec3::new((-0.3f64).cos(), (-0.3f64).sin(), 0.0);
        let wires = vec![circle(DVec3::ZERO, 50.0), circle(second, 40.0)];
        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let cursor = world_to_screen(crossing, view_rot, DVec3::ZERO, bounds);
        let mut snapper = Snapper::default();
        let snap = |snapper: &Snapper| {
            snapper
                .snap_tangent_only(
                    crossing.as_vec3(),
                    cursor,
                    wires.as_slice(),
                    view_rot,
                    DVec3::ZERO,
                    bounds,
                )
                .expect("a tangent object")
        };

        let first = snap(&snapper);
        assert_eq!(first.snap_type, SnapType::Tangent);
        snapper.skip_in_cycle(&first, cursor);
        let next = snap(&snapper);
        assert_eq!(next.snap_type, SnapType::Tangent);
        let centre = |hit: &SnapResult| match hit.tangent_obj {
            Some(TangentObject::Circle { center, .. }) => center,
            other => panic!("a circle, not {other:?}"),
        };
        assert!((centre(&first) - centre(&next)).length() > 1.0);
    }

    #[test]
    fn the_cycle_ends_when_the_pointer_leaves_the_aperture() {
        let mut snapper = Snapper {
            osnap_radius_px: 10.0,
            ..Snapper::default()
        };
        let hit = SnapResult {
            world: DVec3::new(3.0, 7.0, 0.0),
            screen: Point::new(300.0, 200.0),
            snap_type: SnapType::Endpoint,
            tangent_obj: None,
            deferred: None,
            extension_base: None,
            extension_base2: None,
            extension_origin: None,
            extension_dir: None,
            viewport: None,
            source: None,
            secondary_source: None,
            model_point: None,
        };
        snapper.skip_in_cycle(&hit, Point::new(300.0, 200.0));
        snapper.keep_cycle_near(Point::new(306.0, 208.0));
        assert_eq!(snapper.cycle_len(), 1, "10 px away: in the aperture");
        snapper.keep_cycle_near(Point::new(306.0, 208.1));
        assert_eq!(snapper.cycle_len(), 0);
    }

    #[test]
    fn perpendicular_foot_ranks_by_distance_like_endpoint() {
        // PER, END and CEN on, base at (100, 0): the foot on the circle at
        // (50, 0) is under the cursor, so it beats the rim-hover Center; a
        // line's endpoint nearer the cursor still beats the foot. (#1914)
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [
            SnapType::Perpendicular,
            SnapType::Endpoint,
            SnapType::Center,
        ]
        .into_iter()
        .collect();
        snapper.from_point = Some(DVec3::new(100.0, 0.0, 0.0));
        let points = (0..=64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::TAU;
                [50.0 * a.cos(), 50.0 * a.sin(), 0.0]
            })
            .collect();
        let circle = WireModel {
            aabb: [-50.0, -50.0, 50.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points,
                extras: ocs_model::display::wire_model::WireExtras {
                    // The quadrant hint marks it closed: its seam is no endpoint.
                    snap_pts: vec![
                        (DVec3::ZERO, SnapHint::Center),
                        (DVec3::new(0.0, 50.0, 0.0), SnapHint::Quadrant),
                    ],
                    tangent_geoms: vec![TangentGeom::Circle {
                        center: [0.0, 0.0, 0.0],
                        radius: 50.0,
                    }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        // Ends 3 px left of the foot (1 px = 1 unit at this zoom).
        let line = WireModel {
            aabb: [47.0, -30.0, 47.0, 0.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[47.0, -30.0, 0.0], [47.0, 0.0, 0.0]].into(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![circle, line];
        let view_rot = Mat4::from_scale(Vec3::new(0.002, 0.002, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let pick = |at: DVec3| {
            let cursor = world_to_screen(at, view_rot, DVec3::ZERO, bounds);
            snapper
                .snap(
                    at,
                    cursor,
                    wires.as_slice(),
                    view_rot,
                    DVec3::ZERO,
                    bounds,
                    Vec3::ZERO,
                    (Vec3::X, Vec3::Y, Vec3::Z),
                    None,
                )
                .expect("a snap near the rim")
        };
        let foot = pick(DVec3::new(50.0, 0.5, 0.0));
        assert_eq!(foot.snap_type, SnapType::Perpendicular);
        assert!((foot.world - DVec3::new(50.0, 0.0, 0.0)).length() < 1e-3);
        let end = pick(DVec3::new(47.5, 0.5, 0.0));
        assert_eq!(end.snap_type, SnapType::Endpoint);
    }

    #[test]
    fn hovered_polyline_offers_the_ends_of_the_segment_under_the_cursor() {
        // A Z: the outer end sits nearer the cursor than the inner vertex,
        // but the cursor is on the middle segment, whose end it gets. (#3834)
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Endpoint, SnapType::Midpoint]
            .into_iter()
            .collect();
        let verts = [
            [233.0, 509.0, 0.0],
            [148.0, 472.0, 0.0],
            [1054.0, 241.0, 0.0],
            [1001.0, 170.0, 0.0],
        ];
        let z = WireModel {
            aabb: [148.0, 170.0, 1054.0, 509.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: verts.iter().map(|p| p.map(|c| c as f32)).collect(),
                key_vertices: verts.to_vec(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![z];
        let view_rot = Mat4::from_scale(Vec3::new(0.001, 0.001, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let at = DVec3::new(148.0 + 0.2 * 906.0, 472.0 - 0.2 * 231.0, 0.0);
        let cursor = world_to_screen(at, view_rot, DVec3::ZERO, bounds);
        let hit = snapper
            .snap(
                at,
                cursor,
                wires.as_slice(),
                view_rot,
                DVec3::ZERO,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("the hovered segment's end");
        assert_eq!(hit.snap_type, SnapType::Endpoint);
        assert!((hit.world - DVec3::new(148.0, 472.0, 0.0)).length() < 1e-3);
    }

    #[test]
    fn ellipse_arc_tangent_snap_ignores_break() {
        use std::f64::consts::PI;
        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Tangent].into_iter().collect();

        // Upper semi-ellipse: center at (0, 0), a = 100, b = 50, theta from 0 to PI
        let center = [0.0, 0.0, 0.0];
        let major_axis = [100.0, 0.0, 0.0];
        let normal = [0.0, 0.0, 1.0];
        let minor_axis_ratio = 0.5;
        let start_param = 0.0;
        let end_param = PI;

        // Sample points along the upper semi-ellipse (0..PI)
        let mut points = Vec::new();
        let segments = 32;
        for i in 0..=segments {
            let t = (i as f64 / segments as f64) * PI;
            points.push([(100.0 * t.cos()) as f32, (50.0 * t.sin()) as f32, 0.0]);
        }

        let ellipse_arc = WireModel {
            aabb: [-100.0, -50.0, 100.0, 50.0],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                extras: ocs_model::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarEllipse {
                    center,
                    major_axis,
                    normal,
                    minor_axis_ratio,
                    start_param,
                    end_param,
                }],
                    ..Default::default()
                }.into_optional(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let wires = vec![ellipse_arc];

        let view_rot = Mat4::from_scale(Vec3::new(0.005, 0.005, 1.0));
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let eye = DVec3::ZERO;

        // 1. Cursor hovering directly over the drawn arc near apex (0, 50, 0)
        let cursor_world_arc = DVec3::new(0.0, 50.0, 0.0);
        let cursor_screen_arc = world_to_screen(cursor_world_arc, view_rot, eye, bounds);
        let res_arc = snapper.snap(
            cursor_world_arc,
            cursor_screen_arc,
            wires.as_slice(),
            view_rot,
            eye,
            bounds,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(
            res_arc.is_some(),
            "cursor near valid ellipse arc must snap to tangent"
        );
        let snap = res_arc.unwrap();
        assert_eq!(snap.snap_type, SnapType::Tangent);
        assert!((snap.world.y - 50.0).abs() < 1.0);

        // 2. Cursor hovering over the break at (0, -50, 0)
        let cursor_world_break = DVec3::new(0.0, -50.0, 0.0);
        let cursor_screen_break = world_to_screen(cursor_world_break, view_rot, eye, bounds);
        let res_break = snapper.snap(
            cursor_world_break,
            cursor_screen_break,
            wires.as_slice(),
            view_rot,
            eye,
            bounds,
            Vec3::ZERO,
            (Vec3::X, Vec3::Y, Vec3::Z),
            None,
        );
        assert!(
            res_break.is_none(),
            "cursor over ellipse arc break must NOT snap to tangent"
        );
    }

    #[test]
    fn test_parse_snap_override() {
        use super::{parse_snap_override, SnapOverrideKind, SnapType};

        // 3-letter prefixes
        assert_eq!(
            parse_snap_override("end"),
            Some(SnapOverrideKind::Mode(SnapType::Endpoint))
        );
        assert_eq!(
            parse_snap_override("mid"),
            Some(SnapOverrideKind::Mode(SnapType::Midpoint))
        );
        assert_eq!(
            parse_snap_override("cen"),
            Some(SnapOverrideKind::Mode(SnapType::Center))
        );
        assert_eq!(
            parse_snap_override("nod"),
            Some(SnapOverrideKind::Mode(SnapType::Node))
        );
        assert_eq!(
            parse_snap_override("qua"),
            Some(SnapOverrideKind::Mode(SnapType::Quadrant))
        );
        assert_eq!(
            parse_snap_override("int"),
            Some(SnapOverrideKind::Mode(SnapType::Intersection))
        );
        assert_eq!(
            parse_snap_override("ext"),
            Some(SnapOverrideKind::Mode(SnapType::Extension))
        );
        assert_eq!(
            parse_snap_override("ins"),
            Some(SnapOverrideKind::Mode(SnapType::Insertion))
        );
        assert_eq!(
            parse_snap_override("per"),
            Some(SnapOverrideKind::Mode(SnapType::Perpendicular))
        );
        assert_eq!(
            parse_snap_override("tan"),
            Some(SnapOverrideKind::Mode(SnapType::Tangent))
        );
        assert_eq!(
            parse_snap_override("nea"),
            Some(SnapOverrideKind::Mode(SnapType::Nearest))
        );
        assert_eq!(
            parse_snap_override("app"),
            Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
        );
        assert_eq!(
            parse_snap_override("par"),
            Some(SnapOverrideKind::Mode(SnapType::Parallel))
        );
        assert_eq!(parse_snap_override("non"), Some(SnapOverrideKind::None));
        assert_eq!(
            parse_snap_override("geo"),
            Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
        );
        assert_eq!(
            parse_snap_override("gce"),
            Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
        );

        // Case insensitivity & leading underscores
        assert_eq!(
            parse_snap_override("_MID"),
            Some(SnapOverrideKind::Mode(SnapType::Midpoint))
        );
        assert_eq!(
            parse_snap_override("_Endpoint"),
            Some(SnapOverrideKind::Mode(SnapType::Endpoint))
        );
        assert_eq!(
            parse_snap_override("  _NON  "),
            Some(SnapOverrideKind::None)
        );
        assert_eq!(
            parse_snap_override("CEN"),
            Some(SnapOverrideKind::Mode(SnapType::Center))
        );

        // Full names and aliases
        assert_eq!(
            parse_snap_override("endpoint"),
            Some(SnapOverrideKind::Mode(SnapType::Endpoint))
        );
        assert_eq!(
            parse_snap_override("midpoint"),
            Some(SnapOverrideKind::Mode(SnapType::Midpoint))
        );
        assert_eq!(
            parse_snap_override("center"),
            Some(SnapOverrideKind::Mode(SnapType::Center))
        );
        assert_eq!(
            parse_snap_override("centre"),
            Some(SnapOverrideKind::Mode(SnapType::Center))
        );
        assert_eq!(
            parse_snap_override("quadrant"),
            Some(SnapOverrideKind::Mode(SnapType::Quadrant))
        );
        assert_eq!(
            parse_snap_override("intersection"),
            Some(SnapOverrideKind::Mode(SnapType::Intersection))
        );
        assert_eq!(
            parse_snap_override("perpendicular"),
            Some(SnapOverrideKind::Mode(SnapType::Perpendicular))
        );
        assert_eq!(
            parse_snap_override("tangent"),
            Some(SnapOverrideKind::Mode(SnapType::Tangent))
        );
        assert_eq!(
            parse_snap_override("nearest"),
            Some(SnapOverrideKind::Mode(SnapType::Nearest))
        );
        assert_eq!(
            parse_snap_override("apparent"),
            Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
        );
        assert_eq!(
            parse_snap_override("apparentintersection"),
            Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
        );
        assert_eq!(
            parse_snap_override("appint"),
            Some(SnapOverrideKind::Mode(SnapType::ApparentIntersection))
        );
        assert_eq!(
            parse_snap_override("parallel"),
            Some(SnapOverrideKind::Mode(SnapType::Parallel))
        );
        assert_eq!(
            parse_snap_override("insert"),
            Some(SnapOverrideKind::Mode(SnapType::Insertion))
        );
        assert_eq!(
            parse_snap_override("insertion"),
            Some(SnapOverrideKind::Mode(SnapType::Insertion))
        );
        assert_eq!(parse_snap_override("none"), Some(SnapOverrideKind::None));
        assert_eq!(
            parse_snap_override("gcen"),
            Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
        );
        assert_eq!(
            parse_snap_override("geometriccenter"),
            Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
        );
        assert_eq!(
            parse_snap_override("geocenter"),
            Some(SnapOverrideKind::Mode(SnapType::GeometricCenter))
        );

        // Rejection of strings shorter than 3 chars
        assert_eq!(parse_snap_override("en"), None);
        assert_eq!(parse_snap_override("mi"), None);
        assert_eq!(parse_snap_override("ce"), None);
        assert_eq!(parse_snap_override("p"), None);
        assert_eq!(parse_snap_override("no"), None);
        assert_eq!(parse_snap_override("_m"), None);
        assert_eq!(parse_snap_override(""), None);

        // Non-matching tokens
        assert_eq!(parse_snap_override("line"), None);
        assert_eq!(parse_snap_override("circle"), None);
        assert_eq!(parse_snap_override("10,20"), None);
        assert_eq!(parse_snap_override("@5<45"), None);
        assert_eq!(parse_snap_override("undo"), None);
        assert_eq!(parse_snap_override("close"), None);
    }

    #[test]
    fn node_snap_from_dot_works_unindexed_indexed_and_with_xclip() {
        use std::sync::Arc;
        use crate::scene::pick::interaction_index::InteractionIndex;
        use crate::scene::pick::xclip::clip_wires;

        let target = DVec3::new(1_000_000.125_001, -2_000_000.375_002, 42.625_003);
        let mut scene = crate::scene::Scene::new();
        scene.session.document.header.point_display_mode = 0;
        let mut pt = document::entities::Point::new();
        pt.location = document::types::Vector3::new(target.x, target.y, target.z);
        let handle = scene.add_entity(document::entities::EntityType::Point(pt));
        let wires = scene.wire_models_for(&[handle]);
        assert_eq!(wires.len(), 1);
        let dot = &wires[0];
        assert!(dot.node_snap_from_dot);
        assert!(dot.geom.extras.is_none());
        assert_eq!(dot.snap_point_count(), 1);
        let implicit = dot
            .implicit_node_snap()
            .expect("dot wire exposes implicit node snap");
        assert!((implicit - target).length() < 1e-6);

        let mut snapper = Snapper::default();
        snapper.snap_enabled = true;
        snapper.enabled = [SnapType::Node].into_iter().collect();

        let view = Mat4::IDENTITY;
        let eye = DVec3::new(target.x, target.y, target.z + 500.0);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        };
        let cursor = target + DVec3::new(0.01, 0.01, 0.0);
        let screen = world_to_screen(cursor, view, eye, bounds);

        // Unindexed discrete preview snap
        let unindexed = snapper
            .snap_discrete_preview(screen, wires.as_slice(), view, eye, bounds)
            .expect("unindexed node snap should hit dot wire");
        assert_eq!(unindexed.snap_type, SnapType::Node);
        assert!((unindexed.world - target).length() < 1e-6);

        // Indexed snap via InteractionIndex
        let arc_wires = Arc::new(wires.clone());
        let index = InteractionIndex::build(&arc_wires);
        let candidates = index.query_xy(
            Arc::clone(&arc_wires),
            [target.x - 1.0, target.y - 1.0, target.x + 1.0, target.y + 1.0],
        );
        assert_eq!(candidates.len(), 1);
        let indexed = snapper
            .snap(
                cursor,
                screen,
                &candidates,
                view,
                eye,
                bounds,
                Vec3::ZERO,
                (Vec3::X, Vec3::Y, Vec3::Z),
                None,
            )
            .expect("indexed node snap should hit dot wire");
        assert_eq!(indexed.snap_type, SnapType::Node);
        assert!((indexed.world - target).length() < 1e-6);

        // XCLIP inside preserves implicit node snap; outside removes the wire
        let mut inside = wires.clone();
        clip_wires(
            &mut inside,
            &[
                [target.x - 5.0, target.y - 5.0],
                [target.x + 5.0, target.y - 5.0],
                [target.x + 5.0, target.y + 5.0],
                [target.x - 5.0, target.y + 5.0],
            ],
        );
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].snap_point_count(), 1);
        assert!(inside[0].implicit_node_snap().is_some());

        let mut outside = wires;
        clip_wires(
            &mut outside,
            &[
                [target.x + 10.0, target.y + 10.0],
                [target.x + 20.0, target.y + 10.0],
                [target.x + 20.0, target.y + 20.0],
                [target.x + 10.0, target.y + 20.0],
            ],
        );
        assert!(outside.is_empty());
    }
}
